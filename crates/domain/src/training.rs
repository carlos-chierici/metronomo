//! Treinador: speed trainer, gap click, silêncio aleatório e timer do exercício.

use serde::{Deserialize, Serialize};

use crate::PlaybackMode;
use crate::lenient::{Ranged, lenient};
use crate::tempo::Bpm;

/// Como o BPM evolui no speed trainer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RampMode {
    #[default]
    Steps,
    Ramp,
    UpDown,
}

impl RampMode {
    pub const ALL: [Self; 3] = [Self::Steps, Self::Ramp, Self::UpDown];

    pub fn label(self) -> &'static str {
        match self {
            Self::Steps => "Degraus",
            Self::Ramp => "Rampa contínua",
            Self::UpDown => "Sobe e desce",
        }
    }
}

/// O que acontece ao fim do programa do treinador.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FinishAction {
    #[default]
    Hold,
    Stop,
    Restart,
}

impl FinishAction {
    pub const ALL: [Self; 3] = [Self::Hold, Self::Stop, Self::Restart];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hold => "Manter",
            Self::Stop => "Parar",
            Self::Restart => "Recomeçar",
        }
    }
}

pub type StepBpm = Ranged<1, 40, 4>;
pub type EveryBars = Ranged<1, 32, 4>;

/// Configuração do speed trainer. O BPM inicial é o BPM do preset.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrainerSettings {
    #[serde(deserialize_with = "lenient")]
    pub enabled: bool,
    #[serde(deserialize_with = "lenient")]
    pub target: Bpm,
    #[serde(deserialize_with = "lenient")]
    pub step: StepBpm,
    #[serde(deserialize_with = "lenient")]
    pub every_bars: EveryBars,
    #[serde(deserialize_with = "lenient")]
    pub ramp: RampMode,
    #[serde(deserialize_with = "lenient")]
    pub on_finish: FinishAction,
}

impl Default for TrainerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            target: Bpm::new(140.0),
            step: StepBpm::default(),
            every_bars: EveryBars::default(),
            ramp: RampMode::Steps,
            on_finish: FinishAction::Hold,
        }
    }
}

impl TrainerSettings {
    pub fn plan(&self, start: Bpm) -> TrainerPlan {
        TrainerPlan::new(start, self)
    }
}

/// Posição no programa do treinador: compasso (desde o início do programa) e fração do
/// compasso já percorrida (0..1, usada só pela rampa).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainerPos {
    pub bar: u32,
    pub bar_fraction: f64,
}

impl TrainerPos {
    /// Posição no tempo `beat` do compasso `bar` do programa: regra única da fração, a
    /// mesma no motor (a rampa avalia nela) e no ponto do gráfico da tela do treinador
    /// (U9-8). No Compasso a fração é `min(beat, n − 1) / n`, com `n` os tempos do compasso
    /// em que a rampa avalia (`bar_beats`: os da virada, não os ao vivo; um numerador que
    /// cresce no meio do compasso não faz a rampa voltar, e os tempos acrescentados ficam
    /// no último, sem chegar a 1). Na polirritmia o andamento muda por ciclo inteiro: o
    /// ciclo é o compasso e a fração é 0 (`beat` e `bar_beats` não contam). Vale só fora da
    /// contagem: nela a rampa não avalia (toca o início do programa) e não há posição
    /// (`VisualState::trainer_pos` dá `None`; E10-3).
    pub fn at(mode: PlaybackMode, bar: u32, beat: u8, bar_beats: u8) -> Self {
        let bar_fraction = match mode {
            PlaybackMode::Meter => {
                let n = bar_beats.max(1);
                f64::from(beat.min(n - 1)) / f64::from(n)
            }
            PlaybackMode::Poly => 0.0,
        };
        Self { bar, bar_fraction }
    }

    /// A posição em compassos desde o início do programa (compasso + fração): o eixo do
    /// gráfico do treinador.
    pub fn bars(self) -> f64 {
        f64::from(self.bar) + self.bar_fraction
    }
}

/// Decisão de andamento para uma posição.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoDecision {
    pub bpm: f64,
    /// O programa terminou (a posição está além do último compasso).
    pub finished: bool,
    /// Compassos até o próximo degrau (0 se não há outro).
    pub bars_to_next: u32,
}

/// Programa do speed trainer, calculado uma vez a partir das configurações.
/// É a única fonte das fórmulas (usada pelo motor de áudio, pelo gráfico e pela duração
/// estimada, [`crate::Preset::trainer_estimated_seconds_in`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainerPlan {
    start: f64,
    target: f64,
    step: f64,
    every: u32,
    steps: u32,
    mode: RampMode,
    finish: FinishAction,
}

impl TrainerPlan {
    pub fn new(start: Bpm, settings: &TrainerSettings) -> Self {
        let start = f64::from(start.rounded());
        let target = f64::from(settings.target.rounded());
        let step = f64::from(settings.step.get().max(1));
        let delta = (target - start).abs();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = if delta == 0.0 {
            0
        } else {
            (delta / step).ceil() as u32
        };
        Self {
            start,
            target,
            step,
            every: settings.every_bars.as_u32().max(1),
            steps,
            mode: settings.ramp,
            finish: settings.on_finish,
        }
    }

    pub fn start(&self) -> f64 {
        self.start
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub fn steps(&self) -> u32 {
        self.steps
    }

    pub fn every(&self) -> u32 {
        self.every
    }

    pub fn mode(&self) -> RampMode {
        self.mode
    }

    /// Incremento com o sinal da direção do programa (valores já arredondados): negativo
    /// quando o alvo é menor que o início, 0 quando Δ = 0.
    pub fn signed_step(&self) -> f64 {
        if self.steps == 0 {
            0.0
        } else {
            (self.target - self.start).signum() * self.step
        }
    }

    pub fn finish_action(&self) -> FinishAction {
        self.finish
    }

    pub fn with_finish_action(mut self, finish: FinishAction) -> Self {
        self.finish = finish;
        self
    }

    /// Duração total do programa em compassos.
    pub fn total_bars(&self) -> u32 {
        let blocks = match self.mode {
            RampMode::Steps | RampMode::Ramp => self.steps + 1,
            RampMode::UpDown => 2 * self.steps + 1,
        };
        blocks.saturating_mul(self.every)
    }

    /// BPM do degrau `j` (0..=degraus), na direção do alvo.
    fn step_bpm(&self, j: u32) -> f64 {
        let delta = self.target - self.start;
        let span = (f64::from(j) * self.step).min(delta.abs());
        self.start + delta.signum() * span
    }

    /// BPM ao terminar com a ação “Manter”.
    pub fn final_bpm(&self) -> f64 {
        match self.mode {
            RampMode::Steps | RampMode::Ramp => self.target,
            RampMode::UpDown => self.start,
        }
    }

    /// Decide o BPM na posição dada, conforme o modo do programa.
    pub fn decide(&self, pos: TrainerPos) -> TempoDecision {
        match self.mode {
            RampMode::Steps => self.decide_steps(pos),
            RampMode::Ramp => self.decide_ramp(pos),
            RampMode::UpDown => self.decide_up_down(pos),
        }
    }

    fn finished_decision(&self, pos: TrainerPos) -> Option<TempoDecision> {
        (pos.bar >= self.total_bars()).then(|| TempoDecision {
            bpm: self.final_bpm(),
            finished: true,
            bars_to_next: 0,
        })
    }

    /// Degraus: o BPM muda a cada N compassos e o alvo toca N compassos.
    fn decide_steps(&self, pos: TrainerPos) -> TempoDecision {
        if let Some(done) = self.finished_decision(pos) {
            return done;
        }
        let (block, into) = (pos.bar / self.every, pos.bar % self.every);
        let j = block.min(self.steps);
        let next = if j < self.steps { self.every - into } else { 0 };
        TempoDecision {
            bpm: self.step_bpm(j),
            finished: false,
            bars_to_next: next,
        }
    }

    /// Rampa contínua: interpolação linear por fração de compasso (Δ = 0 usa t = 1).
    fn decide_ramp(&self, pos: TrainerPos) -> TempoDecision {
        if let Some(done) = self.finished_decision(pos) {
            return done;
        }
        let ramp_bars = self.steps * self.every;
        let t = if self.steps == 0 {
            1.0
        } else {
            ((f64::from(pos.bar) + pos.bar_fraction.clamp(0.0, 1.0)) / f64::from(ramp_bars))
                .min(1.0)
        };
        let bpm = self.start + (self.target - self.start) * t;
        TempoDecision {
            bpm,
            finished: false,
            bars_to_next: ramp_bars.saturating_sub(pos.bar),
        }
    }

    /// Sobe e desce: degraus até o alvo e de volta ao início.
    fn decide_up_down(&self, pos: TrainerPos) -> TempoDecision {
        if let Some(done) = self.finished_decision(pos) {
            return done;
        }
        let (block, into) = (pos.bar / self.every, pos.bar % self.every);
        let j = if block <= self.steps {
            block
        } else {
            2 * self.steps - block
        };
        let next = if block < 2 * self.steps {
            self.every - into
        } else {
            0
        };
        TempoDecision {
            bpm: self.step_bpm(j),
            finished: false,
            bars_to_next: next,
        }
    }

    /// Dois planos iguais exceto pela ação final?
    pub fn same_program(&self, other: &Self) -> bool {
        self.with_finish_action(FinishAction::Hold) == other.with_finish_action(FinishAction::Hold)
    }

    /// Pontos `(compasso, BPM)` para desenhar o gráfico do programa.
    pub fn curve(&self) -> Vec<(f64, f64)> {
        let total = self.total_bars();
        let mut points = Vec::new();
        match self.mode {
            RampMode::Ramp => {
                let ramp_bars = f64::from(self.steps * self.every);
                points.push((0.0, self.start));
                points.push((ramp_bars, self.target));
                points.push((f64::from(total), self.target));
            }
            RampMode::Steps | RampMode::UpDown => {
                let mut bar = 0;
                while bar < total {
                    let d = self.decide(TrainerPos {
                        bar,
                        bar_fraction: 0.0,
                    });
                    points.push((f64::from(bar), d.bpm));
                    points.push((f64::from(bar + self.every), d.bpm));
                    bar += self.every;
                }
            }
        }
        points
    }

    /// Duração estimada do programa em segundos, avaliando o BPM nas mesmas posições que o
    /// motor (`TrainerPos::at`, E11-1): no Compasso, uma avaliação por tempo `k` do
    /// compasso de `bar_beats` tempos (cada tempo dura `60 / BPM` dele); na polirritmia,
    /// uma por ciclo (fração 0), que dura `bar_beats · 60 / BPM`. O BPM fica na faixa de
    /// [`Bpm`], como no motor. Os tempos dependem do modo (na poli, os do ciclo): fora do
    /// domain, só pela regra única [`crate::Preset::trainer_estimated_seconds_in`] com o
    /// modo que a tela descreve (E10-1, U11-1).
    pub(crate) fn estimated_seconds(&self, mode: PlaybackMode, bar_beats: u8) -> f64 {
        let n = bar_beats.max(1);
        let (evaluations, beats_each) = match mode {
            PlaybackMode::Meter => (n, 1),
            PlaybackMode::Poly => (1, n),
        };
        (0..self.total_bars())
            .flat_map(|bar| (0..evaluations).map(move |beat| (bar, beat)))
            .map(|(bar, beat)| {
                let bpm = self
                    .decide(TrainerPos::at(mode, bar, beat, n))
                    .bpm
                    .clamp(Bpm::MIN, Bpm::MAX);
                f64::from(beats_each) * 60.0 / bpm
            })
            .sum()
    }
}

/// O que cala nos compassos mudos do gap click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GapKind {
    #[default]
    AllMuted,
    SubsMuted,
    OnlyFirst,
}

impl GapKind {
    pub const ALL: [Self; 3] = [Self::AllMuted, Self::SubsMuted, Self::OnlyFirst];

    pub fn label(self) -> &'static str {
        match self {
            Self::AllMuted => "Tudo mudo",
            Self::SubsMuted => "Só subdivisões",
            Self::OnlyFirst => "Só o tempo 1",
        }
    }
}

pub type GapBars = Ranged<1, 16, 2>;

/// Gap click: N compassos tocados e M mudos, em ciclo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct GapSettings {
    #[serde(deserialize_with = "lenient")]
    pub enabled: bool,
    #[serde(deserialize_with = "lenient")]
    pub play: GapBars,
    #[serde(deserialize_with = "lenient")]
    pub mute: GapBars,
    #[serde(deserialize_with = "lenient")]
    pub kind: GapKind,
}

impl GapSettings {
    /// O compasso real `bar` (0-based, após a contagem) é mudo?
    pub fn is_muted_bar(&self, bar: u32) -> bool {
        if !self.enabled {
            return false;
        }
        let cycle = self.play.as_u32() + self.mute.as_u32();
        cycle > 0 && bar % cycle >= self.play.as_u32()
    }
}

/// Probabilidade de silêncio aleatório: chance de cada tempo (ou pulso) ficar mudo, em %
/// (0–90, passos de 5 — RF-15).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct RandomMute(Ranged<0, 90, 0>);

impl RandomMute {
    pub const MIN: i32 = 0;
    pub const MAX: i32 = 90;
    pub const STEP: i32 = 5;

    /// Limita à faixa e arredonda para o múltiplo de 5 mais próximo.
    pub fn new(percent: i32) -> Self {
        let snapped =
            (percent.clamp(Self::MIN, Self::MAX) + Self::STEP / 2) / Self::STEP * Self::STEP;
        Self(Ranged::new(snapped))
    }

    pub fn get(self) -> i32 {
        self.0.get()
    }
}

impl<'de> Deserialize<'de> for RandomMute {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Ranged::<0, 90, 0>::deserialize(deserializer)?;
        let snapped = Self::new(raw.get());
        if snapped.get() != raw.get() {
            crate::lenient::note_issue();
        }
        Ok(snapped)
    }
}

pub type TimerMinutes = Ranged<1, 120, 10>;

/// Timer do exercício.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ExerciseTimer {
    #[serde(deserialize_with = "lenient")]
    pub enabled: bool,
    #[serde(deserialize_with = "lenient")]
    pub minutes: TimerMinutes,
}

impl ExerciseTimer {
    pub fn duration_secs(&self) -> u64 {
        u64::from(self.minutes.as_u32()) * 60
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(start: f64, target: f64, step: i32, every: i32, mode: RampMode) -> TrainerPlan {
        let s = TrainerSettings {
            enabled: true,
            target: Bpm::new(target),
            step: StepBpm::new(step),
            every_bars: EveryBars::new(every),
            ramp: mode,
            on_finish: FinishAction::Hold,
        };
        s.plan(Bpm::new(start))
    }

    fn bpm_at(p: &TrainerPlan, bar: u32) -> f64 {
        p.decide(TrainerPos {
            bar,
            bar_fraction: 0.0,
        })
        .bpm
    }

    #[test]
    fn steps_go_up_and_hold_target() {
        let p = plan(80.0, 90.0, 4, 2, RampMode::Steps);
        assert_eq!(p.steps(), 3);
        assert_eq!(p.total_bars(), 8);
        let seq: Vec<f64> = (0..8).map(|b| bpm_at(&p, b)).collect();
        assert_eq!(seq, vec![80.0, 80.0, 84.0, 84.0, 88.0, 88.0, 90.0, 90.0]);
        assert!(
            p.decide(TrainerPos {
                bar: 8,
                bar_fraction: 0.0
            })
            .finished
        );
        assert!(
            !p.decide(TrainerPos {
                bar: 7,
                bar_fraction: 0.0
            })
            .finished
        );
    }

    #[test]
    fn steps_go_down() {
        let p = plan(140.0, 120.0, 5, 1, RampMode::Steps);
        let seq: Vec<f64> = (0..5).map(|b| bpm_at(&p, b)).collect();
        assert_eq!(seq, vec![140.0, 135.0, 130.0, 125.0, 120.0]);
    }

    #[test]
    fn zero_delta_is_safe_in_all_modes() {
        for mode in RampMode::ALL {
            let p = plan(100.0, 100.0, 4, 4, mode);
            assert_eq!(p.steps(), 0);
            assert_eq!(p.total_bars(), 4);
            for bar in 0..4 {
                let d = p.decide(TrainerPos {
                    bar,
                    bar_fraction: 0.5,
                });
                assert!(d.bpm.is_finite());
                assert_eq!(d.bpm, 100.0);
            }
        }
    }

    #[test]
    fn ramp_is_linear_and_holds() {
        let p = plan(100.0, 120.0, 10, 2, RampMode::Ramp);
        // 2 degraus × 2 compassos = 4 compassos de rampa + 2 no alvo.
        assert_eq!(p.total_bars(), 6);
        let mid = p
            .decide(TrainerPos {
                bar: 2,
                bar_fraction: 0.0,
            })
            .bpm;
        assert!((mid - 110.0).abs() < 1e-9);
        let quarter = p
            .decide(TrainerPos {
                bar: 0,
                bar_fraction: 0.5,
            })
            .bpm;
        assert!((quarter - 102.5).abs() < 1e-9);
        assert_eq!(bpm_at(&p, 4), 120.0);
        assert_eq!(bpm_at(&p, 5), 120.0);
    }

    #[test]
    fn up_down_returns_to_start() {
        let p = plan(100.0, 110.0, 5, 1, RampMode::UpDown);
        assert_eq!(p.total_bars(), 5);
        let seq: Vec<f64> = (0..5).map(|b| bpm_at(&p, b)).collect();
        assert_eq!(seq, vec![100.0, 105.0, 110.0, 105.0, 100.0]);
        assert_eq!(p.final_bpm(), 100.0);
    }

    #[test]
    fn bars_to_next_counts_down() {
        let p = plan(80.0, 100.0, 10, 4, RampMode::Steps);
        assert_eq!(
            p.decide(TrainerPos {
                bar: 0,
                bar_fraction: 0.0
            })
            .bars_to_next,
            4
        );
        assert_eq!(
            p.decide(TrainerPos {
                bar: 3,
                bar_fraction: 0.0
            })
            .bars_to_next,
            1
        );
        assert_eq!(
            p.decide(TrainerPos {
                bar: 8,
                bar_fraction: 0.0
            })
            .bars_to_next,
            0
        );
    }

    #[test]
    fn gap_cycle() {
        let g = GapSettings {
            enabled: true,
            play: GapBars::new(2),
            mute: GapBars::new(1),
            kind: GapKind::AllMuted,
        };
        let muted: Vec<bool> = (0..6).map(|b| g.is_muted_bar(b)).collect();
        assert_eq!(muted, vec![false, false, true, false, false, true]);
        let off = GapSettings::default();
        assert!(!off.is_muted_bar(1));
    }

    #[test]
    fn curve_and_estimate() {
        let p = plan(60.0, 60.0, 1, 1, RampMode::Steps);
        assert!((p.estimated_seconds(PlaybackMode::Meter, 4) - 4.0).abs() < 1e-9);
        assert!((p.estimated_seconds(PlaybackMode::Poly, 4) - 4.0).abs() < 1e-9);
        assert_eq!(p.curve().len(), 2);
    }

    #[test]
    fn ramp_goes_down_continuously() {
        let p = plan(140.0, 120.0, 5, 2, RampMode::Ramp);
        let at = |bar, f| {
            p.decide(TrainerPos {
                bar,
                bar_fraction: f,
            })
            .bpm
        };
        assert!((at(0, 0.0) - 140.0).abs() < 1e-9);
        assert!((at(1, 0.5) - 136.25).abs() < 1e-9, "{}", at(1, 0.5));
        assert!((at(8, 0.0) - 120.0).abs() < 1e-9);
        assert!((at(9, 0.9) - 120.0).abs() < 1e-9, "segura o alvo");
    }

    #[test]
    fn up_down_descends_back_to_start_when_target_is_lower() {
        let p = plan(100.0, 90.0, 5, 1, RampMode::UpDown);
        let seq: Vec<f64> = (0..p.total_bars()).map(|b| bpm_at(&p, b)).collect();
        assert_eq!(seq, vec![100.0, 95.0, 90.0, 95.0, 100.0]);
        assert!((p.final_bpm() - 100.0).abs() < 1e-9);
    }

    #[test]
    fn random_mute_snaps_to_steps_of_five() {
        assert_eq!(RandomMute::new(37).get(), 35);
        assert_eq!(RandomMute::new(38).get(), 40);
        assert_eq!(RandomMute::new(99).get(), 90);
        let (v, issues) =
            crate::lenient::count_issues(|| serde_json::from_str::<RandomMute>("33").unwrap());
        assert_eq!((v.get(), issues), (35, 1));
        assert_eq!(serde_json::to_string(&v).unwrap(), "35");
    }

    /// A fração do compasso da rampa e do gráfico (U9-8): tempos da virada, o tempo além
    /// deles no último, poli sem fração e compasso de 0 tempos sem divisão por zero.
    #[test]
    fn trainer_position_in_the_bar() {
        let meter = |beat, beats| TrainerPos::at(PlaybackMode::Meter, 2, beat, beats);
        assert_eq!(meter(0, 4).bar_fraction, 0.0);
        assert_eq!(meter(2, 4).bar_fraction, 0.5);
        // Numerador 4 → 5 no meio do compasso: a rampa conta os 4 da virada.
        assert_eq!(meter(3, 4).bar_fraction, 0.75);
        assert_eq!(
            meter(4, 4).bar_fraction,
            0.75,
            "o tempo acrescentado fica no último"
        );
        assert_eq!(meter(0, 0).bar_fraction, 0.0);
        assert_eq!(meter(3, 4).bars(), 2.75);
        let poly = TrainerPos::at(PlaybackMode::Poly, 2, 3, 4);
        assert_eq!((poly.bar, poly.bar_fraction, poly.bars()), (2, 0.0, 2.0));
    }
}
