//! Fila local de comandos de controle (Start/Stop/Preview/Notify), reenviada até entrar
//! na fila da porta.
//!
//! Regras: um Stop pendente cancela um Start pendente e vice-versa; um Preview que não
//! saiu em 300 ms expira (o som atrasado confundiria); o reenvio rápido só é agendado
//! quando a porta recusou por fila cheia (sem stream, quem acorda é a abertura).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::{Pitch, SoundKind};
use engine::{EngineCommand, EngineConfig, EngineSnapshot};

use crate::ports::{AudioPort, SendRejected};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pending {
    Start {
        generation: u32,
        resume: Option<EngineSnapshot>,
    },
    Stop,
    Preview {
        sound: SoundKind,
        pitch: Pitch,
        gain: f32,
        queued: Instant,
    },
    Notify,
}

/// Resultado de um envio da fila.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flushed {
    /// Geração do Start que entrou (a configuração enviada é a corrente).
    pub started: Option<u32>,
    /// Um Stop entrou.
    pub stopped: bool,
    /// Um Preview ou Notify entrou (o som ainda vai soar um pouco).
    pub effects: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CommandQueue {
    queue: VecDeque<Pending>,
    /// A porta recusou o último envio por fila cheia.
    port_full: bool,
}

impl CommandQueue {
    pub const PREVIEW_EXPIRY: Duration = Duration::from_millis(300);
    /// Reenvio quando a fila da porta recusou (cheia).
    pub const RESEND: Duration = Duration::from_millis(20);

    fn cancel_transport(&mut self) {
        self.queue
            .retain(|p| !matches!(p, Pending::Start { .. } | Pending::Stop));
    }

    /// Start de uma geração nova (substitui Start/Stop pendentes).
    pub fn start(&mut self, generation: u32) {
        self.cancel_transport();
        self.queue.push_back(Pending::Start {
            generation,
            resume: None,
        });
    }

    /// Retomada depois de recriar o stream: vai à frente dos efeitos pendentes.
    pub fn resume(&mut self, generation: u32, resume: Option<EngineSnapshot>) {
        self.queue.push_front(Pending::Start { generation, resume });
    }

    pub fn stop(&mut self) {
        self.cancel_transport();
        self.queue.push_back(Pending::Stop);
    }

    /// O motor novo já está parado: um Stop pendente não tem o que parar.
    pub fn discard_stops(&mut self) {
        self.queue.retain(|p| !matches!(p, Pending::Stop));
    }

    pub fn preview(&mut self, sound: SoundKind, pitch: Pitch, gain: f32, now: Instant) {
        self.queue.push_back(Pending::Preview {
            sound,
            pitch,
            gain,
            queued: now,
        });
    }

    pub fn notify(&mut self) {
        self.queue.push_back(Pending::Notify);
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.port_full = false;
    }

    /// Há Start ou Stop esperando?
    pub fn has_transport(&self) -> bool {
        self.queue
            .iter()
            .any(|p| matches!(p, Pending::Start { .. } | Pending::Stop))
    }

    pub fn has_start(&self) -> bool {
        self.queue
            .iter()
            .any(|p| matches!(p, Pending::Start { .. }))
    }

    fn expire_previews(&mut self, now: Instant) {
        self.queue.retain(|p| match p {
            Pending::Preview { queued, .. } => {
                now.saturating_duration_since(*queued) < Self::PREVIEW_EXPIRY
            }
            _ => true,
        });
    }

    /// Sem stream pronto: nada sai; Previews velhos expiram e não há reenvio rápido.
    pub fn hold(&mut self, now: Instant) {
        self.expire_previews(now);
        self.port_full = false;
    }

    /// Envia em ordem o que couber na porta. `config` e `seed` são lidos só para Starts
    /// (semente nova a cada Start, inclusive na retomada).
    pub fn flush(
        &mut self,
        port: &mut dyn AudioPort,
        now: Instant,
        config: impl Fn() -> EngineConfig,
        mut seed: impl FnMut() -> u64,
    ) -> Flushed {
        self.expire_previews(now);
        self.port_full = false;
        let mut flushed = Flushed::default();
        while let Some(pending) = self.queue.front().copied() {
            let command = match pending {
                Pending::Start { generation, resume } => EngineCommand::Start {
                    generation,
                    config: config(),
                    seed: seed(),
                    resume,
                },
                Pending::Stop => EngineCommand::Stop,
                Pending::Preview {
                    sound, pitch, gain, ..
                } => EngineCommand::Preview { sound, pitch, gain },
                Pending::Notify => EngineCommand::Notify,
            };
            if let Err(rejected) = port.try_send(command) {
                self.port_full = rejected == SendRejected::QueueFull;
                break;
            }
            match pending {
                Pending::Start { generation, .. } => flushed.started = Some(generation),
                Pending::Stop => flushed.stopped = true,
                Pending::Preview { .. } | Pending::Notify => flushed.effects = true,
            }
            self.queue.pop_front();
        }
        flushed
    }

    /// Próximo prazo: expiração de um Preview ou reenvio do que a porta recusou por cheia.
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let expiry = self.queue.iter().find_map(|p| match p {
            Pending::Preview { queued, .. } => Some(*queued + Self::PREVIEW_EXPIRY),
            _ => None,
        });
        let resend = (self.port_full && !self.queue.is_empty()).then(|| now + Self::RESEND);
        [expiry, resend].into_iter().flatten().min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::SimulatedAudioPort;

    fn config() -> EngineConfig {
        EngineConfig::default()
    }

    #[test]
    fn stop_cancels_pending_start_and_back() {
        let mut q = CommandQueue::default();
        q.start(1);
        q.stop();
        assert!(!q.has_start());
        q.start(2);
        assert!(q.has_start() && q.has_transport());
        let (mut port, sim) = SimulatedAudioPort::new(8);
        port.request_open(None, domain::BufferMargin::default());
        let flushed = q.flush(&mut port, Instant::now(), config, || 7);
        assert_eq!(flushed.started, Some(2));
        assert!(!flushed.stopped);
        let sent = sim.borrow().sent.clone();
        assert_eq!(sent.len(), 1);
        assert!(matches!(
            sent[0],
            EngineCommand::Start {
                generation: 2,
                seed: 7,
                ..
            }
        ));
    }

    #[test]
    fn previews_expire_before_300_ms() {
        let t0 = Instant::now();
        let mut q = CommandQueue::default();
        q.preview(SoundKind::Clave, Pitch::Mid, 0.5, t0);
        q.hold(t0 + Duration::from_millis(299));
        assert!(!q.is_empty());
        q.hold(t0 + CommandQueue::PREVIEW_EXPIRY);
        assert!(q.is_empty());
    }

    #[test]
    fn resend_deadline_only_when_the_port_queue_is_full() {
        let t0 = Instant::now();
        let mut q = CommandQueue::default();
        assert_eq!(q.next_deadline(t0), None);
        q.notify();
        let (mut port, _) = SimulatedAudioPort::new(0);
        // Sem stream: recusado sem reenvio rápido (a abertura acorda).
        q.flush(&mut port, t0, config, || 0);
        assert_eq!(q.next_deadline(t0), None);
        port.request_open(None, domain::BufferMargin::default());
        q.flush(&mut port, t0, config, || 0);
        assert_eq!(q.next_deadline(t0), Some(t0 + CommandQueue::RESEND));
        q.hold(t0);
        assert_eq!(q.next_deadline(t0), None, "stream caiu: sem reenvio");
    }

    #[test]
    fn effects_and_pending_stops_are_reported() {
        let mut q = CommandQueue::default();
        q.stop();
        q.discard_stops();
        assert!(q.is_empty());
        q.notify();
        let (mut port, _) = SimulatedAudioPort::new(8);
        port.request_open(None, domain::BufferMargin::default());
        let flushed = q.flush(&mut port, Instant::now(), config, || 0);
        assert!(flushed.effects && flushed.started.is_none());
    }
}
