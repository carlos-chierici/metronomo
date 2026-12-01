//! Moldura do app: barra lateral, avisos (flutuantes na janela normal, numa faixa de uma
//! linha no compacto), faixa ou selo de arquivo somente leitura e o pisca-borda do tempo 1.

use std::time::Instant;

use application::ports::ReadOnlyReason;
use application::view::{FileKind, VisualState};
use application::{AppAction, Notice, NoticeAction, NoticeKind};
use egui::accesskit::Live;
use egui::{
    Align2, CornerRadius, Frame, Margin, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::router::ScreenId;
use crate::theme::{Palette, bold, font};
use crate::widgets::animation::glow;
use crate::widgets::cache::Keyed;
use crate::widgets::controls::{Button, TARGET};
use crate::widgets::hover::hover_hint;
use crate::widgets::icons::Icon;
use crate::widgets::style::{self, ControlState, Tone};
use domain::Noun;

/// Largura da barra lateral (§4.11).
pub const SIDEBAR_WIDTH: f32 = 200.0;

/// O que o usuário escolheu na barra lateral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarChoice {
    Navigate(ScreenId),
    Compact,
}

/// Item da barra lateral: ícone e rótulo, ativo em acento. As telas são abas; o “Modo
/// compacto” é um botão (não troca de tela).
struct NavItem<'a> {
    icon: Icon,
    label: &'a str,
    active: bool,
    bordered: bool,
    role: Role,
}

impl NavItem<'_> {
    fn info(&self) -> WidgetInfo {
        if self.role == Role::Tab {
            WidgetInfo::selected(Role::Tab, true, self.active, self.label)
        } else {
            WidgetInfo::labeled(self.role, true, self.label)
        }
    }

    /// Desenha e devolve se foi clicado.
    fn show(&self, ui: &mut Ui, p: &Palette) -> bool {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
        response.widget_info(|| self.info());
        let state = ControlState::of(&response, true, self.active);
        self.paint_background(ui.painter(), p, rect, state);
        self.paint_content(ui.painter(), rect, self.color(p, state));
        if state.focused {
            style::focus_ring(ui.painter(), p, rect.shrink(2.0), 8);
        }
        response.clicked()
    }

    fn color(&self, p: &Palette, state: ControlState) -> egui::Color32 {
        match (self.active, state.hovered) {
            (true, _) => p.accent_text,
            (false, true) => p.text,
            (false, false) => p.text2,
        }
    }

    fn paint_background(
        &self,
        painter: &egui::Painter,
        p: &Palette,
        rect: Rect,
        state: ControlState,
    ) {
        if self.active {
            painter.rect_filled(rect, CornerRadius::same(10), p.nav_active);
        } else if state.hovered {
            painter.rect_filled(rect, CornerRadius::same(10), p.field);
        }
        if self.bordered {
            painter.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
        }
    }

    fn paint_content(&self, painter: &egui::Painter, rect: Rect, color: egui::Color32) {
        self.icon.paint(
            painter,
            Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(20.0, 20.0)),
            color,
        );
        painter.text(
            pos2(rect.left() + 44.0, rect.center().y),
            Align2::LEFT_CENTER,
            self.label,
            if self.active { bold(14.0) } else { font(14.0) },
            color,
        );
    }
}

fn brand(ui: &mut Ui, p: &Palette) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let (logo, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
        ui.painter()
            .rect_filled(logo, CornerRadius::same(10), p.accent_fill);
        Icon::Metronome.paint(ui.painter(), logo.shrink(7.0), p.on_accent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new("Metrônomo").font(bold(15.0)).color(p.text));
            ui.label(
                RichText::new("Estúdio de prática")
                    .font(font(11.0))
                    .color(p.text3),
            );
        });
    });
}

/// Barra lateral: marca, telas e o botão do modo compacto no rodapé.
pub fn sidebar(ui: &mut Ui, p: &Palette, current: ScreenId) -> Option<SidebarChoice> {
    let mut choice = None;
    ui.add_space(6.0);
    brand(ui, p);
    ui.add_space(16.0);
    for screen in ScreenId::ALL {
        let item = NavItem {
            icon: screen.icon(),
            label: screen.label(),
            active: screen == current,
            bordered: false,
            role: Role::Tab,
        };
        if item.show(ui, p) {
            choice = Some(SidebarChoice::Navigate(screen));
        }
    }
    let rest = ui.available_height() - 56.0;
    if rest > 0.0 {
        ui.add_space(rest);
    }
    let compact = NavItem {
        icon: Icon::Compact,
        label: "Modo compacto",
        active: false,
        bordered: true,
        role: Role::Button,
    };
    if compact.show(ui, p) {
        choice = Some(SidebarChoice::Compact);
    }
    choice
}

/// Ação escolhida num aviso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeChoice {
    Dismiss(u64),
    Retry,
}

impl NoticeChoice {
    pub fn into_action(self) -> AppAction {
        match self {
            Self::Dismiss(id) => AppAction::DismissNotice(id),
            Self::Retry => AppAction::RetryAudio,
        }
    }
}

/// Papel e “região viva” de um aviso no AccessKit: o leitor de tela anuncia o aviso
/// novo sem tirar o foco; erros interrompem (`Assertive`).
fn live_region(kind: NoticeKind) -> (Role, Live) {
    match kind {
        NoticeKind::Error => (Role::Alert, Live::Assertive),
        NoticeKind::Info | NoticeKind::Warning => (Role::Status, Live::Polite),
    }
}

/// Escopo de um aviso: nó do AccessKit com o texto, papel e região viva, criado antes do
/// conteúdo (os botões ficam dentro dele).
fn notice_scope<R>(ui: &mut Ui, n: &Notice, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (role, live) = live_region(n.kind);
    let builder = UiBuilder::new()
        .id_salt(("aviso", n.id))
        .accessibility_role(role);
    ui.scope_builder(builder, |ui| {
        let id = ui.unique_id();
        // O texto vira o nome do nó só quando o leitor de tela pede a árvore (sem copiar o
        // texto a cada quadro, U6-5).
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_live(live);
            node.set_label(n.text.as_str());
        });
        add(ui)
    })
    .inner
}

/// Largura máxima de um aviso flutuante (nunca maior que a janela).
pub fn notice_width(window_width: f32) -> f32 {
    const MAX: f32 = 380.0;
    MAX.min(window_width - 36.0).max(160.0)
}

fn notice_colors(p: &Palette, kind: NoticeKind) -> (egui::Color32, egui::Color32) {
    match kind {
        NoticeKind::Info => (p.card, p.control_border),
        NoticeKind::Warning => (p.warn_bg, p.accent_border),
        NoticeKind::Error => (p.error_bg, p.danger_border),
    }
}

/// Um aviso: os botões ficam à direita e o texto quebra no espaço que sobra.
fn notice_card(ui: &mut Ui, p: &Palette, n: &Notice, width: f32) -> Option<NoticeChoice> {
    notice_scope(ui, n, |ui| notice_card_body(ui, p, n, width))
}

fn notice_card_body(ui: &mut Ui, p: &Palette, n: &Notice, width: f32) -> Option<NoticeChoice> {
    let (fill, edge) = notice_colors(p, n.kind);
    let mut choice = None;
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            let inner = width - 30.0;
            ui.set_width(inner);
            // Linha de altura do próprio conteúdo (nunca a altura toda da área): texto que
            // quebra na largura que sobra e o botão de fechar à direita.
            ui.horizontal_top(|ui| {
                let text_w = (inner - TARGET - ui.spacing().item_spacing.x).max(60.0);
                ui.allocate_ui(vec2(text_w, 0.0), |ui| {
                    ui.set_max_width(text_w);
                    ui.add(
                        egui::Label::new(RichText::new(&n.text).font(font(13.0)).color(p.text))
                            .wrap(),
                    );
                });
                if Button::icon(Icon::Close, "Dispensar aviso")
                    .tone(Tone::Ghost)
                    .show(ui, p)
                    .clicked()
                {
                    choice = Some(NoticeChoice::Dismiss(n.id));
                }
            });
            if n.action == Some(NoticeAction::RetryAudio)
                && Button::new("Tentar novamente")
                    .tone(Tone::Primary)
                    .show(ui, p)
                    .clicked()
            {
                choice = Some(NoticeChoice::Retry);
            }
        });
    choice
}

/// Altura da faixa de aviso do modo compacto (uma linha com os botões).
pub const COMPACT_NOTICE_HEIGHT: f32 = TARGET;

/// Aviso do modo compacto: só o mais recente, numa faixa de uma linha (texto cortado com
/// “…”, completo na dica e no AccessKit) que entra no fluxo da tela, então nunca cobre o
/// BPM nem o Play.
pub fn compact_notice(ui: &mut Ui, p: &Palette, list: &[Notice]) -> Option<NoticeChoice> {
    let n = list.last()?;
    notice_scope(ui, n, |ui| compact_notice_body(ui, p, n))
}

fn compact_notice_body(ui: &mut Ui, p: &Palette, n: &Notice) -> Option<NoticeChoice> {
    let (fill, edge) = notice_colors(p, n.kind);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, COMPACT_NOTICE_HEIGHT), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        fill,
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.shrink2(vec2(10.0, 0.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    let mut choice = None;
    row.spacing_mut().item_spacing.x = 4.0;
    if Button::icon(Icon::Close, "Dispensar aviso")
        .tone(Tone::Ghost)
        .show(&mut row, p)
        .clicked()
    {
        choice = Some(NoticeChoice::Dismiss(n.id));
    }
    if n.action == Some(NoticeAction::RetryAudio)
        && Button::new("Tentar novamente")
            .tone(Tone::Primary)
            .show(&mut row, p)
            .clicked()
    {
        choice = Some(NoticeChoice::Retry);
    }
    let text = egui::Label::new(RichText::new(&n.text).font(font(12.0)).color(p.text)).truncate();
    row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let _ = hover_hint(ui.add(text), &n.text, &n.text);
    });
    choice
}

/// Avisos flutuantes no canto inferior direito (janela normal).
pub fn notices(ctx: &egui::Context, p: &Palette, list: &[Notice]) -> Option<NoticeChoice> {
    if list.is_empty() {
        return None;
    }
    let width = notice_width(ctx.content_rect().width());
    let mut choice = None;
    egui::Area::new(egui::Id::unique("avisos"))
        .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -18.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_max_width(width);
            for n in list.iter().rev() {
                if let Some(c) = notice_card(ui, p, n, width) {
                    choice = Some(c);
                }
                ui.add_space(6.0);
            }
        });
    choice
}

/// Texto da faixa fixa para um arquivo protegido.
pub fn read_only_message(kind: FileKind, reason: ReadOnlyReason) -> String {
    let file = kind.file_name();
    match reason {
        ReadOnlyReason::NewerVersion => format!(
            "{file} foi gravado por uma versão mais nova do Metrônomo: as alterações desta sessão não serão salvas nele."
        ),
        ReadOnlyReason::Unreadable => format!(
            "{file} está em uso por outro programa ou sem permissão de leitura: o arquivo foi preservado e as alterações desta sessão não serão salvas nele."
        ),
    }
}

/// Resumo de uma linha dos arquivos protegidos (modo compacto).
pub fn read_only_summary(files: &[(FileKind, ReadOnlyReason)]) -> String {
    Noun::new("arquivo não será salvo", "arquivos não serão salvos").count(files.len())
}

/// Texto completo dos arquivos protegidos (dica e leitor de tela).
pub fn read_only_details(files: &[(FileKind, ReadOnlyReason)]) -> String {
    files
        .iter()
        .map(|(kind, reason)| read_only_message(*kind, *reason))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Textos dos arquivos protegidos já montados: as mensagens de cada arquivo (faixa fixa e
/// Configurações) e o resumo, o nome acessível e a dica do selo do compacto.
struct ReadOnlyMessages {
    messages: Vec<String>,
    /// “resumo: detalhes” (nome acessível do selo) e “resumo.\ndetalhes” (dica).
    spoken: String,
    tooltip: String,
}

impl ReadOnlyMessages {
    fn of(files: &[(FileKind, ReadOnlyReason)]) -> Self {
        let summary = read_only_summary(files);
        let details = read_only_details(files);
        Self {
            messages: files
                .iter()
                .map(|(kind, reason)| read_only_message(*kind, *reason))
                .collect(),
            spoken: format!("{summary}: {details}"),
            tooltip: format!("{summary}.\n{details}"),
        }
    }
}

/// Arquivos protegidos (D14): a faixa fixa, o selo do compacto e as mensagens das
/// Configurações, com os textos montados só quando a lista de arquivos muda (U6-5).
#[derive(Default)]
pub struct ReadOnlyTexts {
    texts: Keyed<Vec<(FileKind, ReadOnlyReason)>, ReadOnlyMessages>,
}

impl ReadOnlyTexts {
    fn of(&mut self, files: &[(FileKind, ReadOnlyReason)]) -> &ReadOnlyMessages {
        self.texts.get_by(files, ReadOnlyMessages::of)
    }

    /// A mensagem de cada arquivo protegido.
    pub fn messages(&mut self, files: &[(FileKind, ReadOnlyReason)]) -> &[String] {
        &self.of(files).messages
    }

    /// Selo do modo compacto (D14 numa linha só): ícone de alerta que não some, com o
    /// resumo e o texto completo na dica e no AccessKit.
    pub fn badge(&mut self, ui: &mut Ui, p: &Palette, files: &[(FileKind, ReadOnlyReason)]) {
        if files.is_empty() {
            return;
        }
        let texts = self.of(files);
        let (rect, response) = ui.allocate_exact_size(vec2(TARGET, TARGET), Sense::hover());
        let spoken = texts.spoken.as_str();
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, spoken));
        ui.painter().rect(
            rect,
            CornerRadius::same(10),
            p.warn_bg,
            Stroke::new(1.0, p.accent_border),
            StrokeKind::Inside,
        );
        Icon::Warning.paint(ui.painter(), rect.shrink(8.0), p.accent_text);
        // O nome acessível já tem o resumo e os detalhes: o tooltip não vira descrição.
        let tooltip = texts.tooltip.as_str();
        let _ = response.on_hover_ui(|ui| {
            ui.label(tooltip);
        });
    }

    /// Faixa fixa no topo (D14): não some nem tem botão de fechar.
    pub fn banner(&mut self, ui: &mut Ui, p: &Palette, files: &[(FileKind, ReadOnlyReason)]) {
        if files.is_empty() {
            return;
        }
        let texts = self.of(files);
        egui::Panel::top("somente-leitura")
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(p.warn_bg)
                    .stroke(Stroke::new(1.0, p.accent_border))
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                for message in &texts.messages {
                    ui.add(
                        egui::Label::new(RichText::new(message).font(font(13.0)).color(p.text))
                            .wrap(),
                    );
                }
            });
    }

    #[cfg(test)]
    fn spoken(&mut self, files: &[(FileKind, ReadOnlyReason)]) -> &str {
        &self.of(files).spoken
    }
}

/// Pisca a borda da janela no tempo 1 (§4.8: âmbar por 120 ms).
pub struct FlashBorder<'a> {
    pub enabled: bool,
    pub playing: bool,
    pub visual: &'a VisualState,
}

impl FlashBorder<'_> {
    pub const SECS: f32 = 0.12;

    /// Intensidade (0 = nada a pintar).
    pub fn intensity(&self, now: Instant) -> f32 {
        if self.enabled && self.playing && !self.visual.count_in {
            glow(self.visual.bar_start, now, Self::SECS)
        } else {
            0.0
        }
    }

    pub fn paint(&self, ctx: &egui::Context, p: &Palette, now: Instant) {
        let g = self.intensity(now);
        if g <= 0.0 {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("piscar-borda"),
        ));
        painter.rect_stroke(
            ctx.content_rect().shrink(2.0),
            0.0,
            Stroke::new(6.0, p.accent_graphic.gamma_multiply(g)),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Avisos como a moldura mostra: flutuantes ou, no compacto, a faixa no fluxo.
    fn show_notices(ui: &mut Ui, p: &Palette, list: &[Notice], compact: bool) {
        if compact {
            compact_notice(ui, p, list);
        } else {
            notices(ui.ctx(), p, list);
        }
    }

    fn notice(id: u64, kind: NoticeKind, text: &str) -> Notice {
        Notice::standalone(id, kind, text, None)
    }

    /// Região viva do nó com o rótulo dado.
    fn live_of(out: &egui::FullOutput, label: &str) -> Option<Live> {
        let update = out.platform_output.accesskit_update.as_ref()?;
        update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .and_then(|(_, n)| n.live())
    }

    #[test]
    fn notices_are_live_regions_and_errors_interrupt() {
        use crate::testkit::UiHarness;
        let list = [
            notice(1, NoticeKind::Info, "Áudio reconectado."),
            notice(2, NoticeKind::Error, "Falha ao gravar settings.json."),
        ];
        for compact in [false, true] {
            let mut h = UiHarness::new(1280.0, 700.0);
            h.frame_output(|ui, p| show_notices(ui, p, &list, compact));
            let out = h.frame_output(|ui, p| show_notices(ui, p, &list, compact));
            assert_eq!(
                live_of(&out, "Falha ao gravar settings.json."),
                Some(Live::Assertive)
            );
            if !compact {
                assert_eq!(live_of(&out, "Áudio reconectado."), Some(Live::Polite));
            }
        }
    }

    #[test]
    fn sidebar_screens_are_tabs_and_compact_is_a_button() {
        use crate::testkit::{UiHarness, nodes};
        use egui::accesskit::Role as AkRole;
        let mut h = UiHarness::new(220.0, 700.0);
        let out = h.frame_output(|ui, p| {
            sidebar(ui, p, ScreenId::Metronome);
        });
        // A marca “Metrônomo” no topo é um rótulo: só os controles contam.
        let role_of = |label: &str| {
            nodes(&out)
                .into_iter()
                .find(|n| n.label.as_deref() == Some(label) && n.role != AkRole::Label)
                .map(|n| n.role)
        };
        assert_eq!(role_of("Modo compacto"), Some(AkRole::Button));
        assert_eq!(role_of("Metrônomo"), Some(AkRole::Tab));
    }

    #[test]
    fn compact_summary_counts_the_protected_files() {
        let one = [(FileKind::Settings, ReadOnlyReason::NewerVersion)];
        assert_eq!(read_only_summary(&one), "1 arquivo não será salvo");
        let two = [
            (FileKind::Settings, ReadOnlyReason::NewerVersion),
            (FileKind::History, ReadOnlyReason::Unreadable),
        ];
        assert_eq!(read_only_summary(&two), "2 arquivos não serão salvos");
        assert!(read_only_details(&two).contains("history.json"));
    }

    #[test]
    fn notices_stay_within_the_window() {
        assert!((notice_width(1280.0) - 380.0).abs() < 0.01);
        assert!(notice_width(300.0) <= 264.0);
    }

    #[test]
    fn long_notice_wraps_and_keeps_its_buttons_inside() {
        use crate::testkit::{UiHarness, nodes_labeled};
        let notice = Notice::standalone(
            1,
            NoticeKind::Error,
            "Não foi possível abrir o dispositivo de áudio escolhido. ".repeat(6),
            Some(NoticeAction::RetryAudio),
        );
        let list = [notice];
        for (window, compact) in [(1280.0, false), (420.0, true)] {
            let mut h = UiHarness::new(window, 700.0);
            let mut out = h.frame_output(|ui, p| {
                show_notices(ui, p, &list, compact);
            });
            for _ in 0..3 {
                out = h.frame_output(|ui, p| {
                    show_notices(ui, p, &list, compact);
                });
            }
            let left = if compact {
                0.0
            } else {
                window - 18.0 - notice_width(window)
            };
            for label in ["Dispensar aviso", "Tentar novamente"] {
                let rects = nodes_labeled(&out, label);
                assert_eq!(rects.len(), 1, "{label} a {window} px");
                let r = rects[0];
                assert!(
                    r.left() >= left - 0.5 && r.right() <= window - 8.0 + 0.5,
                    "{label} fora do aviso a {window} px: {r:?}"
                );
            }
        }
    }

    #[test]
    fn notice_area_is_only_as_tall_as_its_cards() {
        use crate::testkit::UiHarness;
        let short = Notice::standalone(
            2,
            NoticeKind::Error,
            "Erro de áudio.",
            Some(NoticeAction::RetryAudio),
        );
        let list = [short];
        let mut h = UiHarness::new(1280.0, 860.0);
        for _ in 0..4 {
            h.frame_output(|ui, p| {
                notices(ui.ctx(), p, &list);
            });
        }
        let area = h
            .ctx()
            .memory(|m| m.area_rect(egui::Id::unique("avisos")))
            .expect("área dos avisos");
        // Texto curto + botão: bem menos que a janela (antes ocupava quase a altura toda e
        // engolia cliques nos botões embaixo dela).
        assert!(area.height() < 140.0, "{area:?}");
    }

    #[test]
    fn flash_border_only_after_count_in() {
        let now = Instant::now();
        let mut visual = VisualState {
            bar_start: Some(now),
            count_in: true,
            ..VisualState::default()
        };
        let border = |v: &VisualState| {
            FlashBorder {
                enabled: true,
                playing: true,
                visual: v,
            }
            .intensity(now)
        };
        assert!(
            border(&visual).abs() < f32::EPSILON,
            "não pisca na contagem"
        );
        visual.count_in = false;
        assert!(border(&visual) > 0.9);
    }

    /// Os textos dos arquivos protegidos só são refeitos quando a lista muda (U6-5).
    #[test]
    fn read_only_texts_are_rebuilt_only_when_the_files_change() {
        let mut texts = ReadOnlyTexts::default();
        let one = [(FileKind::Settings, ReadOnlyReason::NewerVersion)];
        let first = texts.messages(&one).as_ptr();
        assert_eq!(texts.messages(&one).as_ptr(), first, "mesma lista");
        assert!(texts.spoken(&one).starts_with("1 arquivo não será salvo: "));
        let two = [
            (FileKind::Settings, ReadOnlyReason::NewerVersion),
            (FileKind::History, ReadOnlyReason::Unreadable),
        ];
        assert_eq!(texts.messages(&two).len(), 2);
        assert!(
            texts
                .spoken(&two)
                .starts_with("2 arquivos não serão salvos: ")
        );
    }

    #[test]
    fn read_only_messages_name_the_file_and_reason() {
        let newer = read_only_message(FileKind::Settings, ReadOnlyReason::NewerVersion);
        assert!(newer.starts_with("settings.json") && newer.contains("versão mais nova"));
        let locked = read_only_message(FileKind::History, ReadOnlyReason::Unreadable);
        assert!(locked.starts_with("history.json") && locked.contains("em uso"));
    }
}
