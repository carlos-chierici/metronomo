//! Gráficos: programa do treinador, minutos por dia, evolução do BPM, anéis e grade da
//! polirritmia e a faixa do gap click.

use std::time::Instant;

use application::view::{Flash, VisualState};
use domain::{GapSettings, PolyReference, PolyShape, TrainerPlan};
use egui::{
    Align2, Color32, CornerRadius, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind,
    Ui, WidgetInfo, pos2, vec2,
};

use crate::theme::{Palette, bold, font};
use crate::widgets::animation::{flash_at, glow};
use domain::Noun;

/// “1 pulso”, “3 pulsos” (U7-1).
pub(crate) const PULSES: Noun = Noun::new("pulso", "pulsos");

/// Área do gráfico com o texto para o leitor de tela.
fn chart_area(ui: &mut Ui, height: f32, describe: impl Fn() -> String) -> (Rect, Rect) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    describe_image(&response, describe);
    let plot = Rect::from_min_max(
        pos2(rect.left() + 40.0, rect.top() + 10.0),
        pos2(rect.right() - 10.0, rect.bottom() - 24.0),
    );
    (rect, plot)
}

fn describe_image(response: &Response, describe: impl Fn() -> String) {
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, describe()));
}

fn grid(ui: &Ui, p: &Palette, plot: Rect, lo: f64, hi: f64) {
    let painter = ui.painter();
    for (k, v) in [(0.0, hi), (0.5, (lo + hi) / 2.0), (1.0, lo)] {
        let y = plot.top() + plot.height() * k;
        painter.hline(plot.x_range(), y, Stroke::new(1.0, p.border));
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{v:.0}"),
            font(11.0),
            p.text3,
        );
    }
}

/// Conversão (compasso, BPM) → ponto do gráfico do treinador.
#[derive(Clone, Copy)]
struct TrainerScale {
    plot: Rect,
    total: f64,
    lo: f64,
    hi: f64,
}

impl TrainerScale {
    fn new(plot: Rect, plan: &TrainerPlan) -> Self {
        let lo = plan.start().min(plan.target());
        Self {
            plot,
            total: f64::from(plan.total_bars().max(1)),
            lo,
            hi: plan.start().max(plan.target()).max(lo + 1.0),
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn at(self, bar: f64, bpm: f64) -> Pos2 {
        pos2(
            self.plot.left() + (bar / self.total) as f32 * self.plot.width(),
            self.plot.bottom()
                - ((bpm - self.lo) / (self.hi - self.lo)) as f32 * self.plot.height(),
        )
    }
}

/// O que o gráfico do treinador desenha, já calculado pela tela (em cache pela chave do
/// programa): o plano, a curva, os rótulos do eixo (“compasso 1” e “compasso 16”, U9-10),
/// o que o programa conta (`noun`: compassos, ou ciclos na poli — U11-3) e a unidade dos
/// BPMs (“BPM”, ou “BPM (♩.)” no pontuado — U6-4), lidos pelo leitor de tela.
pub struct TrainerChart<'a> {
    pub plan: &'a TrainerPlan,
    pub curve: &'a [(f64, f64)],
    pub axis: &'a [String; 2],
    pub noun: Noun,
    pub bpm: &'a str,
}

impl TrainerChart<'_> {
    /// Rótulos do primeiro e do último compasso (ou ciclo) do eixo, pelo que o programa
    /// conta (montados com o plano, não a cada quadro).
    pub fn axis_labels(plan: &TrainerPlan, noun: Noun) -> [String; 2] {
        let one = noun.of(1_u8);
        [format!("{one} 1"), format!("{one} {}", plan.total_bars())]
    }

    /// Desenha o gráfico com a posição atual (`position`, em compassos) se tocando.
    pub fn show(self, ui: &mut Ui, p: &Palette, position: Option<f64>) {
        trainer_chart(ui, p, &self, position);
    }
}

fn trainer_chart(ui: &mut Ui, p: &Palette, chart: &TrainerChart<'_>, position: Option<f64>) {
    let TrainerChart {
        plan,
        curve,
        axis,
        noun,
        bpm,
    } = *chart;
    let (_, plot) = chart_area(ui, 180.0, || {
        format!(
            "Programa do treinador: de {:.0} a {:.0} {bpm} em {}",
            plan.start(),
            plan.target(),
            noun.count(plan.total_bars())
        )
    });
    let scale = TrainerScale::new(plot, plan);
    grid(ui, p, plot, scale.lo, scale.hi);
    let points: Vec<Pos2> = curve.iter().map(|&(b, v)| scale.at(b, v)).collect();
    let painter = ui.painter();
    painter.add(Shape::line(points, Stroke::new(2.5, p.accent_graphic)));
    bar_axis(painter, p, plot, axis);
    if let Some(bar) = position {
        trainer_position(painter, p, plan, scale, bar);
    }
}

/// “compasso 1” … “compasso N” (ou “ciclo 1” … “ciclo N”) sob o gráfico.
fn bar_axis(painter: &egui::Painter, p: &Palette, plot: Rect, axis: &[String; 2]) {
    let [first, last] = axis;
    painter.text(
        pos2(plot.left(), plot.bottom() + 12.0),
        Align2::LEFT_CENTER,
        first,
        font(11.0),
        p.text3,
    );
    painter.text(
        pos2(plot.right(), plot.bottom() + 12.0),
        Align2::RIGHT_CENTER,
        last,
        font(11.0),
        p.text3,
    );
}

/// Linha e ponto da posição atual no programa.
fn trainer_position(
    painter: &egui::Painter,
    p: &Palette,
    plan: &TrainerPlan,
    scale: TrainerScale,
    bar: f64,
) {
    let bar = bar.clamp(0.0, scale.total);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bpm = plan
        .decide(domain::TrainerPos {
            bar: bar as u32,
            bar_fraction: bar.fract(),
        })
        .bpm;
    let at = scale.at(bar, bpm);
    painter.vline(at.x, scale.plot.y_range(), Stroke::new(1.5, p.normal));
    painter.circle_filled(at, 5.0, p.normal);
}

/// Uma barra do gráfico de minutos por dia.
struct DayBar<'a> {
    label: &'a str,
    minutes: u64,
    center_x: f32,
    half_width: f32,
    height: f32,
    base: f32,
    today: bool,
}

impl DayBar<'_> {
    fn paint(&self, painter: &egui::Painter, p: &Palette) {
        let cx = self.center_x;
        let bar = Rect::from_min_max(
            pos2(cx - self.half_width, self.base - self.height.max(3.0)),
            pos2(cx + self.half_width, self.base),
        );
        let radius = CornerRadius {
            nw: 6,
            ne: 6,
            sw: 2,
            se: 2,
        };
        let color = if self.today {
            p.accent_graphic
        } else {
            p.normal
        };
        painter.rect_filled(bar, radius, color);
        let value = if self.minutes > 0 {
            self.minutes.to_string()
        } else {
            "—".into()
        };
        painter.text(
            pos2(cx, bar.top() - 8.0),
            Align2::CENTER_CENTER,
            value,
            font(11.0),
            p.text2,
        );
        painter.text(
            pos2(cx, self.base + 12.0),
            Align2::CENTER_CENTER,
            self.label,
            font(11.0),
            p.text3,
        );
    }
}

/// Altura padrão das barras de minutos por dia.
pub const DAY_BARS_HEIGHT: f32 = 190.0;
/// Altura padrão da evolução do BPM.
pub const EVOLUTION_HEIGHT: f32 = 180.0;

/// Barras de minutos por dia (o último dia é hoje) com a meta tracejada, na altura dada
/// (o card ao lado pode pedir mais que [`DAY_BARS_HEIGHT`]).
pub fn day_bars(ui: &mut Ui, p: &Palette, days: &[(String, u64)], goal: u64, height: f32) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    describe_image(&response, || {
        let list: Vec<String> = days.iter().map(|(d, m)| format!("{d}: {m} min")).collect();
        format!("Minutos por dia (meta {goal} min): {}", list.join(", "))
    });
    let max = days.iter().map(|d| d.1).max().unwrap_or(0).max(goal).max(1);
    #[allow(clippy::cast_precision_loss)]
    let slot = rect.width() / days.len().max(1) as f32;
    let (base, top) = (rect.bottom() - 22.0, rect.top() + 18.0);
    #[allow(clippy::cast_precision_loss)]
    let height_of = |minutes: u64| (minutes as f32 / max as f32) * (base - top);
    let painter = ui.painter();
    let goal_y = base - height_of(goal);
    painter.add(Shape::dashed_line(
        &[pos2(rect.left(), goal_y), pos2(rect.right(), goal_y)],
        Stroke::new(1.0, p.text3),
        5.0,
        4.0,
    ));
    for (i, (label, minutes)) in days.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let center_x = rect.left() + slot * (i as f32 + 0.5);
        DayBar {
            label,
            minutes: *minutes,
            center_x,
            half_width: slot.min(40.0) * 0.4,
            height: height_of(*minutes),
            base,
            today: i + 1 == days.len(),
        }
        .paint(painter, p);
    }
}

/// Linha de evolução do BPM máximo, na altura dada (padrão [`EVOLUTION_HEIGHT`]).
pub fn evolution(ui: &mut Ui, p: &Palette, values: &[u16], height: f32) {
    let (_, plot) = chart_area(ui, height, || {
        if values.is_empty() {
            "Evolução do BPM: sem sessões".to_owned()
        } else {
            let list: Vec<String> = values.iter().map(u16::to_string).collect();
            format!("Evolução do BPM máximo: {}", list.join(", "))
        }
    });
    if values.is_empty() {
        ui.painter().text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Sem sessões deste exercício ainda.",
            font(13.0),
            p.text3,
        );
        return;
    }
    let lo = f64::from(values.iter().copied().min().unwrap_or(0)) - 4.0;
    let hi = f64::from(values.iter().copied().max().unwrap_or(0)) + 4.0;
    grid(ui, p, plot, lo, hi);
    #[allow(clippy::cast_precision_loss)]
    let n = (values.len().max(2) - 1) as f32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let points: Vec<Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            pos2(
                plot.left() + i as f32 / n * plot.width(),
                plot.bottom() - ((f64::from(*v) - lo) / (hi - lo)) as f32 * plot.height(),
            )
        })
        .collect();
    let painter = ui.painter();
    for pt in &points {
        painter.circle_filled(*pt, 3.5, p.accent_graphic);
    }
    painter.add(Shape::line(points, Stroke::new(2.5, p.accent_graphic)));
}

/// Uma camada desenhada num anel.
#[derive(Clone, Copy)]
struct RingLayer<'f> {
    pulses: u8,
    radius: f32,
    color: Color32,
    flash: Option<&'f Flash>,
}

/// Nome de uma camada no meio de uma frase (“camada B”): regra única dos textos que dizem a
/// que camada o BPM ou os blocos do compacto se referem (U8-6).
pub fn layer_name(reference: PolyReference) -> &'static str {
    match reference {
        PolyReference::A => "camada A",
        PolyReference::B => "camada B",
    }
}

/// Textos de uma forma da poli, montados só quando a forma muda (a tela os guarda num
/// `Keyed` pela forma, U7-9): a proporção do centro dos anéis e os nomes dos anéis e das
/// linhas da grade comum. Guarda a forma de que saíram: os anéis e a grade desenham a
/// mesma forma que os textos dizem (U7-3).
#[derive(Debug)]
pub struct PolyShapeTexts {
    shape: PolyShape,
    ratio: String,
    rings: String,
    layers: [String; 2],
}

impl PolyShapeTexts {
    pub fn of(shape: PolyShape) -> Self {
        let (a, b, lcm) = (shape.a_pulses(), shape.b_pulses(), shape.lcm());
        let ratio = shape.ratio_label();
        let divisions = Noun::new("divisão", "divisões").count(lcm);
        let layer = |name: &str, pulses: u8| {
            format!(
                "Camada {name}: {} em {divisions} do ciclo",
                PULSES.count(pulses)
            )
        };
        Self {
            rings: format!(
                "Anéis da polirritmia {ratio}: camada A com {}, camada B com {b}",
                PULSES.count(a)
            ),
            layers: [layer("A", a), layer("B", b)],
            ratio,
            shape,
        }
    }

    pub fn shape(&self) -> PolyShape {
        self.shape
    }

    /// A proporção do centro dos anéis (os testes conferem o cache por ela).
    #[cfg(test)]
    pub fn ratio(&self) -> &str {
        &self.ratio
    }
}

/// Anéis da polirritmia com o ponteiro pela fase do ciclo, na forma de `texts` (a que
/// soa, tocando — U7-3).
pub struct PolyRings<'a> {
    pub texts: &'a PolyShapeTexts,
    pub visual: &'a VisualState,
    pub playing: bool,
    pub now: Instant,
    pub cycle_secs: f64,
}

impl PolyRings<'_> {
    pub fn show(self, ui: &mut Ui, p: &Palette) {
        let size = ui.available_width().min(380.0);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
        describe_image(&response, || self.texts.rings.clone());
        let c = rect.center();
        let (outer, inner) = (size * 0.44, size * 0.28);
        let painter = ui.painter();
        painter.circle_stroke(c, outer, Stroke::new(2.0, p.border));
        painter.circle_stroke(c, inner, Stroke::new(2.0, p.border));
        for layer in self.layers(p, outer, inner) {
            self.ring(painter, p, c, &layer);
        }
        self.hand(painter, p, c, outer);
        self.center_label(painter, p, c);
    }

    fn layers(&self, p: &Palette, outer: f32, inner: f32) -> [RingLayer<'_>; 2] {
        let shape = self.texts.shape;
        [
            RingLayer {
                pulses: shape.a_pulses(),
                radius: outer,
                color: p.accent_graphic,
                flash: self.visual.pulse_a.as_ref(),
            },
            RingLayer {
                pulses: shape.b_pulses(),
                radius: inner,
                color: p.normal,
                flash: self.visual.pulse_b.as_ref(),
            },
        ]
    }

    /// Proporção “A:B” no centro.
    fn center_label(&self, painter: &egui::Painter, p: &Palette, c: Pos2) {
        painter.text(
            c - vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            self.texts.ratio.as_str(),
            bold(40.0),
            p.text,
        );
        painter.text(
            c + vec2(0.0, 24.0),
            Align2::CENTER_CENTER,
            "A contra B",
            font(11.0),
            p.text2,
        );
    }

    /// Pulsos de uma camada: apagados em cinza com o contorno da cor da camada. Só acende
    /// um pulso que existe no anel (o índice do flash conta os pulsos da forma que soa).
    fn ring(&self, painter: &egui::Painter, p: &Palette, c: Pos2, layer: &RingLayer<'_>) {
        let RingLayer {
            pulses,
            radius,
            color,
            flash,
        } = *layer;
        let g = glow(flash_at(flash), self.now, 0.18);
        let n = pulses.max(1);
        for k in 0..n {
            let a =
                std::f32::consts::TAU * f32::from(k) / f32::from(n) - std::f32::consts::FRAC_PI_2;
            let pos = c + vec2(a.cos(), a.sin()) * radius;
            let lit = self.playing && flash.is_some_and(|f| f.index == k) && g > 0.0;
            if lit {
                painter.circle_filled(pos, 14.0 + 3.0 * g, color);
            } else {
                painter.circle(pos, 10.0, p.mark_off, Stroke::new(2.0, color));
            }
        }
    }

    fn hand(&self, painter: &egui::Painter, p: &Palette, c: Pos2, outer: f32) {
        if !self.playing {
            return;
        }
        let Some(start) = self.visual.bar_start else {
            return;
        };
        let t = (self.now.saturating_duration_since(start).as_secs_f64()
            / self.cycle_secs.max(0.05))
        .fract();
        #[allow(clippy::cast_possible_truncation)]
        let a = std::f32::consts::TAU * t as f32 - std::f32::consts::FRAC_PI_2;
        painter.line_segment(
            [c, c + vec2(a.cos(), a.sin()) * (outer - 16.0)],
            Stroke::new(2.0, p.text),
        );
    }
}

/// Largura mínima de uma célula da grade comum para ainda ser legível.
pub const MIN_GRID_CELL: f32 = 6.0;

/// A grade comum cabe com células legíveis?
pub fn poly_grid_fits(lcm: u32, width: f32) -> bool {
    #[allow(clippy::cast_precision_loss)]
    let cell = width / lcm.max(1) as f32;
    cell >= MIN_GRID_CELL
}

/// Grade comum (MMC) com as duas camadas, na forma de `texts` (a que soa, tocando —
/// U7-3). Com MMC grande demais para células legíveis, mostra os pulsos como marcas sobre
/// a linha do ciclo.
pub fn poly_grid(ui: &mut Ui, p: &Palette, texts: &PolyShapeTexts) {
    let shape = texts.shape;
    let lcm = shape.lcm().max(1);
    let width = ui.available_width();
    let cells = poly_grid_fits(lcm, width);
    for (name, pulses, color) in [
        (
            &texts.layers[0],
            u32::from(shape.a_pulses()),
            p.accent_graphic,
        ),
        (&texts.layers[1], u32::from(shape.b_pulses()), p.normal),
    ] {
        let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        describe_image(&response, || name.clone());
        if cells {
            grid_cells(ui, p, rect, lcm, pulses, color);
        } else {
            grid_ticks(ui, p, rect, pulses, color);
        }
        ui.add_space(2.0);
    }
}

fn grid_cells(ui: &Ui, p: &Palette, rect: Rect, lcm: u32, pulses: u32, color: Color32) {
    #[allow(clippy::cast_precision_loss)]
    let cell = rect.width() / lcm as f32;
    let every = (lcm / pulses.max(1)).max(1);
    for i in 0..lcm {
        #[allow(clippy::cast_precision_loss)]
        let r = Rect::from_min_size(
            pos2(rect.left() + i as f32 * cell, rect.top()),
            vec2((cell - 3.0).max(1.0), rect.height()),
        );
        let fill = if i % every == 0 { color } else { p.mark_off };
        ui.painter().rect_filled(r, CornerRadius::same(4), fill);
    }
}

fn grid_ticks(ui: &Ui, p: &Palette, rect: Rect, pulses: u32, color: Color32) {
    let painter = ui.painter();
    painter.hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(2.0, p.mark_off),
    );
    let n = pulses.max(1);
    for k in 0..n {
        #[allow(clippy::cast_precision_loss)]
        let x = rect.left() + rect.width() * k as f32 / n as f32;
        let tick = Rect::from_center_size(pos2(x + 2.0, rect.center().y), vec2(4.0, rect.height()));
        painter.rect_filled(tick, CornerRadius::same(2), color);
    }
}

/// O que a faixa e os steppers do gap contam, tocados e mudos (U11-3): o que as rotinas
/// contam no modo (`PlaybackMode::bar_noun`, E12-1: compassos no Compasso, ciclos na
/// polirritmia, em que o gap cala ciclos inteiros) com o adjetivo que concorda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GapNouns {
    unit: Noun,
}

impl GapNouns {
    const PLAYED: Noun = Noun::new("tocado", "tocados");
    const MUTED: Noun = Noun::new("mudo", "mudos");

    /// As palavras do gap que conta `unit`.
    pub const fn of(unit: Noun) -> Self {
        Self { unit }
    }

    /// “1 compasso tocado”, “2 ciclos tocados”.
    fn played(self, n: i32) -> String {
        format!("{} {}", self.unit.count(n), Self::PLAYED.of(n))
    }

    /// “1 compasso mudo”, “2 ciclos mudos”.
    fn muted(self, n: i32) -> String {
        format!("{} {}", self.unit.count(n), Self::MUTED.of(n))
    }

    /// Nomes dos steppers do gap, tocados e mudos: “compassos tocados”, “ciclos mudos”.
    pub fn stepper_names(self) -> [String; 2] {
        [Self::PLAYED, Self::MUTED]
            .map(|adjective| format!("{} {}", self.unit.plural(), adjective.plural()))
    }
}

/// Faixa de 8 compassos (ou ciclos) do gap click (tocados cheios, mudos tracejados).
pub fn gap_strip(ui: &mut Ui, p: &Palette, gap: &GapSettings, nouns: GapNouns) {
    const BARS: u32 = 8;
    const SPACING: f32 = 4.0;
    let avail = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(avail, 28.0), Sense::hover());
    describe_image(&response, || {
        format!(
            "{}, {}, em repetição",
            nouns.played(gap.play.get()),
            nouns.muted(gap.mute.get())
        )
    });
    #[allow(clippy::cast_precision_loss)]
    let cell = (avail - (BARS - 1) as f32 * SPACING) / BARS as f32;
    let painter = ui.painter();
    for i in 0..BARS {
        #[allow(clippy::cast_precision_loss)]
        let r = Rect::from_min_size(
            rect.min + vec2(i as f32 * (cell + SPACING), 0.0),
            vec2(cell, rect.height()),
        );
        let text_color = if gap.is_muted_bar(i) {
            painter.rect_stroke(
                r,
                6.0,
                Stroke::new(1.0, p.control_border),
                StrokeKind::Inside,
            );
            p.text3
        } else {
            painter.rect_filled(r, 6.0, p.normal);
            p.on_normal
        };
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            (i + 1).to_string(),
            font(11.0),
            text_color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os textos da forma concordam em número (U7-1) e dizem a forma que guardam.
    #[test]
    fn shape_texts_agree_in_number() {
        use domain::{PolyReference, PolySpan};
        let texts = PolyShapeTexts::of(PolyShape::new(1, 1, PolyReference::B, PolySpan::Bar));
        assert_eq!(
            texts.rings,
            "Anéis da polirritmia 1:1: camada A com 1 pulso, camada B com 1"
        );
        assert_eq!(texts.layers[0], "Camada A: 1 pulso em 1 divisão do ciclo");
        let texts = PolyShapeTexts::of(PolyShape::default());
        assert_eq!(texts.ratio, "3:2");
        assert_eq!(texts.layers[1], "Camada B: 2 pulsos em 6 divisões do ciclo");
        assert_eq!(texts.shape(), PolyShape::default());
    }

    /// “1 compasso tocado, 2 compassos mudos” na faixa do gap (U7-1); na poli, ciclos
    /// (U11-3).
    #[test]
    fn gap_strip_agrees_in_number() {
        let gap = GapSettings {
            play: domain::training::GapBars::new(1),
            mute: domain::training::GapBars::new(2),
            ..GapSettings::default()
        };
        for (unit, text) in [
            (
                Noun::BAR,
                "1 compasso tocado, 2 compassos mudos, em repetição",
            ),
            (Noun::CYCLE, "1 ciclo tocado, 2 ciclos mudos, em repetição"),
        ] {
            let nouns = GapNouns::of(unit);
            let mut h = crate::testkit::UiHarness::new(400.0, 100.0);
            let out = h.frame_output(|ui, p| gap_strip(ui, p, &gap, nouns));
            assert_eq!(crate::testkit::nodes_labeled(&out, text).len(), 1, "{text}");
        }
        assert_eq!(
            GapNouns::of(Noun::CYCLE).stepper_names(),
            ["ciclos tocados".to_owned(), "ciclos mudos".to_owned()]
        );
    }

    #[test]
    fn large_lcm_switches_to_ticks() {
        assert!(poly_grid_fits(12, 300.0));
        assert!(
            !poly_grid_fits(240, 300.0),
            "15:16 tem MMC 240: células de 1,25 px"
        );
    }
}
