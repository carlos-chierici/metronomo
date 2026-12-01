//! Controles compostos usados por várias telas: ladrilho com título e subtítulo, botão
//! redondo de iniciar/parar, chip de subdivisão, pílula liga/desliga, pílulas de
//! informação, selo ligado/desligado (`state_badge`), texto auxiliar de largura reservada
//! (`hint_reserved`), caixa de campo, caixas só de leitura lado a lado (`value_boxes`) e
//! linha de volume.

use domain::sound::Volume;
use domain::{PlaybackMode, SubdivisionText};
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, Response, RichText, Role,
    Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};

use crate::theme::{Palette, bold, font};
use crate::widgets::controls::{Slider, TARGET, caption, hint};
use crate::widgets::hover::{self, hover_hint};
use crate::widgets::icons::Icon;
use crate::widgets::style::{self, ControlState, Look, Tone};

/// Ladrilho clicável com título e subtítulo (TAP, contagem inicial).
pub struct TileButton<'a> {
    title: &'a str,
    subtitle: &'a str,
    width: f32,
    enabled: bool,
    /// Dica de hover (e descrição) quando desabilitado: por que está bloqueado (U8-4).
    disabled_hint: Option<&'a str>,
    title_color: Option<Color32>,
    /// Ladrilho que liga/desliga uma opção (U9-4): o nome é só o título (fixo, a ação), o
    /// estado vai no `toggled` do AccessKit e o subtítulo vira a descrição.
    toggled: Option<bool>,
}

impl<'a> TileButton<'a> {
    pub const HEIGHT: f32 = 64.0;

    pub fn new(title: &'a str, subtitle: &'a str, width: f32) -> Self {
        Self {
            title,
            subtitle,
            width,
            enabled: true,
            disabled_hint: None,
            title_color: None,
            toggled: None,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Dica mostrada enquanto o ladrilho está desabilitado (como em
    /// [`crate::widgets::Button::disabled_hint`]).
    pub fn disabled_hint(mut self, hint: &'a str) -> Self {
        self.disabled_hint = Some(hint);
        self
    }

    /// Ladrilho alternável no estado `on` (botão alternável na UIA, U9-4).
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    /// Cor do título (o padrão é a cor do texto).
    pub fn title_color(mut self, color: Color32) -> Self {
        self.title_color = Some(color);
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let enabled = style::is_enabled(ui, self.enabled);
        let (rect, response) = ui.allocate_exact_size(
            vec2(self.width, Self::HEIGHT),
            style::sense(enabled, Sense::click()),
        );
        match self.toggled {
            Some(on) => {
                response
                    .widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, self.title));
                hover::describe(&response, self.subtitle);
            }
            None => response.widget_info(|| {
                WidgetInfo::labeled(
                    Role::Button,
                    enabled,
                    format!("{} — {}", self.title, self.subtitle),
                )
            }),
        }
        if ui.is_rect_visible(rect) {
            let state = ControlState::of(&response, enabled, false);
            let look = Look::of(p, Tone::Normal, state);
            let painter = ui.painter();
            look.paint_box(painter, rect, 16);
            let title_color = self
                .title_color
                .unwrap_or(p.text)
                .gamma_multiply(state.alpha());
            let title = painter.layout_no_wrap(self.title.to_owned(), bold(16.0), title_color);
            painter.galley(
                rect.center() - vec2(title.size().x / 2.0, 9.0 + title.size().y / 2.0),
                title,
                title_color,
            );
            let sub_color = p.text2.gamma_multiply(state.alpha());
            let sub = painter.layout_no_wrap(self.subtitle.to_owned(), font(11.0), sub_color);
            painter.galley(
                rect.center() + vec2(-sub.size().x / 2.0, 13.0 - sub.size().y / 2.0),
                sub,
                sub_color,
            );
            if state.focused {
                style::focus_ring(painter, p, rect, 16);
            }
        }
        match self.disabled_hint.filter(|_| !enabled) {
            Some(why) => hover_hint(response, self.title, why),
            None => response,
        }
    }
}

/// O que o Play de uma tela faz agora (`ScreenContext::play_state`, U10-2): o ícone, o
/// nome e a dica. O nome só promete o Espaço quando o Espaço faz o mesmo que o botão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    /// Nada toca: o botão e o Espaço iniciam.
    Start,
    /// Toca no modo da tela: o botão e o Espaço param.
    Stop,
    /// Outro modo toca: o botão troca para o modo dado (o Espaço só pararia).
    Switch(PlaybackMode),
}

impl PlayState {
    /// Nome lido pelo leitor de tela.
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Iniciar metrônomo (Espaço)",
            Self::Stop => "Parar metrônomo (Espaço)",
            Self::Switch(PlaybackMode::Meter) => "Tocar no modo Compasso",
            Self::Switch(PlaybackMode::Poly) => "Tocar no modo Polirritmia",
        }
    }

    /// Dica de hover (com a troca de modo explicada; nos outros casos, o próprio nome).
    pub fn hint(self) -> &'static str {
        match self {
            Self::Switch(PlaybackMode::Meter) => {
                "Para a polirritmia e toca no modo Compasso (o Espaço só para)."
            }
            Self::Switch(PlaybackMode::Poly) => {
                "Para o modo Compasso e toca a polirritmia (o Espaço só para)."
            }
            other => other.label(),
        }
    }

    /// O ícone de parar (só tocando no modo da tela).
    fn stops(self) -> bool {
        self == Self::Stop
    }
}

/// Botão redondo iniciar/parar, no estado `state`.
pub fn play_button(ui: &mut Ui, p: &Palette, state: PlayState, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let playing = state.stops();
    let label = state.label();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let state = ControlState::of(&response, true, false);
        let look = Look::of(p, Tone::Primary, state);
        let painter = ui.painter();
        painter.circle(
            rect.center(),
            size / 2.0,
            look.fill,
            Stroke::new(1.0, look.stroke),
        );
        let icon = if playing { Icon::Stop } else { Icon::Play };
        icon.paint(
            painter,
            Rect::from_center_size(rect.center(), vec2(size * 0.42, size * 0.42)),
            look.text,
        );
        if state.focused {
            style::focus_circle(painter, p, rect.center(), size / 2.0);
        }
    }
    hover_hint(response, label, state.hint())
}

/// Tamanho do texto para caber em `room` px: `base`, ou menor (até `min`) quando o texto
/// natural passa da largura.
fn fit_size(ui: &Ui, text: &str, base: f32, min: f32, room: f32) -> f32 {
    let natural = text_width(ui, text, bold(base));
    if natural <= room {
        base
    } else {
        (base * room / natural).max(min)
    }
}

/// Chip de subdivisão com os textos do domain: com glifo, o glifo grande e o nome curto
/// embaixo; sem glifo (mínima, fusas, semifusas, semicolcheia simples, swing — V6-1), só
/// o nome curto, numa linha centrada. A altura é a mesma nos dois casos.
pub struct SubdivisionChip {
    pub text: SubdivisionText,
    pub selected: bool,
    pub width: f32,
}

impl SubdivisionChip {
    /// Altura do chip.
    const HEIGHT: f32 = 48.0;
    /// Tamanho do glifo grande.
    const GLYPH_SIZE: f32 = 20.0;
    /// Menor tamanho do glifo quando ele não cabe.
    const GLYPH_MIN_SIZE: f32 = 11.0;
    /// Tamanho do nome sozinho (sem glifo) e o menor a que ele encolhe.
    const NAME_SIZE: f32 = 14.0;
    const NAME_MIN_SIZE: f32 = 10.0;
    /// Folga do texto até as bordas do chip, somando os dois lados.
    pub const TEXT_PADDING: f32 = 12.0;

    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let enabled = ui.is_enabled();
        let label = self.text.label;
        let (rect, response) = ui.allocate_exact_size(
            vec2(self.width.max(56.0), Self::HEIGHT),
            style::sense(enabled, Sense::click()),
        );
        response
            .widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, self.selected, label));
        if ui.is_rect_visible(rect) {
            let state = ControlState::of(&response, enabled, self.selected);
            let look = Look::of(p, Tone::Choice, state);
            look.paint_box(ui.painter(), rect, 10);
            let room = rect.width() - Self::TEXT_PADDING;
            match self.text.glyph {
                Some(glyph) => {
                    let size = fit_size(ui, glyph, Self::GLYPH_SIZE, Self::GLYPH_MIN_SIZE, room);
                    paint_centered(
                        ui,
                        glyph,
                        bold(size),
                        look.text,
                        rect.center() - vec2(0.0, 7.0),
                    );
                    let short = self.text.short;
                    paint_centered(
                        ui,
                        short,
                        font(10.5),
                        look.text,
                        rect.center() + vec2(0.0, 12.0),
                    );
                }
                None => {
                    let short = self.text.short;
                    let size = fit_size(ui, short, Self::NAME_SIZE, Self::NAME_MIN_SIZE, room);
                    paint_ink_centered(ui, short, bold(size), look.text, rect.center());
                }
            }
            if state.focused {
                style::focus_ring(ui.painter(), p, rect, 10);
            }
        }
        hover_hint(response, label, label)
    }
}

/// Texto de uma linha com a caixa da linha centrada em `center`.
fn paint_centered(ui: &Ui, text: &str, font: FontId, color: Color32, center: egui::Pos2) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let pos = center - galley.size() / 2.0;
    ui.painter().galley(pos, galley, color);
}

/// Texto de uma linha com a tinta (as letras, sem o espaço das descendentes que não há)
/// centrada em `center`: um nome sozinho fica no meio do chip.
fn paint_ink_centered(ui: &Ui, text: &str, font: FontId, color: Color32, center: egui::Pos2) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let pos = center - galley.mesh_bounds.center().to_vec2();
    ui.painter().galley(pos, galley, color);
}

/// Largura natural de uma pílula de posição.
pub const PILL_W: f32 = 38.0;
/// Menor largura de uma pílula (cabe “&” e “7” em negrito 13).
pub const PILL_MIN_W: f32 = 26.0;

/// Largura de cada uma de `count` pílulas para caberem numa linha de `available` px com
/// `gap` entre elas: a natural quando cabe, senão encolhe até [`PILL_MIN_W`].
pub fn pill_width(available: f32, count: usize, gap: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let n = count.max(1) as f32;
    ((available - gap * (n - 1.0)) / n).clamp(PILL_MIN_W, PILL_W)
}

/// Textos de uma pílula de posição, montados uma vez pelo chamador (U7-8): a sílaba
/// mostrada e o que o leitor de tela lê.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PillTexts {
    label: String,
    /// “Posição 3 de 4”.
    name: String,
    /// A sílaba (“&”), quando não é o próprio número da posição.
    description: Option<String>,
}

impl PillTexts {
    /// Posição `index` (a partir de 0) de `count`, com a sílaba `syllable`.
    pub fn position(index: usize, count: usize, syllable: String) -> Self {
        let number = index + 1;
        Self {
            name: format!("Posição {number} de {count}"),
            description: (syllable != number.to_string()).then(|| syllable.clone()),
            label: syllable,
        }
    }

    /// A descrição lida depois da posição (os testes conferem quando há).
    #[cfg(test)]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

/// Pílula liga/desliga (posição da subdivisão): mostra a sílaba e o leitor de tela lê a
/// posição, com a sílaba como descrição ([`PillTexts`]).
pub fn toggle_pill(ui: &mut Ui, p: &Palette, texts: &PillTexts, on: bool, width: f32) -> Response {
    let enabled = ui.is_enabled();
    let width = width.clamp(PILL_MIN_W, PILL_W);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, TARGET), style::sense(enabled, Sense::click()));
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, &texts.name));
    if let Some(description) = &texts.description {
        hover::describe(&response, description);
    }
    let label = texts.label.as_str();
    if ui.is_rect_visible(rect) {
        let state = ControlState::of(&response, enabled, on);
        let look = Look::of(p, Tone::Toggle, state);
        let painter = ui.painter();
        look.paint_box(painter, rect, 8);
        let text = painter.layout_no_wrap(label.to_owned(), bold(13.0), look.text);
        painter.galley(rect.center() - text.size() / 2.0, text, look.text);
        if state.focused {
            style::focus_ring(painter, p, rect, 8);
        }
    }
    response
}

fn pill_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 7))
}

/// Largura de `text` numa fonte (para reservar o espaço do conteúdo mais largo).
fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
        .size()
        .x
}

/// Texto pintado numa caixa da largura do texto mais largo que pode aparecer ali; o
/// chamador dá o `widget_info` (leitura única pelo leitor de tela).
fn reserved_text(ui: &mut Ui, text: &str, font: FontId, color: Color32, widest: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color);
    let size = galley.size();
    let width = text_width(ui, widest, font).max(size.x);
    let (rect, response) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - size.y / 2.0),
        galley,
        color,
    );
    response
}

/// Texto auxiliar com a largura do texto mais largo que pode aparecer no lugar (dicas que
/// mudam com o estado não mexem no arranjo do cabeçalho).
pub fn hint_reserved(ui: &mut Ui, p: &Palette, text: &str, widest: &str) {
    let response = reserved_text(ui, text, font(12.0), p.text3, widest);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// Pílula de informação “rótulo valor” (cabeçalhos). A largura do valor é a do valor mais
/// largo do formato ([`Self::reserve`]): o conteúdo que muda a cada compasso não muda a
/// largura das ações, então o cabeçalho não alterna entre uma e duas linhas.
pub struct InfoPill<'a> {
    label: &'a str,
    value: &'a str,
    widest: &'a str,
}

impl<'a> InfoPill<'a> {
    pub fn new(label: &'a str, value: &'a str) -> Self {
        Self {
            label,
            value,
            widest: value,
        }
    }

    /// Valor mais largo que pode aparecer (p.ex. “000” ou “00:00”).
    pub fn reserve(mut self, widest: &'a str) -> Self {
        self.widest = widest;
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        pill_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.label).font(font(13.0)).color(p.text2));
                let value = reserved_text(ui, self.value, bold(14.0), p.text, self.widest);
                let text = self.value;
                value.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
            });
        });
    }
}

/// Pílula de status com o ponto aceso quando ativo (largura do texto mais largo do formato;
/// lida pelo leitor de tela como status).
pub struct StatusPill<'a> {
    text: &'a str,
    active: bool,
    widest: &'a str,
    hint: Option<&'a str>,
}

impl<'a> StatusPill<'a> {
    pub fn new(text: &'a str, active: bool) -> Self {
        Self {
            text,
            active,
            widest: text,
            hint: None,
        }
    }

    pub fn reserve(mut self, widest: &'a str) -> Self {
        self.widest = widest;
        self
    }

    /// Dica ao passar o mouse (vazia = sem dica).
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint).filter(|h| !h.is_empty());
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        pill_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                let dot = if self.active {
                    p.accent_graphic
                } else {
                    p.text3
                };
                ui.painter().circle_filled(r.center(), 5.0, dot);
                let response = reserved_text(ui, self.text, font(13.0), p.text, self.widest);
                let text = self.text;
                response.widget_info(|| WidgetInfo::labeled(Role::Status, true, text));
                if let Some(hint) = self.hint {
                    let _ = hover_hint(response, text, hint);
                }
            });
        });
    }
}

/// Selo “Ligado”/“Desligado” de uma rotina (mesma largura nos dois estados).
pub fn state_badge(ui: &mut Ui, p: &Palette, on: bool) {
    const ON: &str = "Ligado";
    const OFF: &str = "Desligado";
    let (text, fill, edge, color) = if on {
        (ON, p.nav_active, p.accent_border, p.accent_text)
    } else {
        (OFF, p.field, p.border, p.text2)
    };
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            let response = reserved_text(ui, text, bold(11.0), color, OFF);
            response.widget_info(|| WidgetInfo::labeled(Role::Status, true, text));
        });
}

/// Caixa de campo: rótulo, controle e unidade.
pub fn field_box(ui: &mut Ui, p: &Palette, label: &str, unit: &str, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(p.field)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical(|ui| {
                caption(ui, p, label);
                add(ui);
                hint(ui, p, unit);
            });
        });
}

/// “Rótulo ……… valor” numa linha (valor em negrito encostado à direita).
pub fn value_row(ui: &mut Ui, p: &Palette, label: &str, value: &str) {
    ui.horizontal(|ui| {
        caption(ui, p, label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).font(bold(13.0)).color(p.text));
        });
    });
}

/// Caixas só de leitura lado a lado na largura disponível, cada uma com a largura do seu
/// conteúdo (rótulo ou valor, o mais largo) e a sobra dividida por igual: um BPM curto não
/// tira espaço de um compasso como “12/8 (♩.)” (U5-2). Se nem assim couberem, o valor
/// encolhe até [`VALUE_MIN_SIZE`] antes de ser cortado com “…”.
pub fn value_boxes(ui: &mut Ui, p: &Palette, items: &[(&str, &str)]) {
    let spacing = ui.spacing().item_spacing.x;
    #[allow(clippy::cast_precision_loss)]
    let n = items.len().max(1) as f32;
    let room = ui.available_width() - n * VALUE_BOX_CHROME - (n - 1.0) * spacing;
    let measure = |text: &str, font: FontId| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
            .size()
            .x
    };
    let natural = |size: f32| -> Vec<f32> {
        items
            .iter()
            .map(|(label, value)| measure(label, font(11.0)).max(measure(value, bold(size))))
            .collect()
    };
    let mut size = VALUE_SIZE;
    let mut widths = natural(size);
    let total: f32 = widths.iter().sum();
    if total > room {
        size = (VALUE_SIZE * room / total).max(VALUE_MIN_SIZE);
        widths = natural(size);
    }
    let extra = ((room - widths.iter().sum::<f32>()) / n).max(0.0);
    ui.horizontal(|ui| {
        for ((label, value), width) in items.iter().zip(widths) {
            value_box_sized(ui, p, label, value, width + extra, size);
        }
    });
}

/// Tamanho do valor das caixas de leitura.
const VALUE_SIZE: f32 = 20.0;
/// Menor tamanho do valor quando as caixas não cabem.
const VALUE_MIN_SIZE: f32 = 14.0;
/// Margem interna das caixas de leitura (8 de cada lado).
const VALUE_BOX_CHROME: f32 = 16.0;

/// Caixa só de leitura: rótulo e valor em destaque (valor no tamanho `size`).
fn value_box_sized(ui: &mut Ui, p: &Palette, label: &str, value: &str, width: f32, size: f32) {
    Frame::new()
        .fill(p.field)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 8))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.vertical(|ui| {
                // Rótulo numa linha só (cortado com “…” se faltar espaço).
                ui.add(
                    egui::Label::new(RichText::new(label).font(font(11.0)).color(p.text2))
                        .truncate(),
                );
                ui.add(
                    egui::Label::new(RichText::new(value).font(bold(size)).color(p.text))
                        .truncate(),
                );
            });
        });
}

/// Linha `rótulo — slider — valor` para um volume: `caption` é o rótulo visível e `name` o
/// nome falado do slider, com o contexto quando o rótulo sozinho não basta (“Volume” de
/// cada camada da poli → “Volume da Camada A”, U8-2; como [`crate::widgets::StepperLabels`]).
pub fn volume_row(ui: &mut Ui, p: &Palette, caption: &str, name: &str, volume: &mut Volume) {
    const LABEL_W: f32 = 84.0;
    const VALUE_W: f32 = 36.0;
    ui.horizontal(|ui| {
        ui.add_sized(
            vec2(LABEL_W, TARGET),
            egui::Label::new(RichText::new(caption).font(font(12.0)).color(p.text2)),
        );
        #[allow(clippy::cast_precision_loss)]
        let mut v = volume.get() as f32;
        let spacing = ui.spacing().item_spacing.x;
        let w = ui.available_width() - VALUE_W - spacing;
        if Slider::new(name, 0.0..=100.0)
            .width(w)
            .show(ui, p, &mut v)
            .changed()
        {
            #[allow(clippy::cast_possible_truncation)]
            let value = v.round() as i32;
            *volume = Volume::new(value);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(VALUE_W, TARGET), Sense::hover());
        let text = ui
            .painter()
            .layout_no_wrap(volume.get().to_string(), bold(13.0), p.text);
        ui.painter().galley(
            pos2(
                rect.right() - text.size().x,
                rect.center().y - text.size().y / 2.0,
            ),
            text,
            p.text,
        );
    });
}
