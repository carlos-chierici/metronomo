//! Cabeçalho de tela: conteúdo à esquerda (título) e grupo de ações à direita.
//!
//! A largura das ações é medida a cada quadro e guardada na memória do egui; quando
//! título + ações não cabem na linha, as ações descem para a linha de baixo (e quebram
//! se ainda assim faltar espaço), em vez de passarem por cima do título. As ações são
//! escritas na ordem de leitura e aparecem nessa ordem nos dois arranjos.
//!
//! Estabilidade: a volta para a linha única exige [`HYSTERESIS`] px de folga (um conteúdo
//! que muda alguns pixels não faz o cabeçalho alternar a cada quadro). A folga só vale
//! depois da primeira decisão: a primeira medida decide sem folga (o arranjo de medição
//! do 1º quadro não conta como decisão). O cabeçalho
//! inteiro, a esquerda e as ações ficam em escopos de id fixo nos dois arranjos, então os
//! ids dos widgets (de dentro e de depois do cabeçalho) não mudam quando o arranjo muda.

use egui::{Align, Id, Layout, Rect, RichText, Ui, UiBuilder, vec2};

use crate::theme::{Palette, bold, font};

/// Espaço entre o título e as ações.
const GAP: f32 = 16.0;

/// Altura mínima da faixa das ações na linha única (botões de 34 px e pílulas).
const ROW_MIN_HEIGHT: f32 = 40.0;

/// Folga exigida para voltar de duas linhas para uma.
pub const HYSTERESIS: f32 = 24.0;

/// Largura mínima reservada ao título quando as ações ficam na mesma linha.
pub const TITLE_MIN: f32 = 280.0;

/// Arranjo do cabeçalho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    /// Título e ações lado a lado.
    SingleRow,
    /// Ações na linha de baixo (também o arranjo de medição antes da primeira medida).
    Stacked,
}

/// O que o cabeçalho lembra entre quadros.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Memory {
    actions_width: Option<f32>,
    /// Última decisão tomada com uma medida (`None` até a primeira).
    arrangement: Option<Arrangement>,
}

/// Cabeçalho genérico (esquerda livre + ações).
pub struct HeaderBar {
    id: Id,
    left_min: f32,
}

impl HeaderBar {
    pub fn new(ui: &Ui, id_salt: &str) -> Self {
        Self {
            id: ui.scope_id().with(("cabeçalho", id_salt)),
            left_min: TITLE_MIN,
        }
    }

    /// Largura mínima do conteúdo da esquerda na linha única.
    pub fn left_min(mut self, width: f32) -> Self {
        self.left_min = width;
        self
    }

    /// Arranjo deste quadro: a linha única só volta com [`HYSTERESIS`] px de folga depois
    /// de uma decisão por duas linhas; a primeira decisão (`previous = None`) não tem folga.
    pub fn arrange(
        left_min: f32,
        actions: Option<f32>,
        available: f32,
        previous: Option<Arrangement>,
    ) -> Arrangement {
        let slack = match previous {
            None | Some(Arrangement::SingleRow) => 0.0,
            Some(Arrangement::Stacked) => HYSTERESIS,
        };
        match actions {
            Some(w) if left_min + GAP + w + slack <= available => Arrangement::SingleRow,
            _ => Arrangement::Stacked,
        }
    }

    pub fn show(self, ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
        let memory: Memory = ui.data(|d| d.get_temp(self.id)).unwrap_or_default();
        let avail = ui.available_width();
        let arrangement = Self::arrange(
            self.left_min,
            memory.actions_width,
            avail,
            memory.arrangement,
        );
        // Um escopo só para o cabeçalho: os widgets depois dele mantêm os ids.
        let width = ui
            .scope_builder(UiBuilder::new().id_salt(self.id), |ui| match arrangement {
                Arrangement::SingleRow => Self::single_row(
                    ui,
                    avail,
                    memory.actions_width.unwrap_or_default(),
                    left,
                    right,
                ),
                Arrangement::Stacked => Self::stacked(ui, left, right),
            })
            .inner;
        let next = Memory {
            actions_width: Some(width),
            // Sem medida, o arranjo foi só para medir: a decisão fica para o próximo quadro.
            arrangement: memory.actions_width.map(|_| arrangement),
        };
        let moved = memory.actions_width.is_none_or(|m| (m - width).abs() > 0.5);
        if moved || memory.arrangement != next.arrangement {
            ui.data_mut(|d| d.insert_temp(self.id, next));
        }
        if moved {
            // O próximo quadro já usa a medida nova.
            ui.ctx().request_repaint();
        }
    }

    /// Construtor do escopo da esquerda (id fixo nos dois arranjos).
    fn left_scope() -> UiBuilder {
        UiBuilder::new()
            .id_salt("esquerda")
            .layout(Layout::top_down(Align::Min))
    }

    /// Construtor do escopo das ações (id fixo nos dois arranjos).
    fn right_scope(wrap: bool) -> UiBuilder {
        UiBuilder::new()
            .id_salt("acoes")
            .layout(Layout::left_to_right(Align::Center).with_main_wrap(wrap))
    }

    /// Título e ações lado a lado; devolve a largura das ações.
    fn single_row(
        ui: &mut Ui,
        avail: f32,
        actions_w: f32,
        left: impl FnOnce(&mut Ui),
        right: impl FnOnce(&mut Ui),
    ) -> f32 {
        let top = ui.cursor().min;
        let left_w = avail - actions_w - GAP;
        let left_rect = Rect::from_min_size(top, vec2(left_w, f32::INFINITY));
        let left_resp = ui.scope_builder(Self::left_scope().max_rect(left_rect), |ui| {
            ui.set_width(left_w);
            left(ui);
        });
        let height = left_resp.response.rect.height();
        // As ações ficam encostadas à direita, mas na ordem de leitura (esquerda → direita).
        let right_rect = Rect::from_min_size(
            egui::pos2(top.x + avail - actions_w, top.y),
            vec2(actions_w, height.max(ROW_MIN_HEIGHT)),
        );
        let right_resp = ui.scope_builder(Self::right_scope(false).max_rect(right_rect), right);
        let bottom = left_resp
            .response
            .rect
            .bottom()
            .max(right_resp.response.rect.bottom());
        ui.allocate_rect(
            Rect::from_min_max(top, egui::pos2(top.x + avail, bottom)),
            egui::Sense::hover(),
        );
        right_resp.response.rect.width()
    }

    /// Título numa linha, ações na de baixo; devolve a largura das ações.
    fn stacked(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) -> f32 {
        ui.scope_builder(Self::left_scope(), left);
        ui.add_space(4.0);
        // Linha de altura limitada: um layout centralizado numa coluna de altura infinita
        // jogaria as ações para o infinito.
        let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW_MIN_HEIGHT));
        ui.scope_builder(Self::right_scope(true).max_rect(row), right)
            .response
            .rect
            .width()
    }
}

/// Título e subtítulo padrão das telas.
pub fn title_block(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(bold(24.0)).color(p.text));
    if !subtitle.is_empty() {
        ui.label(RichText::new(subtitle).font(font(14.0)).color(p.text2));
    }
}

/// Título (negrito) e linha pequena, cortados em `width`, num bloco da altura de um
/// controle; a linha pequena fica em cima (`small_first`: o contexto do setlist) ou
/// embaixo (subtítulo).
pub fn title_lines(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    title: &str,
    small: &str,
    small_first: bool,
) {
    ui.allocate_ui(vec2(width, crate::widgets::TARGET + 4.0), |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let small =
                egui::Label::new(RichText::new(small).font(font(12.0)).color(p.text2)).truncate();
            let title =
                egui::Label::new(RichText::new(title).font(bold(17.0)).color(p.text)).truncate();
            if small_first {
                ui.add(small);
                ui.add(title);
            } else {
                ui.add(title);
                ui.add(small);
            }
        });
    });
}

/// Cabeçalho padrão: título, subtítulo e ações (que descem quando não cabem).
pub fn screen_header(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui),
) {
    HeaderBar::new(ui, title).show(ui, |ui| title_block(ui, p, title, subtitle), actions);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{UiHarness, nodes_labeled};

    #[test]
    fn actions_drop_below_when_they_do_not_fit() {
        use Arrangement::{SingleRow, Stacked};
        let arrange = HeaderBar::arrange;
        assert_eq!(
            arrange(TITLE_MIN, Some(300.0), 700.0, Some(SingleRow)),
            SingleRow
        );
        assert_eq!(
            arrange(TITLE_MIN, Some(500.0), 700.0, Some(SingleRow)),
            Stacked
        );
        assert_eq!(
            arrange(TITLE_MIN, None, 2000.0, None),
            Stacked,
            "sem medida"
        );
    }

    #[test]
    fn going_back_to_one_row_needs_slack() {
        use Arrangement::{SingleRow, Stacked};
        let arrange = HeaderBar::arrange;
        // Cabe por pouco: fica como estava.
        let tight = TITLE_MIN + GAP + 300.0 + HYSTERESIS / 2.0;
        assert_eq!(
            arrange(TITLE_MIN, Some(300.0), tight, Some(SingleRow)),
            SingleRow
        );
        assert_eq!(
            arrange(TITLE_MIN, Some(300.0), tight, Some(Stacked)),
            Stacked
        );
        let roomy = TITLE_MIN + GAP + 300.0 + HYSTERESIS;
        assert_eq!(
            arrange(TITLE_MIN, Some(300.0), roomy, Some(Stacked)),
            SingleRow
        );
    }

    /// A primeira decisão não tem folga: cabendo com menos de [`HYSTERESIS`] px de sobra,
    /// o cabeçalho já assenta numa linha (U3-3).
    #[test]
    fn first_decision_has_no_slack() {
        assert_eq!(
            HeaderBar::arrange(TITLE_MIN, Some(300.0), TITLE_MIN + GAP + 301.0, None),
            Arrangement::SingleRow
        );
        // No widget: o 1º quadro mede (duas linhas) e o 2º já decide pela linha única.
        let (mut actions, mut margin) = (0.0, 0.0);
        let mut probe = UiHarness::new(2000.0, 200.0);
        probe.frame(|ui, p| {
            margin = 2000.0 - ui.available_width();
            HeaderBar::new(ui, "sonda").show(
                ui,
                |ui| title_block(ui, p, "Título", ""),
                |ui| {
                    actions = ui
                        .add(egui::Button::new("Ação longa do cabeçalho"))
                        .rect
                        .width()
                },
            );
        });
        let width = margin + TITLE_MIN + GAP + actions + HYSTERESIS / 2.0;
        let mut h = UiHarness::new(width, 200.0);
        let mut out = None;
        for _ in 0..4 {
            out = Some(h.frame_output(|ui, p| {
                HeaderBar::new(ui, "cabecalho").show(
                    ui,
                    |ui| title_block(ui, p, "Título", ""),
                    |ui| {
                        ui.add(egui::Button::new("Ação longa do cabeçalho"));
                    },
                );
            }));
        }
        let out = out.expect("quadros");
        let title = nodes_labeled(&out, "Título")[0];
        let action = nodes_labeled(&out, "Ação longa do cabeçalho")[0];
        assert!(
            action.top() < title.bottom(),
            "uma linha com folga < {HYSTERESIS} px: título {title:?}, ação {action:?}"
        );
    }
}
