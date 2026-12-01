//! Card “Subdivisão”: os chips das subdivisões que valem na unidade do tempo, as posições
//! do padrão e, no swing, o ajuste na mesma linha.

use domain::{Subdivision, Swing};
use egui::{Ui, vec2};

use super::CAPTION_W;
use crate::context::ScreenContext;
use crate::theme::Palette;
use crate::widgets::{
    Keyed, PillTexts, Slider, SubdivisionChip, caption_sized, card, pill_width, toggle_pill,
};

/// Textos do card, refeitos só quando mudam (U5-4, U6-5).
#[derive(Default)]
pub(super) struct SubdivisionTexts {
    /// Sílabas do padrão e o que o leitor de tela lê de cada posição, pela subdivisão.
    syllables: Keyed<Subdivision, Vec<PillTexts>>,
    /// “Swing N%”, pela porcentagem.
    swing: Keyed<i32, String>,
}

impl SubdivisionTexts {
    fn syllables(&mut self, sub: Subdivision) -> &[PillTexts] {
        self.syllables.get(sub, |s| {
            let syllables = s.syllables();
            let count = syllables.len();
            syllables
                .into_iter()
                .enumerate()
                .map(|(k, syllable)| PillTexts::position(k, count, syllable))
                .collect()
        })
    }

    fn swing(&mut self, pct: i32) -> &str {
        self.swing.get(pct, |pct| format!("Swing {pct}%"))
    }
}

pub(super) fn show(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut SubdivisionTexts,
) {
    card(ui, p, Some("SUBDIVISÃO"), |ui| {
        subdivision_chips(ui, ctx, p);
        const GAP: f32 = 6.0;
        // Medida fora da linha: dentro de `horizontal_wrapped` a largura disponível ainda
        // inclui a margem do card.
        let row = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            caption_sized(ui, p, "Padrão", CAPTION_W - GAP);
            let sub = ctx.draft.sub();
            let syllables = texts.syllables(sub);
            // As posições ficam sempre numa linha só: encolhem até a septina caber.
            // 1 px de folga: a soma exata arredondada passaria da borda e quebraria a linha.
            let width = pill_width(row - CAPTION_W - 1.0, syllables.len(), GAP);
            for (k, pill) in syllables.iter().enumerate() {
                #[allow(clippy::cast_possible_truncation)]
                let pos = k as u8;
                if toggle_pill(ui, p, pill, ctx.draft.mask().is_on(pos), width).clicked() {
                    ctx.draft.toggle_position(pos);
                }
            }
            // O swing tem só 2 posições: o ajuste cabe na mesma linha do padrão.
            if sub == Subdivision::Swing {
                ui.add_space(6.0);
                swing_slider(ui, ctx, p, texts);
            }
        });
    });
}

/// Só as subdivisões que valem na unidade do tempo, com os textos dela (no 6/8 pontuado:
/// ♩., colcheias e semicolcheias, numa linha); sem glifo, o chip mostra só o nome (V6-1).
fn subdivision_chips(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    const PER_ROW: usize = 4;
    const GAP: f32 = 6.0;
    #[allow(clippy::cast_precision_loss)]
    let width = (ui.available_width() - (PER_ROW - 1) as f32 * GAP) / PER_ROW as f32;
    let unit = ctx.draft.measure().meter().unit();
    egui::Grid::new("subdivisoes")
        .spacing(vec2(GAP, GAP))
        .show(ui, |ui| {
            for (i, s) in unit.subdivisions().iter().enumerate() {
                let chip = SubdivisionChip {
                    text: unit.subdivision_text(*s),
                    selected: *s == ctx.draft.sub(),
                    width,
                };
                if chip.show(ui, p).clicked() {
                    ctx.draft.set_subdivision(*s);
                }
                if i % PER_ROW == PER_ROW - 1 {
                    ui.end_row();
                }
            }
        });
}

/// “Swing N%” e o slider no espaço que sobra da linha.
fn swing_slider(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut SubdivisionTexts,
) {
    caption_sized(ui, p, texts.swing(ctx.draft.swing.get()), CAPTION_W + 10.0);
    #[allow(clippy::cast_precision_loss)]
    let mut v = ctx.draft.swing.get() as f32;
    // O que sobra na linha (numa linha com quebra, `available_width` é a linha inteira).
    let w = ui.available_size_before_wrap().x - 1.0;
    #[allow(clippy::cast_precision_loss)]
    let range = Swing::MIN as f32..=Swing::MAX as f32;
    if Slider::new("Swing", range)
        .width(w)
        .show(ui, p, &mut v)
        .changed()
    {
        #[allow(clippy::cast_possible_truncation)]
        let pct = v.round() as i32;
        ctx.draft.swing = Swing::new(pct);
    }
}

#[cfg(test)]
mod tests {
    use domain::TimeSignature;

    use super::super::MetronomeScreen;
    use super::*;
    use crate::testkit::{
        ScreenHarness, ViewTweak, controller_editing, nodes_labeled, nodes_where,
    };

    /// As posições do padrão ficam numa linha só, até na septina (7) e na janela mais
    /// estreita, e encolhem só quando não cabem.
    #[test]
    fn pattern_positions_stay_on_one_row() {
        for width in [900.0 - crate::widgets::chrome::SIDEBAR_WIDTH - 56.0, 1024.0] {
            let ctl = controller_editing(|p| p.set_subdivision(Subdivision::Septuplet));
            let mut h = ScreenHarness::new(ctl, MetronomeScreen::default(), width, 900.0);
            h.frame();
            let out = h.frame_with(&ViewTweak::default()).1;
            let pills = nodes_where(&out, |l| l.starts_with("Posição "));
            assert_eq!(pills.len(), 7, "{width}");
            let top = pills[0].top();
            assert!(
                pills.iter().all(|r| (r.top() - top).abs() < 0.5),
                "uma linha a {width}: {pills:?}"
            );
            assert!(
                pills
                    .iter()
                    .all(|r| r.width() >= crate::widgets::PILL_MIN_W - 0.5)
            );
        }
        assert!((pill_width(1000.0, 2, 6.0) - crate::widgets::PILL_W).abs() < f32::EPSILON);
        assert!((pill_width(10.0, 7, 6.0) - crate::widgets::PILL_MIN_W).abs() < f32::EPSILON);
    }

    /// No /16, cada pílula diz a posição e a sílaba fica na descrição (U7-8); com
    /// sílabas numéricas (septina) não há descrição repetindo o número.
    #[test]
    fn pattern_pills_name_the_position() {
        let ctl = controller_editing(|p| p.set_subdivision(Subdivision::Sixteenth));
        let mut h = ScreenHarness::new(ctl, MetronomeScreen::default(), 1024.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for (name, syllable) in [
            ("Posição 1 de 4", None),
            ("Posição 2 de 4", Some("e")),
            ("Posição 3 de 4", Some("&")),
            ("Posição 4 de 4", Some("a")),
        ] {
            assert_eq!(nodes_labeled(&out, name).len(), 1, "{name}");
            assert_eq!(
                crate::testkit::description_of(&out, name).as_deref(),
                syllable,
                "{name}"
            );
        }
        assert!(nodes_labeled(&out, "Posição &").is_empty());
        let mut texts = SubdivisionTexts::default();
        let septuplet = texts.syllables(Subdivision::Septuplet);
        assert!(septuplet.iter().all(|p| p.description().is_none()));
    }

    /// Sílabas e “Swing N%” só são refeitos quando mudam (U6-5).
    #[test]
    fn texts_are_rebuilt_only_on_change() {
        let mut texts = SubdivisionTexts::default();
        let first = texts.syllables(Subdivision::Eighth).as_ptr();
        assert_eq!(
            texts.syllables(Subdivision::Eighth).as_ptr(),
            first,
            "mesma lista"
        );
        assert_eq!(texts.syllables(Subdivision::Quarter).len(), 1);
        let swing = texts.swing(60).as_ptr();
        assert_eq!(texts.swing(60).as_ptr(), swing, "mesma porcentagem");
        assert_eq!(texts.swing(66), "Swing 66%");
    }

    /// A janela de cada arrumação: a 1280 px os chips ficam na coluna de 380 px (os mais
    /// estreitos); a 900 px, na coluna empilhada.
    fn page(window: f32) -> f32 {
        window - crate::widgets::chrome::SIDEBAR_WIDTH - 56.0
    }

    /// Textos de um chip, o retângulo dele e os textos pintados dentro.
    type ChipTexts = (
        domain::SubdivisionText,
        egui::Rect,
        Vec<(String, egui::Rect)>,
    );

    /// Textos pintados dentro de cada chip de subdivisão de `preset` (o nome completo é o
    /// do chip), nas duas arrumações.
    fn chip_texts(edit: impl Fn(&mut domain::Preset) + Copy) -> Vec<ChipTexts> {
        let mut found = Vec::new();
        for width in [page(900.0), page(1280.0)] {
            let ctl = controller_editing(edit);
            let unit = ctl
                .view(std::time::Instant::now())
                .preset
                .measure()
                .meter()
                .unit();
            // Alta o bastante para a coluna empilhada ser pintada inteira.
            let mut h = ScreenHarness::new(ctl, MetronomeScreen::default(), width, 2000.0);
            h.frame();
            let out = h.frame_with(&ViewTweak::default()).1;
            let texts = crate::testkit::text_rects(&out);
            for sub in unit.subdivisions() {
                let text = unit.subdivision_text(*sub);
                let chip = nodes_labeled(&out, text.label);
                assert_eq!(chip.len(), 1, "{}", text.label);
                let inside = texts
                    .iter()
                    .filter(|(_, r)| chip[0].contains(r.center()))
                    .cloned()
                    .collect();
                found.push((text, chip[0], inside));
            }
        }
        found
    }

    /// Os chips de subdivisão cabem nos textos longos em todas as unidades — /2, /4, /8,
    /// /16 e as pontuadas — e nas duas arrumações.
    #[test]
    fn subdivision_chips_fit_their_texts_in_every_unit() {
        for (num, den) in [(4, 2), (4, 4), (4, 8), (4, 16), (6, 8), (12, 16)] {
            for (text, chip, inside) in
                chip_texts(move |p| p.choose_signature(TimeSignature::new(num, den)))
            {
                let room = chip.shrink(2.0);
                for (shown, rect) in &inside {
                    assert!(
                        room.contains_rect(*rect),
                        "{num}/{den}: “{shown}” {rect:?} sai do chip {room:?} ({})",
                        text.label
                    );
                }
            }
        }
    }

    /// Com glifo, o chip mostra o glifo e o nome; sem glifo (Mínima, Fusas, Semifusas,
    /// “Semicolch.” no /16 pontuado, swing), só o nome, uma vez, centrado na vertical
    /// (V6-1).
    #[test]
    fn chips_without_a_glyph_show_the_name_once() {
        let mut without = Vec::new();
        let cases: [(u8, u8, bool); 5] = [
            (4, 2, false),
            (4, 8, false),
            (4, 16, false),
            (12, 16, false),
            (4, 4, true),
        ];
        for (num, den, swing) in cases {
            let edit = move |p: &mut domain::Preset| {
                p.choose_signature(TimeSignature::new(num, den));
                if swing {
                    p.set_subdivision(Subdivision::Swing);
                }
            };
            for (text, chip, inside) in chip_texts(edit) {
                let shown: Vec<&str> = inside.iter().map(|(t, _)| t.as_str()).collect();
                match text.glyph {
                    Some(glyph) => {
                        assert_eq!(shown.len(), 2, "{num}/{den} {}: {shown:?}", text.label);
                        assert!(shown.contains(&glyph) && shown.contains(&text.short));
                    }
                    None => {
                        assert_eq!(shown, [text.short], "{num}/{den} {}", text.label);
                        let center = inside[0].1.center().y;
                        assert!(
                            (center - chip.center().y).abs() < 1.0,
                            "{}: nome centrado ({center} × {})",
                            text.label,
                            chip.center().y
                        );
                        without.push(text.short);
                    }
                }
            }
        }
        for name in ["Mínima", "Fusas", "Semifusas", "Semicolch.", "Swing"] {
            assert!(without.contains(&name), "{name} sem glifo: {without:?}");
        }
    }
}
