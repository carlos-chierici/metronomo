//! Motor de áudio em tempo real do metrônomo.
//!
//! `Engine::apply` e `Engine::process` rodam no callback de áudio: não alocam, não travam,
//! não fazem I/O.
//! Toda a configuração chega por `EngineCommand` (tipos `Copy`).

mod command;
mod event;
mod parameters;
mod planner;
mod rules;
mod scheduler;
mod sounds;
mod tempo_program;
mod timeline;
mod transport;
mod voices;
mod voicing;

use std::sync::Arc;

pub use command::{EngineCommand, EngineConfig, EngineSnapshot, LayerConfig, MixGains};
#[cfg(any(test, feature = "testing"))]
pub use event::ArraySink;
pub use event::{ControlEvent, EventSink, Layer, TickEvent, TickKind};
pub use sounds::{SoundBank, resample_linear};

use domain::{Pitch, SoundKind};
use scheduler::{Emission, ScheduleOutput, Scheduler};
use voices::VoicePool;

/// Aviso de fim do timer: dois bipes agudos com este intervalo e ganho.
const NOTIFY_GAP_MS: u32 = 180;
const NOTIFY_GAIN: f32 = 0.6;

/// Liga o agendador às vozes e ao destino dos eventos.
struct Output<'a, S: EventSink> {
    voices: &'a mut VoicePool,
    bank: &'a SoundBank,
    sink: &'a mut S,
}

impl<S: EventSink> ScheduleOutput for Output<'_, S> {
    fn emit(&mut self, emission: Emission) {
        if let Some(v) = emission.voice {
            let clip = self.bank.resolve(v.sound, v.pitch, v.word);
            self.voices
                .trigger(self.bank, clip, emission.offset, v.gain, v.max_frames);
        }
        self.sink.tick(emission.event);
    }

    fn control(&mut self, event: ControlEvent) {
        self.sink.control(event);
    }

    fn stopped_at(&mut self, offset: u32) {
        self.voices.fade_all_from(offset);
    }
}

/// Fachada do callback: agendador + vozes + banco de amostras.
pub struct Engine {
    scheduler: Scheduler,
    voices: VoicePool,
    bank: Arc<SoundBank>,
    frames: u64,
}

impl Engine {
    pub fn new(bank: Arc<SoundBank>) -> Self {
        let sr = bank.sample_rate();
        Self {
            scheduler: Scheduler::new(sr),
            voices: VoicePool::new(sr),
            bank,
            frames: 0,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.bank.sample_rate()
    }

    /// Quadros já processados (relógio do motor).
    pub fn frames_processed(&self) -> u64 {
        self.frames
    }

    pub fn is_playing(&self) -> bool {
        self.scheduler.is_playing()
    }

    /// Aplica um comando no callback de áudio, antes do buffer em que ele vale (o
    /// `Start`, o `Stop` e o `Update` no agendador; o `Preview` e o `Notify` nas vozes),
    /// com as mesmas garantias de `process`: não aloca, não trava, não faz I/O.
    pub fn apply<S: EventSink>(&mut self, command: EngineCommand, sink: &mut S) {
        let mut out = Output {
            voices: &mut self.voices,
            bank: &self.bank,
            sink,
        };
        match command {
            EngineCommand::Start {
                generation,
                config,
                seed,
                resume,
            } => {
                // Tocando, o próprio agendador faz o Stop implícito (fade + `Stopped`).
                self.scheduler
                    .start(generation, config, seed, resume, self.frames, &mut out);
            }
            EngineCommand::Stop => self.scheduler.stop(&mut out),
            EngineCommand::Update(config) => self.scheduler.update(config, self.frames),
            EngineCommand::Preview { sound, pitch, gain } => {
                let clip = self.bank.resolve(sound, pitch, Some(1));
                let gain = if gain.is_finite() {
                    gain.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                out.voices.trigger(&self.bank, clip, 0, gain, None);
            }
            EngineCommand::Notify => {
                let clip = self.bank.resolve(SoundKind::Beep, Pitch::High, None);
                let gap = self.bank.sample_rate() * NOTIFY_GAP_MS / 1000;
                out.voices.trigger(&self.bank, clip, 0, NOTIFY_GAIN, None);
                out.voices.trigger(&self.bank, clip, gap, NOTIFY_GAIN, None);
            }
        }
    }

    /// Gera um buffer intercalado de `channels` canais.
    pub fn process<S: EventSink>(&mut self, out: &mut [f32], channels: usize, sink: &mut S) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        out.fill(0.0);
        let mut output = Output {
            voices: &mut self.voices,
            bank: &self.bank,
            sink,
        };
        self.scheduler.run(
            self.frames,
            u32::try_from(frames).unwrap_or(u32::MAX),
            &mut output,
        );
        self.voices.render(&self.bank, out, channels);
        self.frames += frames as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::Preset;

    fn engine() -> Engine {
        Engine::new(Arc::new(SoundBank::build(48_000, None)))
    }

    #[test]
    fn start_plays_and_stop_reports() {
        let mut e = engine();
        let mut sink = ArraySink::default();
        let cfg = EngineConfig::from_preset(&Preset::default(), 0);
        e.apply(
            EngineCommand::Start {
                generation: 1,
                config: cfg,
                seed: 1,
                resume: None,
            },
            &mut sink,
        );
        let mut buf = vec![0.0f32; 2 * 480];
        e.process(&mut buf, 2, &mut sink);
        assert!(buf.iter().any(|s| s.abs() > 0.01));
        assert_eq!(sink.ticks[0].frame, 0);
        e.apply(EngineCommand::Stop, &mut sink);
        assert_eq!(
            sink.controls,
            vec![
                ControlEvent::Started { generation: 1 },
                ControlEvent::Stopped { generation: 1 }
            ]
        );
    }

    #[test]
    fn start_while_playing_emits_both_generations() {
        let mut e = engine();
        let mut sink = ArraySink::default();
        let cfg = EngineConfig::from_preset(&Preset::default(), 0);
        e.apply(
            EngineCommand::Start {
                generation: 1,
                config: cfg,
                seed: 1,
                resume: None,
            },
            &mut sink,
        );
        e.apply(
            EngineCommand::Start {
                generation: 2,
                config: cfg,
                seed: 1,
                resume: None,
            },
            &mut sink,
        );
        assert_eq!(
            sink.controls,
            vec![
                ControlEvent::Started { generation: 1 },
                ControlEvent::Stopped { generation: 1 },
                ControlEvent::Started { generation: 2 }
            ]
        );
    }

    /// Fade de todas as vozes depois do 1º bipe do aviso e antes do 2º: o 2º (ainda à
    /// espera) não toca nem o começo do ataque.
    #[test]
    fn fade_before_second_notify_beep_keeps_silence() {
        let mut e = engine();
        let mut sink = ArraySink::default();
        e.apply(EngineCommand::Notify, &mut sink);
        let mut buf = vec![0.0f32; 4_800];
        e.process(&mut buf, 1, &mut sink);
        assert!(buf.iter().any(|s| s.abs() > 0.01), "1º bipe");
        e.voices.fade_all();
        let mut next = vec![0.0f32; 9_600];
        e.process(&mut next, 1, &mut sink);
        assert!(next.iter().all(|s| *s == 0.0), "2º bipe descartado");
    }

    #[test]
    fn preview_works_while_stopped() {
        let mut e = engine();
        let mut sink = ArraySink::default();
        e.apply(
            EngineCommand::Preview {
                sound: SoundKind::Clave,
                pitch: Pitch::Mid,
                gain: 0.8,
            },
            &mut sink,
        );
        let mut buf = vec![0.0f32; 480];
        e.process(&mut buf, 1, &mut sink);
        assert!(buf.iter().any(|s| s.abs() > 0.01));
        assert!(sink.ticks.is_empty());
    }
}
