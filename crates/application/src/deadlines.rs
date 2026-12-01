//! Acumulador do próximo prazo (para agendar a repintura da UI).

use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Deadlines(Option<Instant>);

impl Deadlines {
    pub fn add(&mut self, at: Option<Instant>) {
        if let Some(at) = at {
            self.0 = Some(self.0.map_or(at, |cur| cur.min(at)));
        }
    }

    pub fn earliest(self) -> Option<Instant> {
        self.0
    }
}
