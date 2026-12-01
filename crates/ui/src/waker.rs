//! `Waker` que acorda a UI; o `egui::Context` só existe depois que a janela é criada.

use std::sync::{Arc, OnceLock};

use application::ports::Waker;

#[derive(Clone, Default)]
pub struct LateWaker {
    ctx: Arc<OnceLock<egui::Context>>,
}

impl LateWaker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Preenchido dentro do `AppCreator`.
    pub fn set(&self, ctx: egui::Context) {
        let _ = self.ctx.set(ctx);
    }
}

impl Waker for LateWaker {
    fn wake(&self) {
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
    }
}
