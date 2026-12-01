//! Tela 4 — Presets e setlists.
//!
//! Três colunas na janela padrão: setlists (cards), itens (tabela) e o item selecionado
//! (seções). Em janelas estreitas o detalhe desce e, mais estreitas ainda, tudo vira uma
//! coluna. A tela guarda a seleção e orquestra os painéis: [`SetlistListPanel`] (cards,
//! renomear e criar), a tabela de itens e [`ItemDetailPanel`] (nome e anotações).

mod detail_panel;
mod list_panel;

use application::AppAction;
use application::view::AppView;
use domain::{ItemRef, Setlist};
use egui::{Align, Id, RichText, Ui};

use crate::context::ScreenContext;
use crate::screens::Screen;
use crate::screens::item_table::{ItemTable, RowEvents, subdivision_column_width};
use crate::screens::save_dialog::{Confirm, SavePresetDialog};
use crate::theme::{Palette, bold};
use crate::widgets::layout::{COLUMN_GAP, remaining_height};
use crate::widgets::rows::ItemRow;
use crate::widgets::table::{Column, Resolved, Table};
use crate::widgets::{
    Button, Keyed, Noun, TARGET, TextField, Tone, caption, card, fixed_columns, hint, screen_header,
};
use detail_panel::ItemDetailPanel;
use list_panel::SetlistListPanel;

/// Coluna dos setlists: 260 px na janela padrão, crescendo com a janela (Q8).
const LIST_MIN_W: f32 = 260.0;
const LIST_MAX_W: f32 = 320.0;
/// Fração da largura da tela que a coluna dos setlists ocupa (entre o mínimo e o máximo).
const LIST_FRACTION: f32 = 0.254;
const DETAIL_W: f32 = 270.0;
/// Margens internas e borda de um card (dos dois lados).
const CARD_PADDING: f32 = crate::widgets::card::CARD_CHROME_X;
/// Linhas da tabela sempre visíveis antes de a página rolar (janelas baixas).
const MIN_VISIBLE_ROWS: f32 = 4.0;
/// Como mexer nos itens: as setas do teclado são ±1 BPM, então a dica fala dos botões ↑ ↓
/// das linhas (U8-5), numa linha só na coluna da tabela (≈ 403 de 421 px a 1280).
const ITEMS_HINT: &str =
    "Arraste (ou botões ↑ ↓) para reordenar · duplo clique carrega no metrônomo";

/// Título e largura mínima da coluna da subdivisão (a real é a do texto mais largo).
const SUBDIV_TITLE: &str = "SUBDIV.";
const SUBDIV_MIN_W: f32 = 52.0;

/// Colunas da tabela de itens com a coluna da subdivisão de largura `subdiv`.
const fn columns_with_subdiv(subdiv: f32) -> [Column; 5] {
    [
        Column::fixed("#", 24.0, Align::Center),
        // Mínimo de 110 px: com a coluna SUBDIV. na largura de “Semicolch.” (U6-8), as três
        // colunas da tela continuam cabendo a 1280 px.
        Column::flex("NOME · ROTINAS", 110.0),
        Column::fixed("BPM", 40.0, Align::Center),
        Column::fixed("COMPASSO", 64.0, Align::Center),
        Column::fixed(SUBDIV_TITLE, subdiv, Align::Center),
    ]
}

/// Largura depois das células da tabela de itens: os dois botões ↑↓.
const ITEM_TRAILING: f32 = 2.0 * TARGET + 8.0;

/// Largura da coluna dos setlists para a largura `total` da tela.
fn list_width(total: f32) -> f32 {
    (total * LIST_FRACTION).clamp(LIST_MIN_W, LIST_MAX_W)
}

/// Ids fixos dos campos (foco consultado antes de desenhar e nos testes).
fn field_id(name: &str) -> Id {
    Id::unique(("setlists-campo", name))
}

fn item_count(n: usize) -> String {
    Noun::new("item", "itens").count(n)
}

/// Textos “1 item” / “n itens”, montados uma vez por contagem: os cards e o cabeçalho da
/// tabela pedem o texto a cada quadro sem formatar de novo.
#[derive(Default)]
struct ItemCountLabels {
    /// `labels[n]` é o texto de `n` itens.
    labels: Vec<String>,
}

impl ItemCountLabels {
    fn get(&mut self, n: usize) -> &str {
        while self.labels.len() <= n {
            self.labels.push(item_count(self.labels.len()));
        }
        &self.labels[n]
    }
}

/// Botão “Restaurar exemplo” (estado vazio e lista de setlists).
fn restore_sample_button(ui: &mut Ui, p: &Palette, actions: &mut Vec<AppAction>) {
    if Button::new("Restaurar exemplo")
        .hint("Recria o setlist de exemplo “Rotina diária · Guitarra”")
        .show(ui, p)
        .clicked()
    {
        actions.push(AppAction::RestoreSampleSetlist);
    }
}

#[derive(Default)]
pub struct SetlistsScreen {
    selected_setlist: Option<u64>,
    selected_item: Option<u64>,
    /// Item corrente deste quadro (da seleção resolvida), o que o card do item mostra.
    current: Option<ItemRef>,
    search: String,
    table: ItemTable,
    /// Texto da contagem no cabeçalho da tabela.
    counts: ItemCountLabels,
    list: SetlistListPanel,
    detail: ItemDetailPanel,
    confirm: Confirm,
    save: SavePresetDialog,
    /// Colunas da tabela, com a da subdivisão medida no 1º quadro (U6-8).
    columns: Option<[Column; 5]>,
    /// “Nenhum item corresponde a …”, pela busca.
    no_match: Keyed<String, String>,
}

impl Screen for SetlistsScreen {
    fn flush(&mut self, actions: &mut Vec<AppAction>) {
        self.list.flush(actions);
        self.detail.flush(actions);
    }

    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        let view = ctx.view;
        let current = self.resolve_selection(view);
        self.list
            .sync(ui, view.library, self.selected_setlist, ctx.actions);
        self.follow_selection(ui, ctx, current);
        self.header(ui, ctx, &p);
        ui.add_space(10.0);
        self.panels(ui, ctx, &p);
        let egui_ctx = ui.ctx().clone();
        self.confirm.show(&egui_ctx, ctx);
        self.save.show(&egui_ctx, ctx);
    }
}

impl SetlistsScreen {
    // ---- seleção ------------------------------------------------------------------

    /// Seleção válida (o setlist/item pode ter sido excluído); devolve o item corrente.
    fn resolve_selection(&mut self, view: &AppView<'_>) -> Option<ItemRef> {
        let library = view.library;
        if self
            .selected_setlist
            .is_none_or(|id| library.setlist(id).is_none())
        {
            self.selected_setlist = view
                .loaded
                .map(|r| r.setlist)
                .or_else(|| library.setlists().first().map(|s| s.id));
            self.selected_item = None;
            self.list.selection_reset();
        }
        let setlist = self.selected_setlist.and_then(|id| library.setlist(id))?;
        if self
            .selected_item
            .is_none_or(|id| setlist.item(id).is_none())
        {
            self.selected_item = view
                .loaded
                .filter(|r| r.setlist == setlist.id)
                .map(|r| r.item)
                .or_else(|| setlist.items.first().map(|i| i.id));
        }
        self.selected_item.map(|item| ItemRef {
            setlist: setlist.id,
            item,
        })
    }

    /// Põe em dia o que lê a seleção, antes de quem a mostra: a tabela e o card do item
    /// leem os mesmos textos ([`ItemTable::sync`]), e o card envia o pendente do item
    /// anterior. Também no meio do quadro, quando um card de setlist é escolhido: a tabela
    /// e o card, desenhados depois da lista, já mostram o setlist novo (U12-3).
    fn follow_selection(
        &mut self,
        ui: &Ui,
        ctx: &mut ScreenContext<'_, '_>,
        current: Option<ItemRef>,
    ) {
        let library = ctx.view.library;
        if let Some(setlist) = self.selected_setlist.and_then(|id| library.setlist(id)) {
            self.table.sync(setlist);
        }
        self.detail.sync(ui, library, current, ctx.actions);
        self.current = current;
    }

    // ---- cabeçalho e layout -------------------------------------------------------

    /// Busca, ações secundárias (Importar, Exportar) e a principal (Salvar).
    fn header(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let view = ctx.view;
        let busy = view.dialog_busy;
        let selected = self
            .selected_setlist
            .filter(|id| view.library.setlist(*id).is_some());
        let mut clicked = (false, false, false);
        let search = &mut self.search;
        screen_header(
            ui,
            p,
            "Presets e setlists",
            "Exercícios salvos, organizados em setlists para a sua rotina.",
            |ui| {
                TextField::singleline(search)
                    .hint("Buscar exercício ou música")
                    .name("Buscar exercício ou música")
                    .width(200.0)
                    .id(field_id("busca"))
                    .show(ui, p);
                ui.add_space(8.0);
                clicked.0 = Button::new("Importar").enabled(!busy).show(ui, p).clicked();
                clicked.1 = Button::new("Exportar")
                    .enabled(selected.is_some() && !busy)
                    .show(ui, p)
                    .clicked();
                ui.add_space(8.0);
                clicked.2 = Button::new("Salvar configuração atual")
                    .tone(Tone::Primary)
                    .show(ui, p)
                    .clicked();
            },
        );
        let (import, export, save) = clicked;
        if import {
            ctx.actions.push(AppAction::ImportSetlists);
        }
        if export && let Some(id) = selected {
            ctx.actions.push(AppAction::ExportSetlist(id));
        }
        if save {
            self.save
                .open(&view.preset.name, view.loaded, selected, view.library);
        }
    }

    /// Colunas da tabela de itens, com a da subdivisão na largura do texto mais largo que
    /// ela mostra, medida uma vez (U6-8).
    fn item_columns(&mut self, ui: &Ui) -> [Column; 5] {
        *self.columns.get_or_insert_with(|| {
            columns_with_subdiv(subdivision_column_width(ui, SUBDIV_TITLE).max(SUBDIV_MIN_W))
        })
    }

    /// Três colunas, duas (detalhe embaixo) ou uma, pela largura mínima real da tabela. A
    /// lista vem sempre antes da tabela e do card do item (a escolha dela vale para eles
    /// no mesmo quadro, U12-3).
    fn panels(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let total = ui.available_width();
        let list_w = list_width(total);
        let columns = self.item_columns(ui);
        let table_min = Table::new(&columns, ITEM_TRAILING).min_width() + CARD_PADDING;
        let three = total - list_w - DETAIL_W - 2.0 * COLUMN_GAP;
        let two = total - list_w - COLUMN_GAP;
        if three >= table_min {
            fixed_columns(
                ui,
                &[list_w, three, DETAIL_W],
                COLUMN_GAP,
                |ui, i| match i {
                    0 => self.list_panel(ui, ctx, p),
                    1 => self.items_panel(ui, ctx, p),
                    _ => self.detail_panel(ui, ctx, p),
                },
            );
        } else if two >= table_min {
            fixed_columns(ui, &[list_w, two], COLUMN_GAP, |ui, i| match i {
                0 => self.list_panel(ui, ctx, p),
                _ => self.items_panel(ui, ctx, p),
            });
            ui.add_space(COLUMN_GAP);
            self.detail_panel(ui, ctx, p);
        } else {
            self.list_panel(ui, ctx, p);
            ui.add_space(COLUMN_GAP);
            self.items_panel(ui, ctx, p);
            ui.add_space(COLUMN_GAP);
            self.detail_panel(ui, ctx, p);
        }
    }

    /// Coluna dos setlists; escolher outro card troca a seleção (e o item) já neste quadro,
    /// antes da tabela e do card do item (U12-3).
    fn list_panel(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let chosen = self
            .list
            .show(ui, ctx, p, self.selected_setlist, &mut self.confirm);
        if let Some(id) = chosen {
            self.selected_setlist = Some(id);
            self.selected_item = None;
            let current = self.resolve_selection(ctx.view);
            self.follow_selection(ui, ctx, current);
        }
    }

    fn detail_panel(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let current = self.current;
        let texts = current.and_then(|r| self.table.texts_of(r.item));
        self.detail
            .show(ui, ctx, p, current, texts, &mut self.confirm);
    }

    // ---- tabela de itens ----------------------------------------------------------

    fn items_panel(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let view = ctx.view;
        let columns = self.item_columns(ui);
        let table = Table::new(&columns, ITEM_TRAILING);
        let Some(setlist) = self
            .selected_setlist
            .and_then(|id| view.library.setlist(id))
        else {
            card(ui, p, None, |ui| {
                ui.label(
                    RichText::new("Nenhum setlist")
                        .font(bold(16.0))
                        .color(p.text),
                );
                hint(
                    ui,
                    p,
                    "Crie um setlist na coluna ao lado ou restaure o exemplo para começar.",
                );
                restore_sample_button(ui, p, ctx.actions);
            });
            return;
        };
        let mut chose = false;
        card(ui, p, None, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(&setlist.name).font(bold(16.0)).color(p.text))
                        .truncate(),
                );
                caption(ui, p, self.counts.get(setlist.items.len()));
            });
            if setlist.items.is_empty() {
                hint(
                    ui,
                    p,
                    "Nenhum item ainda. Ajuste o metrônomo e use “Salvar configuração atual” para guardar o exercício aqui.",
                );
                return;
            }
            hint(ui, p, ITEMS_HINT);
            self.table.filter(view.library, &self.search);
            if self.table.visible().is_empty() {
                let text = self.no_match.get_by(self.search.trim(), |search| {
                    format!("Nenhum item corresponde a “{search}”.")
                });
                hint(ui, p, text);
                return;
            }
            table.show(ui, "itens", |ui, resolved| {
                table.header(ui, p, resolved);
                let row_h = ItemRow::HEIGHT + ui.spacing().item_spacing.y;
                // Altura que sobra na página sem rolagem: rolar a página não estica a lista.
                let max_h = remaining_height(ui, 20.0, MIN_VISIBLE_ROWS * row_h);
                let events = egui::ScrollArea::vertical()
                    .id_salt("itens-linhas")
                    .max_height(max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        self.item_rows(ui, ctx, p, setlist, &table, resolved)
                    })
                    .inner;
                chose = self.apply_row_events(ctx, setlist.id, events);
            });
        });
        // Um item escolhido vale já neste quadro para o card do item, desenhado depois da
        // tabela (U13-2), como a escolha de um setlist (U12-3).
        if chose {
            let current = self.resolve_selection(ctx.view);
            self.follow_selection(ui, ctx, current);
        }
    }

    /// As linhas visíveis (guardadas na tabela); devolve o que pediram neste quadro.
    fn item_rows(
        &self,
        ui: &mut Ui,
        ctx: &ScreenContext<'_, '_>,
        p: &Palette,
        setlist: &Setlist,
        table: &Table<'_>,
        resolved: Resolved,
    ) -> RowEvents {
        let loaded = ctx.view.loaded;
        let mut events = RowEvents::default();
        for row in self.table.visible() {
            let (Some(item), Some(texts)) =
                (setlist.items.get(row.index), self.table.texts(row.index))
            else {
                continue;
            };
            let r = ItemRef {
                setlist: setlist.id,
                item: item.id,
            };
            let selected = Some(item.id) == self.selected_item;
            let cells = texts.cells(p, selected || loaded == Some(r));
            let out = ItemRow {
                key: item.id,
                index: row.index,
                table,
                resolved,
                cells: &cells,
                title: &texts.name,
                selected,
                can_up: row.above.is_some(),
                can_down: row.below.is_some(),
                accessible: &texts.accessible,
                move_up: &texts.move_up,
                move_down: &texts.move_down,
            }
            .show(ui, p);
            events.collect(&out, setlist, *row, r);
        }
        events
    }

    /// Aplica o que as linhas pediram; devolve se um item foi escolhido (a seleção muda e
    /// quem a mostra precisa ser posto em dia, [`Self::follow_selection`]).
    fn apply_row_events(
        &mut self,
        ctx: &mut ScreenContext<'_, '_>,
        setlist: u64,
        events: RowEvents,
    ) -> bool {
        let chose = events
            .select
            .is_some_and(|id| self.selected_item != Some(id));
        if let Some(id) = events.select {
            self.selected_item = Some(id);
        }
        if let Some(r) = events.load {
            self.detail.flush(ctx.actions);
            ctx.actions.push(AppAction::LoadItem(r));
        }
        if let Some((item, to)) = events.move_to {
            ctx.actions
                .push(AppAction::MoveItem(ItemRef { setlist, item }, to));
        }
        chose
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use application::AppController;
    use egui::{Event, Key, Rect};

    use super::*;
    use crate::router::ScreenId;
    use crate::testkit::{
        AppHarness, ScreenHarness, TestController, ViewTweak, add_setlist, buttons_labeled,
        controller, line_segments, nodes_labeled, nodes_where, rect_shapes,
    };

    impl crate::testkit::ScreenKind for SetlistsScreen {
        const ID: Option<crate::router::ScreenId> = Some(crate::router::ScreenId::Setlists);
    }

    type Harness = ScreenHarness<SetlistsScreen>;

    fn screen_harness(ctl: AppController) -> Harness {
        ScreenHarness::new(ctl, SetlistsScreen::default(), 1600.0, 900.0)
    }

    fn focus(h: &mut Harness, field: &str) {
        h.ui.ctx().memory_mut(|m| m.request_focus(field_id(field)));
        h.frame();
    }

    fn type_text(h: &mut Harness, text: &str) -> Vec<AppAction> {
        h.ui.push(Event::Text(text.to_owned()));
        h.frame()
    }

    fn notes_of(h: &Harness, r: ItemRef) -> String {
        h.ctl
            .view(Instant::now())
            .library
            .item(r)
            .map(|i| i.preset.notes.clone())
            .unwrap_or_default()
    }

    fn two_items() -> (AppController, Vec<ItemRef>) {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Primeiro", "Segundo"]);
        assert_eq!(refs.len(), 2);
        (ctl, refs)
    }

    /// A moldura inteira na tela 4.
    fn app_on_setlists(ctl: AppController) -> AppHarness {
        app_on_setlists_sized(ctl, egui::vec2(1600.0, 900.0))
    }

    fn app_on_setlists_sized(mut ctl: AppController, size: egui::Vec2) -> AppHarness {
        ctl.dispatch(
            AppAction::SetScreen(ScreenId::Setlists.key().to_owned()),
            Instant::now(),
        );
        AppHarness::new(ctl, size)
    }

    fn order(h: &AppHarness, setlist: u64) -> Vec<u64> {
        h.shell
            .controller()
            .view(Instant::now())
            .library
            .setlist(setlist)
            .map(|s| s.items.iter().map(|i| i.id).collect())
            .unwrap_or_default()
    }

    /// Botões ↑ (`"para cima"`) ou ↓ (`"para baixo"`) das linhas, de cima para baixo.
    fn move_buttons(out: &egui::FullOutput, direction: &str) -> Vec<Rect> {
        let suffix = format!("” {direction}");
        nodes_where(out, |l| l.starts_with("Mover “") && l.ends_with(&suffix))
    }

    /// Linha da tabela pelo número (“1. …”).
    fn row(out: &egui::FullOutput, number: usize) -> Rect {
        nodes_where(out, |l| l.starts_with(&format!("{number}. ")))
            .first()
            .copied()
            .expect("linha")
    }

    /// No quadro em que o clique noutro card de setlist é solto, a tabela e o card do item,
    /// desenhados depois da lista, já mostram o setlist novo: linhas com os nomes dele, nada
    /// do anterior (U12-3).
    #[test]
    fn choosing_a_setlist_shows_its_items_in_the_same_frame() {
        let mut ctl = controller();
        add_setlist(&mut ctl, "Ensaio", &["Primeiro", "Segundo"]);
        add_setlist(&mut ctl, "Show", &["Abertura", "Final"]);
        let mut h = screen_harness(ctl);
        let card = |out: &egui::FullOutput, name: &str| {
            nodes_where(out, |l| l.starts_with(&format!("{name}, ")))[0]
        };
        // Os nomes das linhas, pelos rótulos de ↓ (de cima para baixo).
        let names = |out: &egui::FullOutput| -> Vec<String> {
            let mut rows: Vec<(f32, String)> = crate::testkit::labeled_rects(out)
                .into_iter()
                .filter_map(|(l, rect)| {
                    let name = l.strip_prefix("Mover “")?.strip_suffix("” para baixo")?;
                    Some((rect.top(), name.to_owned()))
                })
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            rows.into_iter().map(|(_, name)| name).collect()
        };
        let out = h.frame_with(&ViewTweak::default()).1;
        h.click(card(&out, "Ensaio"));
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(names(&out), ["Primeiro", "Segundo"]);
        // Pressiona num quadro e solta no seguinte: o da soltura é o da escolha.
        let at = card(&out, "Show").center();
        h.ui.click_events(at, true);
        h.frame();
        h.ui.click_events(at, false);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(names(&out), ["Abertura", "Final"], "linhas do setlist novo");
        let painted = crate::testkit::text_shapes(&out);
        for old in ["Primeiro", "Segundo"] {
            assert!(!painted.iter().any(|t| t == old), "{old}: {painted:?}");
        }
        assert!(painted.iter().any(|t| t == "Abertura"), "{painted:?}");
    }

    /// No quadro em que o clique noutro item é solto, o card “Item selecionado”, desenhado
    /// depois da tabela, já mostra o item novo (U13-2).
    #[test]
    fn choosing_an_item_shows_it_in_the_detail_in_the_same_frame() {
        let mut ctl = controller();
        add_setlist(&mut ctl, "Ensaio", &["Alfa", "Beta"]);
        let mut h = screen_harness(ctl);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let name = |out: &egui::FullOutput| crate::testkit::text_value(out, "Nome do item");
        assert_eq!(
            name(&out).as_deref(),
            Some("Beta"),
            "o item salvo por último"
        );
        // Pressiona num quadro e solta no seguinte: o da soltura é o da escolha.
        let at = row(&out, 1).center();
        h.ui.click_events(at, true);
        h.frame();
        h.ui.click_events(at, false);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            name(&out).as_deref(),
            Some("Alfa"),
            "o item novo no mesmo quadro"
        );
    }

    #[test]
    fn pending_notes_go_to_the_previous_item_before_reloading() {
        let (ctl, refs) = two_items();
        let mut h = screen_harness(ctl);
        h.frame();
        h.screen.selected_item = Some(refs[0].item);
        h.frame();
        focus(&mut h, "anotacoes");
        assert!(
            type_text(&mut h, "ensaiar devagar").is_empty(),
            "ainda editando"
        );
        h.screen.selected_item = Some(refs[1].item);
        let actions = h.frame();
        assert_eq!(
            actions.first(),
            Some(&AppAction::EditItemNotes(
                refs[0],
                "ensaiar devagar".to_owned()
            )),
            "o pendente vai para o item anterior antes de recarregar"
        );
        h.dispatch(actions);
        assert_eq!(notes_of(&h, refs[0]), "ensaiar devagar");
        assert!(
            h.screen.detail.notes_buffer().text_mut().is_empty(),
            "buffer recarregado com o item novo"
        );
    }

    #[test]
    fn flush_sends_every_dirty_buffer() {
        let (ctl, refs) = two_items();
        let mut h = screen_harness(ctl);
        h.frame();
        h.screen.selected_item = Some(refs[0].item);
        h.frame();
        focus(&mut h, "anotacoes");
        type_text(&mut h, "anotação pendente");
        let mut actions = Vec::new();
        h.screen.flush(&mut actions);
        assert_eq!(
            actions,
            vec![AppAction::EditItemNotes(
                refs[0],
                "anotação pendente".to_owned()
            )]
        );
        let mut again = Vec::new();
        h.screen.flush(&mut again);
        assert!(again.is_empty(), "enviado uma vez só");
    }

    #[test]
    fn clean_buffers_follow_external_renames() {
        let (ctl, refs) = two_items();
        let mut h = screen_harness(ctl);
        h.frame();
        h.screen.selected_item = Some(refs[0].item);
        h.frame();
        h.dispatch(vec![
            AppAction::RenameItem(refs[0], "Renomeado fora".to_owned()),
            AppAction::RenameSetlist(refs[0].setlist, "Show".to_owned()),
        ]);
        h.frame();
        assert_eq!(h.screen.detail.name_buffer().text_mut(), "Renomeado fora");
        assert_eq!(h.screen.list.name_buffer().text_mut(), "Show");
    }

    #[test]
    fn enter_elsewhere_does_not_resend_the_setlist_rename() {
        let (ctl, _) = two_items();
        let mut h = screen_harness(ctl);
        h.frame();
        h.screen.list.open_rename();
        focus(&mut h, "nome-setlist");
        type_text(&mut h, " 2");
        // O foco vai para as anotações: o campo de renomear perde o foco e envia uma vez.
        h.ui.ctx()
            .memory_mut(|m| m.request_focus(field_id("anotacoes")));
        let sent = h.frame();
        let renames = |a: &[AppAction]| {
            a.iter()
                .filter(|a| matches!(a, AppAction::RenameSetlist(..)))
                .count()
        };
        assert_eq!(renames(&sent), 1);
        assert!(!h.screen.list.renaming(), "o campo fecha ao perder o foco");
        // Sem despachar (o controlador ainda não aplicou), Enter em outro campo não reenvia.
        h.ui.press_key(Key::Enter);
        assert_eq!(renames(&h.frame()), 0);
        h.ui.press_key(Key::Enter);
        assert_eq!(renames(&h.frame()), 0);
    }

    /// Esc no renomear descarta o nome digitado e fecha sem enviar; Enter e Tab enviam
    /// uma vez (U9-5, `FieldExit`; o Tab, U10-7).
    #[test]
    fn escape_cancels_the_setlist_rename_and_enter_confirms_it() {
        let renames = |a: &[AppAction]| {
            a.iter()
                .filter(|a| matches!(a, AppAction::RenameSetlist(..)))
                .cloned()
                .collect::<Vec<_>>()
        };
        for (key, sent) in [(Key::Escape, false), (Key::Enter, true), (Key::Tab, true)] {
            let (ctl, refs) = two_items();
            let mut h = screen_harness(ctl);
            h.frame();
            h.screen.list.open_rename();
            focus(&mut h, "nome-setlist");
            assert!(type_text(&mut h, " 2").is_empty(), "ainda editando");
            h.ui.press_key(key);
            let mut actions = h.frame();
            actions.extend(h.frame());
            assert!(!h.screen.list.renaming(), "{key:?} fecha o campo");
            let expected = if sent {
                vec![AppAction::RenameSetlist(
                    refs[0].setlist,
                    "Ensaio 2".to_owned(),
                )]
            } else {
                Vec::new()
            };
            assert_eq!(renames(&actions), expected, "{key:?}");
            if !sent {
                assert_eq!(h.screen.list.name_buffer().text_mut(), "Ensaio");
                assert_eq!(h.screen.list.name_buffer().take_pending(), None);
            }
        }
    }

    /// No nome do item e nas anotações, Esc descarta a edição sem enviar; Enter (no nome)
    /// e Tab (nos dois) enviam (U9-5, `FieldExit`; o Tab, U10-7).
    #[test]
    fn escape_cancels_the_item_edits() {
        for (field, key, sent) in [
            ("nome-item", Key::Escape, false),
            ("nome-item", Key::Enter, true),
            ("nome-item", Key::Tab, true),
            ("anotacoes", Key::Escape, false),
            ("anotacoes", Key::Tab, true),
        ] {
            let (ctl, refs) = two_items();
            let mut h = screen_harness(ctl);
            h.frame();
            h.screen.selected_item = Some(refs[0].item);
            h.frame();
            focus(&mut h, field);
            assert!(type_text(&mut h, " novo").is_empty(), "ainda editando");
            h.ui.press_key(key);
            let mut actions = h.frame();
            actions.extend(h.frame());
            let edits: Vec<&AppAction> = actions
                .iter()
                .filter(|a| matches!(a, AppAction::RenameItem(..) | AppAction::EditItemNotes(..)))
                .collect();
            if sent {
                let expected = if field == "nome-item" {
                    AppAction::RenameItem(refs[0], "Primeiro novo".to_owned())
                } else {
                    AppAction::EditItemNotes(refs[0], " novo".to_owned())
                };
                assert_eq!(edits, vec![&expected], "{field} {key:?}");
            } else {
                assert!(edits.is_empty(), "{field} {key:?}: {edits:?}");
                let (buffer, saved) = if field == "nome-item" {
                    (h.screen.detail.name_buffer(), "Primeiro")
                } else {
                    (h.screen.detail.notes_buffer(), "")
                };
                assert_eq!(buffer.text_mut(), saved, "{field}");
                assert_eq!(buffer.take_pending(), None, "{field}");
            }
        }
    }

    #[test]
    fn rename_icon_opens_the_field_with_focus() {
        let (ctl, _) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        let pencil = nodes_labeled(&out, "Renomear setlist");
        assert_eq!(pencil.len(), 1, "só no setlist selecionado");
        h.click(pencil[0]);
        assert_eq!(
            h.ctx().memory(|m| m.focused()),
            Some(field_id("nome-setlist")),
            "o campo abre com o foco"
        );
    }

    /// Fechar o renomear pelo lápis envia o nome digitado no mesmo quadro, uma vez só, e
    /// deixa o buffer limpo (sem renomeação “fantasma” depois — U3-1).
    #[test]
    fn closing_the_rename_with_the_pencil_sends_the_name() {
        let (ctl, refs) = two_items();
        let mut h = screen_harness(ctl);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let pencil = nodes_labeled(&out, "Renomear setlist")[0];
        h.click(pencil);
        h.frame();
        assert!(h.screen.list.renaming(), "o lápis abriu o campo");
        assert_eq!(
            h.ui.ctx().memory(|m| m.focused()),
            Some(field_id("nome-setlist"))
        );
        assert!(type_text(&mut h, " ao vivo").is_empty(), "ainda editando");
        let renames = |a: &[AppAction]| {
            a.iter()
                .filter(|a| matches!(a, AppAction::RenameSetlist(..)))
                .cloned()
                .collect::<Vec<_>>()
        };
        // Pressiona num quadro e solta no outro: o clique (e o envio) sai no da soltura.
        h.ui.click_events(pencil.center(), true);
        let pressed = h.frame();
        h.ui.click_events(pencil.center(), false);
        let released = h.frame();
        assert!(
            renames(&pressed).is_empty(),
            "nada antes do clique: {pressed:?}"
        );
        assert_eq!(
            renames(&released),
            vec![AppAction::RenameSetlist(
                refs[0].setlist,
                "Ensaio ao vivo".to_owned()
            )],
            "um único envio, no quadro do clique"
        );
        assert!(!h.screen.list.renaming(), "o lápis fechou o campo");
        assert_eq!(
            h.screen.list.name_buffer().take_pending(),
            None,
            "buffer limpo"
        );
        for _ in 0..3 {
            assert!(renames(&h.frame()).is_empty(), "sem envio fantasma depois");
        }
    }

    /// A moldura na tela 4 com um setlist longo (a lista rola), na largura dada.
    fn long_setlist_at(width: f32) -> AppHarness {
        let mut ctl = controller();
        let names: Vec<String> = (1..=18).map(|i| format!("Exercício {i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        add_setlist(&mut ctl, "Longo", &names);
        let now = Instant::now();
        let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
        for id in ids {
            ctl.dispatch(AppAction::DismissNotice(id), now);
        }
        app_on_setlists_sized(ctl, egui::vec2(width, 860.0))
    }

    /// Com o detalhe embaixo (900 e 1024 px), rolar a página não estica a lista e o
    /// detalhe do item é alcançável (U3-2).
    #[test]
    fn page_scroll_keeps_the_list_height_and_reaches_the_detail() {
        for width in [900.0, 1024.0] {
            let mut h = long_setlist_at(width);
            let out = h.settle();
            // Distância entre a 1ª linha e o detalhe: muda se a lista crescer.
            let span = |out: &egui::FullOutput| {
                let load = buttons_labeled(out, "Carregar no metrônomo")[0];
                load.top() - row(out, 1).top()
            };
            let before = span(&out);
            let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
            assert!(content > viewport + 0.5, "a página rola a {width} px");
            for offset in [(content - viewport) / 2.0, content] {
                h.shell.scroll_page_to(offset);
                let out = h.settle();
                assert!(
                    (span(&out) - before).abs() < 0.5,
                    "a {width} px a lista não cresce com a rolagem: {before} → {}",
                    span(&out)
                );
            }
            let out = h.settle();
            let load = buttons_labeled(&out, "Carregar no metrônomo")[0];
            assert!(
                load.bottom() <= 860.0 && load.top() >= 0.0,
                "a {width} px o detalhe é alcançável: {load:?}"
            );
        }
    }

    #[test]
    fn new_setlist_field_has_a_fixed_id_and_enter_creates() {
        let (ctl, _) = two_items();
        let mut h = screen_harness(ctl);
        h.frame();
        focus(&mut h, "novo-setlist");
        type_text(&mut h, "Show");
        assert_eq!(
            h.ui.ctx().memory(|m| m.focused()),
            Some(field_id("novo-setlist")),
            "o foco continua no campo enquanto digita"
        );
        h.ui.press_key(Key::Enter);
        let actions = h.frame();
        assert!(actions.contains(&AppAction::CreateSetlist("Show".to_owned())));
    }

    #[test]
    fn up_button_of_a_row_moves_the_item() {
        let (ctl, refs) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        let ups = move_buttons(&out, "para cima");
        assert_eq!(ups.len(), 2, "um ↑ por linha");
        assert_eq!(
            nodes_labeled(&out, &ItemRow::move_label("Segundo", -1)).len(),
            1,
            "o rótulo diz qual item sobe"
        );
        h.click(ups[1]);
        assert_eq!(
            order(&h, refs[0].setlist),
            vec![refs[1].item, refs[0].item],
            "o ↑ recebeu o clique"
        );
    }

    #[test]
    fn down_button_works_with_short_and_long_clicks() {
        for frames in [1usize, 6] {
            let (ctl, refs) = two_items();
            let mut h = app_on_setlists(ctl);
            let out = h.settle();
            let downs = move_buttons(&out, "para baixo");
            h.click_held(downs[0], frames);
            assert_eq!(
                order(&h, refs[0].setlist),
                vec![refs[1].item, refs[0].item],
                "segurando {}",
                Noun::new("quadro", "quadros").count(frames)
            );
        }
    }

    #[test]
    fn dragging_a_row_onto_another_moves_it() {
        let (ctl, refs) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        let (first, second) = (row(&out, 1), row(&out, 2));
        let from = egui::pos2(second.left() + 60.0, second.center().y);
        let to = egui::pos2(first.left() + 60.0, first.center().y);
        h.drag(from, to);
        assert_eq!(
            order(&h, refs[0].setlist),
            vec![refs[1].item, refs[0].item],
            "arrastar reordena"
        );
    }

    /// Arrastar para baixo: [A,B,C,D], A sobre C → [B,C,A,D]; a marca fica entre C e D,
    /// onde o item vai parar (U2-3).
    #[test]
    fn dragging_down_marks_below_the_target_where_the_item_lands() {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["A", "B", "C", "D"]);
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        let (a, c, d) = (row(&out, 1), row(&out, 3), row(&out, 4));
        let from = egui::pos2(a.left() + 60.0, a.center().y);
        let to = egui::pos2(c.left() + 60.0, c.center().y);
        let held = h.hold_drag(from, to);
        let accent = h.shell.palette().accent_graphic;
        let marks: Vec<f32> = line_segments(&held)
            .into_iter()
            .filter(|(pts, stroke)| {
                stroke.color == accent
                    && (stroke.width - 2.0).abs() < 0.01
                    && (pts[0].y - pts[1].y).abs() < 0.01
            })
            .map(|(pts, _)| pts[0].y)
            .collect();
        assert_eq!(marks.len(), 1, "uma marca de inserção: {marks:?}");
        assert!(
            marks[0] > c.bottom() - 0.5 && marks[0] < d.top() + 0.5,
            "marca entre C ({c:?}) e D ({d:?}): {}",
            marks[0]
        );
        h.release(to);
        let ids: Vec<u64> = refs.iter().map(|r| r.item).collect();
        assert_eq!(
            order(&h, refs[0].setlist),
            vec![ids[1], ids[2], ids[0], ids[3]]
        );
    }

    /// Com busca mostrando itens não adjacentes, ↓ troca com o vizinho visível (U2-4).
    #[test]
    fn with_a_search_moves_swap_visible_neighbors() {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Alfa", "Beta", "Alfa 2", "Gama"]);
        let ids: Vec<u64> = refs.iter().map(|r| r.item).collect();
        let mut h = app_on_setlists(ctl);
        h.settle();
        h.ctx().memory_mut(|m| m.request_focus(field_id("busca")));
        h.frame();
        h.push(Event::Text("alfa".to_owned()));
        h.frame();
        let out = h.settle();
        let downs = move_buttons(&out, "para baixo");
        assert_eq!(downs.len(), 2, "só as linhas visíveis");
        h.click(downs[0]);
        assert_eq!(
            order(&h, refs[0].setlist),
            vec![ids[1], ids[2], ids[0], ids[3]],
            "Alfa passa para depois de Alfa 2 (o vizinho visível)"
        );
        let out = h.settle();
        let ups = move_buttons(&out, "para cima");
        h.click(ups[1]);
        assert_eq!(
            order(&h, refs[0].setlist),
            vec![ids[1], ids[0], ids[2], ids[3]],
            "e volta para antes dele com ↑"
        );
    }

    #[test]
    fn notes_are_saved_on_exit() {
        let (ctl, refs) = two_items();
        let mut h = app_on_setlists(ctl);
        h.settle();
        h.ctx()
            .memory_mut(|m| m.request_focus(field_id("anotacoes")));
        h.frame();
        h.push(Event::Text("fechar sem perder".to_owned()));
        h.frame();
        h.shell.on_exit();
        let view = h.shell.controller().view(Instant::now());
        // O item carregado (o último salvo) é o selecionado ao abrir a tela.
        let notes = view.library.item(refs[1]).map(|i| i.preset.notes.as_str());
        assert_eq!(notes, Some("fechar sem perder"));
    }

    /// Sem setlists: orientação e “Restaurar exemplo” recria o setlist de exemplo (P7).
    #[test]
    fn empty_library_offers_to_restore_the_sample() {
        let mut h = app_on_setlists(TestController::new().build());
        let out = h.settle();
        let restore = nodes_labeled(&out, "Restaurar exemplo");
        assert_eq!(restore.len(), 2, "na lista e no estado vazio dos itens");
        h.click(restore[0]);
        let view = h.shell.controller().view(Instant::now());
        let names: Vec<&str> = view
            .library
            .setlists()
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, vec![domain::SAMPLE_SETLIST]);
    }

    /// Pelo teclado, a confirmação de excluir recebe o foco em “Cancelar” (a opção segura):
    /// Esc cancela e devolve o foco ao botão que abriu; o 1º Tab vai a “Confirmar” e só o
    /// Enter nele exclui (U10-1).
    #[test]
    fn delete_confirmation_takes_the_keyboard_focus() {
        use crate::testkit::{focus_request, focused_label, node_ids_labeled};
        let (ctl, refs) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        let delete = node_ids_labeled(&out, "Excluir setlist");
        assert_eq!(delete.len(), 1);
        h.push(focus_request(delete[0]));
        let out = h.settle();
        assert_eq!(focused_label(&out).as_deref(), Some("Excluir setlist"));
        let exists = |h: &AppHarness| {
            h.shell
                .controller()
                .view(Instant::now())
                .library
                .setlist(refs[0].setlist)
                .is_some()
        };
        // Esc cancela e o foco volta ao botão.
        let out = h.press(Key::Enter);
        assert_eq!(buttons_labeled(&out, "Confirmar").len(), 1, "abriu");
        assert_eq!(focused_label(&out).as_deref(), Some("Cancelar"));
        let out = h.press(Key::Escape);
        assert!(buttons_labeled(&out, "Confirmar").is_empty(), "fechou");
        assert!(exists(&h), "Esc não exclui");
        assert_eq!(focused_label(&out).as_deref(), Some("Excluir setlist"));
        // Enter abre de novo; Tab vai de “Cancelar” a “Confirmar”; Enter exclui.
        let out = h.press(Key::Enter);
        assert_eq!(focused_label(&out).as_deref(), Some("Cancelar"));
        let out = h.press(Key::Tab);
        assert_eq!(focused_label(&out).as_deref(), Some("Confirmar"));
        assert!(exists(&h), "nada antes do Enter");
        h.press(Key::Enter);
        assert!(!exists(&h), "Enter em “Confirmar” exclui");
    }

    /// Pelo teclado, o ↑ que leva o item à 1ª linha passa o foco ao ↓ do mesmo item em vez
    /// de perdê-lo ao se desabilitar (U12-4).
    #[test]
    fn moving_up_to_the_first_row_hands_the_focus_to_move_down() {
        use crate::testkit::focused_label;
        let (ctl, refs) = two_items();
        let mut h = app_on_setlists(ctl);
        h.focus("Mover “Segundo” para cima");
        let out = h.press(Key::Enter);
        assert_eq!(
            order(&h, refs[0].setlist),
            [refs[1].item, refs[0].item],
            "subiu para a 1ª linha"
        );
        assert_eq!(
            crate::testkit::is_disabled(&out, "Mover “Segundo” para cima"),
            Some(true)
        );
        assert_eq!(
            focused_label(&out).as_deref(),
            Some("Mover “Segundo” para baixo")
        );
    }

    /// Excluir pede confirmação dizendo que não tem volta e que o exemplo volta (P7).
    #[test]
    fn deleting_a_setlist_asks_first() {
        let (ctl, refs) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        h.click(nodes_labeled(&out, "Excluir setlist")[0]);
        let out = h.settle();
        let question = nodes_where(&out, |l| l.starts_with("Excluir o setlist “Ensaio”"));
        assert_eq!(question.len(), 1, "a confirmação abriu");
        let text = crate::testkit::labeled_rects(&out)
            .into_iter()
            .map(|(l, _)| l)
            .find(|l| l.starts_with("Excluir o setlist"))
            .unwrap_or_default();
        assert!(
            text.contains("não pode ser desfeito") && text.contains("restaurado"),
            "{text}"
        );
        assert!(
            h.shell
                .controller()
                .view(Instant::now())
                .library
                .setlist(refs[0].setlist)
                .is_some(),
            "nada é excluído antes de confirmar"
        );
        h.click(buttons_labeled(&out, "Confirmar")[0]);
        assert!(
            h.shell
                .controller()
                .view(Instant::now())
                .library
                .setlist(refs[0].setlist)
                .is_none()
        );
    }

    /// A moldura na tela 4 com o setlist de exemplo, na largura dada (altura padrão).
    fn sample_on_setlists(width: f32) -> (AppHarness, egui::FullOutput) {
        let mut ctl = TestController::new().build();
        let now = Instant::now();
        ctl.dispatch(AppAction::RestoreSampleSetlist, now);
        let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
        for id in ids {
            ctl.dispatch(AppAction::DismissNotice(id), now);
        }
        ctl.dispatch(
            AppAction::SetScreen(ScreenId::Setlists.key().to_owned()),
            now,
        );
        let mut h = AppHarness::new(ctl, egui::vec2(width, crate::WINDOW_SIZE.y));
        let out = h.settle();
        (h, out)
    }

    /// Campos de uma linha com a altura dos botões vizinhos e centralizados com eles (Q7).
    #[test]
    fn single_line_fields_match_the_buttons_beside_them() {
        let (h, out) = sample_on_setlists(crate::WINDOW_SIZE.x);
        let p = h.shell.palette();
        let painted: Vec<Rect> = rect_shapes(&out)
            .into_iter()
            .filter(|r| r.fill == p.field && r.stroke.color == p.control_border)
            .map(|r| r.rect)
            .collect();
        // A moldura de cada campo é o menor retângulo pintado que contém o texto editável.
        let frame_of = |input: Rect| {
            painted
                .iter()
                .copied()
                .filter(|f| f.contains_rect(input))
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .unwrap_or_else(|| panic!("moldura de {input:?}"))
        };
        let single: Vec<Rect> = crate::testkit::nodes(&out)
            .into_iter()
            .filter(|n| n.role == egui::accesskit::Role::TextInput)
            .map(|n| frame_of(n.rect))
            .collect();
        assert!(
            single.len() >= 3,
            "busca, novo setlist e nome do item: {single:?}"
        );
        for field in &single {
            assert!(
                (field.height() - TARGET).abs() < 0.5,
                "uma linha: {field:?}"
            );
        }
        for label in ["Importar", "Criar setlist"] {
            let button = buttons_labeled(&out, label)[0];
            let field = single
                .iter()
                .copied()
                .find(|f| {
                    f.right() <= button.left() && (f.center().y - button.center().y).abs() < 8.0
                })
                .unwrap_or_else(|| panic!("campo ao lado de {label}: {single:?}"));
            assert!(
                (field.height() - button.height()).abs() < 0.5
                    && (field.center().y - button.center().y).abs() < 0.5,
                "{label}: campo {field:?} × botão {button:?}"
            );
        }
    }

    /// Na moldura a 1280 px, com o setlist `setlist` e o item `item`: quantos nós dizem
    /// `label` a mais com o mouse parado sobre o primeiro nó cujo nome começa com `target`
    /// (1: a dica com o texto completo; 0: sem dica).
    fn hint_count(setlist: &str, item: &str, target: &str, label: &str) -> usize {
        let mut ctl = controller();
        add_setlist(&mut ctl, setlist, &[item]);
        let mut h = app_on_setlists_sized(ctl, crate::WINDOW_SIZE);
        let out = h.settle();
        let before = nodes_labeled(&out, label).len();
        let rect = nodes_where(&out, |l| l.starts_with(target))
            .first()
            .copied()
            .unwrap_or_else(|| panic!("{target}"));
        h.push(Event::PointerMoved(rect.center()));
        let mut out = h.frame();
        // O tooltip só abre com o mouse parado (o tempo do egui anda 1/60 s por quadro).
        for _ in 0..60 {
            out = h.frame();
        }
        nodes_labeled(&out, label).len() - before
    }

    /// O nome do setlist cortado no card mostra o nome inteiro no hover; sem corte, sem
    /// dica (U11-4).
    #[test]
    fn cut_setlist_name_shows_the_full_name_on_hover() {
        let long = "Repertório completo do recital de formatura de piano, segunda parte";
        let entry = format!("{long}, ");
        assert_eq!(hint_count(long, "Item", &entry, long), 1, "a dica");
        assert_eq!(hint_count("Ensaio", "Item", "Ensaio, ", "Ensaio"), 0);
    }

    /// A linha de item com o nome cortado a 1280 px mostra o texto completo no hover; sem
    /// corte, sem dica (U10-5, U11-8).
    #[test]
    fn cut_item_row_shows_the_full_text_on_hover() {
        let hint = |name: &str| {
            let row = format!("1. {name}, ");
            let mut ctl = controller();
            add_setlist(&mut ctl, "Ensaio", &[name]);
            let mut h = app_on_setlists_sized(ctl, crate::WINDOW_SIZE);
            let out = h.settle();
            let label = crate::testkit::nodes(&out)
                .into_iter()
                .find_map(|n| n.label.filter(|l| l.starts_with(&row)))
                .unwrap_or_else(|| panic!("linha de {name}"));
            hint_count("Ensaio", name, &row, &label)
        };
        let long = "Estudo de independência das mãos com acentos deslocados e ghost notes";
        assert_eq!(hint(long), 1, "nome cortado: a dica");
        assert_eq!(hint("Curto"), 0, "sem corte, sem dica");
    }

    /// A 1280 px: três colunas e o nome do setlist de exemplo inteiro (Q8); em janela
    /// estreita tudo empilha.
    #[test]
    fn setlist_column_shows_the_sample_name_in_full() {
        let (_, out) = sample_on_setlists(crate::WINDOW_SIZE.x);
        let list = nodes_labeled(&out, "SETLISTS")[0];
        let detail = nodes_labeled(&out, "ITEM SELECIONADO")[0];
        assert!(
            (list.top() - detail.top()).abs() < 1.0,
            "três colunas: {list:?} {detail:?}"
        );
        let texts = crate::testkit::text_shapes(&out);
        assert!(
            texts.iter().any(|t| t == domain::SAMPLE_SETLIST),
            "{texts:?}"
        );
        let elided = crate::testkit::elided_texts(&out);
        assert!(
            !elided.iter().any(|t| t == domain::SAMPLE_SETLIST),
            "nome cortado: {elided:?}"
        );
        let wide = sample_on_setlists(1920.0).1;
        let entry = format!("{}, ", domain::SAMPLE_SETLIST);
        let wide_list = nodes_where(&wide, |l| l.starts_with(&entry))[0];
        let normal_list = nodes_where(&out, |l| l.starts_with(&entry))[0];
        assert!(
            wide_list.width() > normal_list.width() + 20.0,
            "cresce com a janela"
        );
        let (_, narrow) = sample_on_setlists(900.0);
        let list = nodes_labeled(&narrow, "SETLISTS")[0];
        let detail = nodes_labeled(&narrow, "ITEM SELECIONADO")[0];
        assert!(detail.top() > list.bottom(), "empilhado a 900 px");
    }

    /// A dica da tabela fala dos botões ↑ ↓ (as setas do teclado são ±1 BPM) e cabe numa
    /// linha de 1024 a 1920 px (U8-5).
    #[test]
    fn items_hint_names_the_row_buttons_on_one_line() {
        assert!(ITEMS_HINT.contains("(ou botões ↑ ↓)"));
        for width in [1024.0, crate::WINDOW_SIZE.x, 1920.0] {
            let (_, out) = sample_on_setlists(width);
            let hint = nodes_labeled(&out, ITEMS_HINT);
            assert_eq!(hint.len(), 1, "a {width} px");
            assert!(
                hint[0].height() < 20.0,
                "uma linha a {width} px: {:?}",
                hint[0]
            );
        }
    }

    #[test]
    fn rows_are_comfortable_and_aligned() {
        let (ctl, _) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        let (first, second) = (row(&out, 1), row(&out, 2));
        assert!(first.height() >= ItemRow::HEIGHT - 0.5, "{first:?}");
        assert!(
            (first.left() - second.left()).abs() < 0.5,
            "colunas alinhadas"
        );
    }

    /// Selecionado o “Shuffle blues” do exemplo (12/8 ♩.), o card do item mostra
    /// “12/8 (♩.)” inteiro, com as fontes do app, de 1024 a 1600 px: as caixas têm a
    /// largura do conteúdo (U5-2).
    #[test]
    fn item_card_shows_a_dotted_meter_in_full() {
        for width in [1024.0, crate::WINDOW_SIZE.x, 1600.0] {
            let (mut h, out) = sample_on_setlists(width);
            let row = nodes_where(&out, |l| l.contains(". Shuffle blues, "))[0];
            h.click(row);
            let mut out = h.settle();
            // Em janela estreita o detalhe fica embaixo: rola até ele.
            let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
            if content > viewport {
                h.shell.scroll_page_to(content);
                out = h.settle();
            }
            let texts = crate::testkit::text_shapes(&out);
            assert!(
                texts.iter().filter(|t| *t == "12/8 (♩.)").count() >= 2,
                "tabela e card a {width} px: {texts:?}"
            );
            // Os nomes compridos da tabela são cortados de propósito; BPM, compasso e
            // subdivisão (da tabela e do card) nunca.
            let elided = crate::testkit::elided_texts(&out);
            let cut: Vec<&String> = elided
                .iter()
                .filter(|t| t.starts_with(char::is_numeric) || t.as_str() == "♪♪♪")
                .collect();
            assert!(cut.is_empty(), "cortado a {width} px: {cut:?}");
        }
    }

    /// A coluna SUBDIV. cabe os nomes sem glifo (“Semifusas” no 4/16, “Semicolch.” no 12/16
    /// pontuado) sem cortar, na janela padrão e na mínima (U6-8).
    #[test]
    fn subdivision_column_fits_names_without_glyph() {
        for width in [900.0, 1280.0] {
            let mut ctl = controller();
            let now = Instant::now();
            for (num, den, sub) in [
                (4, 16, domain::Subdivision::Sixteenth),
                (12, 16, domain::Subdivision::Triplet),
            ] {
                let mut preset = ctl.view(now).preset.clone();
                preset.choose_signature(domain::TimeSignature::new(num, den));
                preset.set_subdivision(sub);
                ctl.dispatch(AppAction::EditPreset(Box::new(preset)), now);
                add_setlist(&mut ctl, &format!("{num}/{den}"), &["Item"]);
            }
            let mut h = app_on_setlists_sized(ctl, egui::vec2(width, 860.0));
            // Os dois setlists, um de cada vez: cada nome aparece inteiro.
            let mut seen = Vec::new();
            for name in ["4/16, ", "12/16, "] {
                let out = h.settle();
                h.click(nodes_where(&out, |l| l.starts_with(name))[0]);
                let out = h.settle();
                let elided = crate::testkit::elided_texts(&out);
                assert!(
                    !elided.iter().any(|t| t.starts_with("Semi")),
                    "a {width} px: {elided:?}"
                );
                seen.extend(crate::testkit::text_shapes(&out));
            }
            for full in ["Semifusas", "Semicolch."] {
                assert!(seen.iter().any(|t| t == full), "{full} a {width} px");
            }
        }
    }

    /// O lápis do setlist selecionado diz o que faz agora: “Renomear setlist” fechado,
    /// “Concluir renomear” com o campo aberto (U6-12).
    #[test]
    fn rename_pencil_is_named_by_its_state() {
        let (ctl, _) = two_items();
        let mut h = app_on_setlists(ctl);
        let out = h.settle();
        assert!(nodes_labeled(&out, "Concluir renomear").is_empty());
        h.click(nodes_labeled(&out, "Renomear setlist")[0]);
        let out = h.settle();
        assert!(nodes_labeled(&out, "Renomear setlist").is_empty());
        let finish = nodes_labeled(&out, "Concluir renomear");
        assert_eq!(finish.len(), 1, "aberto, o lápis conclui");
        h.click(finish[0]);
        let out = h.settle();
        assert_eq!(nodes_labeled(&out, "Renomear setlist").len(), 1, "fechou");
    }
}
