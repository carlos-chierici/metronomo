//! Mapeamento tick → voz (timbre, registro, ganho e duração), conforme a §4.6.1.

use domain::{AccentLevel, Pitch, SoundKind};

use crate::command::EngineConfig;
use crate::event::{Layer, TickKind};
use crate::planner::PlannedTick;

/// Voz a disparar para um tick audível.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceRequest {
    pub sound: SoundKind,
    pub pitch: Pitch,
    /// Palavra da contagem falada (1-based) quando o timbre é Voz.
    pub word: Option<u8>,
    pub gain: f32,
    /// Limite de duração (a palavra não invade o próximo tempo).
    pub max_frames: Option<u32>,
}

/// Ganho do 1º pulso do ciclo e dos demais na polirritmia.
const PULSE_ACCENT: (f32, f32) = (1.0, 0.8);
/// Ganho das subdivisões.
const SUB_GAIN: f32 = 0.6;
/// Fração do tempo que uma palavra da contagem pode durar.
const WORD_SHARE: f64 = 0.9;

/// Decide a voz de cada tick a partir da configuração corrente.
pub(crate) struct VoiceMapper<'a> {
    cfg: &'a EngineConfig,
    /// Duração de um tempo no BPM corrente, em quadros.
    beat_frames: f64,
}

impl<'a> VoiceMapper<'a> {
    pub fn new(cfg: &'a EngineConfig, beat_frames: f64) -> Self {
        Self { cfg, beat_frames }
    }

    /// `None` para ticks mudos ou de nível Mudo.
    pub fn voice_for(&self, tick: &PlannedTick) -> Option<VoiceRequest> {
        if tick.muted {
            return None;
        }
        let mix = self.cfg.mix;
        let request = match tick.kind {
            TickKind::Pulse => {
                let layer = if tick.layer == Layer::A {
                    self.cfg.poly_a
                } else {
                    self.cfg.poly_b
                };
                let accent = if tick.index == 0 {
                    PULSE_ACCENT.0
                } else {
                    PULSE_ACCENT.1
                };
                VoiceRequest {
                    sound: synthesized(layer.sound),
                    pitch: layer.pitch,
                    word: None,
                    gain: mix.master * layer.gain * accent,
                    max_frames: None,
                }
            }
            TickKind::Beat => {
                let (pitch, channel) = match tick.level {
                    AccentLevel::Accent => (Pitch::High, mix.accent),
                    AccentLevel::Normal | AccentLevel::Soft => (Pitch::Mid, mix.beat),
                    AccentLevel::Mute => return None,
                };
                let voice = self.cfg.sound == SoundKind::Voice;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let limit = (self.beat_frames * WORD_SHARE) as u32;
                VoiceRequest {
                    sound: self.cfg.sound,
                    pitch,
                    word: voice.then_some(tick.index.saturating_add(1)),
                    gain: mix.master * channel * tick.level.gain(),
                    max_frames: voice.then_some(limit),
                }
            }
            TickKind::Sub => VoiceRequest {
                sound: synthesized(self.cfg.sound),
                pitch: Pitch::Low,
                word: None,
                gain: mix.master * mix.sub * SUB_GAIN,
                max_frames: None,
            },
        };
        Some(request)
    }
}

/// Subdivisões e pulsos não falam: a Voz vira o Clássico.
fn synthesized(sound: SoundKind) -> SoundKind {
    if sound == SoundKind::Voice {
        SoundKind::Classic
    } else {
        sound
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::Preset;

    fn tick(kind: TickKind, level: AccentLevel, index: u8) -> PlannedTick {
        PlannedTick {
            frac: 0.0,
            kind,
            layer: Layer::Main,
            index,
            sub: 0,
            level,
            muted: false,
            count_in: false,
        }
    }

    #[test]
    fn levels_map_to_pitch_and_gain() {
        let cfg = EngineConfig::from_preset(&Preset::default(), 0);
        let m = VoiceMapper::new(&cfg, 24_000.0);
        let accent = m
            .voice_for(&tick(TickKind::Beat, AccentLevel::Accent, 0))
            .unwrap();
        let soft = m
            .voice_for(&tick(TickKind::Beat, AccentLevel::Soft, 1))
            .unwrap();
        let sub = m
            .voice_for(&tick(TickKind::Sub, AccentLevel::Normal, 1))
            .unwrap();
        assert_eq!(
            (accent.pitch, soft.pitch, sub.pitch),
            (Pitch::High, Pitch::Mid, Pitch::Low)
        );
        assert!(accent.gain > soft.gain);
        assert!(
            m.voice_for(&tick(TickKind::Beat, AccentLevel::Mute, 2))
                .is_none()
        );
    }

    #[test]
    fn voice_words_are_limited_and_subs_use_classic() {
        let mut p = Preset::default();
        p.sound = SoundKind::Voice;
        let cfg = EngineConfig::from_preset(&p, 0);
        let m = VoiceMapper::new(&cfg, 1000.0);
        let beat = m
            .voice_for(&tick(TickKind::Beat, AccentLevel::Normal, 2))
            .unwrap();
        assert_eq!((beat.word, beat.max_frames), (Some(3), Some(900)));
        let sub = m
            .voice_for(&tick(TickKind::Sub, AccentLevel::Normal, 2))
            .unwrap();
        assert_eq!(sub.sound, SoundKind::Classic);
    }

    #[test]
    fn poly_accent_is_relative_to_layer_volume() {
        let mut p = Preset::default();
        p.mode = domain::PlaybackMode::Poly;
        let cfg = EngineConfig::from_preset(&p, 0);
        let m = VoiceMapper::new(&cfg, 1000.0);
        let mut first = tick(TickKind::Pulse, AccentLevel::Accent, 0);
        first.layer = Layer::A;
        let mut other = first;
        other.index = 1;
        let (g0, g1) = (
            m.voice_for(&first).unwrap().gain,
            m.voice_for(&other).unwrap().gain,
        );
        assert!((g1 / g0 - 0.8).abs() < 1e-6);
    }
}
