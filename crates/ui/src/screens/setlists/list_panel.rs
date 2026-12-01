//! Coluna dos setlists: os cards, o renomear do selecionado e a criação de um setlist.

use application::AppAction;
use domain::{Setlist, SetlistLibrary};
use egui::{Key, Ui};

use super::{ItemCountLabels, field_id, item_count, restore_sample_button};
use crate::context::ScreenContext;
use crate::screens::edit_buffer::{EditBuffer, FieldExit};
use crate::screens::save_dialog::Confirm;
use crate::theme::Palette;
use crate::widgets::icons::Icon;
use crate::widgets::rows::SetlistEntry;
use crate::widgets::{Button, TARGET, TextField, caption, card, hint};

/// Texto da confirmação de exclusão de um setlist (P7), com a contagem dos itens na forma
/// certa (“com 1 item”, “com 3 itens”, “vazio” — U6-11).
fn delete_question(s: &Setlist) -> String {
    let what = match s.items.len() {
        0 => format!("o setlist vazio “{}”", s.name),
        n => format!("o setlist “{}” com {}", s.name, item_count(n)),
    };
    format!(
        "Excluir {what}? Isso não pode ser desfeito; o setlist de exemplo pode ser restaurado depois."
    )
}

/// Largura de um campo seguido de um botão de ícone na mesma linha.
fn beside_button(ui: &Ui) -> f32 {
    ui.available_width() - TARGET - ui.spacing().item_spacing.x
}

/// Painel dos setlists. A seleção fica com a tela; o painel só avisa qual card foi
/// escolhido.
#[derive(Default)]
pub(super) struct SetlistListPanel {
    /// Nome do setlist selecionado (campo de renomear).
    name: EditBuffer<u64>,
    /// O campo de renomear do setlist selecionado está aberto.
    renaming: bool,
    /// O campo de renomear acabou de abrir: pede o foco até pegá-lo.
    focus_rename: bool,
    /// Nome do setlist a criar.
    new_setlist: String,
    /// Texto da contagem de cada card.
    counts: ItemCountLabels,
}

impl SetlistListPanel {
    /// Envia o nome pendente do dono anterior antes de recarregar (R6) e acompanha
    /// renomeações externas quando o campo está limpo e sem foco.
    pub(super) fn sync(
        &mut self,
        ui: &Ui,
        library: &SetlistLibrary,
        selected: Option<u64>,
        actions: &mut Vec<AppAction>,
    ) {
        let setlist = selected.and_then(|id| library.setlist(id));
        let name = setlist.map_or("", |s| s.name.as_str());
        let focused = ui.memory(|m| m.has_focus(field_id("nome-setlist")));
        if let Some((id, text)) = self.name.sync(setlist.map(|s| s.id), name, focused) {
            actions.push(AppAction::RenameSetlist(id, text));
        }
    }

    /// Envia o nome pendente (ao sair do app, ao fechar o campo).
    pub(super) fn flush(&mut self, actions: &mut Vec<AppAction>) {
        if let Some((id, text)) = self.name.take_pending() {
            actions.push(AppAction::RenameSetlist(id, text));
        }
    }

    /// A seleção mudou por fora (setlist excluído): o campo de renomear fecha (o nome
    /// pendente vai para o dono anterior no próximo [`Self::sync`]).
    pub(super) fn selection_reset(&mut self) {
        self.renaming = false;
    }

    /// Desenha o painel; devolve o setlist escolhido neste quadro (se mudou).
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        selected: Option<u64>,
        confirm: &mut Confirm,
    ) -> Option<u64> {
        let library = ctx.view.library;
        let mut chosen = None;
        card(ui, p, Some("SETLISTS"), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if library.setlists().is_empty() {
                hint(
                    ui,
                    p,
                    "Nenhum setlist ainda. Crie um abaixo ou restaure o exemplo.",
                );
            }
            for s in library.setlists() {
                if self.entry(ui, ctx, p, s, Some(s.id) == selected, confirm) {
                    chosen = Some(s.id);
                }
            }
            ui.add_space(4.0);
            self.new_setlist_row(ui, ctx, p);
            restore_sample_button(ui, p, ctx.actions);
        });
        chosen
    }

    /// Card de um setlist; o selecionado tem renomear (abre o campo logo abaixo) e excluir.
    /// Devolve se um card não selecionado foi escolhido.
    fn entry(
        &mut self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        s: &Setlist,
        selected: bool,
        confirm: &mut Confirm,
    ) -> bool {
        let out = SetlistEntry {
            key: s.id,
            title: &s.name,
            detail: self.counts.get(s.items.len()),
            selected,
            renaming: selected && self.renaming,
        }
        .show(ui, p);
        let chosen = out.response.clicked() && !selected;
        if chosen {
            self.renaming = false;
        }
        if out.rename {
            self.toggle_rename(ctx.actions);
        }
        if out.delete {
            confirm.ask(delete_question(s), AppAction::DeleteSetlist(s.id));
        }
        if selected && self.renaming {
            self.rename_field(ui, ctx, p, &s.name);
        }
        chosen
    }

    /// O lápis abre o campo (com foco) ou o fecha enviando o nome digitado: fechado, o
    /// campo não é desenhado e não teria como perder o foco e enviar (U3-1).
    fn toggle_rename(&mut self, actions: &mut Vec<AppAction>) {
        if self.renaming {
            self.flush(actions);
            self.renaming = false;
            self.focus_rename = false;
        } else {
            self.renaming = true;
            self.focus_rename = true;
        }
    }

    fn new_setlist_row(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let title = caption(ui, p, "Novo setlist");
        ui.horizontal(|ui| {
            let field = TextField::singleline(&mut self.new_setlist)
                .hint("Nome")
                .labelled_by(title.id)
                .width(beside_button(ui))
                .id(field_id("novo-setlist"))
                .show(ui, p);
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = !self.new_setlist.trim().is_empty();
            let add = Button::icon(Icon::Plus, "Criar setlist")
                .enabled(ready)
                .show(ui, p)
                .clicked();
            if ready && (add || entered) {
                ctx.actions.push(AppAction::CreateSetlist(std::mem::take(
                    &mut self.new_setlist,
                )));
            }
        });
    }

    /// Campo de renomear o setlist selecionado (`saved`: o nome guardado): envia ao perder
    /// o foco ou no Enter; o Esc descarta o nome digitado e fecha sem enviar (U9-5).
    fn rename_field(
        &mut self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        saved: &str,
    ) {
        if self.focus_rename {
            ui.memory_mut(|m| m.request_focus(field_id("nome-setlist")));
        }
        let field = TextField::singleline(self.name.text_mut())
            .hint("Novo nome do setlist")
            .name("Novo nome do setlist")
            .width(ui.available_width())
            .id(field_id("nome-setlist"))
            .show(ui, p);
        if field.has_focus() {
            self.focus_rename = false;
        }
        if field.changed() {
            self.name.mark_edited();
        }
        // Enter e Esc também tiram o foco do campo.
        match FieldExit::of(&field) {
            Some(FieldExit::Confirm) => self.flush(ctx.actions),
            Some(FieldExit::Cancel) => self.name.revert(saved),
            None => return,
        }
        self.renaming = false;
    }

    #[cfg(test)]
    pub(super) fn renaming(&self) -> bool {
        self.renaming
    }

    #[cfg(test)]
    pub(super) fn open_rename(&mut self) {
        self.renaming = true;
    }

    #[cfg(test)]
    pub(super) fn name_buffer(&mut self) -> &mut EditBuffer<u64> {
        &mut self.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A confirmação diz a contagem na forma certa: nunca “seus 1 itens” (U6-11).
    #[test]
    fn delete_question_counts_the_items() {
        let item = |id| domain::SetlistItem {
            id,
            preset: domain::Preset::default(),
        };
        let mut setlist = Setlist {
            id: 1,
            name: "Ensaio".to_owned(),
            items: Vec::new(),
        };
        assert!(delete_question(&setlist).starts_with("Excluir o setlist vazio “Ensaio”?"));
        setlist.items.push(item(1));
        assert!(delete_question(&setlist).starts_with("Excluir o setlist “Ensaio” com 1 item?"));
        setlist.items.push(item(2));
        assert!(delete_question(&setlist).starts_with("Excluir o setlist “Ensaio” com 2 itens?"));
    }
}
