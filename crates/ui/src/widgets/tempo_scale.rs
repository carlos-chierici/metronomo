//! Escala de andamentos sob o slider de BPM: cada nome fica sobre a sua faixa real.
//!
//! As faixas saem de `Bpm::marking` (fonte única no domínio); os nomes que não cabem
//! sem encostar no vizinho ficam de fora, na ordem de prioridade abaixo. As medições e a
//! disputa por espaço só são refeitas quando a largura muda ([`TempoScale`], U7-9).

use std::sync::LazyLock;

use domain::{Bpm, TempoMarking};
use egui::{Align2, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::theme::{Palette, font};
use crate::widgets::cache::Keyed;
use crate::widgets::controls::SliderTrack;

/// Faixa inteira de BPM de uma indicação.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub marking: TempoMarking,
    pub lo: u16,
    pub hi: u16,
}

impl Band {
    fn center(self) -> f64 {
        (f64::from(self.lo) + f64::from(self.hi)) / 2.0
    }
}

fn compute_bands() -> Vec<Band> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (lo, hi) = (Bpm::MIN as u16, Bpm::MAX as u16);
    let mut bands: Vec<Band> = Vec::new();
    for bpm in lo..=hi {
        let marking = Bpm::new(f64::from(bpm)).marking();
        match bands.last_mut() {
            Some(last) if last.marking == marking => last.hi = bpm,
            _ => bands.push(Band {
                marking,
                lo: bpm,
                hi: bpm,
            }),
        }
    }
    bands
}

static BANDS: LazyLock<Vec<Band>> = LazyLock::new(compute_bands);

/// Faixas de andamento de 20 a 400 BPM, em ordem.
pub fn bands() -> &'static [Band] {
    &BANDS
}

/// Ordem em que os nomes disputam espaço (os mais usados primeiro).
const PRIORITY: [TempoMarking; 10] = [
    TempoMarking::Allegro,
    TempoMarking::Andante,
    TempoMarking::Presto,
    TempoMarking::Adagio,
    TempoMarking::Largo,
    TempoMarking::Moderato,
    TempoMarking::Prestissimo,
    TempoMarking::Grave,
    TempoMarking::Vivace,
    TempoMarking::Larghetto,
];

/// Espaço mínimo entre dois nomes.
const LABEL_GAP: f32 = 6.0;

/// Fração 0..1 de um BPM na faixa do slider.
fn fraction(bpm: f64) -> f32 {
    #[allow(clippy::cast_possible_truncation)]
    let t = ((bpm - Bpm::MIN) / (Bpm::MAX - Bpm::MIN)) as f32;
    t
}

/// Centro de cada nome que cabe sem sobrepor outro nem sair da área `[left, right]`.
pub fn place_labels(
    track: SliderTrack,
    left: f32,
    right: f32,
    width_of: impl Fn(TempoMarking) -> f32,
) -> Vec<(TempoMarking, f32)> {
    let mut placed: Vec<(TempoMarking, f32, f32)> = Vec::new();
    for marking in PRIORITY {
        let Some(band) = bands().iter().find(|b| b.marking == marking) else {
            continue;
        };
        let w = width_of(marking);
        let x = track
            .x_at(fraction(band.center()))
            .clamp(left + w / 2.0, right - w / 2.0);
        let (a, b) = (x - w / 2.0, x + w / 2.0);
        let free = placed
            .iter()
            .all(|(_, l, r)| b + LABEL_GAP <= *l || a >= *r + LABEL_GAP);
        if free {
            placed.push((marking, a, b));
        }
    }
    placed.sort_by(|x, y| x.1.total_cmp(&y.1));
    placed
        .into_iter()
        .map(|(m, a, b)| (m, f32::midpoint(a, b)))
        .collect()
}

/// Tamanho dos nomes da escala.
const LABEL_SIZE: f32 = 10.5;

/// Escala de andamentos com a mesma largura do slider de BPM. Os nomes que cabem e o
/// centro de cada um (a partir da esquerda da escala) ficam em cache pela largura e pela
/// escala de pixels (os bits dos `f32`): por quadro sem mudança, só a pintura.
#[derive(Default)]
pub struct TempoScale {
    placed: Keyed<(u32, u32), Vec<(TempoMarking, f32)>>,
}

impl TempoScale {
    /// Altura da linha da escala.
    pub const HEIGHT: f32 = 18.0;

    pub fn show(&mut self, ui: &mut Ui, p: &Palette, width: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, Self::HEIGHT), Sense::hover());
        let track = SliderTrack::new(rect);
        let painter = ui.painter();
        for band in bands().iter().skip(1) {
            let x = track.x_at(fraction(f64::from(band.lo)));
            painter.vline(x, rect.top()..=rect.top() + 3.0, Stroke::new(1.0, p.text3));
        }
        let key = (
            rect.width().to_bits(),
            ui.ctx().pixels_per_point().to_bits(),
        );
        let placed = self.placed.get(key, |_| {
            let local = Rect::from_min_size(Pos2::ZERO, rect.size());
            let width_of = |m: TempoMarking| {
                painter
                    .layout_no_wrap(m.name().to_owned(), font(LABEL_SIZE), p.text3)
                    .size()
                    .x
            };
            place_labels(SliderTrack::new(local), 0.0, local.right(), width_of)
        });
        for (marking, x) in placed {
            painter.text(
                pos2(rect.left() + x, rect.center().y + 2.0),
                Align2::CENTER_CENTER,
                marking.name(),
                font(LABEL_SIZE),
                p.text3,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::Rect;

    use super::*;

    #[test]
    fn bands_follow_the_domain_marking() {
        let b = bands();
        assert_eq!(
            b.first().map(|x| (x.marking, x.lo)),
            Some((TempoMarking::Grave, 20))
        );
        assert_eq!(
            b.last().map(|x| (x.marking, x.hi)),
            Some((TempoMarking::Prestissimo, 400))
        );
        let allegro = b.iter().find(|x| x.marking == TempoMarking::Allegro);
        assert_eq!(allegro.map(|x| (x.lo, x.hi)), Some((120, 167)));
        assert!(
            b.windows(2).all(|w| w[0].hi + 1 == w[1].lo),
            "faixas contíguas"
        );
    }

    /// Os nomes só são medidos e posicionados de novo quando a largura muda (U7-9), e
    /// ficam no mesmo lugar da escala em qualquer posição dela.
    #[test]
    fn placement_is_cached_by_width() {
        let mut scale = TempoScale::default();
        let mut h = crate::testkit::UiHarness::new(700.0, 100.0);
        let texts = |h: &mut crate::testkit::UiHarness, scale: &mut TempoScale, indent: f32| {
            let out = h.frame_output(|ui, p| {
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    scale.show(ui, p, 600.0);
                });
            });
            crate::testkit::text_rects(&out)
        };
        let first = texts(&mut h, &mut scale, 0.0);
        assert!(first.iter().any(|(t, _)| t == "Allegro"), "{first:?}");
        let moved = texts(&mut h, &mut scale, 40.0);
        assert_eq!(scale.placed.builds(), 1, "mesma largura: sem medir de novo");
        let names = |v: &[(String, Rect)]| v.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>();
        assert_eq!(names(&moved), names(&first));
        for ((_, a), (_, b)) in first.iter().zip(&moved) {
            assert!(
                (b.center().x - a.center().x - 40.0).abs() < 0.5,
                "{a:?} → {b:?}"
            );
        }
    }

    #[test]
    fn labels_sit_on_their_band_and_never_overlap() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 16.0));
        let track = SliderTrack::new(rect);
        let placed = place_labels(track, 0.0, 600.0, |_| 50.0);
        assert!(
            placed
                .windows(2)
                .all(|w| w[1].1 - w[0].1 >= 50.0 + LABEL_GAP - 0.01)
        );
        let allegro = placed.iter().find(|(m, _)| *m == TempoMarking::Allegro);
        let expected = track.x_at(fraction(143.5));
        assert!(allegro.is_some_and(|(_, x)| (x - expected).abs() < 0.5));
    }
}
