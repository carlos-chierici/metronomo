//! Telas e navegação.

use crate::widgets::icons::Icon;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScreenId {
    #[default]
    Metronome,
    Trainer,
    Poly,
    Setlists,
    Practice,
    Settings,
}

impl ScreenId {
    pub const ALL: [Self; 6] = [
        Self::Metronome,
        Self::Trainer,
        Self::Poly,
        Self::Setlists,
        Self::Practice,
        Self::Settings,
    ];

    /// Chave persistida em `state.json`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Metronome => "metronome",
            Self::Trainer => "trainer",
            Self::Poly => "poly",
            Self::Setlists => "setlists",
            Self::Practice => "practice",
            Self::Settings => "settings",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Metronome => "Metrônomo",
            Self::Trainer => "Treinador",
            Self::Poly => "Polirritmia",
            Self::Setlists => "Presets e setlists",
            Self::Practice => "Prática",
            Self::Settings => "Configurações",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::Metronome => Icon::Metronome,
            Self::Trainer => Icon::Trainer,
            Self::Poly => Icon::Poly,
            Self::Setlists => Icon::List,
            Self::Practice => Icon::Clock,
            Self::Settings => Icon::Sliders,
        }
    }

    /// Modo que o Espaço toca nesta tela (telas 1 e 2 → Compasso, tela 3 → Poli).
    pub fn play_mode(self) -> Option<domain::PlaybackMode> {
        match self {
            Self::Metronome | Self::Trainer => Some(domain::PlaybackMode::Meter),
            Self::Poly => Some(domain::PlaybackMode::Poly),
            _ => None,
        }
    }
}
