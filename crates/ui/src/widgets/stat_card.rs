//! Card de um número (tela Prática): rótulo, valor grande e detalhe, com uma ação
//! opcional na linha do rótulo.

use egui::{RichText, Ui};

use crate::theme::{Palette, bold, font};
use crate::widgets::card::Card;
use crate::widgets::controls::{Button, TARGET};
use crate::widgets::hover::{hinted_label, hinted_label_sense, hover_hint};
use crate::widgets::icons::Icon;
use crate::widgets::style::Tone;

/// O que o card de número desenhou: altura natural e se a ação do rótulo foi clicada.
pub struct StatCardResponse {
    pub natural_height: f32,
    pub action_clicked: bool,
}

/// Card de um número: rótulo, valor grande e detalhe, cada um numa linha só (cortada com
/// “…” se faltar largura), nas mesmas posições em todos os cards (Q9). A ação opcional
/// (ícone pequeno) fica na linha do rótulo sem aumentar a altura.
pub struct StatCard<'a> {
    title: &'a str,
    /// Dica do rótulo (com o sinal visual de dica), se houver.
    title_hint: Option<&'a str>,
    value: &'a str,
    detail: &'a str,
    color: egui::Color32,
    action: Option<(Icon, &'a str)>,
}

impl<'a> StatCard<'a> {
    pub fn new(title: &'a str, value: &'a str, detail: &'a str, color: egui::Color32) -> Self {
        Self {
            title,
            title_hint: None,
            value,
            detail,
            color,
            action: None,
        }
    }

    /// Dica do rótulo (U5-6: sublinhado pontilhado, hover, foco e descrição).
    pub fn title_hint(mut self, hint: &'a str) -> Self {
        self.title_hint = Some(hint);
        self
    }

    /// Botão de ícone na linha do rótulo, encostado à direita.
    pub fn action(mut self, icon: Icon, hint: &'a str) -> Self {
        self.action = Some((icon, hint));
        self
    }

    /// Desenha com a altura mínima da linha.
    pub fn show(self, ui: &mut Ui, p: &Palette, fill: f32) -> StatCardResponse {
        let response = Card::new().fill_height(fill).show(ui, p, |ui| {
            let line = |text: &str, font: egui::FontId, color| {
                egui::Label::new(RichText::new(text).font(font).color(color)).truncate()
            };
            let label = match self.title_hint {
                Some(hint) => {
                    let label =
                        ui.add(line(self.title, font(12.0), p.text3).sense(hinted_label_sense()));
                    hinted_label(ui, p, label, self.title, hint)
                }
                None => ui.add(line(self.title, font(12.0), p.text3)),
            };
            let clicked = self
                .action
                .is_some_and(|(icon, hint)| Self::label_action(ui, p, label.rect, icon, hint));
            ui.add(line(self.value, bold(28.0), self.color));
            let detail = ui.add(line(self.detail, font(12.0), p.text3));
            // O nome completo (cortado com “…”) no tooltip; o leitor já lê o texto.
            let _ = hover_hint(detail, self.detail, self.detail);
            clicked
        });
        StatCardResponse {
            natural_height: response.natural_height,
            action_clicked: response.inner,
        }
    }

    /// Ícone clicável centralizado na linha do rótulo, à direita, fora do layout (não muda
    /// a altura do card); o alvo continua com [`TARGET`] px.
    pub fn label_action(
        ui: &mut Ui,
        p: &Palette,
        label: egui::Rect,
        icon: Icon,
        hint: &str,
    ) -> bool {
        let right = ui.max_rect().right();
        let rect = egui::Rect::from_center_size(
            egui::pos2(right - TARGET / 2.0 + 6.0, label.center().y),
            egui::vec2(TARGET, TARGET),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        Button::icon(icon, hint)
            .tone(Tone::Ghost)
            .show(&mut child, p)
            .clicked()
    }
}
