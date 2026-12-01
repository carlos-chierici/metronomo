//! Configurações do aplicativo.

use serde::{Deserialize, Serialize};

use crate::Versioned;
use crate::lenient::{Ranged, lenient, lenient_option};

/// Folga do buffer de saída (no WASAPI compartilhado não define a latência).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BufferMargin {
    #[default]
    Auto,
    Frames128,
    Frames256,
    Frames512,
    Frames1024,
}

impl BufferMargin {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Frames128,
        Self::Frames256,
        Self::Frames512,
        Self::Frames1024,
    ];

    pub fn frames(self) -> Option<u32> {
        match self {
            Self::Auto => None,
            Self::Frames128 => Some(128),
            Self::Frames256 => Some(256),
            Self::Frames512 => Some(512),
            Self::Frames1024 => Some(1024),
        }
    }

    pub fn label(self) -> String {
        self.frames()
            .map_or_else(|| "Automático".to_owned(), |f| f.to_string())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Escuro",
            Self::Light => "Claro",
            Self::System => "Sistema",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IndicatorStyle {
    #[default]
    Blocks,
    Pendulum,
    Circle,
}

impl IndicatorStyle {
    pub const ALL: [Self; 3] = [Self::Blocks, Self::Pendulum, Self::Circle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blocks => "Blocos",
            Self::Pendulum => "Pêndulo",
            Self::Circle => "Círculo",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// Id estável do dispositivo (`DeviceId` em texto); `None` = padrão do sistema.
    #[serde(deserialize_with = "lenient_option")]
    pub device_id: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub margin: BufferMargin,
}

pub type CountInBars = Ranged<1, 2, 1>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Behavior {
    #[serde(deserialize_with = "lenient")]
    pub always_on_top: bool,
    #[serde(deserialize_with = "lenient")]
    pub flash_bar: bool,
    #[serde(deserialize_with = "lenient")]
    pub restore_last: bool,
    #[serde(deserialize_with = "lenient")]
    pub count_in_default: bool,
    #[serde(deserialize_with = "lenient")]
    pub count_in_bars: CountInBars,
    #[serde(deserialize_with = "lenient")]
    pub track_sessions: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            always_on_top: false,
            flash_bar: true,
            restore_last: true,
            count_in_default: true,
            count_in_bars: CountInBars::new(1),
            track_sessions: true,
        }
    }
}

pub type VisualOffsetMs = Ranged<-100, 150, 0>;
pub type DailyGoalMinutes = Ranged<5, 600, 45>;

/// Configurações persistidas em `settings.json`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    #[serde(deserialize_with = "lenient")]
    pub audio: AudioSettings,
    #[serde(deserialize_with = "lenient")]
    pub visual_offset_ms: VisualOffsetMs,
    #[serde(deserialize_with = "lenient")]
    pub theme: ThemeChoice,
    #[serde(deserialize_with = "lenient")]
    pub indicator: IndicatorStyle,
    #[serde(deserialize_with = "lenient")]
    pub behavior: Behavior,
    #[serde(deserialize_with = "lenient")]
    pub daily_goal_min: DailyGoalMinutes,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            audio: AudioSettings::default(),
            visual_offset_ms: VisualOffsetMs::default(),
            theme: ThemeChoice::Dark,
            indicator: IndicatorStyle::Blocks,
            behavior: Behavior::default(),
            daily_goal_min: DailyGoalMinutes::default(),
        }
    }
}

impl Versioned for AppSettings {
    const CURRENT_VERSION: u32 = 1;
}
