//! Instalação da contagem falada: espera a fonte (thread da infraestrutura) sem bloquear.

use crate::ports::{VoiceSamples, VoiceSource};

/// Fonte sem voz (sem síntese disponível, ou desligada nos testes).
pub struct NoVoice {
    reason: Option<String>,
}

impl NoVoice {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
        }
    }
}

impl VoiceSource for NoVoice {
    fn poll(&mut self) -> Option<Result<VoiceSamples, String>> {
        self.reason.take().map(Err)
    }
}

/// Desfecho da síntese, entregue uma única vez.
#[derive(Debug)]
pub(crate) enum VoiceOutcome {
    Ready(VoiceSamples),
    /// Falhou (o motivo fica em [`VoiceInstaller::message`]).
    Unavailable,
}

/// Espera a voz e guarda a mensagem de indisponibilidade para a interface.
pub(crate) struct VoiceInstaller {
    source: Option<Box<dyn VoiceSource>>,
    message: Option<String>,
}

impl VoiceInstaller {
    pub fn new(source: Box<dyn VoiceSource>) -> Self {
        Self {
            source: Some(source),
            message: None,
        }
    }

    /// O desfecho da síntese (uma única vez); `None` enquanto espera e depois dele.
    pub fn poll(&mut self) -> Option<VoiceOutcome> {
        let result = self.source.as_mut()?.poll()?;
        self.source = None;
        Some(match result {
            Ok(samples) => VoiceOutcome::Ready(samples),
            Err(message) => {
                self.message = Some(message);
                VoiceOutcome::Unavailable
            }
        })
    }

    /// Ainda esperando a síntese?
    pub fn is_pending(&self) -> bool {
        self.source.is_some()
    }

    /// Motivo da indisponibilidade, se a síntese falhou.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_voice_reports_once() {
        let mut v = VoiceInstaller::new(Box::new(NoVoice::new("sem voz")));
        assert!(v.is_pending());
        assert!(matches!(v.poll(), Some(VoiceOutcome::Unavailable)));
        assert_eq!(v.message(), Some("sem voz"));
        assert!(!v.is_pending());
        assert!(v.poll().is_none());
    }
}
