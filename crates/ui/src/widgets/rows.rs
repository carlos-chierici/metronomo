//! Linhas de lista: card de setlist (com renomear/excluir no selecionado) e linha de item
//! (clicável, arrastável, com ↑/↓).

use egui::{
    Align, CornerRadius, Layout, Order, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::theme::{Palette, bold, font};
use crate::widgets::controls::{Button, FocusPair, TARGET};
use crate::widgets::icons::Icon;
use crate::widgets::style::{self, ControlState, Tone};
use crate::widgets::table::{Cell, Resolved, Table, full_text_hint, paint_text};

/// Card de um setlist na lista: nome (cortado só se não couber na largura toda) e
/// contagem de itens. O selecionado cresce uma linha com os botões de renomear e excluir,
/// abaixo da área clicável (nunca por cima dela nem tirando largura do nome — Q8).
pub struct SetlistEntry<'a> {
    pub key: u64,
    pub title: &'a str,
    pub detail: &'a str,
    pub selected: bool,
    /// O campo de renomear está aberto: o lápis vira “Concluir renomear” (U6-12).
    pub renaming: bool,
}

/// O que aconteceu num card de setlist neste quadro.
pub struct SetlistEntryOutput {
    pub response: Response,
    pub rename: bool,
    pub delete: bool,
}

impl SetlistEntry<'_> {
    /// Nome do lápis com o campo fechado e aberto.
    pub const RENAME: &'static str = "Renomear setlist";
    pub const FINISH_RENAME: &'static str = "Concluir renomear";

    /// Altura da área clicável (nome e contagem).
    pub const HEIGHT: f32 = 52.0;
    /// Linha dos botões do selecionado.
    const ACTIONS_HEIGHT: f32 = TARGET + 6.0;
    /// Recuo do texto e dos botões dentro do card.
    const INSET: f32 = 12.0;

    pub fn show(self, ui: &mut Ui, p: &Palette) -> SetlistEntryOutput {
        let background = ui.painter().add(Shape::Noop);
        let width = ui.available_width();
        let height = if self.selected {
            Self::HEIGHT + Self::ACTIONS_HEIGHT
        } else {
            Self::HEIGHT
        };
        let band = Rect::from_min_size(ui.cursor().min, vec2(width, height));
        let builder = UiBuilder::new()
            .id_salt(("setlist", self.key))
            .max_rect(band)
            .layout(Layout::top_down(Align::Min));
        let inner = ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            let (rect, response) =
                ui.allocate_exact_size(vec2(width, Self::HEIGHT), Sense::click());
            // Montado só quando o leitor de tela pede (não a cada quadro).
            response.widget_info(|| {
                WidgetInfo::selected(
                    Role::ListItem,
                    true,
                    self.selected,
                    format!("{}, {}", self.title, self.detail),
                )
            });
            let text = rect.shrink2(vec2(Self::INSET, 8.0));
            let (top, bottom) = text.split_top_bottom_at_fraction(0.55);
            let cut = paint_text(
                ui.painter(),
                top,
                self.title,
                bold(14.0),
                p.text,
                Align::Min,
            );
            // Nome cortado: o nome inteiro no hover, como nas linhas de tabela (regra única,
            // U10-5, U11-4). A contagem (“3 itens”) é curta e cabe sempre.
            let response = full_text_hint(response, cut, self.title);
            paint_text(
                ui.painter(),
                bottom,
                self.detail,
                font(12.0),
                p.text2,
                Align::Min,
            );
            let (rename, delete) = if self.selected {
                Self::actions(ui, p, rect, self.renaming)
            } else {
                (false, false)
            };
            (response, rename, delete)
        });
        let (response, rename, delete) = inner.inner;
        let state = ControlState::of(&response, true, self.selected);
        let (fill, edge) = if self.selected {
            (p.nav_active, p.accent_border)
        } else if state.hovered {
            (p.field, p.border)
        } else {
            (p.card, p.border)
        };
        ui.painter().set(
            background,
            Shape::Rect(egui::epaint::RectShape::new(
                band,
                CornerRadius::same(12),
                fill,
                Stroke::new(1.0, edge),
                StrokeKind::Inside,
            )),
        );
        if state.focused {
            style::focus_ring(ui.painter(), p, band, 12);
        }
        SetlistEntryOutput {
            response,
            rename,
            delete,
        }
    }

    /// Renomear (ou concluir, com o campo aberto) e excluir, encostados à direita na linha
    /// de baixo do card selecionado.
    fn actions(ui: &mut Ui, p: &Palette, clickable: Rect, renaming: bool) -> (bool, bool) {
        let row = Rect::from_min_size(
            pos2(clickable.left(), clickable.bottom()),
            vec2(clickable.width(), Self::ACTIONS_HEIGHT),
        );
        let builder = UiBuilder::new()
            .max_rect(row)
            .layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(builder, |ui| {
            let gap = ui.spacing().item_spacing.x;
            ui.add_space((row.width() - 2.0 * TARGET - gap - Self::INSET / 2.0).max(0.0));
            let pencil = if renaming {
                Self::FINISH_RENAME
            } else {
                Self::RENAME
            };
            let rename = Button::icon(Icon::Pencil, pencil)
                .tone(Tone::Ghost)
                .show(ui, p)
                .clicked();
            let delete = Button::icon(Icon::Trash, "Excluir setlist")
                .tone(Tone::Ghost)
                .show(ui, p)
                .clicked();
            (rename, delete)
        })
        .inner
    }
}

/// Carga arrastada entre linhas de item (índice de origem).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraggedRow(pub usize);

/// O que aconteceu numa linha de item neste quadro.
pub struct ItemRowOutput {
    pub response: Response,
    /// −1 (↑) ou +1 (↓).
    pub step: Option<i32>,
    /// Outra linha foi solta sobre esta (índice de origem).
    pub dropped: Option<usize>,
}

/// Linha de item do setlist.
///
/// Arranjo lado a lado, sem sobreposição: as células são a área de clique e arrasto da
/// linha e os botões ↑/↓ ficam à direita delas, cada um com o próprio retângulo. Um
/// clique rápido num botão nunca vira arrasto da linha, e o arrasto nunca começa sobre
/// um botão. O fundo (realce e borda do selecionado) cobre a linha inteira.
pub struct ItemRow<'a> {
    pub key: u64,
    pub index: usize,
    pub table: &'a Table<'a>,
    pub resolved: Resolved,
    pub cells: &'a [Cell<'a>],
    /// Nome mostrado no fantasma ao arrastar.
    pub title: &'a str,
    pub selected: bool,
    pub can_up: bool,
    pub can_down: bool,
    /// Texto lido pelo leitor de tela (nome e resumo).
    pub accessible: &'a str,
    /// Rótulos (e dicas) de ↑ e ↓, guardados com os textos da linha
    /// ([`ItemRow::move_label`]).
    pub move_up: &'a str,
    pub move_down: &'a str,
}

impl ItemRow<'_> {
    /// Altura da linha (duas linhas de texto: nome e resumo das rotinas).
    pub const HEIGHT: f32 = 44.0;

    pub fn show(self, ui: &mut Ui, p: &Palette) -> ItemRowOutput {
        let background = ui.painter().add(Shape::Noop);
        // Faixa de altura fixa: o alinhamento vertical não pode herdar a coluna infinita.
        let width = self.table.row_width(self.resolved);
        let band = Rect::from_min_size(ui.cursor().min, vec2(width, Self::HEIGHT));
        // Ids pelo item, não pela posição: a linha que sobe ou desce mantém o foco dos
        // botões (U12-4) e o arrasto.
        let builder = UiBuilder::new()
            .scope_id(ui.make_persistent_id(("linha-item", self.key)))
            .max_rect(band)
            .layout(Layout::left_to_right(Align::Center));
        // As células são a área de clique/arrasto da linha; ↑/↓ ficam ao lado, sem
        // sobreposição (um clique rápido no botão nunca vira arrasto da linha).
        let inner = ui.scope_builder(builder, |ui| {
            let (cells, response) = ui.allocate_exact_size(
                vec2(self.table.cells_width(self.resolved), Self::HEIGHT),
                Sense::click_and_drag(),
            );
            let cut = self
                .table
                .paint_cells(ui.painter(), p, cells, self.resolved, self.cells);
            (response, cut, self.move_buttons(ui, p))
        });
        let (response, cut, step) = inner.inner;
        let row_rect = inner.response.rect;
        response.widget_info(|| {
            WidgetInfo::selected(Role::ListItem, true, self.selected, self.accessible)
        });
        // Nome ou resumo cortado: o texto completo no hover, como no histórico (U10-5).
        let response = full_text_hint(response, cut, self.accessible);
        let state = ControlState::of(&response, true, self.selected);
        ui.painter()
            .set(background, self.background(p, row_rect, state));
        if state.focused {
            style::focus_ring(ui.painter(), p, row_rect, 8);
        }
        response.dnd_set_drag_payload(DraggedRow(self.index));
        self.paint_drag(ui, p, &response, row_rect);
        let dropped = response
            .dnd_release_payload::<DraggedRow>()
            .map(|from| from.0);
        ItemRowOutput {
            response,
            step,
            dropped,
        }
    }

    /// Rótulo acessível (e dica) de ↑/↓, com o nome do item: cada linha tem o seu (montado
    /// quando os textos da linha mudam, não a cada quadro).
    pub fn move_label(title: &str, delta: i32) -> String {
        let direction = if delta < 0 { "para cima" } else { "para baixo" };
        format!("Mover “{title}” {direction}")
    }

    /// ↑ e ↓: o que chega à ponta com o foco o passa ao outro (U12-4); os ids seguem o
    /// item (a faixa da linha tem o `key` dele), que muda de lugar.
    fn move_buttons(&self, ui: &mut Ui, p: &Palette) -> Option<i32> {
        let mut step = None;
        let mut pair = FocusPair::default();
        for (delta, icon, enabled, hint) in [
            (-1, Icon::Up, self.can_up, self.move_up),
            (1, Icon::Down, self.can_down, self.move_down),
        ] {
            let button = Button::icon(icon, hint).tone(Tone::Ghost).enabled(enabled);
            if pair.show(ui, p, button).clicked() {
                step = Some(delta);
            }
        }
        step
    }

    fn background(&self, p: &Palette, rect: Rect, state: ControlState) -> Shape {
        let fill = if state.hovered {
            p.field
        } else {
            egui::Color32::TRANSPARENT
        };
        let stroke = if self.selected {
            Stroke::new(1.0, p.accent_border)
        } else {
            Stroke::NONE
        };
        Shape::Rect(egui::epaint::RectShape::new(
            rect.expand(2.0),
            CornerRadius::same(8),
            fill,
            stroke,
            StrokeKind::Outside,
        ))
    }

    /// Onde o item arrastado de `from` vai parar ao ser solto nesta linha: arrastando para
    /// baixo, depois dela (borda de baixo); para cima, antes (borda de cima).
    pub fn insertion_y(from: usize, index: usize, row: Rect) -> f32 {
        if from < index {
            row.bottom() + 2.0
        } else {
            row.top() - 2.0
        }
    }

    /// Fantasma junto do ponteiro e marca de inserção na linha de destino.
    fn paint_drag(&self, ui: &Ui, p: &Palette, response: &Response, row: Rect) {
        if response.dragged()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(Order::Tooltip, response.id));
            let ghost = Rect::from_min_size(pointer + vec2(12.0, -14.0), vec2(220.0, 28.0));
            painter.rect(
                ghost,
                CornerRadius::same(8),
                p.card,
                Stroke::new(1.0, p.accent_border),
                StrokeKind::Inside,
            );
            paint_text(
                &painter,
                ghost.shrink2(vec2(10.0, 0.0)),
                self.title,
                bold(13.0),
                p.text,
                Align::Min,
            );
        }
        if let Some(from) = response.dnd_hover_payload::<DraggedRow>()
            && !response.dragged()
        {
            let y = Self::insertion_y(from.0, self.index, row);
            ui.painter()
                .hline(row.x_range(), y, Stroke::new(2.0, p.accent_graphic));
        }
    }
}
