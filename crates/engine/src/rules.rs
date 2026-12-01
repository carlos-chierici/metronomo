//! Regras de silêncio aplicadas aos ticks planejados (gap click e silêncio aleatório).

use domain::{GapKind, GapSettings, PlaybackMode};

use crate::event::TickKind;
use crate::planner::PlannedTick;
use domain::XorShift64;

/// Contexto de um tick para as regras.
#[derive(Clone, Copy, Debug)]
pub struct TickContext {
    pub mode: PlaybackMode,
    /// Compasso real (0-based).
    pub bar: u32,
    /// Identificador do segmento (muda a cada tempo/ciclo).
    pub segment: u64,
}

/// Uma regra só pode marcar ticks como mudos.
pub trait TickRule {
    fn apply(&mut self, ctx: &TickContext, tick: &mut PlannedTick);
}

/// Gap click: cala compassos inteiros (ou parte deles) em ciclo.
#[derive(Clone, Copy, Debug, Default)]
pub struct GapRule {
    settings: GapSettings,
}

impl GapRule {
    pub fn new(settings: GapSettings) -> Self {
        Self { settings }
    }

    pub fn set_settings(&mut self, settings: GapSettings) {
        self.settings = settings;
    }
}

impl TickRule for GapRule {
    fn apply(&mut self, ctx: &TickContext, tick: &mut PlannedTick) {
        if !self.settings.is_muted_bar(ctx.bar) {
            return;
        }
        let silence = match (ctx.mode, self.settings.kind) {
            (_, GapKind::AllMuted) => true,
            (PlaybackMode::Meter, GapKind::SubsMuted) => tick.kind == TickKind::Sub,
            // Na polirritmia não há subdivisões: tudo segue audível.
            (PlaybackMode::Poly, GapKind::SubsMuted) => false,
            (PlaybackMode::Meter, GapKind::OnlyFirst) => {
                !(tick.kind == TickKind::Beat && tick.index == 0)
            }
            (PlaybackMode::Poly, GapKind::OnlyFirst) => tick.index != 0,
        };
        if silence {
            tick.muted = true;
        }
    }
}

/// Silêncio aleatório: por tempo (Compasso) ou por pulso (Poli).
#[derive(Clone, Copy, Debug)]
pub struct RandomMuteRule {
    probability: f64,
    rng: XorShift64,
    segment: Option<u64>,
    segment_muted: bool,
}

impl RandomMuteRule {
    pub fn new(probability: f64, seed: u64) -> Self {
        Self {
            probability,
            rng: XorShift64::new(seed),
            segment: None,
            segment_muted: false,
        }
    }

    pub fn set_probability(&mut self, probability: f64) {
        self.probability = probability;
    }

    fn draw(&mut self) -> bool {
        self.probability > 0.0 && self.rng.next_f64() < self.probability
    }
}

impl TickRule for RandomMuteRule {
    fn apply(&mut self, ctx: &TickContext, tick: &mut PlannedTick) {
        if self.probability <= 0.0 {
            return;
        }
        let muted = match ctx.mode {
            PlaybackMode::Meter => {
                if self.segment != Some(ctx.segment) {
                    self.segment = Some(ctx.segment);
                    self.segment_muted = self.draw();
                }
                self.segment_muted
            }
            PlaybackMode::Poly => self.draw(),
        };
        if muted {
            tick.muted = true;
        }
    }
}

/// Cadeia de regras: gap e depois aleatório. Ignorada durante a contagem.
#[derive(Clone, Copy, Debug)]
pub struct TickRules {
    gap: GapRule,
    random: RandomMuteRule,
}

impl TickRules {
    pub fn new(gap: GapSettings, random_probability: f64, seed: u64) -> Self {
        Self {
            gap: GapRule::new(gap),
            random: RandomMuteRule::new(random_probability, seed),
        }
    }

    /// Troca os parâmetros (início de compasso) mantendo o estado do sorteio.
    pub fn reconfigure(&mut self, gap: GapSettings, random_probability: f64) {
        self.gap.set_settings(gap);
        self.random.set_probability(random_probability);
    }

    pub fn apply_all(&mut self, ctx: &TickContext, ticks: &mut [PlannedTick]) {
        for tick in ticks {
            self.gap.apply(ctx, tick);
            self.random.apply(ctx, tick);
        }
    }
}
