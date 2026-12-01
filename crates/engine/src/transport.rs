//! Posição musical: contagem, tempo, compasso real e compasso do treinador.

use crate::command::EngineSnapshot;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transport {
    in_count_in: bool,
    count_in_bar: u8,
    count_in_total: u8,
    beat: u8,
    bar: u32,
    trainer_bar: u32,
}

/// O que aconteceu ao avançar um segmento.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// Começou um compasso real novo (inclui o 1º depois da contagem).
    BarStarted,
    /// Começou outro compasso de contagem.
    CountInStarted,
}

impl Transport {
    /// Início do zero, com `count_in_bars` compassos de contagem.
    pub fn fresh(count_in_bars: u8) -> Self {
        Self {
            in_count_in: count_in_bars > 0,
            count_in_total: count_in_bars,
            ..Self::default()
        }
    }

    /// Retoma no compasso seguinte ao snapshot, sem contagem.
    pub fn resumed(snapshot: &EngineSnapshot) -> Self {
        Self {
            bar: snapshot.bar.saturating_add(1),
            trainer_bar: snapshot.trainer_bar.saturating_add(1),
            ..Self::default()
        }
    }

    pub fn in_count_in(&self) -> bool {
        self.in_count_in
    }

    pub fn beat(&self) -> u8 {
        self.beat
    }

    pub fn bar(&self) -> u32 {
        self.bar
    }

    pub fn count_in_bar(&self) -> u8 {
        self.count_in_bar
    }

    pub fn trainer_bar(&self) -> u32 {
        self.trainer_bar
    }

    pub fn restart_trainer(&mut self) {
        self.trainer_bar = 0;
    }

    /// Avança um segmento. `beats_in_bar` é o tamanho do compasso corrente (1 na poli).
    pub fn step(&mut self, beats_in_bar: u8) -> Step {
        self.beat = self.beat.saturating_add(1);
        if self.beat < beats_in_bar.max(1) {
            return Step::Continue;
        }
        self.beat = 0;
        if self.in_count_in {
            self.count_in_bar += 1;
            if self.count_in_bar < self.count_in_total {
                return Step::CountInStarted;
            }
            self.in_count_in = false;
            self.bar = 0;
            self.trainer_bar = 0;
        } else {
            self.bar = self.bar.saturating_add(1);
            self.trainer_bar = self.trainer_bar.saturating_add(1);
        }
        Step::BarStarted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_in_then_bars() {
        let mut t = Transport::fresh(1);
        assert!(t.in_count_in());
        assert_eq!(t.step(4), Step::Continue);
        t.step(4);
        t.step(4);
        assert_eq!(t.step(4), Step::BarStarted);
        assert!(!t.in_count_in());
        assert_eq!((t.bar(), t.beat()), (0, 0));
        for _ in 0..4 {
            t.step(4);
        }
        assert_eq!(t.bar(), 1);
    }

    #[test]
    fn resume_starts_next_bar() {
        let t = Transport::resumed(&EngineSnapshot {
            generation: 1,
            bar: 5,
            trainer_bar: 3,
            trainer: None,
        });
        assert_eq!((t.bar(), t.trainer_bar(), t.in_count_in()), (6, 4, false));
    }
}
