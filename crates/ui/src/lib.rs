//! Interface egui do metrônomo: tema, widgets desenhados e as 7 telas.
//!
//! Depende só de `application` (fachada `AppController` e `AppView`) e de `domain`;
//! nunca da infraestrutura. Os módulos são privados: a crate `app` usa só o que é
//! reexportado aqui.

mod app;
mod compact_mode;
mod context;
mod drafts;
mod fonts;
mod present_settle;
mod router;
mod screens;
mod shell;
mod shortcuts;
mod theme;
mod waker;
mod widgets;
mod window_icon;
mod window_level;

#[cfg(test)]
mod testkit;

pub use app::{ClosingSignal, MetronomeApp};
pub use fonts::FontBytes;
pub use waker::LateWaker;
pub use window_icon::window_icon;

/// Tamanho interno inicial da janela (§4.11).
pub const WINDOW_SIZE: egui::Vec2 = egui::vec2(1280.0, 860.0);

/// Tamanho interno mínimo da janela normal (§4.11).
pub const MIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(900.0, 640.0);
