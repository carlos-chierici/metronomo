//! Timbres, registros e mixagem.

use serde::{Deserialize, Serialize};

use crate::lenient::{Ranged, lenient};

/// Timbre do clique.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoundKind {
    #[default]
    Classic,
    Woodblock,
    Clave,
    Cowbell,
    HiHat,
    Rimshot,
    Beep,
    Voice,
}

impl SoundKind {
    pub const ALL: [Self; 8] = [
        Self::Classic,
        Self::Woodblock,
        Self::Clave,
        Self::Cowbell,
        Self::HiHat,
        Self::Rimshot,
        Self::Beep,
        Self::Voice,
    ];

    /// Timbres sintetizados (todos menos a voz).
    pub const SYNTHESIZED: [Self; 7] = [
        Self::Classic,
        Self::Woodblock,
        Self::Clave,
        Self::Cowbell,
        Self::HiHat,
        Self::Rimshot,
        Self::Beep,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Clássico (click)",
            Self::Woodblock => "Woodblock",
            Self::Clave => "Clave",
            Self::Cowbell => "Cowbell",
            Self::HiHat => "Hi-hat",
            Self::Rimshot => "Rimshot",
            Self::Beep => "Beep eletrônico",
            Self::Voice => "Voz (contagem)",
        }
    }

    /// Índice entre os timbres sintetizados; a voz usa o Clássico.
    pub fn synth_index(self) -> usize {
        Self::SYNTHESIZED
            .iter()
            .position(|s| *s == self)
            .unwrap_or(0)
    }
}

/// Registro do timbre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pitch {
    High,
    #[default]
    Mid,
    Low,
}

impl Pitch {
    pub const ALL: [Self; 3] = [Self::High, Self::Mid, Self::Low];

    pub fn index(self) -> usize {
        match self {
            Self::High => 0,
            Self::Mid => 1,
            Self::Low => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::High => "Agudo",
            Self::Mid => "Médio",
            Self::Low => "Grave",
        }
    }
}

/// Volume 0–100.
pub type Volume = Ranged<0, 100, 80>;

/// Converte um volume em ganho linear (curva quadrática, mais natural ao ouvido).
pub fn volume_gain(v: Volume) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let x = v.get() as f32 / 100.0;
    x * x
}

/// Mixagem por canal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Mix {
    #[serde(deserialize_with = "lenient")]
    pub master: Volume,
    #[serde(deserialize_with = "lenient")]
    pub accent: Volume,
    #[serde(deserialize_with = "lenient")]
    pub beat: Volume,
    #[serde(deserialize_with = "lenient")]
    pub sub: Volume,
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            master: Volume::new(80),
            accent: Volume::new(100),
            beat: Volume::new(80),
            sub: Volume::new(55),
        }
    }
}
