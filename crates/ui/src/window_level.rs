//! Nível da janela: diálogo nativo aberto > pino do modo compacto > “Sempre no topo”.

use egui::{ViewportCommand, WindowLevel};

/// Política do nível da janela; envia o comando só quando o nível muda.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowLevelPolicy {
    applied: Option<WindowLevel>,
}

impl WindowLevelPolicy {
    /// Decide o nível. `compact_pin` é `Some(pino)` no modo compacto.
    ///
    /// Com um diálogo aberto a janela sai do topo (para o diálogo não ficar atrás dela).
    pub fn decide(
        dialog_busy: bool,
        compact_pin: Option<bool>,
        always_on_top: bool,
    ) -> WindowLevel {
        let on_top = !dialog_busy && compact_pin.unwrap_or(always_on_top);
        if on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        }
    }

    pub fn apply(&mut self, ctx: &egui::Context, level: WindowLevel) {
        if self.applied != Some(level) {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
            self.applied = Some(level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::ViewportHarness;

    #[test]
    fn dialog_beats_pin_beats_setting() {
        use WindowLevel::{AlwaysOnTop, Normal};
        let decide = WindowLevelPolicy::decide;
        assert_eq!(
            decide(true, Some(true), true),
            Normal,
            "diálogo vence o pino"
        );
        assert_eq!(
            decide(true, None, true),
            Normal,
            "diálogo vence a configuração"
        );
        assert_eq!(
            decide(false, Some(true), false),
            AlwaysOnTop,
            "pino vence a configuração"
        );
        assert_eq!(
            decide(false, Some(false), true),
            Normal,
            "pino solto vence a configuração"
        );
        assert_eq!(decide(false, None, true), AlwaysOnTop);
        assert_eq!(decide(false, None, false), Normal);
    }

    #[test]
    fn sends_the_command_only_on_change() {
        let mut h = ViewportHarness::new();
        let mut policy = WindowLevelPolicy::default();
        let first = h.frame(|ctx| policy.apply(ctx, WindowLevel::AlwaysOnTop));
        assert_eq!(
            first,
            vec![ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop)]
        );
        let same = h.frame(|ctx| policy.apply(ctx, WindowLevel::AlwaysOnTop));
        assert!(same.is_empty());
        let back = h.frame(|ctx| policy.apply(ctx, WindowLevel::Normal));
        assert_eq!(
            back,
            vec![ViewportCommand::WindowLevel(WindowLevel::Normal)]
        );
    }
}
