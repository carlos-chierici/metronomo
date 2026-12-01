//! Componentes visuais reutilizáveis, pintados com o `Painter` no tema do app.
//!
//! Os componentes reutilizáveis moram aqui (também o cache por chave dos textos,
//! [`Keyed`]); uma tela só define composições dela mesma (uma linha ou um card daquela
//! tela, como a linha “Pulso” ou o card de uma camada da polirritmia), montadas com estes
//! componentes — nenhum widget genérico fica dentro de uma tela (U6-7).

pub mod animation;
pub mod beat;
pub mod bpm;
pub mod cache;
pub mod card;
pub mod charts;
pub mod choice;
pub mod chrome;
pub mod controls;
pub mod guide;
pub mod header;
pub mod hover;
pub mod icons;
pub mod layout;
pub mod rows;
pub mod stat_card;
pub mod style;
pub mod table;
pub mod tempo_scale;
pub mod tiles;

pub use bpm::{BpmNudges, BpmReadout, BpmStep, MarkingCaption};
pub use cache::Keyed;
pub use card::{Card, beside_title, card, card_title, card_title_hinted, section_title};
pub use choice::{Chip, ChipGrid, Segment, Segmented};
pub use controls::{
    Button, FocusPair, Slider, Stepper, StepperLabels, TARGET, TextField, caption, caption_hinted,
    caption_sized, hint, switch, switch_row,
};
/// Plural das contagens: a regra única é a do domain (U7-12).
pub use domain::Noun;
pub use guide::Guide;
pub use header::{HeaderBar, screen_header, title_lines};
pub use layout::{Side, card_grid, columns, fixed_columns};
pub use stat_card::StatCard;
pub use style::Tone;
pub use tiles::{
    InfoPill, PillTexts, PlayState, StatusPill, SubdivisionChip, TileButton, field_box,
    hint_reserved, pill_width, play_button, state_badge, toggle_pill, value_boxes, value_row,
    volume_row,
};
#[cfg(test)]
pub use tiles::{PILL_MIN_W, PILL_W};
