//! Espelho do motor: o que a aplicação sabe do `Engine` que roda na thread de áudio.
//!
//! O motor só fala por eventos (`Started`, `Stopped`, `Finished`, ticks), então o serviço
//! guarda aqui a configuração que o motor tem, se ele está sabidamente tocando, o Stop
//! ainda sem confirmação, o som curto (Preview/Notify) que ainda soa e o último snapshot e
//! andamento (BPM com a fórmula que ele conta) da geração corrente (para a retomada e para
//! desligar o treinador tocando).

use std::time::{Duration, Instant};

use domain::{Bpm, Meter};
use engine::{ControlEvent, EngineConfig, EngineSnapshot, TickKind};

use super::commands::Flushed;
use crate::ports::TimedTick;

/// Transporte do motor, como a aplicação o conhece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Stopped,
    /// Tocando a geração indicada (Start enviado ou `Started` recebido).
    Playing {
        generation: u32,
    },
    /// Stop enviado a um motor que tocava; espera o `Stopped` (ou o prazo).
    Stopping {
        generation: u32,
        since: Instant,
    },
}

/// Fato do motor que o serviço precisa tratar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EngineFact {
    /// O motor parou a geração corrente sem que um Stop tivesse sido enviado.
    StoppedUnexpectedly,
    /// O programa do treinador terminou na geração corrente.
    Finished,
}

#[derive(Clone, Debug)]
pub(crate) struct EngineMirror {
    transport: Transport,
    /// Configuração que o motor tem (para não reenviar um `Update` igual).
    sent: Option<EngineConfig>,
    /// Preview/Notify enviado ainda soando até este instante.
    quiet_until: Option<Instant>,
    snapshot: Option<EngineSnapshot>,
    /// Andamento do último tempo agendado da geração corrente.
    tempo: Option<SoundingTempo>,
}

/// O BPM de um tick e a fórmula cuja unidade ele conta (até a virada de uma troca de pulso,
/// a de antes: ♪ = 180 com o preset já em ♩.).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SoundingTempo {
    pub bpm: f32,
    pub meter: Meter,
}

impl SoundingTempo {
    /// O mesmo andamento contado na unidade de `meter` (regra única do domain,
    /// `Meter::convert_bpm`), a partir do BPM com as 2 casas do arquivo
    /// (`Bpm::with_file_precision`: o `f32` do motor sem o ruído, ♩. = 33,33 e não
    /// 33,330002): sem troca de unidade, o BPM que soa com 2 casas.
    pub fn in_meter(self, meter: Meter) -> Bpm {
        self.meter
            .convert_bpm(Bpm::with_file_precision(f64::from(self.bpm)), meter)
    }
}

impl Default for EngineMirror {
    fn default() -> Self {
        Self {
            transport: Transport::Stopped,
            sent: None,
            quiet_until: None,
            snapshot: None,
            tempo: None,
        }
    }
}

impl EngineMirror {
    /// Sem `Stopped` neste prazo, o Stop é dado como confirmado.
    pub const STOP_CONFIRM: Duration = Duration::from_millis(500);
    /// Um Preview/Notify ainda soa por este tempo depois de enviado.
    pub const EFFECT_TAIL: Duration = Duration::from_millis(500);
    /// Consulta curta enquanto o Stop não é confirmado (o `Stopped` não acorda a UI).
    const STOP_POLL: Duration = Duration::from_millis(20);

    /// Nova geração: o snapshot e o andamento da anterior não valem mais.
    pub fn begin_generation(&mut self) {
        self.snapshot = None;
        self.tempo = None;
    }

    /// O motor precisa de um `Update` com esta configuração?
    pub fn needs_update(&self, config: &EngineConfig) -> bool {
        self.sent.as_ref() != Some(config)
    }

    pub fn config_sent(&mut self, config: EngineConfig) {
        self.sent = Some(config);
    }

    /// O que a fila acabou de entregar à porta.
    pub fn flushed(&mut self, flushed: Flushed, config: EngineConfig, now: Instant) {
        if flushed.stopped {
            self.stop_sent(now);
        }
        if let Some(generation) = flushed.started {
            self.transport = Transport::Playing { generation };
            self.sent = Some(config);
        }
        if flushed.effects {
            self.quiet_until = Some(now + Self::EFFECT_TAIL);
        }
    }

    /// Stop entregue: só espera confirmação se o motor estava sabidamente tocando.
    fn stop_sent(&mut self, now: Instant) {
        if let Transport::Playing { generation } = self.transport {
            self.transport = Transport::Stopping {
                generation,
                since: now,
            };
        }
    }

    /// O stream foi perdido ou trocado: o motor que vale agora (se houver) está parado e
    /// sem configuração. O snapshot e o andamento ficam (a retomada usa).
    pub fn engine_replaced(&mut self) {
        self.transport = Transport::Stopped;
        self.sent = None;
        self.quiet_until = None;
    }

    pub fn observe_tick(&mut self, timed: &TimedTick, current: u32) {
        let t = &timed.tick;
        if t.generation != current {
            return;
        }
        if let Some(s) = t.snapshot {
            self.snapshot = Some(s);
        }
        if matches!(t.kind, TickKind::Beat | TickKind::Pulse) {
            self.tempo = Some(SoundingTempo {
                bpm: t.bpm,
                meter: t.meter,
            });
        }
    }

    pub fn observe_control(&mut self, event: ControlEvent, current: u32) -> Option<EngineFact> {
        match event {
            ControlEvent::Started { generation } => {
                // Um Stop já enviado continua esperando a confirmação.
                if !matches!(self.transport, Transport::Stopping { generation: g, .. } if g == generation)
                {
                    self.transport = Transport::Playing { generation };
                }
                None
            }
            ControlEvent::Stopped { generation } => {
                let unexpected = self.transport == Transport::Playing { generation };
                self.ended(generation);
                (unexpected && generation == current).then_some(EngineFact::StoppedUnexpectedly)
            }
            ControlEvent::Finished { generation } => {
                self.ended(generation);
                (generation == current).then_some(EngineFact::Finished)
            }
        }
    }

    /// O motor parou a geração indicada (o `Stopped` de um reinício é de outra geração).
    fn ended(&mut self, generation: u32) {
        let playing = match self.transport {
            Transport::Playing { generation: g } | Transport::Stopping { generation: g, .. } => {
                Some(g)
            }
            Transport::Stopped => None,
        };
        if playing == Some(generation) {
            self.transport = Transport::Stopped;
        }
    }

    /// Prazos vencidos: Stop sem confirmação e fim do som curto.
    pub fn expire(&mut self, now: Instant) {
        if let Transport::Stopping { since, .. } = self.transport
            && now.saturating_duration_since(since) >= Self::STOP_CONFIRM
        {
            self.transport = Transport::Stopped;
        }
        if self.quiet_until.is_some_and(|q| now >= q) {
            self.quiet_until = None;
        }
    }

    /// Motor parado de verdade e em silêncio (sem Stop por confirmar nem som curto)?
    pub fn is_idle(&self, now: Instant) -> bool {
        self.transport == Transport::Stopped && self.quiet_until.is_none_or(|q| now >= q)
    }

    #[cfg(test)]
    pub fn is_stopping(&self) -> bool {
        matches!(self.transport, Transport::Stopping { .. })
    }

    /// Próximo prazo: consulta curta com Stop em voo e fim do som curto.
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let stop = match self.transport {
            Transport::Stopping { since, .. } => {
                Some((now + Self::STOP_POLL).min(since + Self::STOP_CONFIRM))
            }
            _ => None,
        };
        [stop, self.quiet_until.filter(|q| *q > now)]
            .into_iter()
            .flatten()
            .min()
    }

    /// Snapshot para retomar a geração indicada (só se for dela).
    pub fn resume_point(&self, generation: u32) -> Option<EngineSnapshot> {
        self.snapshot.filter(|s| s.generation == generation)
    }

    /// Andamento do último tempo agendado da geração corrente.
    pub fn last_tempo(&self) -> Option<SoundingTempo> {
        self.tempo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flushed(started: Option<u32>, stopped: bool) -> Flushed {
        Flushed {
            started,
            stopped,
            effects: false,
        }
    }

    /// O BPM `f32` do motor vai ao preset com as 2 casas do arquivo, na mesma unidade e
    /// convertido (♩. = 33,33 e não 33,330002; ♪ = 99,99) (A8-3).
    #[test]
    fn sounding_tempo_keeps_the_file_precision() {
        use domain::{Pulse, TimeSignature};
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let tempo = SoundingTempo {
            bpm: 33.33,
            meter: dotted,
        };
        assert_eq!(tempo.in_meter(dotted), Bpm::new(33.33));
        assert_eq!(
            tempo.in_meter(dotted.with_pulse(Pulse::Figure)),
            Bpm::new(99.99)
        );
    }

    #[test]
    fn stop_to_a_stopped_engine_does_not_wait() {
        let t0 = Instant::now();
        let mut m = EngineMirror::default();
        m.flushed(flushed(None, true), EngineConfig::default(), t0);
        assert!(!m.is_stopping());
        assert!(m.is_idle(t0));
        assert_eq!(m.next_deadline(t0), None);
    }

    #[test]
    fn stop_in_flight_is_confirmed_by_stopped_or_by_the_deadline() {
        let t0 = Instant::now();
        let mut m = EngineMirror::default();
        m.flushed(flushed(Some(1), false), EngineConfig::default(), t0);
        m.flushed(flushed(None, true), EngineConfig::default(), t0);
        assert!(m.is_stopping());
        // O `Started` drenado depois não apaga o Stop em voo.
        m.observe_control(ControlEvent::Started { generation: 1 }, 1);
        assert!(m.is_stopping());
        assert_eq!(
            m.next_deadline(t0),
            Some(t0 + EngineMirror::STOP_POLL),
            "consulta curta"
        );
        assert_eq!(
            m.observe_control(ControlEvent::Stopped { generation: 1 }, 1),
            None,
            "parada pedida"
        );
        assert!(m.is_idle(t0));

        m.flushed(flushed(Some(2), false), EngineConfig::default(), t0);
        m.flushed(flushed(None, true), EngineConfig::default(), t0);
        m.expire(t0 + Duration::from_millis(499));
        assert!(m.is_stopping());
        m.expire(t0 + EngineMirror::STOP_CONFIRM);
        assert!(m.is_idle(t0 + EngineMirror::STOP_CONFIRM));
    }

    #[test]
    fn stopped_without_a_stop_is_unexpected_only_for_the_current_generation() {
        let t0 = Instant::now();
        let mut m = EngineMirror::default();
        m.flushed(flushed(Some(3), false), EngineConfig::default(), t0);
        assert_eq!(
            m.observe_control(ControlEvent::Stopped { generation: 2 }, 3),
            None,
            "Stopped de um reinício"
        );
        assert_eq!(
            m.observe_control(ControlEvent::Stopped { generation: 3 }, 3),
            Some(EngineFact::StoppedUnexpectedly)
        );
        assert!(m.is_idle(t0));
    }

    #[test]
    fn effects_keep_the_engine_busy_for_their_tail() {
        let t0 = Instant::now();
        let mut m = EngineMirror::default();
        m.flushed(
            Flushed {
                effects: true,
                ..Flushed::default()
            },
            EngineConfig::default(),
            t0,
        );
        assert!(!m.is_idle(t0));
        assert_eq!(m.next_deadline(t0), Some(t0 + EngineMirror::EFFECT_TAIL));
        assert!(m.is_idle(t0 + EngineMirror::EFFECT_TAIL));
    }
}
