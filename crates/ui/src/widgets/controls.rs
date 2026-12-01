//! Controles básicos com o visual do app: botão, interruptor, stepper, slider e campo de
//! texto (chips e controle segmentado ficam em `choice`; o card em `card`).

use std::ops::RangeInclusive;
use std::sync::Arc;

use egui::accesskit::{Action, ActionData};
use egui::{
    Align, Align2, Color32, CornerRadius, EventFilter, Frame, Galley, Id, Layout, Margin, Rect,
    Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use crate::theme::{Palette, bold, font};
use crate::widgets::hover::{self, hinted_label, hinted_label_sense, hover_hint};
use crate::widgets::icons::Icon;
use crate::widgets::style::{self, ControlState, Look, Tone};

/// Altura padrão dos alvos clicáveis (≥ 32 px, RNF-07).
pub const TARGET: f32 = 34.0;

const ICON_SIZE: f32 = 18.0;
const ICON_GAP: f32 = 8.0;
/// Folga horizontal de um botão com texto.
const BUTTON_PADDING: f32 = 28.0;
/// Folga de um botão só com ícone (fica com [`TARGET`] de largura).
const ICON_PADDING: f32 = TARGET - ICON_SIZE;

/// Texto com alguma letra ou algarismo (os símbolos “−”, “+”, “×” não bastam como rótulo).
fn is_wordy(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Texto de uma linha já diagramado (pintado com a cor que o estado pedir).
fn galley(ui: &Ui, text: &str, size: f32) -> Arc<Galley> {
    ui.painter()
        .layout_no_wrap(text.to_owned(), bold(size), Color32::PLACEHOLDER)
}

/// Botão com texto e/ou ícone.
pub struct Button<'a> {
    label: &'a str,
    icon: Option<Icon>,
    tone: Tone,
    min_size: Vec2,
    enabled: bool,
    hint: Option<&'a str>,
    /// Dica de hover quando desabilitado (por que está bloqueado); o nome acessível
    /// continua o da dica normal.
    disabled_hint: Option<&'a str>,
    circle: bool,
    /// Botão que liga/desliga uma opção: nome fixo (a ação) e o estado no `toggled` do
    /// AccessKit (botão alternável na UIA, U9-4).
    toggled: Option<bool>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            tone: Tone::Normal,
            min_size: vec2(0.0, TARGET),
            enabled: true,
            hint: None,
            disabled_hint: None,
            circle: false,
            toggled: None,
        }
    }

    /// Botão só com ícone; a dica vira o rótulo acessível.
    pub fn icon(icon: Icon, hint: &'a str) -> Self {
        Self {
            icon: Some(icon),
            min_size: vec2(TARGET, TARGET),
            hint: Some(hint),
            ..Self::new("")
        }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn min_size(mut self, size: Vec2) -> Self {
        self.min_size = size;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// Dica mostrada no lugar da normal enquanto o botão está desabilitado.
    pub fn disabled_hint(mut self, hint: &'a str) -> Self {
        self.disabled_hint = Some(hint);
        self
    }

    /// Dica de hover no estado dado.
    fn hover_hint(&self, enabled: bool) -> Option<&'a str> {
        if enabled {
            self.hint
        } else {
            self.disabled_hint.or(self.hint)
        }
    }

    /// Botão alternável no estado `on` (o nome não muda com o estado, U9-4).
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    /// Ícone antes do texto.
    pub fn leading_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Botão redondo (passos de valor: não se confunde com os chips retangulares).
    pub fn circle(mut self) -> Self {
        self.circle = true;
        self
    }

    /// Rótulo lido pelo leitor de tela: a dica quando o texto é só um símbolo.
    fn accessible_label(&self) -> &'a str {
        match self.hint {
            Some(hint) if !is_wordy(self.label) => hint,
            _ => self.label,
        }
    }

    /// Largura que o botão vai ocupar (para reservar espaço antes de desenhá-lo).
    pub fn natural_width(&self, ui: &Ui) -> f32 {
        let content = ButtonContent::layout(ui, self.label, self.icon);
        (content.width() + content.padding()).max(self.min_size.x)
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) -> Response {
        let enabled = style::is_enabled(ui, self.enabled);
        let content = ButtonContent::layout(ui, self.label, self.icon);
        let size = vec2(
            (content.width() + content.padding()).max(self.min_size.x),
            self.min_size.y.max(TARGET),
        );
        let (rect, response) = ui.allocate_exact_size(size, style::sense(enabled, Sense::click()));
        let label = self.accessible_label();
        response.widget_info(|| match self.toggled {
            Some(on) => WidgetInfo::selected(Role::Button, enabled, on, label),
            None => WidgetInfo::labeled(Role::Button, enabled, label),
        });
        if ui.is_rect_visible(rect) {
            let state = ControlState::of(&response, enabled, false);
            let look = Look::of(p, self.tone, state);
            let painter = ui.painter();
            if self.circle {
                look.paint_circle(painter, rect);
            } else {
                look.paint_box(painter, rect, 10);
            }
            content.paint(painter, rect, look.text);
            if state.focused && self.circle {
                style::focus_circle(
                    painter,
                    p,
                    rect.center(),
                    rect.width().min(rect.height()) / 2.0,
                );
            } else if state.focused {
                style::focus_ring(painter, p, rect, 10);
            }
        }
        match self.hover_hint(enabled) {
            Some(h) => hover_hint(response, label, h),
            None => response,
        }
    }
}

/// Dois botões opostos que se desabilitam no limite: −/+ dos steppers, ↑/↓ das linhas de
/// item, ◀/▶ do item carregado. Regra única do foco no limite (U12-4): o egui tira o foco
/// de um widget desabilitado, e o teclado ficaria sem lugar depois de Enter no botão que
/// chegou ao limite; o botão que se desabilita com o foco o passa ao oposto, que voltou a
/// ter para onde andar. Os dois são desenhados por [`Self::show`], na ordem da tela, no
/// mesmo quadro (o par vale para um quadro).
#[derive(Default)]
pub struct FocusPair {
    /// O primeiro botão já foi desenhado.
    first_drawn: bool,
    /// O primeiro, se habilitado (pode receber o foco do segundo).
    first: Option<Id>,
    /// O primeiro se desabilitou com o foco: vai para o segundo, ao desenhá-lo.
    to_second: bool,
}

impl FocusPair {
    /// Desenha `button`, o primeiro ou o segundo do par, e passa o foco se for o caso.
    pub fn show(&mut self, ui: &mut Ui, p: &Palette, button: Button<'_>) -> Response {
        // O id que o botão vai alocar: o foco dele é lido antes de o egui tirá-lo.
        let id = ui.next_auto_id();
        let enabled = style::is_enabled(ui, button.enabled);
        let lost_focus = !enabled && ui.memory(|m| m.has_focus(id));
        if enabled && std::mem::take(&mut self.to_second) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let response = button.show(ui, p);
        debug_assert_eq!(response.id, id, "o botão aloca o id previsto");
        if !std::mem::replace(&mut self.first_drawn, true) {
            self.first = enabled.then_some(id);
            self.to_second = lost_focus;
        } else if let Some(first) = self.first.filter(|_| lost_focus) {
            // O primeiro já foi desenhado sem o anel: o próximo quadro o mostra.
            ui.memory_mut(|m| m.request_focus(first));
            ui.ctx().request_repaint();
        }
        response
    }
}

/// Ícone e texto (já diagramado) de um botão.
struct ButtonContent {
    icon: Option<Icon>,
    text: Option<Arc<Galley>>,
}

impl ButtonContent {
    fn layout(ui: &Ui, label: &str, icon: Option<Icon>) -> Self {
        Self {
            icon,
            text: (!label.is_empty()).then(|| galley(ui, label, 14.0)),
        }
    }

    fn icon_width(&self) -> f32 {
        if self.icon.is_some() { ICON_SIZE } else { 0.0 }
    }

    fn gap(&self) -> f32 {
        if self.icon.is_some() && self.text.is_some() {
            ICON_GAP
        } else {
            0.0
        }
    }

    fn width(&self) -> f32 {
        self.icon_width() + self.gap() + self.text.as_ref().map_or(0.0, |g| g.size().x)
    }

    fn padding(&self) -> f32 {
        if self.text.is_some() {
            BUTTON_PADDING
        } else {
            ICON_PADDING
        }
    }

    /// Pinta centrado em `rect`.
    fn paint(self, painter: &egui::Painter, rect: Rect, color: Color32) {
        let mut x = rect.center().x - self.width() / 2.0;
        if let Some(icon) = self.icon {
            let icon_rect = Rect::from_center_size(
                pos2(x + ICON_SIZE / 2.0, rect.center().y),
                vec2(ICON_SIZE, ICON_SIZE),
            );
            icon.paint(painter, icon_rect, color);
            x += self.icon_width() + self.gap();
        }
        if let Some(g) = self.text {
            let pos = pos2(x, rect.center().y - g.size().y / 2.0);
            painter.galley(pos, g, color);
        }
    }
}

/// Interruptor liga/desliga. Devolve `true` se mudou.
pub fn switch(ui: &mut Ui, p: &Palette, on: &mut bool, label: &str) -> bool {
    let enabled = ui.is_enabled();
    let (rect, response) =
        ui.allocate_exact_size(vec2(48.0, TARGET), style::sense(enabled, Sense::click()));
    let changed = response.clicked();
    if changed {
        *on = !*on;
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, *on, label));
    if ui.is_rect_visible(rect) {
        let state = ControlState::of(&response, enabled, *on);
        let alpha = state.alpha();
        let track = Rect::from_center_size(rect.center(), vec2(46.0, 26.0));
        let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.12);
        let painter = ui.painter();
        let (fill, edge, knob) = if *on {
            (p.normal, p.normal, p.on_normal)
        } else {
            let fill = if state.hovered {
                p.field_hover
            } else {
                p.field
            };
            (fill, p.control_border, p.text2)
        };
        painter.rect(
            track,
            CornerRadius::same(13),
            fill.gamma_multiply(alpha),
            Stroke::new(1.0, edge.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
        let x = egui::lerp(track.left() + 13.0..=track.right() - 13.0, t);
        painter.circle_filled(pos2(x, track.center().y), 10.0, knob.gamma_multiply(alpha));
        if state.focused {
            style::focus_ring(painter, p, track, 13);
        }
    }
    let _ = hover_hint(response, label, label);
    changed
}

/// Linha de configuração: rótulo e explicação à esquerda (quebrando no espaço que sobra),
/// o interruptor à direita e um separador embaixo.
pub fn switch_row(ui: &mut Ui, p: &Palette, value: &mut bool, label: &str, help: &str) {
    const SWITCH_W: f32 = 48.0;
    let spacing = ui.spacing().item_spacing.x;
    let text_w = (ui.available_width() - SWITCH_W - spacing).max(80.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(text_w, TARGET), Layout::top_down(Align::Min), |ui| {
            ui.set_width(text_w);
            ui.label(egui::RichText::new(label).font(font(13.0)).color(p.text));
            hint(ui, p, help);
        });
        switch(ui, p, value, label);
    });
    ui.separator();
}

/// Nomes de um stepper, montados uma vez (U6-5): o do valor (“numerador”) e os dos
/// botões (“Diminuir numerador”, “Aumentar numerador”). As telas guardam os seus prontos
/// (estáticos ou em cache) em vez de formatá-los a cada quadro. Um rótulo visível curto,
/// que só se entende pelo campo em volta (“A cada”), tem um nome falado próprio, com o
/// contexto (“compassos por degrau”, U7-7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepperLabels {
    caption: String,
    name: String,
    decrease: String,
    increase: String,
}

impl StepperLabels {
    /// O nome falado é também o rótulo visível.
    pub fn new(name: &str) -> Self {
        Self::captioned(name, name)
    }

    /// Rótulo visível `caption` e nome falado `name` (o do valor e o dos botões).
    pub fn captioned(caption: &str, name: &str) -> Self {
        Self {
            caption: caption.to_owned(),
            name: name.to_owned(),
            decrease: format!("Diminuir {name}"),
            increase: format!("Aumentar {name}"),
        }
    }

    /// Rótulo visível do campo.
    pub fn caption(&self) -> &str {
        &self.caption
    }

    /// Nome do valor (o do leitor de tela).
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Stepper `− valor +` (builder). `show` devolve `true` se o valor mudou.
pub struct Stepper<'a> {
    labels: &'a StepperLabels,
    min: i32,
    max: i32,
    step: i32,
    enabled: bool,
    /// Dica dos botões enquanto o stepper está desabilitado (por que está bloqueado).
    disabled_hint: Option<&'a str>,
    value_width: f32,
    round: bool,
}

impl<'a> Stepper<'a> {
    pub fn new(labels: &'a StepperLabels, min: i32, max: i32) -> Self {
        Self {
            labels,
            min,
            max,
            step: 1,
            enabled: true,
            disabled_hint: None,
            value_width: 52.0,
            round: false,
        }
    }

    /// Largura da caixa do valor (padrão 52 px).
    pub fn value_width(mut self, width: f32) -> Self {
        self.value_width = width;
        self
    }

    /// Botões −/+ redondos de contorno, com ícone (distintos dos chips ao lado).
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    pub fn step(mut self, step: i32) -> Self {
        self.step = step.max(1);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Dica de hover dos botões enquanto o stepper inteiro está desabilitado (não no
    /// limite da faixa, que não é um bloqueio), como em [`Button::disabled_hint`].
    pub fn disabled_hint(mut self, hint: &'a str) -> Self {
        self.disabled_hint = Some(hint);
        self
    }

    pub fn show(self, ui: &mut Ui, p: &Palette, value: &mut i32) -> bool {
        let enabled = style::is_enabled(ui, self.enabled);
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // O botão que chega ao limite com o foco o passa ao oposto (U12-4).
            let mut pair = FocusPair::default();
            let dec = &self.labels.decrease;
            if self.side_button(ui, p, &mut pair, Icon::Minus, dec, *value > self.min) {
                *value = (*value - self.step).max(self.min);
                changed = true;
            }
            self.value_display(ui, p, *value, enabled);
            let inc = &self.labels.increase;
            if self.side_button(ui, p, &mut pair, Icon::Plus, inc, *value < self.max) {
                *value = (*value + self.step).min(self.max);
                changed = true;
            }
        });
        changed
    }

    /// Botão −/+ do par `pair` (`room`: o valor ainda pode andar para esse lado).
    fn side_button(
        &self,
        ui: &mut Ui,
        p: &Palette,
        pair: &mut FocusPair,
        icon: Icon,
        hint: &str,
        room: bool,
    ) -> bool {
        let enabled = style::is_enabled(ui, self.enabled);
        let mut button = if self.round {
            Button::icon(icon, hint).circle().tone(Tone::Outline)
        } else {
            let symbol = if icon == Icon::Minus { "−" } else { "+" };
            Button::new(symbol).hint(hint)
        };
        if let Some(why) = self.disabled_hint.filter(|_| !enabled) {
            button = button.disabled_hint(why);
        }
        let button = button
            .min_size(vec2(TARGET, TARGET))
            .enabled(enabled && room);
        pair.show(ui, p, button).clicked()
    }

    fn value_display(&self, ui: &mut Ui, p: &Palette, value: i32, enabled: bool) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(self.value_width, TARGET), Sense::hover());
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::SpinButton, enabled, self.labels.name());
            info.value = Some(f64::from(value));
            info
        });
        // A faixa e o passo do valor (U9-6); quem anda são os botões −/+ ao lado.
        response.ctx.accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(f64::from(self.min));
            node.set_max_numeric_value(f64::from(self.max));
            node.set_numeric_value_step(f64::from(self.step));
        });
        let text = ui.painter().layout_no_wrap(
            value.to_string(),
            bold(20.0),
            if enabled { p.text } else { p.text3 },
        );
        ui.painter()
            .galley(rect.center() - text.size() / 2.0, text, p.text);
    }
}

/// Recuo do botão do slider nas pontas da trilha (a escala de andamento usa o mesmo).
pub const SLIDER_INSET: f32 = 9.0;

/// Trilha de um slider: converte entre posição horizontal e fração 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderTrack {
    left: f32,
    width: f32,
}

impl SliderTrack {
    pub fn new(rect: Rect) -> Self {
        Self {
            left: rect.left() + SLIDER_INSET,
            width: (rect.width() - 2.0 * SLIDER_INSET).max(1.0),
        }
    }

    pub fn x_at(self, t: f32) -> f32 {
        self.left + self.width * t.clamp(0.0, 1.0)
    }

    pub fn fraction_at(self, x: f32) -> f32 {
        ((x - self.left) / self.width).clamp(0.0, 1.0)
    }
}

/// Slider estilizado (arrastar, clicar ou ←/→ com foco), em builder.
///
/// O valor só muda (e só é arredondado ao passo) quando há interação; `show` devolve a
/// resposta com `changed()` marcado nesse caso. No AccessKit, como o slider do egui: faixa,
/// passo e as ações `SetValue`/`Increment`/`Decrement` (atendidas como a seta, U9-6).
pub struct Slider<'a> {
    label: &'a str,
    range: RangeInclusive<f32>,
    step: f32,
    width: f32,
    color: Option<Color32>,
    enabled: bool,
}

impl<'a> Slider<'a> {
    pub fn new(label: &'a str, range: RangeInclusive<f32>) -> Self {
        Self {
            label,
            range,
            step: 1.0,
            width: 160.0,
            color: None,
            enabled: true,
        }
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = if step > 0.0 { step } else { 1.0 };
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn bounds(&self) -> (f32, f32) {
        (*self.range.start(), *self.range.end())
    }

    fn snap(&self, value: f32) -> f32 {
        let (lo, hi) = self.bounds();
        ((value / self.step).round() * self.step).clamp(lo, hi)
    }

    fn fraction(&self, value: f32) -> f32 {
        let (lo, hi) = self.bounds();
        if hi > lo {
            (value - lo) / (hi - lo)
        } else {
            0.0
        }
    }

    /// Valor pedido pela interação deste quadro (já no passo), se houve.
    fn requested(
        &self,
        ui: &Ui,
        response: &Response,
        track: SliderTrack,
        current: f32,
    ) -> Option<f32> {
        let (lo, hi) = self.bounds();
        let pointer =
            (response.is_pointer_button_down_on() || response.dragged() || response.clicked())
                .then(|| response.interact_pointer_pos())
                .flatten()
                .map(|pos| lo + track.fraction_at(pos.x) * (hi - lo));
        let focused = response.has_focus();
        let (keys, set) = ui.input(|i| {
            let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
            let arrows = if focused {
                count(i.num_presses(egui::Key::ArrowRight))
                    - count(i.num_presses(egui::Key::ArrowLeft))
            } else {
                0
            };
            let actions = count(i.num_accesskit_action_requests(response.id, Action::Increment))
                - count(i.num_accesskit_action_requests(response.id, Action::Decrement));
            // O último `SetValue` do quadro vale (como no slider do egui).
            #[allow(clippy::cast_possible_truncation)]
            let set = i
                .accesskit_action_requests(response.id, Action::SetValue)
                .filter_map(|r| match r.data {
                    Some(ActionData::NumericValue(v)) => Some(v as f32),
                    _ => None,
                })
                .last();
            (arrows + actions, set)
        });
        let base = set.or(pointer);
        #[allow(clippy::cast_precision_loss)]
        let stepped = (keys != 0).then(|| base.unwrap_or(current) + keys as f32 * self.step);
        stepped.or(base).map(|v| self.snap(v))
    }

    /// Faixa, passo e ações do nó no AccessKit (as de andar só enquanto há para onde).
    fn declare(&self, response: &Response, enabled: bool, value: f32) {
        let (lo, hi) = self.bounds();
        response.ctx.accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(f64::from(lo));
            node.set_max_numeric_value(f64::from(hi));
            node.set_numeric_value_step(f64::from(self.step));
            if !enabled {
                return;
            }
            node.add_action(Action::SetValue);
            if value < hi {
                node.add_action(Action::Increment);
            }
            if value > lo {
                node.add_action(Action::Decrement);
            }
        });
    }

    pub fn show(self, ui: &mut Ui, p: &Palette, value: &mut f32) -> Response {
        let enabled = style::is_enabled(ui, self.enabled);
        let (rect, mut response) = ui.allocate_exact_size(
            vec2(self.width.max(80.0), TARGET),
            style::sense(enabled, Sense::click_and_drag()),
        );
        let track = SliderTrack::new(rect);
        if enabled {
            if response.has_focus() {
                // ←/→ ajustam o valor em vez de mover o foco.
                let filter = EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
            }
            if let Some(v) = self.requested(ui, &response, track, *value)
                && (v - *value).abs() > f32::EPSILON
            {
                *value = v;
                response.mark_changed();
            }
        }
        response.widget_info(|| WidgetInfo::slider(enabled, f64::from(*value), self.label));
        self.declare(&response, enabled, *value);
        if ui.is_rect_visible(rect) {
            self.paint(
                ui,
                p,
                rect,
                track,
                *value,
                ControlState::of(&response, enabled, false),
            );
        }
        response
    }

    fn paint(
        &self,
        ui: &Ui,
        p: &Palette,
        rect: Rect,
        track: SliderTrack,
        value: f32,
        state: ControlState,
    ) {
        let painter = ui.painter();
        let t = self.fraction(value);
        let bar = Rect::from_min_max(
            pos2(track.x_at(0.0), rect.center().y - 3.0),
            pos2(track.x_at(1.0), rect.center().y + 3.0),
        );
        let alpha = state.alpha();
        painter.rect_filled(bar, CornerRadius::same(3), p.mark_off.gamma_multiply(alpha));
        let knob = pos2(track.x_at(t), rect.center().y);
        let color = self.color.unwrap_or(p.normal).gamma_multiply(alpha);
        let filled = Rect::from_min_max(bar.min, pos2(knob.x, bar.max.y));
        painter.rect_filled(filled, CornerRadius::same(3), color);
        painter.circle(knob, 9.0, color, Stroke::new(2.0, p.card));
        if state.focused {
            style::focus_circle(painter, p, knob, 9.0);
        }
    }
}

/// Moldura do campo: margem interna (8 de cada lado) e borda (1 de cada lado).
const FIELD_CHROME: f32 = 18.0;
/// Borda do campo (1 px em cima e 1 px embaixo).
const FIELD_BORDER: f32 = 2.0;

/// Nome acessível de um campo de texto (U9-1): o rótulo visível ao lado dele ou um nome
/// próprio quando nenhum rótulo visível o nomeia (a dica do campo vira só o `placeholder`,
/// que não é o nome lido pelo leitor de tela).
#[derive(Clone, Copy, Debug)]
enum FieldName<'a> {
    LabelledBy(Id),
    Named(&'a str),
}

/// Campo de texto com o visual do app (uma linha ou várias). A largura é a total,
/// moldura incluída. Todo campo tem nome: [`Self::labelled_by`] ou [`Self::name`].
pub struct TextField<'a> {
    text: &'a mut String,
    hint: &'a str,
    width: f32,
    rows: Option<usize>,
    id: Option<Id>,
    name: Option<FieldName<'a>>,
}

impl<'a> TextField<'a> {
    pub fn singleline(text: &'a mut String) -> Self {
        Self {
            text,
            hint: "",
            width: 200.0,
            rows: None,
            id: None,
            name: None,
        }
    }

    pub fn multiline(text: &'a mut String, rows: usize) -> Self {
        Self {
            rows: Some(rows),
            width: f32::INFINITY,
            ..Self::singleline(text)
        }
    }

    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Id fixo (para consultar o foco antes de desenhar e nos testes).
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// O campo é nomeado pelo rótulo visível `label` (`Response::labelled_by`, U9-1).
    pub fn labelled_by(mut self, label: Id) -> Self {
        self.name = Some(FieldName::LabelledBy(label));
        self
    }

    /// Nome próprio do campo, quando nenhum rótulo visível o nomeia (`hover::name`, U9-1).
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = Some(FieldName::Named(name));
        self
    }

    /// Desenha o campo: fundo de realce no hover e no foco, borda e anel de foco quando
    /// focado (as cores vêm de [`Look::field`]). O de uma linha tem a altura dos botões
    /// ([`TARGET`], borda incluída) com o texto centralizado na vertical, também numa linha
    /// horizontal mais alta (Q7).
    ///
    /// A largura pedida é limitada à disponível uma vez só, e a mesma largura vale para a
    /// moldura e para o texto editável.
    pub fn show(mut self, ui: &mut Ui, p: &Palette) -> Response {
        self.width = self.width.min(ui.available_width());
        if self.rows.is_some() {
            return self.draw(ui, p);
        }
        let size = vec2(self.width, TARGET);
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| self.draw(ui, p))
            .inner
    }

    /// Desenha com `self.width` já limitada à largura disponível (ver [`Self::show`]).
    fn draw(self, ui: &mut Ui, p: &Palette) -> Response {
        let (radius, margin) = if self.rows.is_some() {
            (10, Margin::symmetric(8, 6))
        } else {
            (8, Margin::symmetric(8, 0))
        };
        let mut frame = Frame::new()
            .stroke(Stroke::new(1.0, p.control_border))
            .corner_radius(CornerRadius::same(radius))
            .inner_margin(margin)
            .begin(ui);
        let edit = match self.rows {
            Some(rows) => egui::TextEdit::multiline(self.text).desired_rows(rows),
            None => egui::TextEdit::singleline(self.text)
                .min_size(vec2(0.0, TARGET - FIELD_BORDER))
                .align(Align2::LEFT_CENTER),
        };
        let edit = edit
            .hint_text(self.hint)
            .desired_width((self.width - FIELD_CHROME).max(20.0))
            .margin(Margin::ZERO)
            .frame(Frame::NONE);
        let edit = match self.id {
            Some(id) => edit.id(id),
            None => edit,
        };
        let response = frame.content_ui.add(edit);
        let response = match self.name {
            Some(FieldName::LabelledBy(label)) => response.labelled_by(label),
            Some(FieldName::Named(name)) => {
                hover::name(&response, name);
                response
            }
            None => response,
        };
        let outer = frame.allocate_space(ui);
        let enabled = ui.is_enabled();
        let state = ControlState {
            hovered: enabled && (response.hovered() || outer.contains_pointer()),
            focused: enabled && response.has_focus(),
            enabled,
            selected: false,
        };
        let look = Look::field(p, state);
        frame.frame.fill = look.fill;
        frame.frame.stroke = Stroke::new(1.0, look.stroke);
        frame.paint(ui);
        if state.focused {
            style::focus_ring(ui.painter(), p, outer.rect, radius);
        }
        response
    }
}

/// Texto auxiliar pequeno.
pub fn hint(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(egui::RichText::new(text).font(font(12.0)).color(p.text3));
}

/// Rótulo de campo (para linhas de formulário). Devolve o rótulo: o controle que ele nomeia
/// aponta para ele (`Response::labelled_by`, U8-1).
pub fn caption(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.label(egui::RichText::new(text).font(font(12.0)).color(p.text2))
}

/// Rótulo de campo numa coluna de largura fixa (alinha os controles das linhas seguintes);
/// devolve o rótulo, como [`caption`].
pub fn caption_sized(ui: &mut Ui, p: &Palette, text: &str, width: f32) -> Response {
    ui.allocate_ui_with_layout(
        vec2(width, TARGET),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            caption(ui, p, text)
        },
    )
    .inner
}

/// [`caption_sized`] com uma dica (U5-6): sublinhado pontilhado discreto avisando que há
/// dica, tooltip no hover e no foco do teclado (o rótulo entra no Tab) e a dica como
/// descrição no AccessKit. Devolve o rótulo, como [`caption`].
pub fn caption_hinted(ui: &mut Ui, p: &Palette, text: &str, width: f32, hint: &str) -> Response {
    ui.allocate_ui_with_layout(
        vec2(width, TARGET),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            let response = ui.add(
                egui::Label::new(egui::RichText::new(text).font(font(12.0)).color(p.text2))
                    .sense(hinted_label_sense()),
            );
            hinted_label(ui, p, response, text, hint)
        },
    )
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::UiHarness;

    #[test]
    fn symbol_buttons_read_their_hint() {
        assert_eq!(
            Button::new("−").hint("Diminuir BPM").accessible_label(),
            "Diminuir BPM"
        );
        assert_eq!(
            Button::new("Salvar").hint("Grava").accessible_label(),
            "Salvar"
        );
        assert_eq!(
            Button::icon(Icon::Play, "Iniciar").accessible_label(),
            "Iniciar"
        );
    }

    /// Os nomes dos botões vêm prontos dos `StepperLabels`; bloqueado, os botões dizem
    /// por quê (U6-3), e no limite da faixa não (lá não há bloqueio).
    #[test]
    fn stepper_names_its_buttons_and_says_why_it_is_locked() {
        let labels = StepperLabels::new("BPM inicial");
        let show = |h: &mut UiHarness, enabled: bool, mut value: i32| {
            h.frame_output(|ui, p| {
                Stepper::new(&labels, 1, 10)
                    .enabled(enabled)
                    .disabled_hint("Bloqueado")
                    .show(ui, p, &mut value);
            })
        };
        let mut h = UiHarness::new(300.0, 100.0);
        let out = show(&mut h, false, 5);
        for name in ["Diminuir BPM inicial", "Aumentar BPM inicial"] {
            assert_eq!(crate::testkit::is_disabled(&out, name), Some(true));
            assert_eq!(
                crate::testkit::description_of(&out, name).as_deref(),
                Some("Bloqueado"),
                "{name}"
            );
        }
        let out = show(&mut h, true, 10);
        assert_eq!(
            crate::testkit::is_disabled(&out, "Aumentar BPM inicial"),
            Some(true)
        );
        assert_eq!(
            crate::testkit::description_of(&out, "Aumentar BPM inicial"),
            None,
            "no limite não é bloqueio"
        );
    }

    #[test]
    fn slider_without_interaction_keeps_off_step_value() {
        let mut harness = UiHarness::new(400.0, 200.0);
        let mut value = 37.3_f32;
        for _ in 0..3 {
            let changed = harness.frame(|ui, p| {
                Slider::new("Teste", 0.0..=100.0)
                    .step(5.0)
                    .show(ui, p, &mut value)
                    .changed()
            });
            assert!(!changed, "sem interação não há mudança");
        }
        assert!(
            (value - 37.3).abs() < f32::EPSILON,
            "valor intacto: {value}"
        );
    }

    /// O nó do slider tem a faixa, o passo e as ações; um `Increment` do leitor de tela
    /// anda um passo, como a seta (U9-6). O valor do stepper diz a faixa.
    #[test]
    fn slider_node_declares_range_step_and_actions() {
        use egui::accesskit::{ActionRequest, TreeId};
        let mut h = UiHarness::new(400.0, 200.0);
        let mut value = 50.0_f32;
        let mut count = 3;
        let labels = StepperLabels::new("Teste stepper");
        let mut show = |h: &mut UiHarness, value: &mut f32| {
            h.frame_output(|ui, p| {
                Slider::new("Teste", 0.0..=100.0)
                    .step(5.0)
                    .show(ui, p, value);
                Stepper::new(&labels, 1, 9).show(ui, p, &mut count);
            })
        };
        let out = show(&mut h, &mut value);
        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("árvore");
        let node_of = |label: &str| {
            update
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .map(|(id, n)| (*id, n.clone()))
                .expect(label)
        };
        let (id, slider) = node_of("Teste");
        assert_eq!(slider.min_numeric_value(), Some(0.0));
        assert_eq!(slider.max_numeric_value(), Some(100.0));
        assert_eq!(slider.numeric_value_step(), Some(5.0));
        for action in [Action::SetValue, Action::Increment, Action::Decrement] {
            assert!(slider.supports_action(action), "{action:?}");
        }
        let (_, stepper) = node_of("Teste stepper");
        assert_eq!(stepper.min_numeric_value(), Some(1.0));
        assert_eq!(stepper.max_numeric_value(), Some(9.0));
        h.push(egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Increment,
            target_node: id,
            target_tree: TreeId::ROOT,
            data: None,
        }));
        show(&mut h, &mut value);
        assert!((value - 55.0).abs() < f32::EPSILON, "um passo: {value}");
        h.push(egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetValue,
            target_node: id,
            target_tree: TreeId::ROOT,
            data: Some(ActionData::NumericValue(12.0)),
        }));
        show(&mut h, &mut value);
        assert!((value - 10.0).abs() < f32::EPSILON, "no passo: {value}");
    }

    #[test]
    fn focused_slider_keeps_focus_on_horizontal_arrows() {
        let mut harness = UiHarness::new(400.0, 200.0);
        let mut value = 50.0_f32;
        let id =
            harness.frame(|ui, p| Slider::new("Teste", 0.0..=100.0).show(ui, p, &mut value).id);
        harness.ctx().memory_mut(|m| m.request_focus(id));
        // Um quadro com foco para registrar o filtro; depois a seta.
        harness.frame(|ui, p| Slider::new("Teste", 0.0..=100.0).show(ui, p, &mut value));
        harness.press_key(egui::Key::ArrowRight);
        let changed = harness.frame(|ui, p| {
            Slider::new("Teste", 0.0..=100.0)
                .show(ui, p, &mut value)
                .changed()
        });
        harness.frame(|ui, p| Slider::new("Teste", 0.0..=100.0).show(ui, p, &mut value));
        assert!(changed);
        assert!((value - 51.0).abs() < f32::EPSILON, "um passo: {value}");
        assert_eq!(
            harness.ctx().memory(|m| m.focused()),
            Some(id),
            "foco continua no slider"
        );
    }

    #[test]
    fn disabled_ui_makes_chip_inert() {
        let mut harness = UiHarness::new(400.0, 200.0);
        let enabled = harness.frame(|ui, p| {
            ui.add_enabled_ui(false, |ui| {
                crate::widgets::Chip::new("A")
                    .show(ui, p)
                    .sense
                    .senses_click()
            })
            .inner
        });
        assert!(!enabled, "chip desabilitado não sente clique");
    }

    /// Retângulos pintados com a cor de preenchimento e a cor de borda dadas.
    fn painted(out: &egui::FullOutput, fill: Color32, stroke: Color32) -> Vec<Rect> {
        crate::testkit::rect_shapes(out)
            .into_iter()
            .filter(|r| r.fill == fill && r.stroke.color == stroke)
            .map(|r| r.rect)
            .collect()
    }

    /// Campo de uma linha com a altura dos botões e o texto centralizado (Q7); o de várias
    /// linhas fica compacto.
    #[test]
    fn single_line_field_is_as_tall_as_a_button() {
        let p = Palette::DARK;
        let mut text = "Rotina".to_owned();
        let mut notes = "uma
duas"
            .to_owned();
        let mut h = UiHarness::new(400.0, 300.0);
        let out = h.frame_output(|ui, p| {
            TextField::singleline(&mut text).hint("Nome").show(ui, p);
            TextField::multiline(&mut notes, 3).show(ui, p);
        });
        let frames = painted(&out, p.field, p.control_border);
        assert_eq!(frames.len(), 2, "{frames:?}");
        let field = frames[0];
        assert!(
            (field.height() - TARGET).abs() < 0.5,
            "uma linha: {field:?}"
        );
        let edit = crate::testkit::nodes(&out)
            .into_iter()
            .find(|n| n.role == egui::accesskit::Role::TextInput)
            .map(|n| n.rect)
            .expect("campo");
        assert!(
            (edit.center().y - field.center().y).abs() < 1.0,
            "texto centralizado: {edit:?} em {field:?}"
        );
        let multi = frames[1];
        assert!(
            multi.height() < 3.0 * TARGET,
            "anotações compactas: {multi:?}"
        );
    }

    #[test]
    fn text_field_lights_up_and_shows_the_focus_ring_when_focused() {
        let id = Id::unique("campo-teste");
        let mut text = String::new();
        let mut h = UiHarness::new(400.0, 200.0);
        let p = Palette::DARK;
        let mut show = |h: &mut UiHarness| {
            h.frame_output(|ui, p| {
                TextField::singleline(&mut text).id(id).show(ui, p);
            })
        };
        let rest = show(&mut h);
        assert_eq!(
            painted(&rest, p.field, p.control_border).len(),
            1,
            "repouso"
        );
        h.ctx().memory_mut(|m| m.request_focus(id));
        show(&mut h);
        let focused = show(&mut h);
        assert_eq!(
            painted(&focused, p.field_hover, p.normal).len(),
            1,
            "foco: fundo de realce e borda na cor do foco"
        );
        let ring = crate::testkit::rect_shapes(&focused)
            .into_iter()
            .any(|r| r.stroke.color == p.normal && (r.stroke.width - 2.0).abs() < 0.01);
        assert!(ring, "anel de foco");
    }

    /// O rótulo com dica tem o sinal visual (sublinhado pontilhado), entra no Tab e tem a
    /// dica como descrição (U5-6).
    #[test]
    fn hinted_caption_is_marked_focusable_and_described() {
        let p = Palette::DARK;
        let mut h = UiHarness::new(300.0, 200.0);
        let show = |h: &mut UiHarness| {
            h.frame_output(|ui, p| {
                caption_hinted(ui, p, "Pulso", 40.0, "Dica do pulso");
            })
        };
        let out = show(&mut h);
        assert_eq!(
            crate::testkit::description_of(&out, "Pulso").as_deref(),
            Some("Dica do pulso")
        );
        let dashes = crate::testkit::line_segments(&out)
            .into_iter()
            .filter(|(_, stroke)| stroke.color == p.text3)
            .count();
        assert!(dashes > 1, "sublinhado pontilhado");
        h.press_key(egui::Key::Tab);
        show(&mut h);
        show(&mut h);
        assert!(
            h.ctx().memory(|m| m.focused()).is_some(),
            "o rótulo recebe o foco"
        );
    }
}
