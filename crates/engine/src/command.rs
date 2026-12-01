//! Comandos para o motor e a configuração de tempo real (tipos `Copy`, tamanho fixo).

use domain::poly::Pulses;
use domain::settings::CountInBars;
use domain::sound::volume_gain;
use domain::{
    AccentLevel, Bpm, GapSettings, Meter, Pitch, PlaybackMode, PolyReference, PolyShape, PolySpan,
    Preset, RandomMute, SoundKind, Subdivision, SubdivisionMask, Swing, TimeSignature, TrainerPlan,
};

/// Máximo de tempos por compasso.
pub const MAX_BEATS: usize = TimeSignature::MAX_BEATS as usize;
/// Compassos de contagem no máximo.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
const MAX_COUNT_IN: u8 = CountInBars::MAX as u8;
/// Maior probabilidade de silêncio aleatório (fração).
const MAX_RANDOM_MUTE: f64 = RandomMute::MAX as f64 / 100.0;
/// Faixa de pulsos de uma camada da polirritmia.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
const PULSES: (u8, u8) = (Pulses::MIN as u8, Pulses::MAX as u8);

/// Ganhos lineares da mixagem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixGains {
    pub master: f32,
    pub accent: f32,
    pub beat: f32,
    pub sub: f32,
}

/// Uma camada da polirritmia, já em ganho linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerConfig {
    pub pulses: u8,
    pub sound: SoundKind,
    pub pitch: Pitch,
    pub gain: f32,
}

/// Configuração completa do motor. É `Copy`: atravessa a fila sem heap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineConfig {
    pub mode: PlaybackMode,
    /// BPM da unidade do tempo (a figura pontuada no pulso pontuado).
    pub bpm: f64,
    /// Fórmula efetiva (compasso + pulso, `Copy`): os tempos efetivos (6/8 pontuado = 2) e a
    /// unidade do BPM saem do domain (`Meter::beats`). O numerador vale ao vivo; o
    /// denominador e o pulso, no próximo compasso (§4.5).
    pub meter: Meter,
    /// Um nível por tempo efetivo.
    pub levels: [AccentLevel; MAX_BEATS],
    /// Notas por tempo efetivo.
    pub sub_count: u8,
    pub mask: SubdivisionMask,
    /// Fração da 2ª colcheia com swing (`None` = sem swing).
    pub swing: Option<f64>,
    pub sound: SoundKind,
    pub mix: MixGains,
    pub count_in_bars: u8,
    pub trainer: Option<TrainerPlan>,
    pub gap: GapSettings,
    /// Probabilidade (0–0,9) de cada tempo ficar mudo.
    pub random_mute: f64,
    pub poly_a: LayerConfig,
    pub poly_b: LayerConfig,
    pub poly_reference: PolyReference,
    pub poly_span: PolySpan,
}

impl EngineConfig {
    /// Converte o preset (com a quantidade de compassos de contagem, se ligada).
    pub fn from_preset(p: &Preset, count_in_bars: u8) -> Self {
        // Além dos tempos efetivos, o padrão continua: são os níveis dos tempos que um
        // numerador maior acrescenta ao compasso corrente (§4.5).
        let mut levels = [AccentLevel::Normal; MAX_BEATS];
        for (i, slot) in levels.iter_mut().enumerate() {
            *slot = p.measure().accents().continued_level(i);
        }
        let layer = |l: &domain::PolyLayer| LayerConfig {
            pulses: l.pulses.as_u8(),
            sound: l.sound,
            pitch: l.pitch,
            gain: volume_gain(l.volume),
        };
        Self {
            mode: p.mode,
            bpm: p.bpm.value(),
            meter: p.measure().meter(),
            levels,
            sub_count: p.sub().count(),
            mask: p.mask(),
            swing: (p.sub() == Subdivision::Swing).then(|| domain::rhythm::swing_ratio(p.swing)),
            sound: p.sound,
            mix: MixGains {
                master: volume_gain(p.mix.master),
                accent: volume_gain(p.mix.accent),
                beat: volume_gain(p.mix.beat),
                sub: volume_gain(p.mix.sub),
            },
            count_in_bars: if p.count_in {
                count_in_bars.min(MAX_COUNT_IN)
            } else {
                0
            },
            trainer: p.trainer.enabled.then(|| p.trainer_plan()),
            gap: p.gap,
            random_mute: f64::from(p.random_mute.get()) / 100.0,
            poly_a: layer(&p.poly.a),
            poly_b: layer(&p.poly.b),
            poly_reference: p.poly.reference,
            poly_span: p.poly.span,
        }
    }

    /// Limita todos os valores às faixas válidas (defesa dupla contra pânico no callback).
    pub fn sanitized(mut self) -> Self {
        let finite = |v: f64, d: f64| if v.is_finite() { v } else { d };
        self.bpm = finite(self.bpm, Bpm::DEFAULT).clamp(Bpm::MIN, Bpm::MAX);
        // `Meter` já garante 1–16 tempos.
        self.sub_count = self.sub_count.clamp(1, Subdivision::MAX_COUNT);
        let ratio = |s: i32| domain::rhythm::swing_ratio(Swing::new(s));
        self.swing = self.swing.map(|s| {
            finite(s, ratio(Swing::default().get())).clamp(ratio(Swing::MIN), ratio(Swing::MAX))
        });
        self.count_in_bars = self.count_in_bars.min(MAX_COUNT_IN);
        self.random_mute = finite(self.random_mute, 0.0).clamp(0.0, MAX_RANDOM_MUTE);
        let gain = |g: f32| {
            if g.is_finite() {
                g.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        self.mix = MixGains {
            master: gain(self.mix.master),
            accent: gain(self.mix.accent),
            beat: gain(self.mix.beat),
            sub: gain(self.mix.sub),
        };
        for layer in [&mut self.poly_a, &mut self.poly_b] {
            layer.pulses = layer.pulses.clamp(PULSES.0, PULSES.1);
            layer.gain = gain(layer.gain);
        }
        self
    }

    /// Tempos efetivos do compasso (o numerador, ou numerador ÷ 3 no pontuado).
    pub fn beats(&self) -> u8 {
        self.meter.beats()
    }

    /// Forma rítmica da polirritmia (pulsos, referência e duração do ciclo; as regras do
    /// ciclo são as do domain).
    pub(crate) fn poly_shape(&self) -> PolyShape {
        PolyShape::new(
            self.poly_a.pulses,
            self.poly_b.pulses,
            self.poly_reference,
            self.poly_span,
        )
    }

    /// Tempos da contagem inicial inteira (compassos × tempos de um compasso de contagem;
    /// 0 sem contagem): quantos tempos soam antes do compasso 0 (o pêndulo da ui continua a
    /// alternância por eles).
    pub fn lead_in_beats(&self) -> u32 {
        u32::from(self.count_in_bars) * u32::from(self.count_in_beats())
    }

    /// Tempos de um compasso de contagem (§4.6.2): no Compasso, os da fórmula; na poli, os
    /// da forma ([`Self::poly_count_in_beats`]).
    pub(crate) fn count_in_beats(&self) -> u8 {
        match self.mode {
            PlaybackMode::Meter => self.beats(),
            PlaybackMode::Poly => Self::poly_count_in_beats(self.poly_shape()),
        }
    }

    /// Tempos de um compasso de contagem da poli com a forma `shape`: os pulsos da
    /// referência (`PolySpan::Bar`), ou 4 com o ciclo de um tempo (`PolySpan::Beat`). Regra
    /// única da contagem inteira e da forma que o agendador congela em cada compasso de
    /// contagem (E8-3).
    pub(crate) fn poly_count_in_beats(shape: PolyShape) -> u8 {
        match shape.span() {
            PolySpan::Bar => shape.reference_pulses(),
            PolySpan::Beat => 4,
        }
    }

    /// Mesma fórmula de compasso (numerador, denominador e pulso decidem o agrupamento e
    /// os acentos padrão; 2/8 ≠ 6/8 pontuado, embora os dois tenham 2 tempos).
    pub(crate) fn same_signature(&self, other: &Self) -> bool {
        self.meter == other.meter
    }

    /// Mesmo pulso: a forma do tempo (notas por tempo, unidade do BPM e o que os tempos
    /// efetivos contam) é a mesma; só então o numerador e a subdivisão valem ao vivo.
    pub(crate) fn same_pulse(&self, other: &Self) -> bool {
        self.meter.pulse() == other.meter.pulse()
    }

    /// Campos que só mudam no início de um compasso (a fórmula, pelos níveis que traz).
    pub(crate) fn same_bar_fields(&self, other: &Self) -> bool {
        same_trainer_program(self.trainer.as_ref(), other.trainer.as_ref())
            && self.same_signature(other)
            && self.gap == other.gap
            && (self.random_mute - other.random_mute).abs() < f64::EPSILON
    }
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self::from_preset(&Preset::default(), 1)
    }
}

/// Estado musical para retomar após recriar o stream (Memento).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineSnapshot {
    pub generation: u32,
    /// Compasso real (0-based) em que o snapshot foi tirado.
    pub bar: u32,
    pub trainer_bar: u32,
    /// Programa do treinador ativo no snapshot: se a retomada traz outro, ele recomeça.
    pub trainer: Option<TrainerPlan>,
}

impl EngineSnapshot {
    /// O programa da configuração da retomada é o mesmo do snapshot?
    pub(crate) fn same_trainer(&self, other: Option<&TrainerPlan>) -> bool {
        same_trainer_program(self.trainer.as_ref(), other)
    }
}

/// Regra única de “mesmo programa do treinador” entre dois estados (ligado ou não): os
/// dois desligados, ou os dois ligados com o mesmo programa (a ação final não conta).
pub(crate) fn same_trainer_program(a: Option<&TrainerPlan>, b: Option<&TrainerPlan>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_program(b),
        _ => false,
    }
}

/// Comandos da UI para o motor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EngineCommand {
    Start {
        generation: u32,
        config: EngineConfig,
        seed: u64,
        resume: Option<EngineSnapshot>,
    },
    Stop,
    Update(EngineConfig),
    Preview {
        sound: SoundKind,
        pitch: Pitch,
        gain: f32,
    },
    Notify,
}

#[cfg(test)]
mod lead_in_tests {
    use domain::{Preset, Pulse, TimeSignature};

    use super::EngineConfig;

    /// Contagem inteira em tempos efetivos: 2 compassos de 6/8 pontuado são 4 tempos; sem
    /// contagem, nenhum.
    #[test]
    fn lead_in_counts_the_effective_beats_of_every_count_in_bar() {
        let mut preset = Preset::default();
        preset.choose_signature(TimeSignature::new(6, 8));
        preset.set_pulse(Pulse::Dotted);
        preset.count_in = true;
        assert_eq!(EngineConfig::from_preset(&preset, 2).lead_in_beats(), 4);
        preset.set_pulse(Pulse::Figure);
        assert_eq!(EngineConfig::from_preset(&preset, 2).lead_in_beats(), 12);
        preset.count_in = false;
        assert_eq!(EngineConfig::from_preset(&preset, 2).lead_in_beats(), 0);
    }
}
