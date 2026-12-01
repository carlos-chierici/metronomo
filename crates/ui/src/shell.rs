//! Moldura do app: tema, faixa fixa, barra lateral, roteamento, atalhos, modo compacto e
//! nível da janela. Independente do `eframe` (o `MetronomeApp` só delega), então os
//! testes dirigem a moldura com um `egui::Context` sem janela.

use std::time::Instant;

use application::{AppAction, AppController};
use domain::PlaybackMode;
use egui::{Frame, Margin, Stroke, Ui};

use crate::compact_mode::CompactMode;
use crate::context::{ScreenContext, UiRequests};
use crate::drafts::Drafts;
use crate::present_settle::PresentSettle;
use crate::router::ScreenId;
use crate::screens::{CompactScreen, Screen, ScreenSet};
use crate::shortcuts::{Gate, Shortcut, ShortcutMap};
use crate::theme::{Palette, ThemeCache};
use crate::widgets::chrome::{
    FlashBorder, NoticeChoice, ReadOnlyTexts, SIDEBAR_WIDTH, SidebarChoice, notices, sidebar,
};
use crate::widgets::layout::PageViewport;
use crate::window_level::WindowLevelPolicy;

/// Margens do painel central das telas (horizontal, vertical).
pub const SCREEN_MARGIN: (i8, i8) = (28, 18);

/// O que um quadro da interface produziu.
#[derive(Default)]
struct FrameOutput {
    actions: Vec<AppAction>,
    requests: UiRequests,
    sidebar: Option<SidebarChoice>,
    notice: Option<NoticeChoice>,
    playing: bool,
}

impl FrameOutput {
    /// Escolhas da barra lateral e dos avisos viram pedidos e ações.
    fn resolve_choices(&mut self) {
        match self.sidebar {
            Some(SidebarChoice::Navigate(screen)) => self.requests.navigate = Some(screen),
            Some(SidebarChoice::Compact) => self.requests.enter_compact = true,
            None => {}
        }
        if let Some(choice) = self.notice {
            self.actions.push(choice.into_action());
        }
    }
}

pub struct Shell {
    controller: AppController,
    theme: ThemeCache,
    screen: ScreenId,
    screens: ScreenSet,
    compact_screen: CompactScreen,
    compact: CompactMode,
    shortcuts: ShortcutMap,
    pending: Vec<Shortcut>,
    window_level: WindowLevelPolicy,
    drafts: Drafts,
    /// Repinturas depois de a janela aparecer (V6-2).
    settle: PresentSettle,
    /// Textos da faixa dos arquivos protegidos.
    read_only: ReadOnlyTexts,
    /// Um diálogo modal estava aberto no último quadro (atalhos suspensos).
    modal_open: bool,
    /// Altura do conteúdo e da área visível da tela no último quadro (testes de rolagem).
    #[cfg(test)]
    last_scroll: Option<(f32, f32)>,
    /// Rolagem da página pedida pelo teste para o próximo quadro.
    #[cfg(test)]
    scroll_to: Option<f32>,
}

impl Shell {
    /// Cria a moldura e já aplica o tema, de uma vez (testes; a janela usa
    /// [`Self::unprimed`] + [`Self::prime`], com o encerramento garantido entre os dois).
    #[cfg(test)]
    pub fn new(controller: AppController, ctx: &egui::Context) -> Self {
        Self::with_settle(controller, ctx, PresentSettle::default())
    }

    /// Como [`Self::new`], com a escada de repinturas dada (os testes da moldura usam uma
    /// vazia: o tempo real deles não anda).
    #[cfg(test)]
    pub fn with_settle(
        controller: AppController,
        ctx: &egui::Context,
        settle: PresentSettle,
    ) -> Self {
        let mut shell = Self::unprimed(controller, settle);
        shell.prime(ctx);
        shell
    }

    /// A moldura que só guarda as partes, sem consultar o controlador nem o contexto: quem
    /// garante o encerramento (o `ClosingShell` da janela) já a tem durante [`Self::prime`].
    pub fn unprimed(controller: AppController, settle: PresentSettle) -> Self {
        Self {
            controller,
            theme: ThemeCache::default(),
            screen: ScreenId::default(),
            screens: ScreenSet::default(),
            compact_screen: CompactScreen::default(),
            compact: CompactMode::default(),
            shortcuts: ShortcutMap::default(),
            pending: Vec::new(),
            window_level: WindowLevelPolicy::default(),
            drafts: Drafts::default(),
            settle,
            read_only: ReadOnlyTexts::default(),
            modal_open: false,
            #[cfg(test)]
            last_scroll: None,
            #[cfg(test)]
            scroll_to: None,
        }
    }

    /// A tela inicial e o tema vindos do controlador (o 1º quadro sai com o estilo do app).
    pub fn prime(&mut self, ctx: &egui::Context) {
        let (screen, theme_choice) = {
            let view = self.controller.view(Instant::now());
            (ScreenId::from_key(view.screen), view.settings.theme)
        };
        self.screen = screen;
        self.theme.update(ctx, theme_choice, ctx.system_theme());
    }

    #[cfg(test)]
    pub fn controller(&self) -> &AppController {
        &self.controller
    }

    #[cfg(test)]
    pub fn controller_mut(&mut self) -> &mut AppController {
        &mut self.controller
    }

    #[cfg(test)]
    pub fn is_compact(&self) -> bool {
        self.compact.is_compact()
    }

    /// Paleta do tema aplicado.
    #[cfg(test)]
    pub fn palette(&self) -> Palette {
        self.theme.palette()
    }

    /// A escada de repinturas (os testes a esgotam sem esperar).
    #[cfg(test)]
    pub fn present_settle_mut(&mut self) -> &mut PresentSettle {
        &mut self.settle
    }

    /// (altura do conteúdo, altura visível) da tela no último quadro.
    #[cfg(test)]
    pub fn last_scroll(&self) -> Option<(f32, f32)> {
        self.last_scroll
    }

    /// Rola a página da tela para `offset` no próximo quadro.
    #[cfg(test)]
    pub fn scroll_page_to(&mut self, offset: f32) {
        self.scroll_to = Some(offset);
    }

    /// Modo que o Play e o Espaço tocam na tela visível (`None` no compacto e nas telas sem
    /// modo próprio, que tocam o do preset).
    fn mode_hint(&self) -> Option<PlaybackMode> {
        if self.compact.is_compact() {
            None
        } else {
            self.screen.play_mode()
        }
    }

    /// Antes do passe do egui: tema (com o tema do sistema desta entrada) e atalhos
    /// (suspensos com texto focado, diálogo ou popup aberto — RF-28).
    pub fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let choice = self.controller.view(Instant::now()).settings.theme;
        let system = raw.system_theme.or_else(|| ctx.system_theme());
        self.theme.update(ctx, choice, system);
        let gate = Gate::of(
            ctx.text_edit_focused(),
            self.modal_open,
            egui::Popup::is_any_open(ctx),
        );
        let hint = self.mode_hint();
        self.pending.extend(self.shortcuts.extract(raw, gate, hint));
    }

    /// Atalhos, máquina do compacto, prazos do controlador, a escada de repinturas depois
    /// de a janela aparecer (V6-2) e nível da janela.
    pub fn logic(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        for shortcut in std::mem::take(&mut self.pending) {
            match shortcut {
                Shortcut::Action(action) => self.controller.dispatch(action, now),
                Shortcut::ToggleCompact => self.compact.toggle(ctx),
            }
        }
        self.compact.step(ctx);
        if let Some(deadline) = self.controller.update(now) {
            ctx.request_repaint_after(deadline.saturating_duration_since(now));
        }
        let (minimized, focused) = ctx.input(|i| (i.viewport().minimized, i.viewport().focused));
        self.settle.track(minimized, focused, now);
        if let Some(after) = self.settle.next(now) {
            ctx.request_repaint_after(after);
        }
        let level = {
            let view = self.controller.view(now);
            let pin = self.compact.is_compact().then(|| self.compact.pinned());
            WindowLevelPolicy::decide(view.dialog_busy, pin, view.settings.behavior.always_on_top)
        };
        self.window_level.apply(ctx, level);
    }

    /// Desenha o quadro e despacha o que as telas pediram.
    pub fn ui(&mut self, ui: &mut Ui) {
        let now = Instant::now();
        let ctx = ui.ctx().clone();
        let p = self.theme.palette();
        let compact = self.compact.is_compact();
        // O modo do Play e do Espaço da tela visível (o mesmo dos atalhos, U11-7).
        let screen_mode = self.mode_hint();
        let mut out = FrameOutput::default();
        {
            let view = self.controller.view(now);
            self.drafts.sync(&view);
            let mut sctx = ScreenContext {
                view: &view,
                draft: &mut self.drafts.preset,
                settings: &mut self.drafts.settings,
                actions: &mut out.actions,
                palette: &p,
                now,
                requests: &mut out.requests,
                pinned: self.compact.pinned(),
                screen_mode,
            };
            if compact {
                // O compacto mostra os arquivos protegidos e os avisos no próprio layout.
                compact_panel(ui, &mut self.compact_screen, &mut sctx);
            } else {
                self.read_only.banner(ui, &p, view.read_only_files);
                out.sidebar = sidebar_panel(ui, &p, self.screen);
                #[cfg(test)]
                let scroll_to = self.scroll_to.take();
                #[cfg(not(test))]
                let scroll_to = None;
                let screen = self.screens.get(self.screen);
                let _fit = screen_panel(ui, screen, &mut sctx, self.screen, scroll_to);
                #[cfg(test)]
                {
                    self.last_scroll = Some(_fit);
                }
                out.notice = notices(&ctx, &p, view.notices);
            }
            FlashBorder {
                enabled: view.settings.behavior.flash_bar,
                playing: view.playing,
                visual: view.visual,
            }
            .paint(&ctx, &p, now);
            self.drafts.take_edits(&view, &mut out.actions);
            out.playing = view.playing;
        }
        self.finish(&ctx, out, now);
    }

    fn finish(&mut self, ctx: &egui::Context, mut out: FrameOutput, now: Instant) {
        out.resolve_choices();
        let dispatched = !out.actions.is_empty();
        for action in out.actions {
            self.controller.dispatch(action, now);
        }
        let requests = out.requests;
        self.modal_open = requests.modal_open;
        self.handle_requests(ctx, requests, now);
        if out.playing {
            // Animação contínua com a janela visível (pêndulo, brilho, ponteiros).
            ctx.request_repaint();
        } else if dispatched || requests.changes_frame() {
            // Parado, só repinta com entrada, nos prazos do controlador ou depois de uma
            // ação (o próximo quadro mostra o resultado e lê os prazos novos) — RNF-04.
            ctx.request_repaint();
        }
    }

    fn handle_requests(&mut self, ctx: &egui::Context, requests: UiRequests, now: Instant) {
        if let Some(screen) = requests.navigate {
            self.screen = screen;
            self.controller
                .dispatch(AppAction::SetScreen(screen.key().to_owned()), now);
        }
        if requests.enter_compact {
            self.compact.enter(ctx);
        }
        if requests.leave_compact {
            self.compact.leave(ctx);
        }
        if requests.toggle_pin {
            self.compact.toggle_pin();
        }
    }

    /// Ao fechar: envia os buffers das telas e grava tudo.
    pub fn on_exit(&mut self) {
        let now = Instant::now();
        let mut actions = Vec::new();
        self.screens.flush_all(&mut actions);
        for action in actions {
            self.controller.dispatch(action, now);
        }
        self.controller.shutdown(now);
    }
}

/// Painel único do modo compacto (sem barra lateral nem rolagem).
fn compact_panel(ui: &mut Ui, screen: &mut dyn Screen, sctx: &mut ScreenContext<'_, '_>) {
    let p = *sctx.palette;
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(p.sidebar)
                .inner_margin(Margin::symmetric(14, 12)),
        )
        .show(ui, |ui| screen.show(ui, sctx));
}

fn sidebar_panel(ui: &mut Ui, p: &Palette, current: ScreenId) -> Option<SidebarChoice> {
    egui::Panel::left("barra-lateral")
        .exact_size(SIDEBAR_WIDTH)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(p.sidebar)
                .inner_margin(Margin::symmetric(14, 18))
                .stroke(Stroke::new(1.0, p.border)),
        )
        .show(ui, |ui| sidebar(ui, p, current))
        .inner
}

/// Conteúdo rolável da tela; cada tela tem a própria posição de rolagem (`scroll_to` a
/// muda). Devolve a altura do conteúdo e a da área visível (a janela padrão não rola:
/// §4.11). O fundo da área visível fica registrado para as listas que ocupam o resto da
/// página ([`PageViewport`]).
fn screen_panel(
    ui: &mut Ui,
    screen: &mut dyn Screen,
    sctx: &mut ScreenContext<'_, '_>,
    id: ScreenId,
    scroll_to: Option<f32>,
) -> (f32, f32) {
    let p = *sctx.palette;
    let (mx, my) = SCREEN_MARGIN;
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(p.bg)
                .inner_margin(Margin::symmetric(mx, my)),
        )
        .show(ui, |ui| {
            let mut area = egui::ScrollArea::vertical()
                .id_salt(("rolagem", id.key()))
                .auto_shrink([false, false]);
            if let Some(offset) = scroll_to {
                area = area.vertical_scroll_offset(offset);
            }
            let out = area.show(ui, |ui| PageViewport::scope(ui, |ui| screen.show(ui, sctx)));
            (out.content_size.y, out.inner_rect.height())
        })
        .inner
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use egui::{Event, Key, Rect, ViewportId, vec2};

    use domain::PracticeLog;

    use super::*;
    use crate::testkit::{
        AppHarness, add_setlist, controller_with, key_event, nodes_labeled, sample_log,
    };

    fn harness_on(screen: ScreenId, width: f32) -> AppHarness {
        let mut ctl = controller_with(sample_log());
        add_setlist(&mut ctl, "Ensaio", &["Primeiro", "Segundo"]);
        let now = Instant::now();
        ctl.dispatch(AppAction::SetScreen(screen.key().to_owned()), now);
        // Avisos flutuam por cima do conteúdo de propósito: fora da conta de sobreposição.
        let notices: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
        for id in notices {
            ctl.dispatch(AppAction::DismissNotice(id), now);
        }
        AppHarness::new(ctl, vec2(width, 860.0))
    }

    fn playing(h: &AppHarness) -> bool {
        h.shell.controller().view(Instant::now()).playing
    }

    fn space_reached_egui(h: &AppHarness) -> bool {
        h.ctx().input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Key {
                        key: Key::Space,
                        ..
                    }
                )
            })
        })
    }

    #[test]
    fn held_space_toggles_once_and_never_reaches_widgets() {
        let mut h = harness_on(ScreenId::Metronome, 1280.0);
        h.settle();
        h.push(key_event(Key::Space, true, false));
        h.frame();
        assert!(playing(&h));
        assert!(!space_reached_egui(&h));
        for _ in 0..3 {
            h.push(key_event(Key::Space, true, true));
            h.frame();
            assert!(playing(&h), "a repetição não alterna");
            assert!(
                !space_reached_egui(&h),
                "a repetição não chega ao widget focado"
            );
        }
        h.push(key_event(Key::Space, false, false));
        h.frame();
        assert!(!space_reached_egui(&h), "nem a liberação");
    }

    #[test]
    fn shortcuts_are_suspended_while_a_modal_is_open() {
        let mut h = harness_on(ScreenId::Metronome, 1280.0);
        let out = h.settle();
        let save = nodes_labeled(&out, "Salvar preset");
        assert!(!save.is_empty());
        h.click(save[0]);
        // Tira o foco do campo do nome: só o diálogo aberto suspende os atalhos.
        h.ctx().memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        h.frame();
        assert!(!h.ctx().text_edit_focused());
        h.push(key_event(Key::Space, true, false));
        h.frame();
        assert!(!playing(&h), "Espaço não toca com o diálogo aberto");
        h.push(key_event(Key::Space, false, false));
        h.frame();
    }

    /// Com a lista do Timbre aberta, ↓ fica com a lista: o BPM não baixa (U3-4).
    #[test]
    fn shortcuts_are_suspended_while_a_popup_is_open() {
        let mut h = harness_on(ScreenId::Metronome, 1280.0);
        let bpm = |h: &AppHarness| h.shell.controller().view(Instant::now()).preset.bpm;
        let before = bpm(&h);
        let out = h.settle();
        let combo = crate::testkit::nodes(&out)
            .into_iter()
            .find(|n| n.role == egui::accesskit::Role::ComboBox)
            .map(|n| n.rect)
            .expect("lista do Timbre");
        h.click(combo);
        assert!(egui::Popup::is_any_open(h.ctx()), "a lista abriu");
        h.push(key_event(Key::ArrowDown, true, false));
        h.frame();
        h.push(key_event(Key::ArrowDown, false, false));
        h.frame();
        assert_eq!(bpm(&h), before, "↓ não baixou o BPM com a lista aberta");
        // Fechada a lista, ↓ volta a valer.
        h.push(key_event(Key::Escape, true, false));
        h.frame();
        h.push(key_event(Key::Escape, false, false));
        h.frame();
        assert!(!egui::Popup::is_any_open(h.ctx()), "a lista fechou");
        h.push(key_event(Key::ArrowDown, true, false));
        h.frame();
        h.push(key_event(Key::ArrowDown, false, false));
        h.frame();
        assert!(bpm(&h) < before, "↓ baixa o BPM com a lista fechada");
    }

    #[test]
    fn gate_is_suspended_by_text_modal_or_popup() {
        assert_eq!(Gate::of(false, false, false), Gate::Active);
        for (text, modal, popup) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            assert_eq!(Gate::of(text, modal, popup), Gate::Suspended);
        }
    }

    #[test]
    fn stopped_frames_wait_for_the_next_deadline() {
        let mut h = harness_on(ScreenId::Metronome, 1280.0);
        h.settle();
        let out = h.frame();
        let delay = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::ZERO, |v| v.repaint_delay);
        assert!(
            delay >= Duration::from_secs(1),
            "parado não repinta a cada 250 ms: {delay:?}"
        );
    }

    fn repaint_delay(out: &egui::FullOutput) -> Duration {
        out.viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay)
    }

    /// V6-2: com a escada do app, a janela que aparece (1º quadro), ganha o foco ou volta
    /// de minimizada pede repinturas em até 100 ms mesmo parada; esgotada a escada, volta
    /// a esperar (RNF-04); tocando, a repintura contínua não muda.
    #[test]
    fn shown_window_gets_settling_repaints() {
        let mut ctl = controller_with(sample_log());
        let now = Instant::now();
        let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
        for id in ids {
            ctl.dispatch(AppAction::DismissNotice(id), now);
        }
        let mut h = AppHarness::with_present_settle(ctl, vec2(1280.0, 860.0));
        h.frame();
        assert!(
            h.shell.present_settle_mut().next(Instant::now()).is_some(),
            "o 1º quadro arma a escada"
        );
        let exhaust = |h: &mut AppHarness| {
            let later = Instant::now() + Duration::from_secs(10);
            h.shell.present_settle_mut().next(later);
        };
        exhaust(&mut h);
        let out = h.settle();
        assert!(
            repaint_delay(&out) >= Duration::from_secs(1),
            "esgotada, parado espera: {:?}",
            repaint_delay(&out)
        );
        // V13-2: o foco vem do estado da janela lido no quadro, não do evento — o quadro da
        // repintura que a 2ª instância pede ao trazer a janela para a frente basta.
        h.set_focused(Some(false));
        let out = h.settle();
        assert!(
            repaint_delay(&out) >= Duration::from_secs(1),
            "sem foco, parado espera: {:?}",
            repaint_delay(&out)
        );
        h.set_focused(Some(true));
        let out = h.frame();
        assert!(
            repaint_delay(&out) <= Duration::from_millis(100),
            "o foco repinta logo: {:?}",
            repaint_delay(&out)
        );
        let armed =
            |h: &mut AppHarness| h.shell.present_settle_mut().next(Instant::now()).is_some();
        assert!(armed(&mut h), "o foco rearma a escada");
        exhaust(&mut h);
        h.set_minimized(Some(true));
        let out = h.settle();
        assert!(
            repaint_delay(&out) >= Duration::from_secs(1),
            "minimizada espera"
        );
        assert!(!armed(&mut h), "minimizada não arma");
        h.set_minimized(Some(false));
        let out = h.frame();
        assert!(
            repaint_delay(&out) <= Duration::from_millis(100),
            "a volta de minimizada repinta logo: {:?}",
            repaint_delay(&out)
        );
        assert!(armed(&mut h), "a volta de minimizada rearma a escada");
        // Tocando, a repintura já é contínua, com a escada armada ou não.
        h.dispatch(AppAction::Play(PlaybackMode::Meter), Instant::now());
        h.frame();
        assert_eq!(repaint_delay(&h.frame()), Duration::ZERO);
        exhaust(&mut h);
        assert_eq!(repaint_delay(&h.frame()), Duration::ZERO);
    }

    fn commands(out: &egui::FullOutput) -> Vec<egui::ViewportCommand> {
        out.viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }

    #[test]
    fn compact_mode_pins_and_unpins_the_window() {
        use egui::{ViewportCommand, WindowLevel};
        let mut h = harness_on(ScreenId::Metronome, 1280.0);
        h.settle();
        let ctrl_m = || Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        };
        h.push(ctrl_m());
        let entered = commands(&h.frame());
        assert!(h.shell.is_compact());
        assert!(
            entered.contains(&ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop)),
            "compacto entra com o pino ligado: {entered:?}"
        );
        h.push(key_event(Key::M, false, false));
        h.frame();
        h.push(ctrl_m());
        let left = commands(&h.frame());
        assert!(!h.shell.is_compact());
        assert!(
            left.contains(&ViewportCommand::WindowLevel(WindowLevel::Normal)),
            "ao sair volta à configuração (desligada): {left:?}"
        );
    }

    /// Na janela padrão (1280×860) nenhuma tela rola: o conteúdo cabe na área útil do
    /// painel central (P1), com dados realistas (setlist de exemplo e histórico), a 100%,
    /// 125% e 150%, com a voz disponível ou não, e na tela Treinador também com o treinador
    /// tocando (status ao vivo no cabeçalho e a posição no gráfico, U9-12).
    #[test]
    fn every_screen_fits_the_default_window_without_scrolling() {
        let mut over = Vec::new();
        let trainer_playing = (ScreenId::Trainer, true);
        let cases = ScreenId::ALL
            .into_iter()
            .map(|screen| (screen, false))
            .chain([trainer_playing]);
        for (screen, play) in cases {
            for voice in [false, true] {
                for scale in [1.0, 1.25, 1.5] {
                    let mut h = screen_with(screen, |p| p.trainer.enabled |= play, voice);
                    if play {
                        h.dispatch(AppAction::Play(PlaybackMode::Meter), Instant::now());
                    }
                    h.set_pixels_per_point(scale);
                    h.settle();
                    let view = h.shell.controller().view(Instant::now());
                    assert_eq!(view.trainer_locked, play, "treinador tocando");
                    let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
                    eprintln!(
                        "{screen:?} (treinador {play}, voz {voice}) a {scale}: conteúdo {content:.0} / área {viewport:.0}"
                    );
                    if content > viewport + 0.5 {
                        over.push((screen, play, voice, scale, content, viewport));
                    }
                }
            }
        }
        assert!(over.is_empty(), "telas que rolam a 1280×860: {over:?}");
    }

    /// Todo controle interativo de cada tela tem nome no AccessKit (o próprio `label` ou o
    /// `labelled_by` de um rótulo visível): os campos de texto também, no diálogo “Salvar
    /// preset” e com o renomear e o item do setlist abertos (U9-1); também no modo
    /// compacto, com o editor da meta diária aberto e numa confirmação aberta (U10-7).
    #[test]
    fn every_control_has_an_accessible_name() {
        let mut unnamed = Vec::new();
        let mut check = |out: &egui::FullOutput, place: &str| {
            unnamed.extend(
                crate::testkit::unnamed_controls(out)
                    .into_iter()
                    .map(|c| format!("{place}: {c}")),
            );
        };
        for screen in ScreenId::ALL {
            let mut h = screen_with(screen, |_| {}, true);
            let out = h.settle();
            check(&out, &format!("{screen:?}"));
            match screen {
                ScreenId::Metronome => {
                    h.click(nodes_labeled(&out, "Salvar preset")[0]);
                    let out = h.settle();
                    assert!(h.ctx().text_edit_focused(), "diálogo aberto, no nome");
                    check(&out, "Salvar preset");
                }
                ScreenId::Trainer => {
                    h.click(nodes_labeled(&out, "Modo compacto")[0]);
                    let out = h.settle();
                    assert!(h.shell.is_compact(), "compacto aberto");
                    check(&out, "Compacto");
                }
                ScreenId::Setlists => {
                    let out = open_setlist_editors(&mut h, &out);
                    check(&out, "Setlists (edição)");
                }
                ScreenId::Practice => {
                    h.click(nodes_labeled(&out, "Editar meta diária")[0]);
                    let out = h.settle();
                    assert_eq!(
                        nodes_labeled(&out, "Fechar edição da meta").len(),
                        1,
                        "editor da meta aberto"
                    );
                    check(&out, "Meta diária");
                }
                ScreenId::Settings => {
                    h.click(nodes_labeled(&out, "Restaurar padrões")[0]);
                    let out = h.settle();
                    assert_eq!(
                        crate::testkit::buttons_labeled(&out, "Confirmar").len(),
                        1,
                        "confirmação aberta"
                    );
                    check(&out, "Confirmação");
                }
                ScreenId::Poly => {}
            }
        }
        assert!(unnamed.is_empty(), "controles sem nome: {unnamed:#?}");
    }

    /// Na tela Setlists (o primeiro item do setlist já vem selecionado: nome e anotações
    /// no card do item), abre o renomear do setlist; devolve o quadro com tudo aberto.
    fn open_setlist_editors(h: &mut AppHarness, out: &egui::FullOutput) -> egui::FullOutput {
        let rename = crate::testkit::buttons_labeled(out, "Renomear setlist");
        assert_eq!(rename.len(), 1, "um setlist selecionado");
        h.click(rename[0]);
        let out = h.settle();
        // Busca, novo setlist, renomear e nome do item, contados pelo papel (o nome é o
        // que se testa), e as anotações.
        assert_eq!(
            fields(&out, egui::accesskit::Role::TextInput),
            4,
            "campos abertos"
        );
        assert_eq!(
            fields(&out, egui::accesskit::Role::MultilineTextInput),
            1,
            "anotações"
        );
        out
    }

    /// Quantos campos de texto com o papel dado há no quadro.
    fn fields(out: &egui::FullOutput, role: egui::accesskit::Role) -> usize {
        crate::testkit::nodes(out)
            .into_iter()
            .filter(|n| n.role == role)
            .count()
    }

    /// Rolar a página até o fim não estica o histórico da Prática (o último card, com a
    /// altura que sobra na página sem rolagem): a altura do conteúdo não muda (U3-2).
    #[test]
    fn page_scroll_does_not_stretch_the_practice_history() {
        for width in [900.0, 1024.0] {
            let mut ctl = controller_with(crate::testkit::long_log(40));
            let now = Instant::now();
            ctl.dispatch(
                AppAction::SetScreen(ScreenId::Practice.key().to_owned()),
                now,
            );
            let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
            for id in ids {
                ctl.dispatch(AppAction::DismissNotice(id), now);
            }
            let mut h = AppHarness::new(ctl, vec2(width, 860.0));
            h.settle();
            let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
            if width < 1000.0 {
                assert!(content > viewport + 0.5, "a página rola a {width} px");
            }
            h.shell.scroll_page_to(content);
            h.settle();
            let (after, _) = h.shell.last_scroll().expect("tela desenhada");
            assert!(
                (after - content).abs() < 0.5,
                "a {width} px o histórico cresceu com a rolagem: {content} → {after}"
            );
        }
    }

    /// A tela Metrônomo também cabe com o swing (linha extra) e com cada indicador.
    #[test]
    fn metronome_fits_with_swing_and_every_indicator() {
        use domain::{IndicatorStyle, Subdivision};
        for indicator in IndicatorStyle::ALL {
            let mut ctl = controller_with(sample_log());
            let now = Instant::now();
            let mut preset = ctl.view(now).preset.clone();
            preset.set_subdivision(Subdivision::Swing);
            preset.count_in = true;
            ctl.dispatch(AppAction::EditPreset(Box::new(preset)), now);
            let mut settings = ctl.view(now).settings.clone();
            settings.indicator = indicator;
            ctl.dispatch(AppAction::EditSettings(Box::new(settings)), now);
            ctl.dispatch(AppAction::RestoreSampleSetlist, now);
            let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
            for id in ids {
                ctl.dispatch(AppAction::DismissNotice(id), now);
            }
            let mut h = AppHarness::new(ctl, crate::WINDOW_SIZE);
            h.settle();
            let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
            assert!(
                content <= viewport + 0.5,
                "{indicator:?} com swing: {content} > {viewport}"
            );
        }
    }

    /// Metrônomo com o preset corrente editado por `f`, na janela padrão.
    fn metronome_with(f: impl FnOnce(&mut domain::Preset)) -> AppHarness {
        metronome_voiced(f, false)
    }

    /// Como [`metronome_with`], com a contagem falada disponível (`voice`) ou não.
    fn metronome_voiced(f: impl FnOnce(&mut domain::Preset), voice: bool) -> AppHarness {
        screen_with(ScreenId::Metronome, f, voice)
    }

    /// A tela `screen` com o preset editado por `f` e a voz disponível (`voice`) ou não, na
    /// janela padrão, com o setlist de exemplo e sem avisos.
    fn screen_with(
        screen: ScreenId,
        f: impl FnOnce(&mut domain::Preset),
        voice: bool,
    ) -> AppHarness {
        let mut builder = crate::testkit::TestController::new().history(sample_log());
        if voice {
            builder = builder.with_voice();
        }
        let mut ctl = builder.build();
        let now = Instant::now();
        let mut preset = ctl.view(now).preset.clone();
        f(&mut preset);
        ctl.dispatch(AppAction::EditPreset(Box::new(preset)), now);
        ctl.dispatch(AppAction::RestoreSampleSetlist, now);
        ctl.dispatch(AppAction::SetScreen(screen.key().to_owned()), now);
        let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
        for id in ids {
            ctl.dispatch(AppAction::DismissNotice(id), now);
        }
        AppHarness::new(ctl, crate::WINDOW_SIZE)
    }

    /// A linha “Pulso” dos compostos (e “2 tempos de 3 colcheias” no pontuado) não faz a
    /// tela Metrônomo rolar na janela padrão (R1-5).
    #[test]
    fn metronome_fits_with_compound_meters() {
        use domain::{Pulse, TimeSignature};
        let mut over = Vec::new();
        for (num, den, pulse) in [
            (6, 8, Pulse::Figure),
            (6, 8, Pulse::Dotted),
            (12, 8, Pulse::Dotted),
            (9, 16, Pulse::Dotted),
            (15, 8, Pulse::Figure),
        ] {
            let mut h = metronome_with(|p| {
                p.choose_signature(TimeSignature::new(num, den));
                p.set_pulse(pulse);
            });
            h.settle();
            let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
            eprintln!("{num}/{den} {pulse:?}: conteúdo {content:.0} / área {viewport:.0}");
            if content > viewport + 0.5 {
                over.push((num, den, pulse, content, viewport));
            }
        }
        assert!(over.is_empty(), "compostos que rolam a 1280×860: {over:?}");
    }

    /// Uma linha de texto (12 px nas fontes do app): a folga que a tela Metrônomo deixa na
    /// janela padrão.
    const LINE: f32 = 16.0;

    /// Na janela padrão, com as fontes do app (Segoe UI), a tela Metrônomo deixa ao menos
    /// uma linha de folga nos compassos comuns e compostos, a 100%, 125% e 150% e com a
    /// voz disponível ou não (U5-1, D25).
    #[test]
    fn metronome_keeps_a_line_of_slack_at_every_scale() {
        use domain::{Pulse, TimeSignature};
        if cfg!(windows) {
            assert!(
                crate::testkit::app_fonts_loaded(),
                "as medidas valem só com as fontes do app"
            );
        }
        let mut tight = Vec::new();
        for (num, den, pulse) in [
            (4, 4, Pulse::Figure),
            (6, 8, Pulse::Figure),
            (6, 8, Pulse::Dotted),
            (12, 8, Pulse::Dotted),
            (9, 16, Pulse::Dotted),
        ] {
            for voice in [false, true] {
                for scale in [1.0, 1.25, 1.5] {
                    let mut h = metronome_voiced(
                        |p| {
                            p.choose_signature(TimeSignature::new(num, den));
                            p.set_pulse(pulse);
                        },
                        voice,
                    );
                    h.set_pixels_per_point(scale);
                    let out = h.settle();
                    let view = h.shell.controller().view(Instant::now());
                    assert_eq!(view.voice_available, voice, "estado da voz");
                    let timbre = crate::testkit::description_of(&out, "Timbre");
                    assert_eq!(timbre.is_some(), !voice, "dica da voz só sem voz");
                    let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
                    if content + LINE > viewport + 0.5 {
                        tight.push((num, den, pulse, voice, scale, content, viewport));
                    }
                }
            }
        }
        assert!(tight.is_empty(), "sem uma linha de folga: {tight:?}");
    }

    /// Com o treinador tocando, a dica do bloqueio (“O treinador controla o BPM enquanto
    /// toca.”) fica na linha da escala de andamentos; a tela Metrônomo continua com uma
    /// linha de folga a 1280×860 com cada indicador (o círculo é o mais alto), a 100%, 125%
    /// e 150% (U8-7).
    #[test]
    fn metronome_keeps_a_line_of_slack_with_the_trainer_playing() {
        use domain::IndicatorStyle;
        let mut tight = Vec::new();
        for indicator in IndicatorStyle::ALL {
            for scale in [1.0, 1.25, 1.5] {
                let mut h = metronome_with(|p| p.trainer.enabled = true);
                let now = Instant::now();
                let mut settings = h.shell.controller().view(now).settings.clone();
                settings.indicator = indicator;
                h.dispatch(AppAction::EditSettings(Box::new(settings)), now);
                h.dispatch(AppAction::Play(PlaybackMode::Meter), now);
                h.set_pixels_per_point(scale);
                let out = h.settle();
                assert!(h.shell.controller().view(Instant::now()).trainer_locked);
                assert_eq!(
                    nodes_labeled(&out, crate::widgets::BpmNudges::LOCKED_HINT).len(),
                    1,
                    "dica do bloqueio na tela"
                );
                let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
                eprintln!("{indicator:?} a {scale}: conteúdo {content:.0} / área {viewport:.0}");
                if content + LINE > viewport + 0.5 {
                    tight.push((indicator, scale, content, viewport));
                }
            }
        }
        assert!(tight.is_empty(), "sem uma linha de folga: {tight:?}");
    }

    /// A Polirritmia não rola a 1280×860 e deixa uma linha de folga, a 100%, 125% e 150%:
    /// com o treinador tocando (a dica do bloqueio quebra em duas linhas na seção de 216 px,
    /// ao lado dos anéis, mais altos), com o ciclo de 1 tempo (dica a mais no card Ciclo) e
    /// com uma proporção de MMC grande (15:16, legenda “finas demais” da grade) (U8-7).
    #[test]
    fn poly_fits_with_the_trainer_a_beat_cycle_and_a_large_lcm() {
        use domain::PolySpan;
        use domain::poly::Pulses;
        type Setup = fn(&mut domain::Preset);
        let cases: [(&str, Setup, bool); 3] = [
            ("treinador", |p| p.trainer.enabled = true, true),
            ("ciclo de 1 tempo", |p| p.poly.span = PolySpan::Beat, false),
            (
                "15:16",
                |p| {
                    p.poly.a.pulses = Pulses::new(15);
                    p.poly.b.pulses = Pulses::new(16);
                },
                false,
            ),
        ];
        let mut over = Vec::new();
        for (name, setup, play) in cases {
            for scale in [1.0, 1.25, 1.5] {
                let mut h = screen_with(ScreenId::Poly, setup, false);
                if play {
                    h.dispatch(AppAction::Play(PlaybackMode::Poly), Instant::now());
                }
                h.set_pixels_per_point(scale);
                let out = h.settle();
                let rings =
                    crate::testkit::nodes_where(&out, |l| l.starts_with("Anéis da polirritmia"));
                assert_eq!(rings.len(), 1, "tela da Polirritmia");
                if play {
                    assert!(h.shell.controller().view(Instant::now()).trainer_locked);
                    let hint = nodes_labeled(&out, crate::widgets::BpmNudges::LOCKED_HINT);
                    assert_eq!(hint.len(), 1, "dica do bloqueio na tela");
                }
                let (content, viewport) = h.shell.last_scroll().expect("tela desenhada");
                eprintln!("poli {name} a {scale}: conteúdo {content:.0} / área {viewport:.0}");
                if content + LINE > viewport + 0.5 {
                    over.push((name, scale, content, viewport));
                }
            }
        }
        assert!(over.is_empty(), "poli sem uma linha de folga: {over:?}");
    }

    /// De 900 a 1920 px, o card Compasso de um composto (linha do pulso e tempos efetivos,
    /// também o 12/8 pontuado, de título mais largo) não passa da borda, não sobrepõe
    /// controles nem corta texto, e os nomes do pulso cabem com folga no segmento (U5-1).
    #[test]
    fn compound_meter_card_fits_between_900_and_1920_px() {
        use domain::{Pulse, TimeSignature};
        for (num, den, pulse) in [
            (9, 16, Pulse::Figure),
            (9, 16, Pulse::Dotted),
            (12, 8, Pulse::Dotted),
        ] {
            for width in [900.0, 1024.0, 1280.0, 1920.0] {
                let mut ctl = controller_with(sample_log());
                let now = Instant::now();
                let mut preset = ctl.view(now).preset.clone();
                preset.choose_signature(TimeSignature::new(num, den));
                preset.set_pulse(pulse);
                ctl.dispatch(AppAction::EditPreset(Box::new(preset)), now);
                let ids: Vec<u64> = ctl.view(now).notices.iter().map(|n| n.id).collect();
                for id in ids {
                    ctl.dispatch(AppAction::DismissNotice(id), now);
                }
                let mut h = AppHarness::new(ctl, vec2(width, 860.0));
                let out = h.settle();
                let edge = width - 18.0;
                let over: Vec<(String, Rect)> = crate::testkit::labeled_rects(&out)
                    .into_iter()
                    .filter(|(_, r)| r.right() > edge + 0.5)
                    .collect();
                assert!(over.is_empty(), "{pulse:?} a {width} px: {over:?}");
                let overlaps = crate::testkit::overlapping_controls(&out);
                assert!(overlaps.is_empty(), "{pulse:?} a {width} px: {overlaps:?}");
                // A coluna da direita (do card Compasso para baixo): o subtítulo do
                // cabeçalho pode ser cortado de propósito.
                let readout = nodes_labeled(&out, &format!("Compasso {num}/{den}"))[0];
                let column = Rect::from_min_max(
                    egui::pos2(readout.left() - 24.0, readout.top() - 40.0),
                    egui::pos2(width, 860.0),
                );
                let elided = crate::testkit::elided_texts_in(&out, column);
                assert!(elided.is_empty(), "{num}/{den} a {width} px: {elided:?}");
                for p in Pulse::ALL {
                    let meter = domain::Meter::new(TimeSignature::new(num, den), p);
                    let unit = meter.unit();
                    let segment = nodes_labeled(&out, &format!("Pulso {}", unit.label()))[0];
                    let text = h.ctx().fonts_mut(|f| {
                        f.layout_no_wrap(
                            unit.choice_label().to_owned(),
                            crate::theme::bold(13.0),
                            egui::Color32::WHITE,
                        )
                        .size()
                        .x
                    });
                    let room = crate::widgets::Segmented::text_room(segment.width());
                    assert!(
                        room - text >= 6.0,
                        "{num}/{den} a {width} px: {} com {text:.1} de {room:.1} px",
                        unit.choice_label()
                    );
                }
            }
        }
    }

    /// Com o treinador tocando, a linha “Pulso” fica desabilitada com a dica do bloqueio e
    /// um clique nela não muda o pulso nem o BPM (X5-1).
    #[test]
    fn pulse_row_is_locked_while_the_trainer_plays() {
        use domain::{Bpm, Pulse, TimeSignature};
        let mut h = metronome_with(|p| {
            p.choose_signature(TimeSignature::new(6, 8));
            p.set_pulse(Pulse::Figure);
            p.bpm = Bpm::new(180.0);
            p.trainer.enabled = true;
        });
        h.dispatch(AppAction::Play(PlaybackMode::Meter), Instant::now());
        let out = h.settle();
        assert!(h.shell.controller().view(Instant::now()).trainer_locked);
        let dotted = "Pulso ♩. (semínima pontuada)";
        assert_eq!(crate::testkit::is_disabled(&out, dotted), Some(true));
        assert_eq!(
            crate::testkit::description_of(&out, dotted).as_deref(),
            Some(crate::widgets::BpmNudges::LOCKED_HINT)
        );
        let before = h.shell.controller().view(Instant::now()).preset.clone();
        h.click(nodes_labeled(&out, dotted)[0]);
        h.settle();
        let after = h.shell.controller().view(Instant::now()).preset.clone();
        assert_eq!(
            (after.measure().pulse(), after.bpm),
            (before.measure().pulse(), before.bpm),
            "pulso e BPM iguais"
        );
        // Parado, a linha volta a valer (com a dica do pulso como descrição).
        h.dispatch(AppAction::Stop, Instant::now());
        let out = h.settle();
        assert_eq!(crate::testkit::is_disabled(&out, dotted), Some(false));
        assert!(
            crate::testkit::description_of(&out, dotted)
                .is_some_and(|d| d.starts_with("No compasso composto"))
        );
    }

    /// Clicar no pulso pontuado converte o BPM mostrado (♪ = 180 → ♩. = 60) e escolher
    /// 6/8 vindo de 4/4 entra no pontuado com o mesmo número (R1-3, R1-5).
    #[test]
    fn pulse_segment_converts_the_shown_bpm() {
        use domain::{Bpm, Pulse, TimeSignature};
        let mut h = metronome_with(|p| {
            p.choose_signature(TimeSignature::new(6, 8));
            p.set_pulse(Pulse::Figure);
            p.bpm = Bpm::new(180.0);
        });
        let out = h.settle();
        assert!(
            crate::testkit::text_shapes(&out)
                .iter()
                .any(|t| t == "♪ = 180")
        );
        h.click(nodes_labeled(&out, "Pulso ♩. (semínima pontuada)")[0]);
        let out = h.settle();
        let preset = h.shell.controller().view(Instant::now()).preset.clone();
        assert_eq!(
            (preset.measure().pulse(), preset.bpm.rounded()),
            (Pulse::Dotted, 60)
        );
        let shapes = crate::testkit::text_shapes(&out);
        assert!(shapes.iter().any(|t| t == "♩. = 60"), "{shapes:?}");
        h.click(nodes_labeled(&out, "Pulso ♪ (colcheia)")[0]);
        h.settle();
        let preset = h.shell.controller().view(Instant::now()).preset.clone();
        assert_eq!(
            (preset.measure().pulse(), preset.bpm.rounded()),
            (Pulse::Figure, 180)
        );
        // 4/4 → chip 6/8: pontuado, BPM com o mesmo número.
        let mut h = metronome_with(|p| p.bpm = Bpm::new(100.0));
        let out = h.settle();
        h.click(nodes_labeled(&out, "6/8")[0]);
        h.settle();
        let preset = h.shell.controller().view(Instant::now()).preset.clone();
        assert_eq!(
            (preset.measure().pulse(), preset.bpm.rounded()),
            (Pulse::Dotted, 100)
        );
        assert_eq!(preset.measure().beats(), 2);
    }

    /// O 1º quadro já sai com o estilo do app (o tema é aplicado antes do passe) e o tema
    /// do sistema não troca o estilo escolhido (U2-9).
    #[test]
    fn first_frame_uses_the_app_style_and_ignores_the_system_theme() {
        let mut ctl = controller_with(PracticeLog::default());
        let now = Instant::now();
        let mut settings = ctl.view(now).settings.clone();
        settings.theme = domain::ThemeChoice::Light;
        ctl.dispatch(AppAction::EditSettings(Box::new(settings)), now);
        let mut h = AppHarness::new(ctl, vec2(1280.0, 860.0));
        let first = h.frame();
        let light = Palette::LIGHT;
        let fills: Vec<egui::Color32> = crate::testkit::rect_shapes(&first)
            .into_iter()
            .map(|r| r.fill)
            .collect();
        assert!(
            fills.contains(&light.bg),
            "fundo do tema claro no 1º quadro"
        );
        assert!(!fills.contains(&Palette::DARK.bg), "nada do tema escuro");
        assert_eq!(h.ctx().global_style().visuals.panel_fill, light.bg);
        // O Windows passa para o escuro: a escolha “Claro” continua valendo.
        h.set_system_theme(Some(egui::Theme::Dark));
        h.frame();
        assert_eq!(h.ctx().global_style().visuals.panel_fill, light.bg);
    }

    /// Na tela Treinador o Espaço toca no modo Compasso (P3).
    #[test]
    fn space_on_the_trainer_plays_the_meter() {
        let mut h = harness_on(ScreenId::Trainer, 1280.0);
        // O preset ficou na polirritmia: na tela Treinador o Espaço toca o Compasso.
        let now = Instant::now();
        h.dispatch(AppAction::Play(PlaybackMode::Poly), now);
        h.dispatch(AppAction::Stop, now);
        assert_eq!(
            h.shell.controller().view(now).preset.mode,
            PlaybackMode::Poly
        );
        h.settle();
        h.push(key_event(Key::Space, true, false));
        h.frame();
        let view = h.shell.controller().view(Instant::now());
        assert!(view.playing && view.preset.mode == PlaybackMode::Meter);
    }

    /// Confirmada pelo teclado, a confirmação devolve o foco ao botão que a abriu, como
    /// cancelada (U11-5): “Restaurar padrões” → Enter → Tab → Enter em “Confirmar”.
    #[test]
    fn confirming_returns_the_focus_to_the_opener() {
        use crate::testkit::{buttons_labeled, focused_label};
        let mut h = harness_on(ScreenId::Settings, 1280.0);
        h.focus("Restaurar padrões");
        let out = h.press(Key::Enter);
        assert_eq!(buttons_labeled(&out, "Confirmar").len(), 1, "abriu");
        assert_eq!(focused_label(&out).as_deref(), Some("Cancelar"));
        let out = h.press(Key::Tab);
        assert_eq!(focused_label(&out).as_deref(), Some("Confirmar"));
        let out = h.press(Key::Enter);
        assert!(buttons_labeled(&out, "Confirmar").is_empty(), "fechou");
        assert_eq!(
            focused_label(&out).as_deref(),
            Some("Restaurar padrões"),
            "o foco volta ao botão"
        );
    }

    /// O “Salvar preset” devolve o foco ao botão que o abriu ao fechar por Esc, por
    /// “Cancelar” e ao salvar com Enter no nome (`DialogFocus`, U11-8).
    #[test]
    fn save_preset_dialog_returns_the_focus_to_its_button() {
        use crate::testkit::{buttons_labeled, focused_label};
        const SAVE: &str = "Salvar preset";
        let mut h = harness_on(ScreenId::Metronome, 1280.0);
        let open = |h: &mut AppHarness| {
            h.focus(SAVE);
            let out = h.press(Key::Enter);
            assert_eq!(buttons_labeled(&out, "Salvar como novo").len(), 1, "abriu");
        };
        let closed = |out: &egui::FullOutput, how: &str| {
            assert!(
                buttons_labeled(out, "Salvar como novo").is_empty(),
                "{how}: fechou"
            );
            assert_eq!(focused_label(out).as_deref(), Some(SAVE), "{how}");
        };
        open(&mut h);
        let out = h.press(Key::Escape);
        closed(&out, "Esc");
        open(&mut h);
        let out = h.settle();
        h.click(buttons_labeled(&out, "Cancelar")[0]);
        let out = h.settle();
        closed(&out, "Cancelar");
        open(&mut h);
        h.push(Event::Text(" menor".to_owned()));
        h.settle();
        let out = h.press(Key::Enter);
        closed(&out, "Enter no nome");
        let view = h.shell.controller().view(Instant::now());
        let saved = view
            .library
            .setlists()
            .iter()
            .flat_map(|s| &s.items)
            .any(|i| i.preset.name.ends_with(" menor"));
        assert!(saved, "salvou com o nome digitado");
    }

    /// O Play de cada tela e o Espaço nela tocam o mesmo modo, o de `ScreenId::play_mode`
    /// que chega ao contexto, qualquer que seja o do preset parado (U11-7).
    #[test]
    fn play_button_and_space_of_each_screen_play_the_same_mode() {
        for screen in [ScreenId::Metronome, ScreenId::Trainer, ScreenId::Poly] {
            let expected = screen.play_mode().expect("tela com Play");
            for preset_mode in [PlaybackMode::Meter, PlaybackMode::Poly] {
                let mut h = harness_on(screen, 1280.0);
                let stop_in = |h: &mut AppHarness, mode| {
                    let now = Instant::now();
                    h.dispatch(AppAction::Play(mode), now);
                    h.dispatch(AppAction::Stop, now);
                };
                stop_in(&mut h, preset_mode);
                let out = h.settle();
                let play = crate::testkit::buttons_labeled(&out, "Iniciar metrônomo (Espaço)");
                assert_eq!(play.len(), 1, "{screen:?}");
                h.click(play[0]);
                let view = h.shell.controller().view(Instant::now());
                let button = (view.playing, view.preset.mode);
                stop_in(&mut h, preset_mode);
                h.settle();
                h.push(key_event(Key::Space, true, false));
                h.frame();
                let view = h.shell.controller().view(Instant::now());
                let space = (view.playing, view.preset.mode);
                assert_eq!(
                    button,
                    (true, expected),
                    "{screen:?}, preset {preset_mode:?}"
                );
                assert_eq!(space, button, "{screen:?}, preset {preset_mode:?}");
            }
        }
    }

    /// Gap click: os steppers numa linha e os três tipos num segmentado de uma linha, sem
    /// sobreposição, de 900 a 1920 px (P4).
    #[test]
    fn gap_card_never_wraps_between_900_and_1920_px() {
        for width in [900.0, 1024.0, 1212.0, 1280.0, 1440.0, 1920.0] {
            let mut h = harness_on(ScreenId::Trainer, width);
            let out = h.settle();
            let top_of = |label: &str| {
                let rects = nodes_labeled(&out, label);
                assert_eq!(rects.len(), 1, "{label} a {width} px");
                rects[0].center().y
            };
            let steppers = [
                "Diminuir compassos tocados",
                "Aumentar compassos tocados",
                "Diminuir compassos mudos",
                "Aumentar compassos mudos",
            ]
            .map(top_of);
            assert!(
                steppers.iter().all(|t| (t - steppers[0]).abs() < 1.5),
                "steppers numa linha a {width} px: {steppers:?}"
            );
            let kinds = ["Tudo mudo", "Só subdivisões", "Só o tempo 1"].map(top_of);
            assert!(
                kinds.iter().all(|t| (t - kinds[0]).abs() < 1.5),
                "tipos numa linha a {width} px: {kinds:?}"
            );
            let overlaps = crate::testkit::overlapping_controls(&out);
            assert!(overlaps.is_empty(), "{width} px: {overlaps:?}");
        }
    }

    /// Proporções comuns da polirritmia: 4 colunas de mesma largura e 2 linhas cheias, de
    /// 900 a 1920 px (Q6).
    #[test]
    fn poly_ratios_form_a_full_grid_between_900_and_1920_px() {
        let labels: Vec<String> = domain::PolySettings::PRESETS
            .iter()
            .map(|(a, b)| format!("{a}:{b}"))
            .collect();
        for width in [900.0, 1024.0, 1280.0, 1440.0, 1920.0] {
            let mut h = harness_on(ScreenId::Poly, width);
            let out = h.settle();
            let chips: Vec<Rect> = labels
                .iter()
                .map(|l| {
                    let found = nodes_labeled(&out, l);
                    assert_eq!(found.len(), 1, "{l} a {width} px");
                    found[0]
                })
                .collect();
            let w = chips[0].width();
            assert!(
                chips.iter().all(|c| (c.width() - w).abs() < 0.5),
                "larguras a {width} px: {chips:?}"
            );
            let (first, second) = chips.split_at(4);
            for row in [first, second] {
                assert!(
                    row.iter().all(|c| (c.top() - row[0].top()).abs() < 0.5),
                    "linha cheia a {width} px: {row:?}"
                );
            }
            assert!(
                second[0].top() > first[0].bottom(),
                "duas linhas a {width} px"
            );
            for (a, b) in first.iter().zip(second) {
                assert!(
                    (a.left() - b.left()).abs() < 0.5,
                    "colunas alinhadas a {width} px"
                );
            }
        }
    }

    /// De 900 a 1920 px: nenhum widget passa da borda útil da janela e nenhum controle
    /// fica por cima de outro (conteúdo cortado ou empurrado) — U13.
    #[test]
    fn layouts_fit_between_900_and_1920_px() {
        for width in [900.0, 1024.0, 1100.0, 1280.0, 1440.0, 1600.0, 1920.0] {
            for screen in ScreenId::ALL {
                let mut h = harness_on(screen, width);
                let out = h.settle();
                let edge = width - 18.0;
                let over: Vec<(String, Rect)> = crate::testkit::labeled_rects(&out)
                    .into_iter()
                    .filter(|(_, r)| r.right() > edge + 0.5)
                    .collect();
                assert!(
                    over.is_empty(),
                    "{screen:?} a {width} px passa da borda: {over:?}"
                );
                let overlaps = crate::testkit::overlapping_controls(&out);
                assert!(
                    overlaps.is_empty(),
                    "{screen:?} a {width} px tem controles sobrepostos: {overlaps:?}"
                );
            }
        }
    }
}
