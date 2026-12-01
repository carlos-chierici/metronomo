//! Card do app (fundo, borda, cantos) e os títulos usados dentro dele.

use egui::{Align, CornerRadius, Frame, Layout, Margin, Rect, RichText, Stroke, Ui, UiBuilder};

use crate::theme::{Palette, bold};

/// Margens internas de um card.
const MARGIN: Margin = Margin::symmetric(18, 12);

/// Moldura horizontal de um card (margens e borda dos dois lados).
pub const CARD_CHROME_X: f32 = 2.0 * 18.0 + 2.0;

/// Card (builder): título opcional, borda de acento quando “ligado” e altura mínima do
/// conteúdo (para cards lado a lado ficarem da mesma altura).
#[derive(Clone, Copy, Debug, Default)]
pub struct Card<'a> {
    title: Option<&'a str>,
    active: bool,
    fill_height: f32,
}

/// O que o card devolveu e a altura natural do conteúdo (antes da altura mínima).
pub struct CardResponse<R> {
    pub inner: R,
    pub natural_height: f32,
}

impl<'a> Card<'a> {
    pub const RADIUS: u8 = 16;

    pub fn new() -> Self {
        Self::default()
    }

    /// Título de seção no topo, já em caixa alta ([`section_title`]).
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Borda de acento: a rotina do card está ligada.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Altura mínima do conteúdo (a maior da linha, medida no quadro anterior).
    pub fn fill_height(mut self, height: f32) -> Self {
        self.fill_height = height;
        self
    }

    pub fn show<R>(
        self,
        ui: &mut Ui,
        p: &Palette,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> CardResponse<R> {
        let edge = if self.active {
            p.accent_border
        } else {
            p.border
        };
        Frame::new()
            .fill(p.card)
            .stroke(Stroke::new(1.0, edge))
            .corner_radius(CornerRadius::same(Self::RADIUS))
            .inner_margin(MARGIN)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(t) = self.title {
                    section_title(ui, p, t);
                    ui.add_space(2.0);
                }
                let inner = add(ui);
                let content = ui.min_rect();
                let natural_height = content.height();
                // A partir do topo (o `set_min_height` contaria a partir do cursor).
                ui.expand_to_include_y(content.top() + self.fill_height);
                CardResponse {
                    inner,
                    natural_height,
                }
            })
            .inner
    }
}

/// Card com título opcional (já em caixa alta).
pub fn card<R>(ui: &mut Ui, p: &Palette, title: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let card = match title {
        Some(t) => Card::new().title(t),
        None => Card::new(),
    };
    card.show(ui, p, add).inner
}

/// Título de seção em caixa alta. O texto chega pronto, em maiúsculas (uma constante ou
/// um texto em cache): nada é convertido a cada quadro (U6-5). Devolve o rótulo, para o
/// campo da seção apontar para ele (`labelled_by`, U9-1).
pub fn section_title(ui: &mut Ui, p: &Palette, text: &str) -> egui::Response {
    debug_assert!(
        !text.chars().any(char::is_lowercase),
        "título de seção em caixa alta: {text}"
    );
    ui.label(
        RichText::new(text)
            .font(bold(12.0))
            .color(p.text2)
            .extra_letter_spacing(0.8),
    )
}

/// Título de card (negrito, cor do texto).
pub fn card_title(ui: &mut Ui, p: &Palette, text: &str) -> egui::Response {
    ui.label(RichText::new(text).font(bold(16.0)).color(p.text))
}

/// Conteúdo encostado à direita na linha de um título (`title`, o retângulo dele), fora
/// do layout: o título fica no topo do card, sem a altura mínima de uma linha horizontal.
pub fn beside_title(ui: &mut Ui, title: Rect, add: impl FnOnce(&mut Ui)) {
    let row = Rect::from_x_y_ranges(title.right() + 8.0..=ui.max_rect().right(), title.y_range());
    let layout = Layout::right_to_left(Align::Center);
    add(&mut ui.new_child(UiBuilder::new().max_rect(row).layout(layout)));
}

/// [`card_title`] com uma dica (sinal visual, hover, foco e descrição; U5-6).
pub fn card_title_hinted(ui: &mut Ui, p: &Palette, text: &str, hint: &str) -> egui::Response {
    let title = egui::Label::new(RichText::new(text).font(bold(16.0)).color(p.text))
        .sense(crate::widgets::hover::hinted_label_sense());
    let response = ui.add(title);
    crate::widgets::hover::hinted_label(ui, p, response, text, hint)
}
