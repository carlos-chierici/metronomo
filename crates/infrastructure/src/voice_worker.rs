//! A thread que roda o sintetizador da contagem falada e entrega o resultado à aplicação
//! (`VoiceWorker`, um `VoiceSource`).

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use application::ports::{VoiceSamples, VoiceSource, VoiceSynthesizer, Waker};

/// Começo de toda mensagem de voz indisponível.
const VOICE_UNAVAILABLE: &str = "Contagem falada indisponível";

/// A mensagem de voz indisponível, com o detalhe entre parênteses quando há (uma pontuação
/// só para o sintetizador e a thread).
pub(crate) fn voice_unavailable(detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("{VOICE_UNAVAILABLE} ({detail})."),
        None => format!("{VOICE_UNAVAILABLE}."),
    }
}

/// Acorda a UI quando a thread da voz termina, mesmo num pânico (a UI então vê o canal
/// fechado e mostra a voz como indisponível).
struct WakeOnExit(Arc<dyn Waker>);

impl Drop for WakeOnExit {
    fn drop(&mut self) {
        self.0.wake();
    }
}

/// Inicia a thread da voz com o corpo dado (injetável: os testes simulam a falha).
type Spawner = fn(Box<dyn FnOnce() + Send>) -> std::io::Result<()>;

fn spawn_voice_thread(body: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("metronomo-voz".into())
        .spawn(body)
        .map(drop)
}

/// Em que pé está a entrega do resultado.
enum Delivery {
    Waiting(Receiver<Result<VoiceSamples, String>>),
    /// A thread nem iniciou: a falha é entregue uma vez.
    Failed(String),
    Done,
}

/// Roda o sintetizador numa thread e entrega o resultado como `VoiceSource`.
pub struct VoiceWorker {
    delivery: Delivery,
}

impl VoiceWorker {
    pub fn spawn(synth: Box<dyn VoiceSynthesizer>, words: u8, waker: Arc<dyn Waker>) -> Self {
        Self::spawn_with(synth, words, waker, spawn_voice_thread)
    }

    fn spawn_with(
        synth: Box<dyn VoiceSynthesizer>,
        words: u8,
        waker: Arc<dyn Waker>,
        spawner: Spawner,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let spawned = spawner(Box::new(move || {
            let _wake = WakeOnExit(waker);
            // Local declarado depois da guarda: é solto antes dela (ordem inversa), e quem
            // acordar já vê o resultado ou o canal fechado.
            let tx = tx;
            let _ = tx.send(synth.synthesize_counts(words));
        }));
        let delivery = match spawned {
            Ok(()) => Delivery::Waiting(rx),
            Err(e) => {
                log::warn!("sem thread de voz: {e}");
                Delivery::Failed(voice_unavailable(Some(&e.to_string())))
            }
        };
        Self { delivery }
    }
}

impl VoiceSource for VoiceWorker {
    fn poll(&mut self) -> Option<Result<VoiceSamples, String>> {
        let result = match &self.delivery {
            Delivery::Done => return None,
            Delivery::Failed(message) => Err(message.clone()),
            Delivery::Waiting(rx) => match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err(voice_unavailable(None)),
            },
        };
        self.delivery = Delivery::Done;
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{CountingWaker, NoWake};

    #[test]
    fn the_unavailable_message_has_one_punctuation() {
        assert_eq!(voice_unavailable(None), "Contagem falada indisponível.");
        assert_eq!(
            voice_unavailable(Some("sem voz")),
            "Contagem falada indisponível (sem voz)."
        );
    }

    #[test]
    fn worker_delivers_once() {
        struct Fixed;
        impl VoiceSynthesizer for Fixed {
            fn synthesize_counts(&self, max: u8) -> Result<VoiceSamples, String> {
                Ok(VoiceSamples {
                    sample_rate: 8_000,
                    words: vec![vec![0.1; 10]; usize::from(max)],
                    language: "pt-br".into(),
                })
            }
        }
        let mut w = VoiceWorker::spawn(Box::new(Fixed), 4, Arc::new(NoWake));
        let result = loop {
            if let Some(r) = w.poll() {
                break r;
            }
            std::thread::yield_now();
        };
        assert_eq!(result.unwrap().words.len(), 4);
        assert!(w.poll().is_none());
    }

    #[test]
    fn a_voice_thread_that_does_not_start_reports_once() {
        struct Never;
        impl VoiceSynthesizer for Never {
            fn synthesize_counts(&self, _max: u8) -> Result<VoiceSamples, String> {
                unreachable!("a thread não iniciou")
            }
        }
        let mut w = VoiceWorker::spawn_with(Box::new(Never), 4, Arc::new(NoWake), |_| {
            Err(std::io::Error::other("sem recursos"))
        });
        let first = w.poll().expect("a falha é entregue");
        assert_eq!(
            first.unwrap_err(),
            "Contagem falada indisponível (sem recursos)."
        );
        assert!(w.poll().is_none(), "uma vez só");
    }

    #[test]
    fn a_panicking_synthesizer_still_wakes_the_ui() {
        struct Broken;
        impl VoiceSynthesizer for Broken {
            fn synthesize_counts(&self, _max: u8) -> Result<VoiceSamples, String> {
                panic!("síntese quebrou")
            }
        }
        let waker = Arc::new(CountingWaker::default());
        let mut w = VoiceWorker::spawn(Box::new(Broken), 4, waker.clone());
        let result = loop {
            if let Some(r) = w.poll() {
                break r;
            }
            std::thread::yield_now();
        };
        assert_eq!(result.unwrap_err(), "Contagem falada indisponível.");
        let started = std::time::Instant::now();
        while waker.count() == 0 {
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
            std::thread::yield_now();
        }
    }
}
