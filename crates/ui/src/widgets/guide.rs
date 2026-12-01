//! Card-guia compacto: título, passos numerados numa linha (quebram se faltar espaço) e
//! uma nota curta embaixo.

use egui::{Align2, RichText, Role, Sense, Ui, WidgetInfo, vec2};

use crate::theme::{Palette, bold, font};
use crate::widgets::card::Card;
use crate::widgets::controls::hint;

/// Diâmetro do número de cada passo.
const BADGE: f32 = 18.0;

/// “Como usar”: passos numerados e uma nota (builder).
pub struct Guide<'a> {
    title: &'a str,
    steps: &'a [&'a str],
    note: &'a str,
}

impl<'a> Guide<'a> {
    pub fn new(title: &'a str, steps: &'a [&'a str]) -> Self {
        Self {
            title,
            steps,
            note: "",
        }
    }

    pub fn note(mut self, note: &'a str) -> Self {
        self.note = note;
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        Card::new().show(ui, p, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(self.title).font(bold(14.0)).color(p.text));
                for (i, step) in self.steps.iter().enumerate() {
                    ui.add_space(8.0);
                    step_badge(ui, p, i + 1);
                    ui.label(RichText::new(*step).font(font(13.0)).color(p.text));
                }
            });
            if !self.note.is_empty() {
                hint(ui, p, self.note);
            }
        });
    }
}

/// Número do passo num círculo (o texto do passo vem logo depois).
fn step_badge(ui: &mut Ui, p: &Palette, n: usize) {
    let (rect, response) = ui.allocate_exact_size(vec2(BADGE, BADGE), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Passo {n}")));
    let painter = ui.painter();
    painter.circle_filled(rect.center(), BADGE / 2.0, p.nav_active);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        n.to_string(),
        bold(11.0),
        p.accent_text,
    );
}
