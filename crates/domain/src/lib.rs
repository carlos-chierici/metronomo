//! Regras de negócio do metrônomo, puras e testáveis.
//!
//! Não conhece interface, áudio, arquivos nem relógio de parede. Os objetos de valor
//! (`Bpm`, `TimeSignature`, `Volume`…) garantem as próprias invariantes e sabem se ler de
//! arquivos de forma tolerante.

pub mod lenient;
pub mod meter;
mod notation;
mod noun;
pub mod poly;
pub mod practice;
pub mod preset;
pub mod rhythm;
pub mod rng;
pub mod setlist;
pub mod settings;
pub mod sound;
pub mod tempo;
pub mod training;
mod unit_text;

/// Tipo gravado em arquivo com número de versão do formato.
///
/// O repositório grava `"version": CURRENT_VERSION` junto dos campos e lê a versão do
/// arquivo antes de desserializar; os tipos do domínio não guardam a versão.
pub trait Versioned {
    /// Versão que esta compilação escreve e entende por completo.
    const CURRENT_VERSION: u32;
}

pub use meter::{AccentLevel, BeatPattern, BeatUnit, Grouping, Meter, Pulse, TimeSignature};
pub use noun::Noun;
pub use poly::{PolyLayer, PolyReference, PolySettings, PolyShape, PolySpan};
pub use practice::{ExerciseKey, HistoryEntry, Period, PracticeLog, SessionMode, Totals};
pub use preset::{Measure, PlaybackMode, Preset, Routine};
pub use rhythm::{Subdivision, SubdivisionMask, Swing};
pub use rng::XorShift64;
pub use setlist::{
    IdGenerator, ImportParse, ImportReport, ItemRef, SAMPLE_SETLIST, Setlist, SetlistItem,
    SetlistLibrary,
};
pub use settings::{
    AppSettings, AudioSettings, Behavior, BufferMargin, IndicatorStyle, ThemeChoice,
};
pub use sound::{Mix, Pitch, SoundKind, Volume};
pub use tempo::{Bpm, TapTempo, TempoMarking};
pub use training::{
    ExerciseTimer, FinishAction, GapKind, GapSettings, RampMode, RandomMute, TempoDecision,
    TrainerPlan, TrainerPos, TrainerSettings,
};
pub use unit_text::SubdivisionText;
