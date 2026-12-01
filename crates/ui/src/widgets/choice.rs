//! Opções exclusivas: chip (solto, quebra em linhas) e controle segmentado (uma faixa só).

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, CornerRadius, Galley, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo};
use egui::{pos2, vec2};

use crate::theme::{Palette, bold};
use crate::widgets::controls::TARGET;
use crate::widgets::hover::hover_hint;
use crate::widgets::style::{self, ControlState, Look, Tone};

/// Folga horizontal do texto de um chip.
const CHIP_PADDING: f32 = 22.0;
/// Tamanho do texto dos chips e segmentos.
const TEXT_SIZE: f32 = 13.0;

/// Texto de uma linha, cortado com “…” em `max_width` (pintado na cor que o estado pedir).
fn line_galley(ui: &Ui, text: &str, max_width: f32) -> Arc<Galley> {
    let mut job =
        LayoutJob::simple_singleline(text.to_owned(), bold(TEXT_SIZE), Color32::PLACEHOLDER);
    job.wrap = TextWrapping::truncate_at_width(max_width.max(1.0));
    ui.painter().layout_job(job)
}

/// Chip selecionável (builder). Nome longo é cortado com “…” na largura máxima; o nome
/// completo fica na dica e no rótulo acessível. Um rótulo curto sem contexto (“1”, “2”)
/// ganha um nome acessível próprio ([`Self::accessible`]), lido também na dica. Num `Ui`
/// desabilitado, a dica de bloqueio ([`Self::disabled_hint`]) diz por quê (U9-3).
pub struct Chip<'a> {
    label: &'a str,
    accessible: Option<&'a str>,
    disabled_hint: Option<&'a str>,
    selected: bool,
    min_width: f32,
    max_width: f32,
}

impl<'a> Chip<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            accessible: None,
            disabled_hint: None,
            selected: false,
            min_width: 0.0,
            max_width: f32::INFINITY,
        }
    }

    /// Nome lido pelo leitor de tela (e dica) no lugar do rótulo visível.
    pub fn accessible(mut self, name: &'a str) -> Self {
        self.accessible = Some(name);
        self
    }

    /// Dica (e descrição no AccessKit) enquanto o `Ui` está desabilitado: por que o chip
    /// está bloqueado, como em [`crate::widgets::Button::disabled_hint`].
    pub fn disabled_hint(mut self, hint: &'a str) -> Self {
        self.disabled_hint = Some(hint);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = width;
        self
    }

    /// Largura do chip e se o texto precisa ser cortado.
    fn width_for(&self, text_width: f32) -> (f32, bool) {
        let natural = text_width + CHIP_PADDING;
        let max = self.max_width.max(TARGET);
        let width = natural.max(self.min_width).max(TARGET).min(max);
        (width, natural > width + 0.5)
    }

    /// Respeita `ui.is_enabled()`.
    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let enabled = ui.is_enabled();
        let full = line_galley(ui, self.label, f32::INFINITY);
        let (width, truncated) = self.width_for(full.size().x);
        let text = if truncated {
            line_galley(ui, self.label, width - CHIP_PADDING)
        } else {
            full
        };
        let (rect, response) =
            ui.allocate_exact_size(vec2(width, TARGET), style::sense(enabled, Sense::click()));
        let label = self.accessible.unwrap_or(self.label);
        response
            .widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, self.selected, label));
        if ui.is_rect_visible(rect) {
            let state = ControlState::of(&response, enabled, self.selected);
            let look = Look::of(p, Tone::Choice, state);
            let painter = ui.painter();
            look.paint_box(painter, rect, 8);
            painter.galley(rect.center() - text.size() / 2.0, text, look.text);
            if state.focused {
                style::focus_ring(painter, p, rect, 8);
            }
        }
        match self.disabled_hint.filter(|_| !enabled) {
            Some(why) => hover_hint(response, label, why),
            None if truncated || self.accessible.is_some() => hover_hint(response, label, label),
            None => response,
        }
    }
}

/// Grade de chips de mesma largura: [`ChipGrid::COLUMNS`] colunas que dividem a largura
/// disponível e linhas completas (a última só fica incompleta se faltarem opções).
///
/// Os rótulos são emprestados (`&str`, `String` ou outro `AsRef<str>`): a tela guarda a
/// lista pronta (estática ou em cache) em vez de montá-la a cada quadro.
pub struct ChipGrid<'a, S: AsRef<str>> {
    labels: &'a [S],
    selected: Option<usize>,
}

impl<'a, S: AsRef<str>> ChipGrid<'a, S> {
    /// Espaço entre os chips, nas duas direções.
    pub const GAP: f32 = 6.0;
    pub const COLUMNS: usize = 4;

    pub fn new(labels: &'a [S], selected: Option<usize>) -> Self {
        Self { labels, selected }
    }

    /// Largura de cada chip para ocupar `available`.
    fn chip_width(available: f32) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let n = Self::COLUMNS as f32;
        ((available - (n - 1.0) * Self::GAP) / n).max(TARGET)
    }

    /// Desenha e devolve o índice clicado.
    pub fn show(self, ui: &mut Ui, p: &Palette) -> Option<usize> {
        let width = Self::chip_width(ui.available_width());
        let mut clicked = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = Self::GAP;
            for (row, labels) in self.labels.chunks(Self::COLUMNS).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = Self::GAP;
                    for (col, label) in labels.iter().enumerate() {
                        let i = row * Self::COLUMNS + col;
                        if Chip::new(label.as_ref())
                            .selected(self.selected == Some(i))
                            .min_width(width)
                            .max_width(width)
                            .show(ui, p)
                            .clicked()
                        {
                            clicked = Some(i);
                        }
                    }
                });
            }
        });
        clicked
    }
}

/// Uma opção do controle segmentado: texto curto e nome completo (leitor de tela e dica).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    pub label: &'a str,
    pub accessible: &'a str,
}

impl<'a> Segment<'a> {
    pub const fn new(label: &'a str, accessible: &'a str) -> Self {
        Self { label, accessible }
    }
}

/// Controle segmentado: opções exclusivas lado a lado numa faixa de uma linha, com a
/// largura dividida por igual (nunca quebra).
///
/// A dica de cada segmento (tooltip) é, nesta ordem: a de desabilitado (num `Ui`
/// desabilitado), a dica do controle ([`Self::hint`], também a descrição no AccessKit) ou
/// o nome completo quando o texto é curto (só tooltip: o nome já é lido).
pub struct Segmented<'a> {
    segments: &'a [Segment<'a>],
    selected: Option<usize>,
    hint: Option<&'a str>,
    disabled_hint: Option<&'a str>,
}

impl<'a> Segmented<'a> {
    /// Largura mínima de cada segmento (alvo ≥ 32 px).
    pub const MIN_SEGMENT: f32 = 36.0;
    /// Recuo do realce dentro do segmento, de cada lado.
    const INSET: f32 = 3.0;
    /// Folga do texto dentro do realce, somando os dois lados.
    const TEXT_PADDING: f32 = 4.0;

    pub fn new(segments: &'a [Segment<'a>], selected: Option<usize>) -> Self {
        Self {
            segments,
            selected,
            hint: None,
            disabled_hint: None,
        }
    }

    /// Dica de todos os segmentos (tooltip e descrição no AccessKit).
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// Dica mostrada no lugar da normal quando o `Ui` está desabilitado (por que está
    /// bloqueado), como em [`crate::widgets::Button::disabled_hint`].
    pub fn disabled_hint(mut self, hint: &'a str) -> Self {
        self.disabled_hint = Some(hint);
        self
    }

    /// Largura disponível para o texto num segmento de largura `segment` (o texto mais
    /// largo que isso é cortado com “…”).
    pub fn text_room(segment: f32) -> f32 {
        segment - 2.0 * Self::INSET - Self::TEXT_PADDING
    }

    /// Dica de um segmento no estado dado (ver o tipo).
    fn segment_hint(&self, segment: &Segment<'a>, enabled: bool) -> Option<&'a str> {
        let disabled = self.disabled_hint.filter(|_| !enabled);
        let full_name = (segment.label != segment.accessible).then_some(segment.accessible);
        disabled.or(self.hint).or(full_name)
    }

    /// Ocupa a largura disponível (nunca menos que o mínimo dos segmentos).
    fn total_width(&self, available: f32) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let min = Self::MIN_SEGMENT * self.segments.len() as f32;
        available.max(min)
    }

    /// Desenha e devolve o índice clicado (respeita `ui.is_enabled()`).
    pub fn show(self, ui: &mut Ui, p: &Palette) -> Option<usize> {
        let enabled = ui.is_enabled();
        let width = self.total_width(ui.available_width());
        let (rect, response) = ui.allocate_exact_size(vec2(width, TARGET), Sense::hover());
        let alpha = if enabled { 1.0 } else { style::DISABLED_ALPHA };
        ui.painter().rect(
            rect,
            CornerRadius::same(9),
            p.field.gamma_multiply(alpha),
            Stroke::new(1.0, p.control_border.gamma_multiply(alpha)),
            egui::StrokeKind::Inside,
        );
        #[allow(clippy::cast_precision_loss)]
        let seg_w = width / self.segments.len().max(1) as f32;
        let mut clicked = None;
        for (i, segment) in self.segments.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let left = rect.left() + seg_w * i as f32;
            let seg = Rect::from_min_size(pos2(left, rect.top()), vec2(seg_w, rect.height()));
            let selected = self.selected == Some(i);
            let r = ui.interact(
                seg,
                response.id.with(i),
                style::sense(enabled, Sense::click()),
            );
            r.widget_info(|| {
                WidgetInfo::selected(Role::RadioButton, enabled, selected, segment.accessible)
            });
            if r.clicked() {
                clicked = Some(i);
            }
            self.paint_segment(
                ui,
                p,
                seg,
                segment,
                ControlState::of(&r, enabled, selected),
                i,
            );
            if let Some(hint) = self.segment_hint(segment, enabled) {
                let _ = hover_hint(r, segment.accessible, hint);
            }
        }
        clicked
    }

    fn paint_segment(
        &self,
        ui: &Ui,
        p: &Palette,
        seg: Rect,
        segment: &Segment<'_>,
        state: ControlState,
        index: usize,
    ) {
        let painter = ui.painter();
        let inner = seg.shrink(Self::INSET);
        let text_color = if state.selected {
            let look = Look::of(p, Tone::Choice, state);
            look.paint_box(painter, inner, 7);
            look.text
        } else {
            if state.hovered {
                painter.rect_filled(inner, CornerRadius::same(7), p.field_hover);
            }
            let next_selected = self.selected == Some(index + 1);
            if index + 1 < self.segments.len() && !next_selected {
                painter.vline(
                    seg.right(),
                    seg.y_range().shrink(9.0),
                    Stroke::new(1.0, p.border),
                );
            }
            p.text.gamma_multiply(state.alpha())
        };
        let text = line_galley(ui, segment.label, Self::text_room(seg.width()));
        painter.galley(inner.center() - text.size() / 2.0, text, text_color);
        if state.focused {
            style::focus_ring(painter, p, inner, 7);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{UiHarness, nodes};

    #[test]
    fn long_chip_is_cut_and_keeps_the_full_name_for_screen_readers() {
        let name = "Escalas maiores em semicolcheias com acentos deslocados";
        let mut h = UiHarness::new(800.0, 200.0);
        let mut width = 0.0;
        let out = h.frame_output(|ui, p| {
            width = Chip::new(name).max_width(160.0).show(ui, p).rect.width();
        });
        assert!(width <= 160.5, "largura máxima respeitada: {width}");
        let node = nodes(&out)
            .into_iter()
            .find(|n| n.role == egui::accesskit::Role::RadioButton)
            .expect("chip");
        assert_eq!(node.label.as_deref(), Some(name), "nome completo acessível");
        let (w, truncated) = Chip::new("Curto").max_width(160.0).width_for(30.0);
        assert!(!truncated && w < 160.0);
    }

    /// Quatro colunas de mesma largura ocupando a largura toda, em linhas completas.
    #[test]
    fn chip_grid_fills_the_width_in_full_rows() {
        let labels = ["1:3", "2:3", "3:3", "4:3", "5:3", "6:3", "7:3", "8:3"];
        let mut h = UiHarness::new(344.0, 200.0);
        let mut available = 0.0;
        let out = h.frame_output(|ui, p| {
            available = ui.available_width();
            ChipGrid::new(&labels, Some(1)).show(ui, p);
        });
        let rects: Vec<Rect> = nodes(&out)
            .into_iter()
            .filter(|n| n.role == egui::accesskit::Role::RadioButton)
            .map(|n| n.rect)
            .collect();
        assert_eq!(rects.len(), 8);
        let w = rects[0].width();
        assert!(
            rects.iter().all(|r| (r.width() - w).abs() < 0.5),
            "{rects:?}"
        );
        let top = rects.iter().map(|r| r.top()).fold(f32::INFINITY, f32::min);
        let first_row: Vec<&Rect> = rects
            .iter()
            .filter(|r| (r.top() - top).abs() < 0.5)
            .collect();
        assert_eq!(first_row.len(), 4, "linhas completas: {rects:?}");
        let left = first_row
            .iter()
            .map(|r| r.left())
            .fold(f32::INFINITY, f32::min);
        let right = first_row.iter().map(|r| r.right()).fold(0.0, f32::max);
        let span = right - left;
        assert!(
            (span - available).abs() < 1.0,
            "ocupa a largura: {span} de {available}"
        );
    }

    /// Bloqueado, o chip diz por quê na descrição; habilitado, não (U9-3).
    #[test]
    fn disabled_chip_says_why() {
        for enabled in [true, false] {
            let mut h = UiHarness::new(300.0, 200.0);
            let out = h.frame_output(|ui, p| {
                ui.add_enabled_ui(enabled, |ui| {
                    Chip::new("B")
                        .accessible("Camada B")
                        .disabled_hint("Bloqueado")
                        .show(ui, p);
                });
            });
            let expected = (!enabled).then_some("Bloqueado");
            assert_eq!(
                crate::testkit::description_of(&out, "Camada B").as_deref(),
                expected
            );
        }
    }

    #[test]
    fn segmented_stays_on_one_row_and_reports_the_click() {
        const SEGMENTS: [Segment<'static>; 3] = [
            Segment::new("Tudo", "Tudo mudo"),
            Segment::new("Subdivisões", "Só subdivisões"),
            Segment::new("Só o 1", "Só o tempo 1"),
        ];
        let mut h = UiHarness::new(300.0, 200.0);
        let out = h.frame_output(|ui, p| {
            Segmented::new(&SEGMENTS, Some(0)).show(ui, p);
        });
        let rects: Vec<Rect> = nodes(&out)
            .into_iter()
            .filter(|n| n.role == egui::accesskit::Role::RadioButton)
            .map(|n| n.rect)
            .collect();
        assert_eq!(rects.len(), 3);
        assert!(
            rects.iter().all(|r| (r.top() - rects[0].top()).abs() < 0.5),
            "uma linha"
        );
        let target = rects[2].center();
        h.click_events(target, true);
        h.frame(|ui, p| Segmented::new(&SEGMENTS, Some(0)).show(ui, p));
        h.click_events(target, false);
        let clicked = h.frame(|ui, p| Segmented::new(&SEGMENTS, Some(0)).show(ui, p));
        assert_eq!(clicked, Some(2));
    }

    /// O nome completo fica só no tooltip (é o nome lido); a dica do controle vira a
    /// descrição; desabilitado, a dica de bloqueio no lugar dela (X5-1, U5-6).
    #[test]
    fn segment_hints_follow_the_state() {
        const SEGMENTS: [Segment<'static>; 2] = [
            Segment::new("♪", "Pulso ♪ (colcheia)"),
            Segment::new("♩.", "Pulso ♩. (semínima pontuada)"),
        ];
        for (enabled, hint, expected) in [
            (true, None, None),
            (true, Some("Dica"), Some("Dica")),
            (false, Some("Dica"), Some("Bloqueado")),
        ] {
            let mut h = UiHarness::new(300.0, 200.0);
            let out = h.frame_output(|ui, p| {
                ui.add_enabled_ui(enabled, |ui| {
                    let mut seg = Segmented::new(&SEGMENTS, Some(0)).disabled_hint("Bloqueado");
                    if let Some(hint) = hint {
                        seg = seg.hint(hint);
                    }
                    seg.show(ui, p);
                });
            });
            assert_eq!(
                crate::testkit::description_of(&out, "Pulso ♪ (colcheia)").as_deref(),
                expected,
                "{enabled} {hint:?}"
            );
            assert_eq!(
                crate::testkit::is_disabled(&out, "Pulso ♪ (colcheia)"),
                Some(!enabled)
            );
        }
    }
}
