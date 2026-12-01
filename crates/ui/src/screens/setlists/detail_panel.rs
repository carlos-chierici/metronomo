//! Card do item selecionado: nome, “Carregar no metrônomo” e as seções dados, rotinas e
//! anotações, com duplicar e excluir.

use application::AppAction;
use domain::{ItemRef, SetlistItem, SetlistLibrary};
use egui::{Id, RichText, Ui, vec2};

use super::field_id;
use crate::context::ScreenContext;
use crate::screens::edit_buffer::{EditBuffer, FieldExit};
use crate::screens::item_table::RowTexts;
use crate::screens::save_dialog::Confirm;
use crate::theme::{Palette, font};
use crate::widgets::icons::Icon;
use crate::widgets::{Button, Card, TextField, Tone, card, hint, section_title, value_boxes};

/// Painel do item selecionado, com os buffers do nome e das anotações (§4.0).
#[derive(Default)]
pub(super) struct ItemDetailPanel {
    item_name: EditBuffer<ItemRef>,
    notes: EditBuffer<ItemRef>,
}

impl ItemDetailPanel {
    /// Envia o pendente do item anterior antes de recarregar (R6) e acompanha mudanças
    /// externas quando o campo está limpo e sem foco.
    pub(super) fn sync(
        &mut self,
        ui: &Ui,
        library: &SetlistLibrary,
        current: Option<ItemRef>,
        actions: &mut Vec<AppAction>,
    ) {
        let focused = |name| ui.memory(|m| m.has_focus(field_id(name)));
        let item = current.and_then(|r| library.item(r));
        let notes = item.map_or("", |i| i.preset.notes.as_str());
        if let Some((r, text)) = self.notes.sync(current, notes, focused("anotacoes")) {
            actions.push(AppAction::EditItemNotes(r, text));
        }
        let name = item.map_or("", |i| i.preset.name.as_str());
        if let Some((r, text)) = self.item_name.sync(current, name, focused("nome-item")) {
            actions.push(AppAction::RenameItem(r, text));
        }
    }

    /// Envia as edições pendentes (antes de carregar o item e ao sair do app).
    pub(super) fn flush(&mut self, actions: &mut Vec<AppAction>) {
        if let Some((r, text)) = self.notes.take_pending() {
            actions.push(AppAction::EditItemNotes(r, text));
        }
        if let Some((r, text)) = self.item_name.take_pending() {
            actions.push(AppAction::RenameItem(r, text));
        }
    }

    /// Card do item: nome, “Carregar no metrônomo” em destaque e as seções dados, rotinas
    /// e anotações. Os textos de dados e rotinas são os da linha da tabela (`texts`), sem
    /// formatar de novo.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        current: Option<ItemRef>,
        texts: Option<&RowTexts>,
        confirm: &mut Confirm,
    ) {
        let view = ctx.view;
        let found = current
            .and_then(|r| view.library.item(r).map(|i| (r, i)))
            .zip(texts);
        let Some(((r, item), texts)) = found else {
            card(ui, p, Some("ITEM SELECIONADO"), |ui| {
                hint(
                    ui,
                    p,
                    "Selecione um item na tabela para ver os detalhes e carregá-lo no metrônomo.",
                );
            });
            return;
        };
        Card::new().title("ITEM SELECIONADO").show(ui, p, |ui| {
            self.name_field(ui, ctx, p, &item.preset.name);
            if Button::new("Carregar no metrônomo")
                .tone(Tone::Primary)
                .leading_icon(Icon::Play)
                .min_size(vec2(ui.available_width(), 42.0))
                .show(ui, p)
                .clicked()
            {
                self.flush(ctx.actions);
                ctx.actions.push(AppAction::LoadItem(r));
            }
            ui.add_space(4.0);
            section_title(ui, p, "DADOS");
            summary_boxes(ui, p, texts);
            section_title(ui, p, "ROTINAS");
            ui.label(
                RichText::new(texts.routines.as_str())
                    .font(font(13.0))
                    .color(p.text),
            );
            let notes_title = section_title(ui, p, "ANOTAÇÕES");
            self.notes_field(ui, ctx, p, notes_title.id, &item.preset.notes);
            ui.add_space(2.0);
            item_buttons(ui, ctx, p, r, item, confirm);
        });
    }

    /// Nome do item (`saved`: o guardado): envia ao sair do campo; o Esc descarta (U9-5).
    fn name_field(
        &mut self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        saved: &str,
    ) {
        let field = TextField::singleline(self.item_name.text_mut())
            .hint("Nome do item")
            .name("Nome do item")
            .width(ui.available_width())
            .id(field_id("nome-item"))
            .show(ui, p);
        if field.changed() {
            self.item_name.mark_edited();
        }
        match FieldExit::of(&field) {
            Some(FieldExit::Confirm) => {
                if let Some((r, text)) = self.item_name.take_pending() {
                    ctx.actions.push(AppAction::RenameItem(r, text));
                }
            }
            Some(FieldExit::Cancel) => self.item_name.revert(saved),
            None => {}
        }
    }

    /// Anotações, nomeadas pelo título da seção (`title`); como o nome, enviadas ao sair
    /// do campo, e o Esc descarta (U9-5).
    fn notes_field(
        &mut self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        title: Id,
        saved: &str,
    ) {
        let field = TextField::multiline(self.notes.text_mut(), 3)
            .hint("Dicas, objetivos, trechos a revisar…")
            .labelled_by(title)
            .id(field_id("anotacoes"))
            .show(ui, p);
        if field.changed() {
            self.notes.mark_edited();
        }
        match FieldExit::of(&field) {
            Some(FieldExit::Confirm) => {
                if let Some((r, text)) = self.notes.take_pending() {
                    ctx.actions.push(AppAction::EditItemNotes(r, text));
                }
            }
            Some(FieldExit::Cancel) => self.notes.revert(saved),
            None => {}
        }
    }

    #[cfg(test)]
    pub(super) fn notes_buffer(&mut self) -> &mut EditBuffer<ItemRef> {
        &mut self.notes
    }

    #[cfg(test)]
    pub(super) fn name_buffer(&mut self) -> &mut EditBuffer<ItemRef> {
        &mut self.item_name
    }
}

/// Duplicar e excluir (com confirmação).
fn item_buttons(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    r: ItemRef,
    item: &SetlistItem,
    confirm: &mut Confirm,
) {
    ui.horizontal(|ui| {
        if Button::new("Duplicar").show(ui, p).clicked() {
            ctx.actions.push(AppAction::DuplicateItem(r));
        }
        if Button::new("Excluir")
            .tone(Tone::Danger)
            .show(ui, p)
            .clicked()
        {
            confirm.ask(
                format!(
                    "Excluir “{}”? Isso não pode ser desfeito.",
                    item.preset.display_name()
                ),
                AppAction::DeleteItem(r),
            );
        }
    });
}

/// BPM, compasso e subdivisão do item em três caixas (textos da linha da tabela), cada
/// uma com a largura do seu conteúdo: “12/8 (♩.)” cabe ao lado de um BPM curto (U5-2).
fn summary_boxes(ui: &mut Ui, p: &Palette, texts: &RowTexts) {
    value_boxes(
        ui,
        p,
        &[
            ("BPM", &texts.bpm),
            ("Compasso", &texts.signature),
            ("Subdiv.", &texts.sub),
        ],
    );
}
