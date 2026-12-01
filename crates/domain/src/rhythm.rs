//! Subdivisões do tempo, padrão de posições e swing.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::lenient::{Ranged, note_issue, number_of};

/// Quantas notas soam por tempo. Os nomes para o músico dependem da unidade do tempo
/// (`BeatUnit::subdivision_text`); o nome da variante é só o formato gravado no arquivo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Subdivision {
    Quarter,
    #[default]
    Eighth,
    Triplet,
    Sixteenth,
    Quintuplet,
    Sextuplet,
    Septuplet,
    Swing,
}

impl Subdivision {
    pub const ALL: [Self; 8] = [
        Self::Quarter,
        Self::Eighth,
        Self::Triplet,
        Self::Sixteenth,
        Self::Quintuplet,
        Self::Sextuplet,
        Self::Septuplet,
        Self::Swing,
    ];

    /// Maior número de notas por tempo (septina).
    pub const MAX_COUNT: u8 = 7;

    /// Notas por tempo (1–7).
    pub fn count(self) -> u8 {
        match self {
            Self::Quarter => 1,
            Self::Eighth | Self::Swing => 2,
            Self::Triplet => 3,
            Self::Sixteenth => 4,
            Self::Quintuplet => 5,
            Self::Sextuplet => 6,
            Self::Septuplet => 7,
        }
    }

    /// Sílabas de contagem de cada posição.
    pub fn syllables(self) -> Vec<String> {
        match self.count() {
            1 => vec!["1".into()],
            2 => vec!["1".into(), "&".into()],
            3 => vec!["1".into(), "&".into(), "a".into()],
            4 => vec!["1".into(), "e".into(), "&".into(), "a".into()],
            n => (1..=n).map(|i| i.to_string()).collect(),
        }
    }
}

/// Liga/desliga cada posição da subdivisão; a posição 0 é o próprio tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubdivisionMask(u8);

impl SubdivisionMask {
    pub const ALL_ON: Self = Self(u8::MAX);

    pub fn is_on(self, position: u8) -> bool {
        position < 8 && self.0 & (1 << position) != 0
    }

    pub fn toggled(self, position: u8) -> Self {
        if position < 8 {
            Self(self.0 ^ (1 << position))
        } else {
            self
        }
    }

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn from_bits(bits: u8) -> Self {
        Self(bits)
    }
}

impl Default for SubdivisionMask {
    fn default() -> Self {
        Self::ALL_ON
    }
}

impl Serialize for SubdivisionMask {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(self.0)
    }
}

impl<'de> Deserialize<'de> for SubdivisionMask {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match number_of(&value) {
            Some(v) if (0.0..=255.0).contains(&v) => {
                if v.fract() != 0.0 {
                    note_issue();
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let bits = v.round() as u8;
                Ok(Self(bits))
            }
            _ => {
                note_issue();
                Ok(Self::default())
            }
        }
    }
}

/// Swing: posição da 2ª colcheia em % do tempo (50 = reto, 75 = pontuado).
pub type Swing = Ranged<50, 75, 62>;

/// Fração do tempo em que cai a 2ª colcheia com swing.
pub fn swing_ratio(swing: Swing) -> f64 {
    f64::from(swing.get()) / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_is_read_leniently() {
        let read = |json: &str| {
            crate::lenient::count_issues(|| serde_json::from_str::<SubdivisionMask>(json).unwrap())
        };
        assert_eq!(read("5"), (SubdivisionMask::from_bits(5), 0));
        assert_eq!(read("\"6\""), (SubdivisionMask::from_bits(6), 0));
        assert_eq!(read("5.5").1, 1);
        assert_eq!(read("300"), (SubdivisionMask::default(), 1));
        assert_eq!(read("[1]"), (SubdivisionMask::default(), 1));
    }

    #[test]
    fn counts_and_syllables() {
        assert_eq!(Subdivision::Sixteenth.count(), 4);
        assert_eq!(Subdivision::Sixteenth.syllables(), vec!["1", "e", "&", "a"]);
        assert_eq!(Subdivision::Quintuplet.syllables().len(), 5);
    }

    #[test]
    fn mask_toggles() {
        let m = SubdivisionMask::default().toggled(1);
        assert!(m.is_on(0));
        assert!(!m.is_on(1));
        assert!(!m.is_on(9));
        assert!(m.toggled(1).is_on(1));
    }

    #[test]
    fn unknown_subdivision_becomes_default_with_lenient() {
        let v: Subdivision = crate::lenient::from_value_or_default(serde_json::json!("Bogus"));
        assert_eq!(v, Subdivision::Eighth);
    }
}
