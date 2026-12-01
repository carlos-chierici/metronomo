//! Estado visual único dos controles: realce, seleção, foco e desabilitado.
//!
//! Todo widget clicável (botão, chip, interruptor, ladrilho, pílula, linha de lista)
//! lê o seu estado com [`ControlState`] e pinta com [`Look`] e [`focus_ring`], então
//! as regras de cor e de opacidade moram num lugar só.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui};

use crate::theme::Palette;

/// Opacidade de um controle desabilitado.
pub const DISABLED_ALPHA: f32 = 0.45;

/// Espessura do anel de foco.
const FOCUS_WIDTH: f32 = 2.0;

/// Papel do controle (define as cores de repouso).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Controle comum: campo com borda de controle.
    Normal,
    /// Ação principal (preenchimento de acento).
    Primary,
    /// Ação destrutiva.
    Danger,
    /// Sem fundo nem borda até o realce.
    Ghost,
    /// Só o contorno (sem preenchimento até o realce): botões de passo redondos, que não
    /// podem parecer chips.
    Outline,
    /// Opção exclusiva (chip): selecionada vira acento.
    Choice,
    /// Liga/desliga (posição da subdivisão): ligada vira azul do tempo normal.
    Toggle,
}

/// O que o usuário está fazendo com o controle neste quadro.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    pub hovered: bool,
    pub focused: bool,
    pub enabled: bool,
    pub selected: bool,
}

impl ControlState {
    /// Lê o estado da resposta (`enabled` já combina o widget e o `Ui`).
    pub fn of(response: &Response, enabled: bool, selected: bool) -> Self {
        Self {
            hovered: enabled && response.hovered(),
            focused: enabled && response.has_focus(),
            enabled,
            selected,
        }
    }

    /// Opacidade a aplicar às cores.
    pub fn alpha(self) -> f32 {
        if self.enabled { 1.0 } else { DISABLED_ALPHA }
    }
}

/// O widget está habilitado (o próprio pedido e o `Ui` em que está)?
pub fn is_enabled(ui: &Ui, own: bool) -> bool {
    own && ui.is_enabled()
}

/// Sentido de um controle: clicável só quando habilitado.
pub fn sense(enabled: bool, active: Sense) -> Sense {
    if enabled { active } else { Sense::hover() }
}

/// Cores de um controle num estado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub fill: Color32,
    pub stroke: Color32,
    pub text: Color32,
}

impl Look {
    pub fn of(p: &Palette, tone: Tone, state: ControlState) -> Self {
        let rest = Self::rest(p, tone, state.selected);
        let hovered = Self {
            fill: Self::hover_fill(p, tone, state.selected, rest.fill),
            ..rest
        };
        let look = if state.hovered && state.enabled {
            hovered
        } else {
            rest
        };
        look.faded(state.alpha())
    }

    fn rest(p: &Palette, tone: Tone, selected: bool) -> Self {
        match (tone, selected) {
            (Tone::Primary, _) | (Tone::Choice, true) => Self {
                fill: p.accent_fill,
                stroke: p.accent_border,
                text: p.on_accent,
            },
            (Tone::Toggle, true) => Self {
                fill: p.normal,
                stroke: p.normal,
                text: p.on_normal,
            },
            (Tone::Toggle, false) => Self {
                fill: p.field,
                stroke: p.normal,
                text: p.text2,
            },
            (Tone::Danger, _) => Self {
                fill: p.field,
                stroke: p.danger_border,
                text: p.danger_text,
            },
            (Tone::Ghost, _) => Self {
                fill: Color32::TRANSPARENT,
                stroke: Color32::TRANSPARENT,
                text: p.text,
            },
            (Tone::Outline, _) => Self {
                fill: Color32::TRANSPARENT,
                stroke: p.control_border,
                text: p.text,
            },
            (Tone::Normal, _) | (Tone::Choice, false) => Self {
                fill: p.field,
                stroke: p.control_border,
                text: p.text,
            },
        }
    }

    /// Campo de texto: realce no hover e no foco; com foco, a borda fica na cor do foco.
    pub fn field(p: &Palette, state: ControlState) -> Self {
        let lit = state.enabled && (state.hovered || state.focused);
        Self {
            fill: if lit { p.field_hover } else { p.field },
            stroke: if state.focused && state.enabled {
                p.normal
            } else {
                p.control_border
            },
            text: p.text,
        }
        .faded(state.alpha())
    }

    fn hover_fill(p: &Palette, tone: Tone, selected: bool, rest: Color32) -> Color32 {
        match (tone, selected) {
            (Tone::Primary, _) | (Tone::Choice | Tone::Toggle, true) => rest.gamma_multiply(0.92),
            _ => p.field_hover,
        }
    }

    fn faded(self, alpha: f32) -> Self {
        if alpha >= 1.0 {
            return self;
        }
        Self {
            fill: self.fill.gamma_multiply(alpha),
            stroke: self.stroke.gamma_multiply(alpha),
            text: self.text.gamma_multiply(alpha),
        }
    }

    /// Fundo e borda de um controle retangular.
    pub fn paint_box(self, painter: &Painter, rect: Rect, radius: u8) {
        painter.rect(
            rect,
            CornerRadius::same(radius),
            self.fill,
            Stroke::new(1.0, self.stroke),
            StrokeKind::Inside,
        );
    }

    /// Fundo e borda de um controle redondo inscrito em `rect`.
    pub fn paint_circle(self, painter: &Painter, rect: Rect) {
        let radius = rect.width().min(rect.height()) / 2.0;
        painter.circle(
            rect.center(),
            radius - 0.5,
            self.fill,
            Stroke::new(1.0, self.stroke),
        );
    }
}

/// Anel de foco por fora de um controle retangular.
pub fn focus_ring(painter: &Painter, p: &Palette, rect: Rect, radius: u8) {
    painter.rect_stroke(
        rect.expand(2.0),
        CornerRadius::same(radius.saturating_add(2)),
        Stroke::new(FOCUS_WIDTH, p.normal),
        StrokeKind::Outside,
    );
}

/// Anel de foco por fora de um controle redondo.
pub fn focus_circle(painter: &Painter, p: &Palette, center: Pos2, radius: f32) {
    painter.circle_stroke(center, radius + 3.0, Stroke::new(FOCUS_WIDTH, p.normal));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(hovered: bool, enabled: bool, selected: bool) -> ControlState {
        ControlState {
            hovered,
            focused: false,
            enabled,
            selected,
        }
    }

    #[test]
    fn selected_choice_uses_accent_and_hover_only_darkens() {
        let p = Palette::DARK;
        let rest = Look::of(&p, Tone::Choice, state(false, true, true));
        assert_eq!(rest.fill, p.accent_fill);
        assert_eq!(rest.text, p.on_accent);
        let hover = Look::of(&p, Tone::Choice, state(true, true, true));
        assert_eq!(hover.text, p.on_accent);
        assert_ne!(hover.fill, rest.fill);
    }

    #[test]
    fn field_lights_up_on_hover_and_focus() {
        let p = Palette::DARK;
        let rest = Look::field(&p, state(false, true, false));
        assert_eq!((rest.fill, rest.stroke), (p.field, p.control_border));
        let hover = Look::field(&p, state(true, true, false));
        assert_eq!(
            (hover.fill, hover.stroke),
            (p.field_hover, p.control_border)
        );
        let focused = Look::field(
            &p,
            ControlState {
                focused: true,
                ..state(false, true, false)
            },
        );
        assert_eq!((focused.fill, focused.stroke), (p.field_hover, p.normal));
    }

    #[test]
    fn outline_has_no_fill_until_hovered() {
        let p = Palette::LIGHT;
        let rest = Look::of(&p, Tone::Outline, state(false, true, false));
        assert_eq!(rest.fill, Color32::TRANSPARENT);
        assert_eq!(rest.stroke, p.control_border);
        let hover = Look::of(&p, Tone::Outline, state(true, true, false));
        assert_eq!(hover.fill, p.field_hover);
    }

    #[test]
    fn disabled_fades_every_color() {
        let p = Palette::LIGHT;
        let on = Look::of(&p, Tone::Normal, state(false, true, false));
        let off = Look::of(&p, Tone::Normal, state(true, false, false));
        assert_eq!(
            off.fill,
            on.fill.gamma_multiply(DISABLED_ALPHA),
            "sem realce"
        );
        assert_eq!(off.text, on.text.gamma_multiply(DISABLED_ALPHA));
    }
}
