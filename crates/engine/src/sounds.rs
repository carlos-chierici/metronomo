//! Síntese dos timbres e banco de amostras (gerado uma vez por taxa de amostragem).

use std::f32::consts::TAU;

use domain::{Pitch, SoundKind};

use domain::XorShift64;

/// Estratégia de síntese de um timbre.
pub trait SoundSynth {
    fn render(&self, pitch: Pitch, sample_rate: u32) -> Vec<f32>;
}

fn frames(seconds: f32, sample_rate: u32) -> usize {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let n = (seconds * sample_rate as f32).ceil() as usize;
    n.max(1)
}

#[allow(clippy::cast_precision_loss)]
fn time(i: usize, sample_rate: u32) -> f32 {
    i as f32 / sample_rate as f32
}

/// Normaliza o pico em 0,9 e aplica um fade final de 1 ms (sem estalo).
fn finish(mut samples: Vec<f32>, sample_rate: u32) -> Vec<f32> {
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let k = 0.9 / peak;
        samples.iter_mut().for_each(|s| *s *= k);
    }
    let fade = frames(0.001, sample_rate).min(samples.len());
    let len = samples.len();
    for i in 0..fade {
        #[allow(clippy::cast_precision_loss)]
        let g = i as f32 / fade as f32;
        samples[len - 1 - i] *= g;
    }
    samples
}

fn pick(pitch: Pitch, values: [f32; 3]) -> f32 {
    values[pitch.index()]
}

/// Fator de registro (Agudo, Médio, Grave) para timbres de altura fixa.
const REGISTER: [f32; 3] = [1.25, 1.0, 0.8];

fn nyquist(sample_rate: u32) -> f32 {
    time(1, sample_rate).recip() / 2.0
}

/// Seno que some acima de Nyquist (sem aliasing em taxas baixas).
fn sine(freq: f32, t: f32, nyquist: f32) -> f32 {
    if freq < nyquist {
        (TAU * freq * t).sin()
    } else {
        0.0
    }
}

/// Passa-banda biquad (RBJ, ganho 0 dB no pico).
struct BandPass {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x: [f32; 2],
    y: [f32; 2],
}

impl BandPass {
    fn new(center: f32, q: f32, sample_rate: u32) -> Self {
        let center = center.min(nyquist(sample_rate) * 0.9);
        let w = TAU * center * time(1, sample_rate);
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: alpha / a0,
            b2: -alpha / a0,
            a1: -2.0 * w.cos() / a0,
            a2: (1.0 - alpha) / a0,
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b2 * self.x[1] - self.a1 * self.y[0] - self.a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// Clique clássico: seno curto com transiente de ataque.
pub struct ClassicClick;

impl SoundSynth for ClassicClick {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let (f, ny) = (pick(pitch, [1600.0, 1000.0, 800.0]), nyquist(sr));
        let mut noise = XorShift64::new(11);
        let out = (0..frames(0.035, sr))
            .map(|i| {
                let t = time(i, sr);
                sine(f, t, ny) * (-t / 0.007).exp()
                    + 0.4 * noise.next_signed() * (-t / 0.0005).exp()
            })
            .collect();
        finish(out, sr)
    }
}

/// Woodblock: parciais de 800 Hz e 1,2 kHz com estalo de ruído filtrado (§4.7).
pub struct Woodblock;

impl SoundSynth for Woodblock {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let k = pick(pitch, REGISTER);
        let (f1, f2, ny) = (800.0 * k, 1200.0 * k, nyquist(sr));
        let mut noise = XorShift64::new(23);
        let mut click = BandPass::new(2000.0 * k, 1.2, sr);
        let out = (0..frames(0.07, sr))
            .map(|i| {
                let t = time(i, sr);
                let body = 0.6 * sine(f1, t, ny) + 0.4 * sine(f2, t, ny);
                body * (-t / 0.012).exp()
                    + 0.5 * click.process(noise.next_signed()) * (-t / 0.002).exp()
            })
            .collect();
        finish(out, sr)
    }
}

/// Clave: seno agudo e seco.
pub struct Clave;

impl SoundSynth for Clave {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let (f, ny) = (pick(pitch, [2800.0, 2500.0, 2000.0]), nyquist(sr));
        let out = (0..frames(0.05, sr))
            .map(|i| {
                let t = time(i, sr);
                sine(f, t, ny) * (-t / 0.009).exp()
                    + 0.15 * sine(2.0 * f, t, ny) * (-t / 0.004).exp()
            })
            .collect();
        finish(out, sr)
    }
}

/// Cowbell: duas “quadradas” (harmônicos ímpares) a 540 e 800 Hz em passa-banda (§4.7).
pub struct Cowbell;

impl SoundSynth for Cowbell {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let k = pick(pitch, REGISTER);
        let (f1, f2, ny) = (540.0 * k, 800.0 * k, nyquist(sr));
        let square = |f: f32, t: f32| {
            [1.0f32, 3.0, 5.0, 7.0]
                .iter()
                .map(|n| sine(f * n, t, ny) / n)
                .sum::<f32>()
        };
        let mut band = BandPass::new(670.0 * k, 0.9, sr);
        let out = (0..frames(0.2, sr))
            .map(|i| {
                let t = time(i, sr);
                let env = (-t / 0.06).exp() * (0.6 + 0.4 * (-t / 0.008).exp());
                band.process(square(f1, t) + square(f2, t)) * env
            })
            .collect();
        finish(out, sr)
    }
}

/// Hi-hat: ruído branco em passa-alta.
pub struct HiHat;

impl SoundSynth for HiHat {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let fc = pick(pitch, [9000.0, 7000.0, 5000.0]).min(nyquist(sr) * 0.8);
        let decay = pick(pitch, [0.02, 0.03, 0.045]);
        let dt = time(1, sr);
        let rc = 1.0 / (TAU * fc);
        let a = rc / (rc + dt);
        let mut noise = XorShift64::new(37);
        let (mut prev_x, mut prev_y) = (0.0f32, 0.0f32);
        let out = (0..frames(0.08, sr))
            .map(|i| {
                let t = time(i, sr);
                let x = noise.next_signed();
                let y = a * (prev_y + x - prev_x);
                prev_x = x;
                prev_y = y;
                y * (-t / decay).exp()
            })
            .collect();
        finish(out, sr)
    }
}

/// Rimshot: estalo de ruído + tom do aro.
pub struct Rimshot;

impl SoundSynth for Rimshot {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let (f, ny) = (pick(pitch, [650.0, 500.0, 400.0]), nyquist(sr));
        let mut noise = XorShift64::new(53);
        let out = (0..frames(0.06, sr))
            .map(|i| {
                let t = time(i, sr);
                0.6 * noise.next_signed() * (-t / 0.004).exp()
                    + sine(f, t, ny) * (-t / 0.012).exp()
                    + 0.3 * sine(1.7 * f, t, ny) * (-t / 0.006).exp()
            })
            .collect();
        finish(out, sr)
    }
}

/// Beep eletrônico: seno com envelope retangular suave.
pub struct Beep;

impl SoundSynth for Beep {
    fn render(&self, pitch: Pitch, sr: u32) -> Vec<f32> {
        let (f, ny) = (pick(pitch, [1000.0, 880.0, 660.0]), nyquist(sr));
        let len = 0.05;
        let out = (0..frames(len, sr))
            .map(|i| {
                let t = time(i, sr);
                let env = (t / 0.002).min(1.0) * ((len - t) / 0.005).clamp(0.0, 1.0);
                sine(f, t, ny) * env
            })
            .collect();
        finish(out, sr)
    }
}

/// Sintetizador de um timbre (a Voz usa o Clássico).
pub fn synth_for(kind: SoundKind) -> &'static dyn SoundSynth {
    match kind {
        SoundKind::Classic | SoundKind::Voice => &ClassicClick,
        SoundKind::Woodblock => &Woodblock,
        SoundKind::Clave => &Clave,
        SoundKind::Cowbell => &Cowbell,
        SoundKind::HiHat => &HiHat,
        SoundKind::Rimshot => &Rimshot,
        SoundKind::Beep => &Beep,
    }
}

/// Reamostragem linear (usada nas palavras da contagem falada).
pub fn resample_linear(src: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || src.is_empty() || from == 0 || to == 0 {
        return src.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let len = ((src.len() as f64) / ratio).floor() as usize;
    (0..len)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let pos = i as f64 * ratio;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let idx = pos.floor() as usize;
            #[allow(clippy::cast_possible_truncation)]
            let frac = (pos - pos.floor()) as f32;
            let a = src.get(idx).copied().unwrap_or(0.0);
            let b = src.get(idx + 1).copied().unwrap_or(a);
            a + (b - a) * frac
        })
        .collect()
}

/// Identifica uma amostra do banco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipId {
    Synth { kind: usize, pitch: usize },
    Word(usize),
}

/// Banco imutável de amostras para uma taxa de amostragem.
#[derive(Debug)]
pub struct SoundBank {
    sample_rate: u32,
    synth: Vec<[Vec<f32>; 3]>,
    words: Vec<Vec<f32>>,
}

impl SoundBank {
    /// Gera todos os timbres; `voice` = palavras da contagem e a taxa em que foram geradas.
    pub fn build(sample_rate: u32, voice: Option<(&[Vec<f32>], u32)>) -> Self {
        // A taxa é a do stream (o agendador usa a mesma); 0 nunca vem de um dispositivo.
        let sr = sample_rate.max(1);
        let synth = SoundKind::SYNTHESIZED
            .iter()
            .map(|kind| {
                let s = synth_for(*kind);
                [
                    s.render(Pitch::High, sr),
                    s.render(Pitch::Mid, sr),
                    s.render(Pitch::Low, sr),
                ]
            })
            .collect();
        let words = voice
            .map(|(words, rate)| words.iter().map(|w| resample_linear(w, rate, sr)).collect())
            .unwrap_or_default();
        Self {
            sample_rate: sr,
            synth,
            words,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn has_voice(&self) -> bool {
        !self.words.is_empty()
    }

    /// Escolhe a amostra; sem a palavra pedida, cai no Clássico.
    pub fn resolve(&self, sound: SoundKind, pitch: Pitch, word: Option<u8>) -> ClipId {
        if sound == SoundKind::Voice
            && let Some(w) = word.and_then(|w| usize::from(w).checked_sub(1))
            && w < self.words.len()
        {
            return ClipId::Word(w);
        }
        ClipId::Synth {
            kind: sound.synth_index(),
            pitch: pitch.index(),
        }
    }

    pub fn clip(&self, id: ClipId) -> &[f32] {
        match id {
            ClipId::Synth { kind, pitch } => self
                .synth
                .get(kind)
                .and_then(|p| p.get(pitch))
                .map_or(&[], Vec::as_slice),
            ClipId::Word(w) => self.words.get(w).map_or(&[], Vec::as_slice),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_clips_are_finite_and_normalized() {
        let bank = SoundBank::build(48_000, None);
        for kind in SoundKind::SYNTHESIZED {
            for pitch in Pitch::ALL {
                let clip = bank.clip(bank.resolve(kind, pitch, None));
                assert!(!clip.is_empty());
                let peak = clip.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(clip.iter().all(|s| s.is_finite()));
                assert!((peak - 0.9).abs() < 0.05, "{kind:?} {pitch:?} {peak}");
            }
        }
    }

    #[test]
    fn low_sample_rates_stay_finite() {
        for sr in [8_000, 11_025] {
            let bank = SoundBank::build(sr, None);
            assert_eq!(bank.sample_rate(), sr);
            for kind in SoundKind::SYNTHESIZED {
                let clip = bank.clip(bank.resolve(kind, Pitch::High, None));
                assert!(
                    clip.iter().all(|s| s.is_finite() && s.abs() <= 1.0),
                    "{kind:?}"
                );
            }
        }
    }

    #[test]
    fn voice_falls_back_to_classic() {
        let bank = SoundBank::build(48_000, None);
        assert_eq!(
            bank.resolve(SoundKind::Voice, Pitch::High, Some(1)),
            ClipId::Synth { kind: 0, pitch: 0 }
        );
        let words = vec![vec![0.5f32; 100]];
        let bank = SoundBank::build(48_000, Some((&words, 24_000)));
        assert_eq!(
            bank.resolve(SoundKind::Voice, Pitch::High, Some(1)),
            ClipId::Word(0)
        );
        assert_eq!(bank.clip(ClipId::Word(0)).len(), 200);
    }
}
