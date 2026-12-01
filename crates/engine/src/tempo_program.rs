//! Estratégia de andamento: BPM fixo ou o programa do treinador.
//!
//! O despacho por modo do treinador (Degraus, Rampa, Sobe e desce) mora só no domain
//! (`TrainerPlan::decide`), o mesmo usado pelo gráfico da tela 2.

use domain::{TempoDecision, TrainerPlan, TrainerPos};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TempoStrategy {
    /// Sem treinador: o BPM da configuração.
    Fixed,
    /// Speed trainer.
    Trainer(TrainerPlan),
}

impl TempoStrategy {
    pub fn new(trainer: Option<TrainerPlan>) -> Self {
        trainer.map_or(Self::Fixed, Self::Trainer)
    }

    pub fn plan(&self) -> Option<&TrainerPlan> {
        match self {
            Self::Fixed => None,
            Self::Trainer(plan) => Some(plan),
        }
    }

    /// BPM na posição dada; `base_bpm` é o da configuração (usado sem treinador).
    pub fn tempo_at(&self, pos: TrainerPos, base_bpm: f64) -> TempoDecision {
        match self {
            Self::Fixed => TempoDecision {
                bpm: base_bpm,
                finished: false,
                bars_to_next: 0,
            },
            Self::Trainer(plan) => plan.decide(pos),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::Preset;

    #[test]
    fn fixed_and_trainer_follow_their_source() {
        let pos = TrainerPos {
            bar: 3,
            bar_fraction: 0.0,
        };
        assert!((TempoStrategy::new(None).tempo_at(pos, 97.0).bpm - 97.0).abs() < 1e-12);
        let mut p = Preset::default();
        p.trainer.enabled = true;
        let plan = p.trainer_plan();
        let s = TempoStrategy::new(Some(plan));
        assert_eq!(s.tempo_at(pos, 97.0), plan.decide(pos));
        assert_eq!(s.plan(), Some(&plan));
    }
}
