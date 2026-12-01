//! Dicas de hover (regra única das telas): a dica aparece com o controle habilitado ou
//! desabilitado e só vira a descrição do AccessKit quando diz algo além do nome — senão o
//! leitor de tela leria o mesmo texto duas vezes (U5-6). Também o nome do nó de um controle
//! que nenhum rótulo visível nomeia ([`name`]).

use egui::{Response, Sense, Shape, Stroke, Ui, pos2};

use crate::theme::Palette;
use crate::widgets::style;

/// Sentido de um rótulo com dica: hover e foco do teclado (entra no Tab).
pub fn hinted_label_sense() -> Sense {
    Sense::hover() | Sense::FOCUSABLE
}

/// Rótulo (`response`, criado com [`hinted_label_sense`]) que tem uma dica (U5-6):
/// sublinhado pontilhado discreto avisando que há dica, anel de foco, tooltip no hover e
/// no foco do teclado e a dica como descrição no AccessKit.
pub fn hinted_label(ui: &Ui, p: &Palette, response: Response, text: &str, hint: &str) -> Response {
    let rect = response.rect;
    let underline = rect.bottom() - 1.0;
    ui.painter().extend(Shape::dashed_line(
        &[pos2(rect.left(), underline), pos2(rect.right(), underline)],
        Stroke::new(1.0, p.text3),
        2.0,
        2.0,
    ));
    if response.has_focus() {
        style::focus_ring(ui.painter(), p, rect, 4);
    }
    focus_hint(&response, hint);
    hover_hint(response, text, hint)
}

/// Mostra `hint` ao passar o mouse sobre `response` (o controle chamado `name`). A dica
/// igual ao nome fica só no tooltip; diferente, também na descrição do nó do AccessKit.
pub fn hover_hint(response: Response, name: &str, hint: &str) -> Response {
    if hint != name {
        describe(&response, hint);
    }
    let tooltip = |ui: &mut Ui| {
        // Como `Response::on_hover_text`: largura fixa para o tooltip não encolher.
        ui.set_max_width(ui.spacing().tooltip_width);
        ui.label(hint);
    };
    if response.enabled() {
        response.on_hover_ui(tooltip)
    } else {
        response.on_disabled_hover_ui(tooltip)
    }
}

/// Mostra `hint` como tooltip enquanto o controle tem o foco do teclado (quem navega com
/// Tab também vê a dica).
fn focus_hint(response: &Response, hint: &str) {
    if response.has_focus() {
        response.show_tooltip_text(hint);
    }
}

/// Dá `text` como nome do nó do AccessKit do controle (sem criar nó), para um controle que
/// nenhum rótulo visível nomeia por inteiro (o “Timbre” de cada camada da poli é o
/// “Timbre da Camada A”, U8-1). O texto só é copiado com o AccessKit ligado; com um rótulo
/// visível que já diz tudo, `Response::labelled_by` aponta para ele.
pub fn name(response: &Response, text: &str) {
    let ctx = &response.ctx;
    if ctx.has_accesskit_node(response.id) {
        ctx.accesskit_node_builder(response.id, |node| node.set_label(text));
    }
}

/// Põe `text` como descrição do nó do AccessKit do controle (sem criar nó).
pub(crate) fn describe(response: &Response, text: &str) {
    let ctx = &response.ctx;
    if ctx.has_accesskit_node(response.id) {
        ctx.accesskit_node_builder(response.id, |node| {
            if node.description().is_none() {
                node.set_description(text);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use egui::{Role, Sense, WidgetInfo, vec2};

    use super::*;
    use crate::testkit::{UiHarness, description_of};

    fn labeled(ui: &mut Ui, name: &str) -> Response {
        let (_, response) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        response
    }

    /// A dica igual ao nome não vira descrição; a diferente vira.
    #[test]
    fn hint_equal_to_the_name_is_not_read_twice() {
        let mut h = UiHarness::new(300.0, 200.0);
        let out = h.frame_output(|ui, _| {
            let a = labeled(ui, "Ouvir");
            let _ = hover_hint(a, "Ouvir", "Ouvir");
            let b = labeled(ui, "+1");
            let _ = hover_hint(b, "+1", "+1 BPM");
        });
        assert_eq!(description_of(&out, "Ouvir"), None);
        assert_eq!(description_of(&out, "+1").as_deref(), Some("+1 BPM"));
    }

    /// Num `Ui` desabilitado a descrição também vale (o tooltip é o de desabilitado).
    #[test]
    fn disabled_controls_keep_the_description() {
        let mut h = UiHarness::new(300.0, 200.0);
        let out = h.frame_output(|ui, _| {
            ui.add_enabled_ui(false, |ui| {
                let r = labeled(ui, "Pulso");
                let _ = hover_hint(r, "Pulso", "Bloqueado");
            });
        });
        assert_eq!(description_of(&out, "Pulso").as_deref(), Some("Bloqueado"));
    }
}
