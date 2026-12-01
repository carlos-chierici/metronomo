//! Indicadores de tempo: grade de blocos (clicável), pêndulo, círculo e mini blocos.

use std::time::Instant;

use application::view::{Flash, VisualState};
use domain::{AccentLevel, SubdivisionMask};
use egui::{
    Color32, CornerRadius, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::theme::{Palette, bold, font};
use crate::widgets::animation::{flash_at, glow};
use crate::widgets::charts::PULSES;
use crate::widgets::style;
use domain::Noun;

/// “1 tempo”, “4 tempos” (U7-1).
const BEATS: Noun = Noun::new("tempo", "tempos");

/// Fase (0..1) desde o último tempo, pelo período do tempo.
pub fn beat_phase(flash: Option<&Flash>, now: Instant, period: f64) -> f32 {
    flash.map_or(0.0, |f| {
        let age = now.saturating_duration_since(f.at).as_secs_f64();
        #[allow(clippy::cast_possible_truncation)]
        let phase = (age / period.max(0.05)).clamp(0.0, 1.0) as f32;
        phase
    })
}

fn level_style(p: &Palette, level: AccentLevel) -> (f32, Color32) {
    match level {
        AccentLevel::Accent => (1.0, p.accent_graphic),
        AccentLevel::Normal => (0.64, p.normal),
        AccentLevel::Soft => (0.34, p.soft),
        AccentLevel::Mute => (0.0, Color32::TRANSPARENT),
    }
}

fn dashed_rect(painter: &egui::Painter, rect: Rect, color: Color32) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    for w in corners.windows(2) {
        painter.extend(Shape::dashed_line(
            &[w[0], w[1]],
            Stroke::new(1.2, color),
            5.0,
            4.0,
        ));
    }
}

/// Preenchimento do bloco pela altura do nível e contorno (tracejado no Mudo).
fn paint_level(painter: &egui::Painter, p: &Palette, level: AccentLevel, bar: Rect) {
    let (ratio, color) = level_style(p, level);
    if ratio >= 1.0 {
        painter.rect_filled(bar, CornerRadius::same(12), color);
    } else if ratio > 0.0 {
        let fill = Rect::from_min_max(
            pos2(bar.left(), bar.bottom() - bar.height() * ratio),
            bar.max,
        );
        let radius = CornerRadius {
            nw: 0,
            ne: 0,
            sw: 12,
            se: 12,
        };
        painter.rect_filled(fill, radius, color);
    }
    if level == AccentLevel::Mute {
        dashed_rect(painter, bar.shrink(1.0), p.control_border);
    } else {
        painter.rect_stroke(
            bar,
            CornerRadius::same(12),
            Stroke::new(1.0, p.border),
            StrokeKind::Inside,
        );
    }
}

/// Anel âmbar do tempo atual, com o brilho (`ring` 1 → 0) logo depois do clique.
fn paint_current_ring(painter: &egui::Painter, p: &Palette, bar: Rect, ring: f32) {
    painter.rect_stroke(
        bar.expand(1.5),
        CornerRadius::same(14),
        Stroke::new(2.0 + 2.0 * ring, p.accent_graphic),
        StrokeKind::Outside,
    );
    if ring > 0.0 {
        painter.rect_stroke(
            bar.expand(5.0),
            CornerRadius::same(18),
            Stroke::new(4.0, p.accent_graphic.gamma_multiply(0.35 * ring)),
            StrokeKind::Outside,
        );
    }
}

/// Geometria da grade: colunas por fileira, largura e vão proporcional.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridGeometry {
    pub per_row: usize,
    pub rows: usize,
    pub col: f32,
    pub gap: f32,
}

impl GridGeometry {
    pub const MIN_COL: f32 = 32.0;
    pub const MAX_COL: f32 = 76.0;
    /// Vão = coluna × razão (no máximo 12 px).
    const GAP_RATIO: f32 = 0.16;
    const MAX_GAP: f32 = 12.0;

    fn column_for(available: f32, per_row: usize) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let n = per_row.max(1) as f32;
        available / (n + (n - 1.0) * Self::GAP_RATIO)
    }

    /// Uma fileira quando a coluna fica ≥ 32 px; senão duas.
    pub fn new(available: f32, beats: usize) -> Self {
        let beats = beats.max(1);
        let mut per_row = beats;
        let mut col = Self::column_for(available, per_row);
        if col < Self::MIN_COL && beats > 1 {
            per_row = beats.div_ceil(2);
            col = Self::column_for(available, per_row);
        }
        let col = col.min(Self::MAX_COL);
        Self {
            per_row,
            rows: beats.div_ceil(per_row),
            col,
            gap: (col * Self::GAP_RATIO).min(Self::MAX_GAP),
        }
    }

    pub fn row_width(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let n = self.per_row as f32;
        self.col * n + self.gap * (n - 1.0)
    }

    /// Espaço entre os pontos de subdivisão de uma coluna.
    pub fn dot_spacing(&self, subs: usize) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let subs = subs.max(1) as f32;
        (self.col / subs).min(9.0)
    }
}

/// Entrada da grade de tempos.
pub struct BeatGrid<'a> {
    pub levels: &'a [AccentLevel],
    pub sub_count: u8,
    pub mask: SubdivisionMask,
    pub visual: &'a VisualState,
    pub playing: bool,
    pub now: Instant,
    pub bar_height: f32,
    pub interactive: bool,
}

/// Altura da faixa de rótulos (número, pontos e nível) sob os blocos altos.
const LABEL_BAND: f32 = 58.0;

impl BeatGrid<'_> {
    fn label_height(&self) -> f32 {
        if self.bar_height > 80.0 {
            LABEL_BAND
        } else {
            0.0
        }
    }

    /// Os blocos mostram o que soa? Regra única do realce do tempo e dos pontos da
    /// subdivisão (U6-1): tocando, fora da contagem e com os tempos do tick iguais aos
    /// blocos do rascunho — até a virada de uma troca de compasso o tick tem outros tempos
    /// (6/8 ♪ soando, 2 blocos de ♩.), e nada acende até os dois coincidirem (X5-3).
    fn shows_sounding(&self) -> bool {
        let same_beats = usize::from(self.visual.meter.beats()) == self.levels.len();
        self.playing && !self.visual.count_in && same_beats
    }

    /// Flash do tempo atual, pela regra de [`Self::shows_sounding`].
    fn current(&self) -> Option<&Flash> {
        self.visual.beat.as_ref().filter(|_| self.shows_sounding())
    }

    /// Flash da subdivisão atual, pela mesma regra.
    fn current_sub(&self) -> Option<&Flash> {
        self.visual.sub.as_ref().filter(|_| self.shows_sounding())
    }

    /// Desenha e devolve o índice do tempo clicado.
    pub fn show(self, ui: &mut Ui, p: &Palette) -> Option<usize> {
        let n = self.levels.len().max(1);
        let avail = ui.available_width();
        let geo = GridGeometry::new(avail, n);
        let cell_h = self.bar_height + self.label_height();
        #[allow(clippy::cast_precision_loss)]
        let rows = geo.rows as f32;
        let total_h = cell_h * rows + geo.gap * (rows - 1.0);
        let (area, _) = ui.allocate_exact_size(vec2(avail, total_h), Sense::hover());
        let start_x = area.center().x - geo.row_width() / 2.0;
        let mut clicked = None;
        for (i, level) in self.levels.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let (col, row) = ((i % geo.per_row) as f32, (i / geo.per_row) as f32);
            let origin = pos2(
                start_x + col * (geo.col + geo.gap),
                area.top() + row * (cell_h + geo.gap),
            );
            let column = Rect::from_min_size(origin, vec2(geo.col, cell_h));
            let response = self.interact(ui, i, *level, column);
            if response.clicked() {
                clicked = Some(i);
            }
            let bar = Rect::from_min_size(origin, vec2(geo.col, self.bar_height));
            self.paint_bar(ui, p, i, *level, bar, &response);
            if self.label_height() > 0.0 {
                self.paint_labels(ui, p, i, *level, bar, &geo);
            }
        }
        clicked
    }

    fn interact(&self, ui: &Ui, i: usize, level: AccentLevel, column: Rect) -> Response {
        let enabled = style::is_enabled(ui, self.interactive);
        let id = ui.scope_id().with(("tempo", i));
        let response = ui.interact(column, id, style::sense(enabled, Sense::click()));
        response.widget_info(|| {
            let text = if enabled {
                format!("Tempo {}: {}. Clique para alterar.", i + 1, level.label())
            } else {
                format!("Tempo {}: {}.", i + 1, level.label())
            };
            WidgetInfo::labeled(Role::Button, enabled, text)
        });
        response
    }

    fn paint_bar(
        &self,
        ui: &Ui,
        p: &Palette,
        i: usize,
        level: AccentLevel,
        bar: Rect,
        r: &Response,
    ) {
        let painter = ui.painter();
        let hovered = r.hovered() && self.interactive;
        painter.rect_filled(
            bar,
            CornerRadius::same(12),
            if hovered { p.field_hover } else { p.field },
        );
        paint_level(painter, p, level, bar);
        if let Some(flash) = self.current().filter(|f| usize::from(f.index) == i) {
            paint_current_ring(painter, p, bar, glow(Some(flash.at), self.now, 0.15));
        }
        if r.has_focus() {
            style::focus_ring(painter, p, bar.expand(5.0), 18);
        }
    }

    fn paint_labels(
        &self,
        ui: &Ui,
        p: &Palette,
        i: usize,
        level: AccentLevel,
        bar: Rect,
        geo: &GridGeometry,
    ) {
        let painter = ui.painter();
        let number = painter.layout_no_wrap((i + 1).to_string(), bold(20.0), p.text);
        painter.galley(
            pos2(bar.center().x, bar.bottom() + 14.0) - number.size() / 2.0,
            number,
            p.text,
        );
        self.paint_dots(ui, p, i, level, bar, geo);
        let name = painter.layout_no_wrap(level.label().to_owned(), font(11.0), p.text2);
        // Sem espaço, o nome fica só no leitor de tela (a altura já mostra o nível).
        if name.size().x <= geo.col + geo.gap {
            painter.galley(
                pos2(bar.center().x, bar.bottom() + 48.0) - name.size() / 2.0,
                name,
                p.text2,
            );
        }
    }

    fn paint_dots(
        &self,
        ui: &Ui,
        p: &Palette,
        i: usize,
        level: AccentLevel,
        bar: Rect,
        geo: &GridGeometry,
    ) {
        let painter = ui.painter();
        let subs = usize::from(self.sub_count.max(1));
        let spacing = geo.dot_spacing(subs);
        let radius = (spacing * 0.4).min(3.5);
        #[allow(clippy::cast_precision_loss)]
        let width = (subs as f32 - 1.0) * spacing;
        let lit_sub = self
            .current_sub()
            .filter(|f| usize::from(f.index) == i)
            .filter(|f| glow(Some(f.at), self.now, 0.12) > 0.0)
            .map(|f| usize::from(f.sub));
        for k in 0..subs {
            #[allow(clippy::cast_precision_loss)]
            let c = pos2(
                bar.center().x - width / 2.0 + k as f32 * spacing,
                bar.bottom() + 32.0,
            );
            #[allow(clippy::cast_possible_truncation)]
            let on = self.mask.is_on(k as u8) && level.is_audible();
            if lit_sub == Some(k) {
                painter.circle_filled(c, radius + 0.5, p.text);
            } else if on {
                painter.circle_filled(c, radius, p.text3);
            } else {
                painter.circle_stroke(c, radius - 0.5, Stroke::new(1.0, p.text3));
            }
        }
    }
}

/// Legenda das cores dos níveis.
pub fn accent_legend(ui: &mut Ui, p: &Palette) {
    ui.horizontal_wrapped(|ui| {
        for (label, color) in [
            ("Acento", p.accent_graphic),
            ("Normal", p.normal),
            ("Fraco", p.soft),
        ] {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().rect_filled(r, 3.0, color);
            ui.label(egui::RichText::new(label).font(font(12.0)).color(p.text2));
            ui.add_space(8.0);
        }
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter().rect_stroke(
            r,
            3.0,
            Stroke::new(1.0, p.control_border),
            StrokeKind::Inside,
        );
        ui.label(egui::RichText::new("Mudo").font(font(12.0)).color(p.text2));
    });
}

/// O que cada bloco do compacto conta, nos nomes lidos pelo leitor de tela (U8-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockTerms {
    /// Tempos do compasso: “Tempo 2 de 4”, “4 tempos por compasso”.
    Beats,
    /// Pulsos da camada de referência num ciclo da poli (`layer`: “camada B”, de
    /// [`crate::widgets::charts::layer_name`]): “Pulso 2 de 3”, “3 pulsos da camada B por
    /// ciclo” — também com o ciclo de 1 tempo, em que os blocos continuam sendo os pulsos
    /// da camada escolhida em “BPM segue”.
    Pulses { layer: &'static str },
}

impl BlockTerms {
    /// O bloco `index` (a partir de 0) de `count`, aceso.
    fn current(self, index: u8, count: usize) -> String {
        let number = index + 1;
        match self {
            Self::Beats => format!("Tempo {number} de {count}"),
            Self::Pulses { .. } => format!("Pulso {number} de {count}"),
        }
    }

    /// Os `count` blocos, nada aceso.
    fn total(self, count: usize) -> String {
        match self {
            Self::Beats => format!("{} por compasso", BEATS.count(count)),
            Self::Pulses { layer } => format!("{} da {layer} por ciclo", PULSES.count(count)),
        }
    }
}

/// Blocos compactos (modo compacto): um bloco por tempo, ou por pulso da referência na
/// poli (os do tick que soa, X5-3).
pub struct MiniBlocks<'a> {
    pub beats: u8,
    pub terms: BlockTerms,
    pub flash: Option<&'a Flash>,
    pub playing: bool,
    pub count_in: bool,
    pub now: Instant,
    pub height: f32,
}

impl MiniBlocks<'_> {
    /// Tempo aceso: nada parado nem na contagem, e só um tempo que existe nos blocos
    /// (U6-2: nunca “Tempo 3 de 2”).
    fn lit(&self) -> Option<&Flash> {
        self.flash
            .filter(|f| self.playing && !self.count_in && f.index < self.beats.max(1))
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        let n = usize::from(self.beats.max(1));
        let avail = ui.available_width();
        let gap = 8.0;
        #[allow(clippy::cast_precision_loss)]
        let w = (avail - gap * (n as f32 - 1.0)) / n as f32;
        let (area, response) = ui.allocate_exact_size(vec2(avail, self.height), Sense::hover());
        let current = self.lit();
        let terms = self.terms;
        response.widget_info(|| {
            let text = match current {
                Some(f) => terms.current(f.index, n),
                None => terms.total(n),
            };
            WidgetInfo::labeled(Role::Image, true, text)
        });
        let g = glow(flash_at(current), self.now, 0.2);
        let painter = ui.painter();
        for i in 0..n {
            #[allow(clippy::cast_precision_loss)]
            let r = Rect::from_min_size(
                pos2(area.left() + i as f32 * (w + gap), area.top()),
                vec2(w, self.height),
            );
            let lit = current.is_some_and(|f| usize::from(f.index) == i);
            let color = match (lit, i) {
                (false, _) => p.mark_off,
                (true, 0) => p.accent_graphic,
                (true, _) => p.normal,
            };
            painter.rect_filled(r, CornerRadius::same(8), color);
            if lit && g > 0.0 {
                painter.rect_stroke(
                    r.expand(3.0),
                    CornerRadius::same(10),
                    Stroke::new(3.0, color.gamma_multiply(0.4 * g)),
                    StrokeKind::Outside,
                );
            }
        }
    }
}

/// Pêndulo: ângulo pela fase entre o último tempo e o próximo previsto.
pub struct Pendulum<'a> {
    pub visual: &'a VisualState,
    pub playing: bool,
    pub now: Instant,
    /// Tempos da contagem inicial antes do compasso 0 (mantém a alternância na virada).
    pub lead_in_beats: u32,
}

impl Pendulum<'_> {
    const AMPLITUDE: f32 = 0.55;
    const ARM: f32 = 136.0;
    /// Altura da área (braço, arco e pivô).
    const HEIGHT: f32 = 176.0;

    /// Contador contínuo de tempos: a paridade decide o lado (o pêndulo alterna a cada
    /// tempo, inclusive na virada de compassos com numerador ímpar).
    pub fn swing_count(visual: &VisualState, lead_in_beats: u32) -> u64 {
        let Some(beat) = visual.beat.as_ref() else {
            return 0;
        };
        let in_bars =
            u64::from(visual.bar) * u64::from(visual.beats_in_bar.max(1)) + u64::from(beat.index);
        if visual.count_in {
            in_bars
        } else {
            u64::from(lead_in_beats) + in_bars
        }
    }

    /// Ângulo do braço (radianos; 0 = vertical).
    pub fn angle(&self) -> f32 {
        if !self.playing {
            return 0.0;
        }
        let beat = self.visual.beat.as_ref();
        let phase = beat_phase(beat, self.now, self.visual.beat_seconds());
        let parity = if Self::swing_count(self.visual, self.lead_in_beats) % 2 == 0 {
            0.0
        } else {
            1.0
        };
        Self::AMPLITUDE * (std::f32::consts::PI * (parity + phase)).cos()
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        let avail = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(avail, Self::HEIGHT), Sense::hover());
        let beat = self.visual.beat.as_ref();
        response.widget_info(|| {
            let text = match beat.filter(|_| self.playing) {
                Some(b) => format!("Pêndulo no tempo {}", b.index + 1),
                None => "Pêndulo parado".to_owned(),
            };
            WidgetInfo::labeled(Role::Image, true, text)
        });
        let painter = ui.painter();
        let pivot = pos2(rect.center().x, rect.bottom() - 16.0);
        let arc: Vec<Pos2> = (0..=40)
            .map(|k| {
                #[allow(clippy::cast_precision_loss)]
                let a = -Self::AMPLITUDE + 2.0 * Self::AMPLITUDE * k as f32 / 40.0;
                pivot + vec2(a.sin(), -a.cos()) * (Self::ARM + 8.0)
            })
            .collect();
        painter.add(Shape::line(arc, Stroke::new(1.0, p.border)));
        let angle = self.angle();
        let tip = pivot + vec2(angle.sin(), -angle.cos()) * Self::ARM;
        painter.line_segment([pivot, tip], Stroke::new(4.0, p.text2));
        let flash = glow(flash_at(beat), self.now, 0.15);
        let bob = match (self.playing, beat.is_some_and(|b| b.index == 0)) {
            (false, _) => p.text3,
            (true, true) => p.accent_graphic,
            (true, false) => p.normal,
        };
        painter.circle_filled(tip, 14.0 + 3.0 * flash, bob);
        painter.circle_filled(pivot, 8.0, p.text3);
    }
}

/// Círculo: pontos dos tempos e ponteiro pela fase do compasso.
pub struct BeatCircle<'a> {
    pub beats: u8,
    pub visual: &'a VisualState,
    pub playing: bool,
    pub now: Instant,
}

impl BeatCircle<'_> {
    const RADIUS: f32 = 82.0;
    /// Altura da área (mostrador e pontos acesos).
    const HEIGHT: f32 = 196.0;

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        let avail = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(avail, Self::HEIGHT), Sense::hover());
        let beat = self.visual.beat.as_ref().filter(|_| self.playing);
        let n = u32::from(self.beats.max(1));
        response.widget_info(|| {
            let text = match beat {
                Some(b) => format!("Círculo: tempo {} de {n}", b.index + 1),
                None => format!("Círculo com {}", BEATS.count(n)),
            };
            WidgetInfo::labeled(Role::Image, true, text)
        });
        let painter = ui.painter();
        let c = rect.center();
        painter.circle_stroke(c, Self::RADIUS, Stroke::new(2.0, p.border));
        let flash = glow(flash_at(beat), self.now, 0.18);
        for i in 0..n {
            let pos = c + Self::direction(f64::from(i), n) * Self::RADIUS;
            let lit = beat.is_some_and(|b| u32::from(b.index) == i);
            let color = match (lit, i) {
                (false, _) => p.mark_off,
                (true, 0) => p.accent_graphic,
                (true, _) => p.normal,
            };
            painter.circle_filled(pos, if lit { 13.0 + 3.0 * flash } else { 9.0 }, color);
        }
        if let Some(b) = beat {
            let phase = beat_phase(Some(b), self.now, self.visual.beat_seconds());
            let hand = Self::direction(f64::from(b.index) + f64::from(phase), n);
            painter.line_segment(
                [c, c + hand * (Self::RADIUS - 18.0)],
                Stroke::new(3.0, p.text),
            );
        }
        painter.circle_filled(c, 6.0, p.text2);
    }

    /// Direção da posição `beats` (fracionária) no mostrador de `n` tempos.
    fn direction(beats: f64, n: u32) -> egui::Vec2 {
        #[allow(clippy::cast_possible_truncation)]
        let a = (std::f64::consts::TAU * beats / f64::from(n) - std::f64::consts::FRAC_PI_2) as f32;
        vec2(a.cos(), a.sin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visual(bar: u32, index: u8, at: Instant) -> VisualState {
        VisualState {
            beats_in_bar: 3,
            bar,
            bpm: 120.0,
            beat: Some(Flash {
                index,
                sub: 0,
                at,
                level: AccentLevel::Normal,
                muted: false,
            }),
            ..VisualState::default()
        }
    }

    #[test]
    fn pendulum_alternates_across_bars_in_three_four() {
        let now = Instant::now();
        let mut last_sign = None;
        for bar in 0..3 {
            for index in 0..3 {
                let v = visual(bar, index, now);
                let angle = Pendulum {
                    visual: &v,
                    playing: true,
                    now,
                    lead_in_beats: 0,
                }
                .angle();
                let sign = angle > 0.0;
                if let Some(prev) = last_sign {
                    assert_ne!(
                        prev, sign,
                        "compasso {bar}, tempo {index}: o pêndulo saltou"
                    );
                }
                last_sign = Some(sign);
            }
        }
    }

    #[test]
    fn count_in_hands_over_without_a_jump() {
        // 1 compasso de contagem em 3/4: último tempo da contagem → tempo 1 real.
        let mut last = visual(0, 2, Instant::now());
        last.count_in = true;
        let first = visual(0, 0, Instant::now());
        let a = Pendulum::swing_count(&last, 3);
        let b = Pendulum::swing_count(&first, 3);
        assert_eq!(b, a + 1);
    }

    #[test]
    fn grid_uses_two_rows_below_the_minimum_column() {
        let one = GridGeometry::new(600.0, 4);
        assert_eq!((one.rows, one.per_row), (1, 4));
        assert!(one.col <= GridGeometry::MAX_COL);
        let two = GridGeometry::new(520.0, 16);
        assert_eq!((two.rows, two.per_row), (2, 8));
        assert!(two.col >= GridGeometry::MIN_COL);
        assert!(two.row_width() <= 520.0 + 0.01, "nada cortado");
        assert!(
            two.dot_spacing(7) * 6.0 <= two.col,
            "pontos não invadem o vizinho"
        );
    }

    /// Um tempo fora dos blocos (índice ≥ tempos) não acende nem vira “Tempo 3 de 2”
    /// (U6-2).
    #[test]
    fn mini_blocks_ignore_a_beat_beyond_the_blocks() {
        let now = Instant::now();
        let flash = |index| Flash {
            index,
            sub: 0,
            at: now,
            level: AccentLevel::Normal,
            muted: false,
        };
        let label = |index: u8| {
            let f = flash(index);
            let mut h = crate::testkit::UiHarness::new(300.0, 100.0);
            let out = h.frame_output(|ui, p| {
                MiniBlocks {
                    beats: 2,
                    terms: BlockTerms::Beats,
                    flash: Some(&f),
                    playing: true,
                    count_in: false,
                    now,
                    height: 24.0,
                }
                .show(ui, p);
            });
            crate::testkit::labeled_rects(&out)
                .into_iter()
                .map(|(l, _)| l)
                .find(|l| l.contains("tempo") || l.contains("Tempo"))
        };
        assert_eq!(label(1).as_deref(), Some("Tempo 2 de 2"));
        assert_eq!(label(2).as_deref(), Some("2 tempos por compasso"));
    }
}
