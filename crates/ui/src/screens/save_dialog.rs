//! Diálogos modais das telas: “Salvar preset” (D8) e a confirmação genérica (D15).
//!
//! Enquanto um deles está aberto, a tela sinaliza `UiRequests::modal_open` e a moldura
//! suspende os atalhos no quadro seguinte. O foco do teclado segue a regra única
//! [`DialogFocus`]: entra no diálogo ao abrir e volta a quem o abriu ao fechar.

use application::{AppAction, SaveTarget};
use domain::{ItemRef, SetlistLibrary};
use egui::{Id, Key, Response, RichText, Ui};

use crate::context::ScreenContext;
use crate::theme::{Palette, bold};
use crate::widgets::{Button, TextField, Tone, caption};

/// Nome do setlist criado ao salvar sem destino (o mesmo que o controlador usa).
use application::MY_PRESETS;

const FIELD_WIDTH: f32 = 340.0;

/// Foco do teclado de um diálogo modal (regra única dos diálogos, U10-1). Ao abrir, o foco
/// vai para o controle inicial do diálogo e fica pedido até pegar (o 1º quadro do modal só
/// mede o conteúdo): sem isso o Tab não entra no modal (com ele aberto, os controles de
/// trás não recebem o foco) e, depois de um clique, o 1º Tab cairia no primeiro botão. Ao
/// fechar, [`Self::restore`] devolve o foco a quem tinha o foco quando o diálogo abriu (o
/// botão que o abriu, pelo teclado), no quadro seguinte ([`Self::follow_up`]).
#[derive(Debug, Default)]
struct DialogFocus {
    /// O foco inicial ainda não pegou.
    pending: bool,
    /// Quem tinha o foco ao abrir (`Some(None)`: ninguém), lido no 1º quadro do diálogo.
    opener: Option<Option<Id>>,
    /// O foco a devolver no próximo quadro (o diálogo acabou de fechar).
    returning: Option<Id>,
}

impl DialogFocus {
    /// O diálogo abriu: o próximo quadro dele leva o foco ao controle inicial.
    fn arm(&mut self) {
        self.pending = true;
        self.opener = None;
    }

    /// Pede o foco para `target` (o controle inicial, já desenhado neste quadro) até ele
    /// pegar; no 1º quadro guarda quem tinha o foco.
    fn claim(&mut self, target: &Response) {
        if self.opener.is_none() {
            self.opener = Some(target.ctx.memory(egui::Memory::focused));
        }
        if !self.pending {
            return;
        }
        if target.has_focus() {
            self.pending = false;
        } else {
            target.request_focus();
        }
    }

    /// O diálogo fechou: o foco volta a quem o tinha ao abrir, no próximo quadro.
    fn restore(&mut self) {
        self.pending = false;
        self.returning = self.opener.take().flatten();
    }

    /// A cada quadro da tela, aberto ou não, antes do diálogo: devolve o foco pedido por
    /// [`Self::restore`]. No quadro em que o modal fecha os controles de trás ainda estão
    /// bloqueados por ele e o egui tiraria o foco deles; no seguinte, já valem (um controle
    /// que não existe mais perde o foco, como no egui).
    fn follow_up(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.returning.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
}

/// Janela “Salvar preset”: nome, setlist de destino, atualizar ou salvar como novo.
#[derive(Default)]
pub struct SavePresetDialog {
    open: bool,
    name: String,
    target: Option<u64>,
    /// Item carregado quando o diálogo abriu (alvo de “Atualizar item carregado”).
    loaded: Option<ItemRef>,
    /// O foco começa no nome ([`DialogFocus`]).
    focus: DialogFocus,
}

impl SavePresetDialog {
    fn name_id() -> Id {
        Id::unique("salvar-preset-nome")
    }

    /// Setlist “Meus presets” que já existe (então a opção “nenhum” não aparece duplicada).
    fn existing_my_presets(library: &SetlistLibrary) -> Option<u64> {
        library
            .setlists()
            .iter()
            .find(|s| s.name == MY_PRESETS)
            .map(|s| s.id)
    }

    /// Abre com o nome do preset (vazio se não tiver), o item carregado agora e o destino
    /// preferido (se ainda existir).
    pub fn open(
        &mut self,
        preset_name: &str,
        loaded: Option<ItemRef>,
        preferred: Option<u64>,
        library: &SetlistLibrary,
    ) {
        self.open = true;
        preset_name.trim().clone_into(&mut self.name);
        self.loaded = loaded;
        self.target = preferred
            .filter(|id| library.setlist(*id).is_some())
            .or_else(|| Self::existing_my_presets(library));
        self.focus.arm();
    }

    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(&mut self, egui_ctx: &egui::Context, ctx: &mut ScreenContext<'_, '_>) {
        self.focus.follow_up(egui_ctx);
        if !self.open {
            return;
        }
        let p = *ctx.palette;
        let library = ctx.view.library;
        let modal = egui::Modal::new(Id::unique("salvar-preset")).show(egui_ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new("Salvar preset")
                    .font(bold(18.0))
                    .color(p.text),
            );
            ui.add_space(8.0);
            let entered = self.name_field(ui, &p);
            ui.add_space(6.0);
            self.target_combo(ui, &p, library);
            ui.add_space(12.0);
            self.buttons(ui, &p, library, ctx.actions);
            // Enter no nome confirma a ação padrão (“Salvar como novo”).
            if entered && self.open {
                self.save(ctx.actions, SaveTarget::NewIn(self.target));
            }
        });
        if modal.should_close() {
            self.open = false;
        }
        if !self.open {
            self.focus.restore();
        }
        ctx.requests.modal_open |= self.open;
    }

    /// Campo do nome; devolve se o Enter foi pressionado nele.
    fn name_field(&mut self, ui: &mut Ui, p: &Palette) -> bool {
        let title = caption(ui, p, "Nome");
        let field = TextField::singleline(&mut self.name)
            .hint("Nome do exercício")
            .labelled_by(title.id)
            .width(FIELD_WIDTH)
            .id(Self::name_id())
            .show(ui, p);
        self.focus.claim(&field);
        field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    fn target_combo(&mut self, ui: &mut Ui, p: &Palette, library: &SetlistLibrary) {
        let title = caption(ui, p, "Setlist de destino (para salvar como novo)");
        let creates_my_presets = Self::existing_my_presets(library).is_none();
        let label = self
            .target
            .and_then(|id| library.setlist(id))
            .map_or(MY_PRESETS, |s| s.name.as_str());
        // Nomeada pelo rótulo acima dela (U8-1).
        let combo = egui::ComboBox::from_id_salt("destino")
            .selected_text(label)
            .width(FIELD_WIDTH)
            .truncate()
            .show_ui(ui, |ui| {
                if creates_my_presets {
                    ui.selectable_value(&mut self.target, None, MY_PRESETS);
                }
                for s in library.setlists() {
                    ui.selectable_value(&mut self.target, Some(s.id), &s.name);
                }
            });
        let _ = combo.response.labelled_by(title.id);
    }

    fn buttons(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        library: &SetlistLibrary,
        actions: &mut Vec<AppAction>,
    ) {
        let loaded = self.loaded.filter(|r| library.item(*r).is_some());
        ui.horizontal(|ui| {
            if Button::new("Atualizar item carregado")
                .enabled(loaded.is_some())
                .show(ui, p)
                .clicked()
                && let Some(r) = loaded
            {
                self.save(actions, SaveTarget::Update(r));
            }
            if Button::new("Salvar como novo")
                .tone(Tone::Primary)
                .show(ui, p)
                .clicked()
            {
                self.save(actions, SaveTarget::NewIn(self.target));
            }
            if Button::new("Cancelar")
                .tone(Tone::Ghost)
                .show(ui, p)
                .clicked()
            {
                self.open = false;
            }
        });
    }

    fn save(&mut self, actions: &mut Vec<AppAction>, target: SaveTarget) {
        actions.push(AppAction::SavePreset {
            name: self.name.clone(),
            target,
        });
        self.open = false;
    }
}

/// Confirmação genérica (exclusões, restaurar padrões — D15). O foco começa em
/// “Cancelar”, a opção segura ([`DialogFocus`], U10-1): Enter cancela, Tab vai a
/// “Confirmar”.
#[derive(Default)]
pub struct Confirm {
    pending: Option<(String, AppAction)>,
    focus: DialogFocus,
}

impl Confirm {
    pub fn ask(&mut self, message: impl Into<String>, action: AppAction) {
        self.pending = Some((message.into(), action));
        self.focus.arm();
    }

    pub fn show(&mut self, egui_ctx: &egui::Context, ctx: &mut ScreenContext<'_, '_>) {
        let Self { pending, focus } = self;
        focus.follow_up(egui_ctx);
        let Some((message, _)) = pending else {
            return;
        };
        let p = *ctx.palette;
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("confirmar")).show(egui_ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new("Confirmar").font(bold(18.0)).color(p.text));
            ui.add_space(6.0);
            ui.label(RichText::new(message.as_str()).color(p.text));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if Button::new("Confirmar")
                    .tone(Tone::Danger)
                    .show(ui, &p)
                    .clicked()
                {
                    answer = Some(true);
                }
                let cancel = Button::new("Cancelar").tone(Tone::Ghost).show(ui, &p);
                focus.claim(&cancel);
                if cancel.clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        if let Some(confirmed) = answer
            && let Some((_, action)) = pending.take()
        {
            if confirmed {
                ctx.actions.push(action);
            }
            // Cancelado ou confirmado, o foco volta ao botão que abriu (U11-5): um botão
            // que não existe mais (o do setlist excluído) perde o foco, como no egui
            // ([`DialogFocus::follow_up`]).
            focus.restore();
        }
        ctx.requests.modal_open |= pending.is_some();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use application::AppController;
    use egui::FullOutput;

    use super::*;
    use crate::context::UiRequests;
    use crate::testkit::{UiHarness, add_setlist, controller, nodes_labeled};

    /// Um quadro com o diálogo; devolve as ações e a saída (árvore de acessibilidade).
    fn frame(
        h: &mut UiHarness,
        ctl: &AppController,
        dialog: &mut SavePresetDialog,
    ) -> (Vec<AppAction>, UiRequests, FullOutput) {
        let now = Instant::now();
        let mut actions = Vec::new();
        let mut requests = UiRequests::default();
        let out = h.frame_output(|ui, p| {
            let view = ctl.view(now);
            let mut draft = view.preset.clone();
            let mut settings = view.settings.clone();
            let mut sctx = ScreenContext {
                view: &view,
                draft: &mut draft,
                settings: &mut settings,
                actions: &mut actions,
                palette: p,
                now,
                requests: &mut requests,
                pinned: false,
                screen_mode: None,
            };
            let egui_ctx = ui.ctx().clone();
            dialog.show(&egui_ctx, &mut sctx);
        });
        (actions, requests, out)
    }

    #[test]
    fn update_uses_the_item_loaded_when_the_dialog_opened() {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Primeiro", "Segundo"]);
        // O diálogo abriu com “Primeiro” carregado; depois “Segundo” passou a ser o carregado.
        let mut dialog = SavePresetDialog::default();
        let now = Instant::now();
        dialog.open("Primeiro", Some(refs[0]), None, ctl.view(now).library);
        assert_eq!(ctl.view(now).loaded, Some(refs[1]));
        let mut h = UiHarness::new(900.0, 700.0);
        let (_, requests, out) = frame(&mut h, &ctl, &mut dialog);
        assert!(requests.modal_open, "a tela avisa que há um modal aberto");
        drop(out);
        let (_, _, out) = frame(&mut h, &ctl, &mut dialog);
        let update = nodes_labeled(&out, "Atualizar item carregado");
        assert_eq!(update.len(), 1);
        h.click_events(update[0].center(), true);
        frame(&mut h, &ctl, &mut dialog);
        h.click_events(update[0].center(), false);
        let (actions, requests, _) = frame(&mut h, &ctl, &mut dialog);
        assert_eq!(
            actions,
            vec![AppAction::SavePreset {
                name: "Primeiro".to_owned(),
                target: SaveTarget::Update(refs[0]),
            }]
        );
        assert!(!dialog.is_open() && !requests.modal_open);
    }

    /// A lista do destino tem o nome do rótulo acima dela (U8-1).
    #[test]
    fn target_combo_is_named_by_its_caption() {
        let ctl = controller();
        let mut dialog = SavePresetDialog::default();
        dialog.open("", None, None, ctl.view(Instant::now()).library);
        let mut h = UiHarness::new(900.0, 700.0);
        frame(&mut h, &ctl, &mut dialog);
        let (_, _, out) = frame(&mut h, &ctl, &mut dialog);
        assert_eq!(
            crate::testkit::combo_names(&out),
            ["Setlist de destino (para salvar como novo)"]
        );
    }

    #[test]
    fn enter_in_the_name_saves_as_new() {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Primeiro"]);
        let mut dialog = SavePresetDialog::default();
        let now = Instant::now();
        dialog.open("", None, Some(refs[0].setlist), ctl.view(now).library);
        let mut h = UiHarness::new(900.0, 700.0);
        frame(&mut h, &ctl, &mut dialog);
        frame(&mut h, &ctl, &mut dialog);
        h.push(egui::Event::Text("Escala menor".to_owned()));
        frame(&mut h, &ctl, &mut dialog);
        h.press_key(Key::Enter);
        let (actions, requests, _) = frame(&mut h, &ctl, &mut dialog);
        assert_eq!(
            actions,
            vec![AppAction::SavePreset {
                name: "Escala menor".to_owned(),
                target: SaveTarget::NewIn(Some(refs[0].setlist)),
            }]
        );
        assert!(!dialog.is_open() && !requests.modal_open);
    }

    #[test]
    fn opens_with_the_real_name_focused_and_no_duplicate_my_presets() {
        let mut ctl = controller();
        add_setlist(&mut ctl, MY_PRESETS, &[]);
        let now = Instant::now();
        let my_presets = SavePresetDialog::existing_my_presets(ctl.view(now).library);
        assert!(my_presets.is_some());
        let mut dialog = SavePresetDialog::default();
        dialog.open("", None, None, ctl.view(now).library);
        assert!(
            dialog.name.is_empty(),
            "sem nome: campo vazio, não “Sem nome”"
        );
        assert_eq!(
            dialog.target, my_presets,
            "o “Meus presets” existente é o destino"
        );
        let mut h = UiHarness::new(900.0, 700.0);
        frame(&mut h, &ctl, &mut dialog);
        frame(&mut h, &ctl, &mut dialog);
        assert_eq!(
            h.ctx().memory(|m| m.focused()),
            Some(SavePresetDialog::name_id()),
            "o foco começa no nome"
        );
    }
}
