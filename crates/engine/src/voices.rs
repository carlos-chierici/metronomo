//! Vozes pré-alocadas, mixagem e limitador.

use crate::sounds::{ClipId, SoundBank};

/// Vozes simultâneas audíveis.
pub const MAX_VOICES: usize = 32;
/// Espaços extras para vozes em fade de saída.
const SLOTS: usize = MAX_VOICES + 8;
/// Ganho de segurança antes do limitador.
const HEADROOM: f32 = 0.8;

#[derive(Clone, Copy, Debug)]
struct Voice {
    clip: ClipId,
    pos: usize,
    delay: u32,
    gain: f32,
    limit: usize,
    fade_left: u32,
    fade_len: u32,
    /// Quadros até o fade de saída começar (parada no meio do buffer).
    fade_start: Option<u32>,
    active: bool,
    age: u64,
}

impl Voice {
    const IDLE: Self = Self {
        clip: ClipId::Synth { kind: 0, pitch: 0 },
        pos: 0,
        delay: 0,
        gain: 0.0,
        limit: 0,
        fade_left: 0,
        fade_len: 0,
        fade_start: None,
        active: false,
        age: 0,
    };

    fn fading(&self) -> bool {
        self.fade_left > 0
    }

    /// Fade de saída já. Uma voz ainda à espera do deslocamento (`delay`) não soou: sai na
    /// hora, em vez de tocar depois da espera o começo do ataque (estalo).
    fn begin_fade(&mut self, len: u32) {
        self.fade_start = None;
        if self.delay > 0 {
            self.active = false;
        } else if !self.fading() {
            self.fade_left = len;
            self.fade_len = len;
        }
    }
}

#[derive(Clone, Debug)]
pub struct VoicePool {
    voices: [Voice; SLOTS],
    counter: u64,
    steal_fade: u32,
    word_fade: u32,
}

impl VoicePool {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            voices: [Voice::IDLE; SLOTS],
            counter: 0,
            steal_fade: (sample_rate * 3 / 1000).max(1),
            word_fade: (sample_rate * 5 / 1000).max(1),
        }
    }

    /// Quantidade de vozes tocando (inclui as em fade).
    #[cfg(test)]
    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// Dispara uma amostra `offset` quadros à frente; `max_frames` limita a duração.
    pub fn trigger(
        &mut self,
        bank: &SoundBank,
        clip: ClipId,
        offset: u32,
        gain: f32,
        max_frames: Option<u32>,
    ) {
        let len = bank.clip(clip).len();
        if len == 0 || gain <= 0.0 || !gain.is_finite() {
            return;
        }
        let audible = self
            .voices
            .iter()
            .filter(|v| v.active && !v.fading())
            .count();
        if audible >= MAX_VOICES
            && let Some(oldest) = self
                .voices
                .iter_mut()
                .filter(|v| v.active && !v.fading())
                .min_by_key(|v| v.age)
        {
            oldest.begin_fade(self.steal_fade);
        }
        let slot = self.free_slot();
        self.counter += 1;
        let limit = max_frames.map_or(len, |m| (m as usize).min(len));
        self.voices[slot] = Voice {
            clip,
            pos: 0,
            delay: offset,
            gain: gain.min(1.0),
            limit,
            fade_left: 0,
            fade_len: 0,
            fade_start: None,
            active: true,
            age: self.counter,
        };
    }

    /// Espaço para uma voz nova: um livre; senão a voz em fade mais perto do fim
    /// (corte quase inaudível); senão a mais antiga.
    fn free_slot(&self) -> usize {
        let indexed = || self.voices.iter().enumerate();
        indexed()
            .find(|(_, v)| !v.active)
            .or_else(|| {
                indexed()
                    .filter(|(_, v)| v.fading())
                    .min_by_key(|(_, v)| v.fade_left)
            })
            .or_else(|| indexed().min_by_key(|(_, v)| v.age))
            .map_or(0, |(i, _)| i)
    }

    /// Fade de 3 ms em todas as vozes, já (ao parar).
    pub fn fade_all(&mut self) {
        let fade = self.steal_fade;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.begin_fade(fade);
        }
    }

    /// Fade de 3 ms em todas as vozes a partir de `offset` quadros do próximo `render`
    /// (fim do programa no meio do buffer: o que soou antes segue intacto).
    pub fn fade_all_from(&mut self, offset: u32) {
        if offset == 0 {
            self.fade_all();
            return;
        }
        for v in self.voices.iter_mut().filter(|v| v.active && !v.fading()) {
            v.fade_start = Some(offset);
        }
    }

    /// Mixa as vozes em `out` (intercalado, `channels` canais) e aplica o limitador.
    pub fn render(&mut self, bank: &SoundBank, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let word_fade = self.word_fade as usize;
        let stop_fade = self.steal_fade;
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            let clip = bank.clip(voice.clip);
            for frame in 0..frames {
                match voice.fade_start {
                    Some(0) => {
                        voice.begin_fade(stop_fade);
                        if !voice.active {
                            break;
                        }
                    }
                    Some(n) => voice.fade_start = Some(n - 1),
                    None => {}
                }
                if voice.delay > 0 {
                    voice.delay -= 1;
                    continue;
                }
                if voice.pos >= voice.limit || voice.pos >= clip.len() {
                    voice.active = false;
                    break;
                }
                let mut env = 1.0;
                if voice.fading() {
                    #[allow(clippy::cast_precision_loss)]
                    let e = voice.fade_left as f32 / voice.fade_len.max(1) as f32;
                    env = e;
                    voice.fade_left -= 1;
                    if voice.fade_left == 0 {
                        voice.active = false;
                    }
                } else if voice.limit < clip.len() {
                    // Palavra truncada: fade de 5 ms antes do limite.
                    let remaining = voice.limit - voice.pos;
                    if remaining < word_fade {
                        #[allow(clippy::cast_precision_loss)]
                        let e = remaining as f32 / word_fade as f32;
                        env = e;
                    }
                }
                let sample = clip[voice.pos] * voice.gain * env;
                voice.pos += 1;
                let base = frame * channels;
                for s in &mut out[base..base + channels] {
                    *s += sample;
                }
                if !voice.active {
                    break;
                }
            }
        }
        for s in out.iter_mut() {
            *s = (*s * HEADROOM).clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Pitch, SoundKind};

    #[test]
    fn plays_at_offset_and_limits() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Beep, Pitch::Mid, None);
        pool.trigger(&bank, clip, 10, 1.0, None);
        let mut out = vec![0.0f32; 64];
        pool.render(&bank, &mut out, 2);
        assert!(out[..20].iter().all(|s| *s == 0.0));
        assert!(out.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn steals_oldest_when_full() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Cowbell, Pitch::Mid, None);
        for _ in 0..(MAX_VOICES + 20) {
            pool.trigger(&bank, clip, 0, 0.5, None);
        }
        assert!(pool.active_count() <= SLOTS);
    }

    #[test]
    fn fade_from_offset_keeps_earlier_audio() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Cowbell, Pitch::Mid, None);
        pool.trigger(&bank, clip, 0, 1.0, None);
        pool.fade_all_from(300);
        let mut out = vec![0.0f32; 1000];
        pool.render(&bank, &mut out, 1);
        assert!(
            out[250..300].iter().any(|s| s.abs() > 0.05),
            "ainda soando antes da parada"
        );
        assert!(
            out[300 + 144..].iter().all(|s| *s == 0.0),
            "silêncio 3 ms após a parada"
        );
        assert_eq!(pool.active_count(), 0);
    }

    #[test]
    fn stealing_prefers_fading_voice_nearest_to_end() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Cowbell, Pitch::Mid, None);
        for _ in 0..SLOTS {
            pool.trigger(&bank, clip, 0, 0.5, None);
        }
        let mut out = vec![0.0f32; 10];
        pool.render(&bank, &mut out, 1);
        // Espaços cheios: a voz roubada agora (fade cheio) não pode ser a substituída.
        let next_victim = pool
            .voices
            .iter()
            .filter(|v| !v.fading())
            .min_by_key(|v| v.age)
            .unwrap()
            .age;
        pool.trigger(&bank, clip, 0, 0.5, None);
        let victim = pool.voices.iter().find(|v| v.age == next_victim).unwrap();
        assert!(victim.active && victim.fading());
        assert!(
            pool.voices
                .iter()
                .filter(|v| v.active && !v.fading())
                .count()
                <= MAX_VOICES
        );
    }

    /// Parada agendada (`fade_all_from`) antes de a voz começar: ela nunca soa.
    #[test]
    fn delayed_voice_stopped_before_it_starts_never_sounds() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Beep, Pitch::High, None);
        pool.trigger(&bank, clip, 500, 1.0, None);
        pool.fade_all_from(300);
        let mut out = vec![0.0f32; 1000];
        pool.render(&bank, &mut out, 1);
        assert!(out.iter().all(|s| *s == 0.0), "sem ataque depois da espera");
        assert_eq!(pool.active_count(), 0);
        assert!(
            pool.voices.iter().all(|v| v.pos == 0),
            "nenhuma amostra lida"
        );
    }

    /// Roubo da voz mais antiga quando ela ainda espera o deslocamento: sai na hora.
    #[test]
    fn stealing_a_delayed_voice_drops_it() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Cowbell, Pitch::Mid, None);
        pool.trigger(&bank, clip, 1000, 0.5, None);
        let delayed = pool.counter;
        for _ in 0..MAX_VOICES {
            pool.trigger(&bank, clip, 0, 0.5, None);
        }
        assert!(
            pool.voices
                .iter()
                .filter(|v| v.age == delayed)
                .all(|v| !v.active),
            "a voz à espera não fica em fade para soar depois"
        );
    }

    #[test]
    fn fade_all_silences_quickly() {
        let bank = SoundBank::build(48_000, None);
        let mut pool = VoicePool::new(48_000);
        let clip = bank.resolve(SoundKind::Cowbell, Pitch::Mid, None);
        pool.trigger(&bank, clip, 0, 1.0, None);
        pool.fade_all();
        let mut out = vec![0.0f32; 400];
        pool.render(&bank, &mut out, 1);
        assert_eq!(pool.active_count(), 0);
        assert!(out[200..].iter().all(|s| *s == 0.0));
    }
}
