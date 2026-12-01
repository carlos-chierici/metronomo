//! Textos das rotinas do treinador, os mesmos nas telas Treinador e Presets e setlists
//! (uma rotina está ligada quando a chave do card dela está ligada — Q5).

use domain::{Preset, Routine};

use crate::widgets::Noun;

/// Resumo das rotinas ligadas de um preset.
pub struct RoutineSummary<'a> {
    preset: &'a Preset,
    active: Vec<Routine>,
}

impl<'a> RoutineSummary<'a> {
    pub const NONE: &'static str = "Nenhuma rotina ligada";

    pub fn of(preset: &'a Preset) -> Self {
        Self {
            preset,
            active: preset.active_routines(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    /// “1 rotina ligada”, “3 rotinas ligadas” ou “Nenhuma rotina ligada”.
    pub fn count_label(&self) -> String {
        match self.active.len() {
            0 => Self::NONE.to_owned(),
            n => Noun::new("rotina ligada", "rotinas ligadas").count(n),
        }
    }

    /// Status com o metrônomo parado: o que falta fazer.
    pub fn idle_status(&self) -> String {
        if self.is_empty() {
            format!("{} · ligue uma abaixo", Self::NONE)
        } else {
            format!("{} · aperte Play ou Espaço", self.count_label())
        }
    }

    /// Nomes curtos das rotinas ligadas (“Gap click, Timer”), vazio se nenhuma.
    pub fn names(&self) -> String {
        self.active
            .iter()
            .map(|r| r.short_label())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Detalhes das rotinas ligadas (valores), ou “Nenhuma rotina ligada”.
    pub fn details(&self) -> String {
        if self.is_empty() {
            Self::NONE.to_owned()
        } else {
            self.preset.trainer_summary()
        }
    }
}

#[cfg(test)]
mod tests {
    use domain::training::TimerMinutes;

    use super::*;

    #[test]
    fn states_are_explicit() {
        let mut preset = Preset::default();
        let none = RoutineSummary::of(&preset);
        assert_eq!(
            none.idle_status(),
            "Nenhuma rotina ligada · ligue uma abaixo"
        );
        assert_eq!(none.details(), "Nenhuma rotina ligada");
        assert_eq!(none.names(), "");
        preset.gap.enabled = true;
        let one = RoutineSummary::of(&preset);
        assert_eq!(one.idle_status(), "1 rotina ligada · aperte Play ou Espaço");
        assert_eq!(one.names(), "Gap click");
        preset.timer.enabled = true;
        preset.timer.minutes = TimerMinutes::new(5);
        let two = RoutineSummary::of(&preset);
        assert_eq!(
            two.idle_status(),
            "2 rotinas ligadas · aperte Play ou Espaço"
        );
        assert_eq!(two.names(), "Gap click, Timer");
        assert!(two.details().ends_with("Timer 5 min"), "{}", two.details());
    }
}
