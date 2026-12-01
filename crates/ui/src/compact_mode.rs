//! Modo compacto: troca de tamanho, mínimo e botões da janela (máquina de estados, §4.11).
//!
//! O nível da janela (sempre no topo) é decidido pela [`crate::window_level`].

use egui::{Pos2, Vec2, ViewportCommand, vec2};

use crate::{MIN_WINDOW_SIZE, WINDOW_SIZE};

/// Tamanho interno do modo compacto (RF-27).
pub const COMPACT_SIZE: Vec2 = vec2(420.0, 260.0);

/// Quadros que a entrada espera a janela sair do maximizado.
const MAX_WAIT_FRAMES: u8 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Normal,
    /// Esperando a janela sair do estado maximizado.
    Unmaximizing {
        frames: u8,
    },
    Compact,
}

#[derive(Clone, Debug, Default)]
pub struct CompactMode {
    phase: Phase,
    was_maximized: bool,
    saved_size: Option<Vec2>,
    saved_pos: Option<Pos2>,
    pinned: bool,
}

impl CompactMode {
    pub fn is_compact(&self) -> bool {
        self.phase == Phase::Compact
    }

    /// No compacto, o pino decide se fica sempre no topo.
    pub fn pinned(&self) -> bool {
        self.pinned
    }

    pub fn toggle_pin(&mut self) {
        self.pinned = !self.pinned;
    }

    pub fn toggle(&mut self, ctx: &egui::Context) {
        match self.phase {
            Phase::Normal => self.enter(ctx),
            Phase::Compact => self.leave(ctx),
            Phase::Unmaximizing { .. } => {}
        }
    }

    pub fn enter(&mut self, ctx: &egui::Context) {
        if self.phase != Phase::Normal {
            return;
        }
        self.was_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if self.was_maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
            self.phase = Phase::Unmaximizing { frames: 0 };
            ctx.request_repaint();
        } else {
            self.apply_compact(ctx);
        }
    }

    /// Chamado a cada quadro: conclui a entrada depois de desmaximizar.
    pub fn step(&mut self, ctx: &egui::Context) {
        if let Phase::Unmaximizing { frames } = self.phase {
            let restored = ctx.input(|i| i.viewport().maximized) == Some(false);
            if restored || frames >= MAX_WAIT_FRAMES {
                self.apply_compact(ctx);
            } else {
                self.phase = Phase::Unmaximizing { frames: frames + 1 };
                ctx.request_repaint();
            }
        }
    }

    fn apply_compact(&mut self, ctx: &egui::Context) {
        // Geometria normal (já fora do maximizado).
        let (inner, outer) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect));
        self.saved_size = inner.map(|r| r.size());
        self.saved_pos = outer.map(|r| r.min);
        ctx.send_viewport_cmd(ViewportCommand::EnableButtons {
            close: true,
            minimized: true,
            maximize: false,
        });
        ctx.send_viewport_cmd(ViewportCommand::Resizable(false));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(COMPACT_SIZE));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(COMPACT_SIZE));
        self.pinned = true;
        self.phase = Phase::Compact;
        ctx.request_repaint();
    }

    pub fn leave(&mut self, ctx: &egui::Context) {
        if self.phase != Phase::Compact {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::EnableButtons {
            close: true,
            minimized: true,
            maximize: true,
        });
        ctx.send_viewport_cmd(ViewportCommand::Resizable(true));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(
            self.saved_size.unwrap_or(WINDOW_SIZE).max(MIN_WINDOW_SIZE),
        ));
        if let Some(pos) = self.saved_pos {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        }
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_WINDOW_SIZE));
        if self.was_maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        self.phase = Phase::Normal;
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2};

    use super::*;
    use crate::testkit::ViewportHarness;

    fn normal_rect() -> Rect {
        Rect::from_min_size(pos2(100.0, 80.0), vec2(1000.0, 700.0))
    }

    #[test]
    fn enters_directly_when_not_maximized() {
        let mut h = ViewportHarness::new();
        let mut mode = CompactMode::default();
        h.set_window(Some(false), normal_rect());
        let cmds = h.frame(|ctx| mode.enter(ctx));
        assert!(mode.is_compact() && mode.pinned());
        assert!(cmds.contains(&ViewportCommand::InnerSize(COMPACT_SIZE)));
        assert!(cmds.contains(&ViewportCommand::MinInnerSize(COMPACT_SIZE)));
        assert!(cmds.contains(&ViewportCommand::Resizable(false)));
        assert!(cmds.contains(&ViewportCommand::EnableButtons {
            close: true,
            minimized: true,
            maximize: false,
        }));
        assert!(!cmds.contains(&ViewportCommand::Maximized(false)));
    }

    #[test]
    fn unmaximizes_first_and_saves_the_normal_geometry() {
        let mut h = ViewportHarness::new();
        let mut mode = CompactMode::default();
        h.set_window(
            Some(true),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1040.0)),
        );
        let cmds = h.frame(|ctx| mode.enter(ctx));
        assert_eq!(cmds, vec![ViewportCommand::Maximized(false)]);
        assert!(!mode.is_compact(), "espera a janela desmaximizar");
        // O sistema restaurou a janela: só então guarda a geometria normal.
        h.set_window(Some(false), normal_rect());
        let cmds = h.frame(|ctx| mode.step(ctx));
        assert!(mode.is_compact());
        assert!(cmds.contains(&ViewportCommand::InnerSize(COMPACT_SIZE)));
        // Ao sair: tamanho e posição normais e de volta ao maximizado.
        h.set_window(
            Some(false),
            Rect::from_min_size(pos2(100.0, 80.0), COMPACT_SIZE),
        );
        let cmds = h.frame(|ctx| mode.leave(ctx));
        assert!(cmds.contains(&ViewportCommand::InnerSize(vec2(1000.0, 700.0))));
        assert!(cmds.contains(&ViewportCommand::OuterPosition(pos2(100.0, 80.0))));
        assert!(cmds.contains(&ViewportCommand::MinInnerSize(MIN_WINDOW_SIZE)));
        assert!(cmds.contains(&ViewportCommand::Resizable(true)));
        assert_eq!(cmds.last(), Some(&ViewportCommand::Maximized(true)));
        assert!(!mode.is_compact());
    }

    #[test]
    fn gives_up_waiting_after_ten_frames() {
        let mut h = ViewportHarness::new();
        let mut mode = CompactMode::default();
        h.set_window(Some(true), normal_rect());
        h.frame(|ctx| mode.enter(ctx));
        for frame in 0..MAX_WAIT_FRAMES {
            let cmds = h.frame(|ctx| mode.step(ctx));
            assert!(cmds.is_empty(), "quadro {frame}: ainda esperando");
            assert!(!mode.is_compact());
        }
        let cmds = h.frame(|ctx| mode.step(ctx));
        assert!(mode.is_compact(), "desiste depois de 10 quadros");
        assert!(cmds.contains(&ViewportCommand::InnerSize(COMPACT_SIZE)));
    }

    #[test]
    fn leaving_without_saved_size_uses_the_default_window() {
        let mut h = ViewportHarness::new();
        let mut mode = CompactMode::default();
        h.clear_window();
        h.frame(|ctx| mode.enter(ctx));
        let cmds = h.frame(|ctx| mode.leave(ctx));
        assert!(cmds.contains(&ViewportCommand::InnerSize(WINDOW_SIZE)));
        assert!(
            !cmds
                .iter()
                .any(|c| matches!(c, ViewportCommand::OuterPosition(_)))
        );
    }
}
