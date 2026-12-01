//! Tela 3 — Polirritmia.
//!
//! Os anéis ficam ao lado de uma seção de controle (P5): BPM que está soando com o nome do
//! andamento e a duração do ciclo, o Play grande e os botões −5/−1/+1/+5.

use std::sync::LazyLock;

use application::AppAction;
use domain::poly::Pulses;
use domain::{
    Bpm, Pitch, PlaybackMode, PolyLayer, PolyReference, PolySettings, PolyShape, PolySpan,
    SoundKind,
};
use egui::{Align, Color32, Layout, RichText, Ui, Vec2, vec2};

use crate::context::ScreenContext;
use crate::screens::Screen;
use crate::theme::{Palette, bold, font};
use crate::widgets::charts::{PolyRings, PolyShapeTexts, layer_name, poly_grid, poly_grid_fits};
use crate::widgets::hover;
use crate::widgets::{
    BpmNudges, BpmReadout, BpmStep, Chip, ChipGrid, HeaderBar, Keyed, MarkingCaption, Noun, Side,
    Stepper, StepperLabels, caption, card, columns, hint, play_button, screen_header,
    section_title, volume_row,
};

const RIGHT_COLUMN: f32 = 360.0;
/// Largura da seção de controle ao lado dos anéis.
const CONTROL_W: f32 = 216.0;
/// Menor largura dos anéis com a seção de controle ao lado (abaixo disso, ela desce).
const RINGS_MIN: f32 = 260.0;

/// Título e nomes falados dos controles de uma camada, montados uma vez (U6-5): os dois
/// cards têm os mesmos rótulos visíveis (“Timbre”, “Agudo”, “Volume”), então o leitor de
/// tela ouve a camada no nome de cada controle (U8-1, U8-2).
struct LayerNames {
    /// “Camada A”.
    title: String,
    /// Stepper “pulsos da Camada A”.
    pulses: StepperLabels,
    /// “Timbre da Camada A”.
    sound: String,
    /// “Registro agudo da Camada A”, na ordem de [`Pitch::ALL`].
    pitches: [String; 3],
    /// “Volume da Camada A”.
    volume: String,
}

impl LayerNames {
    fn new(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            pulses: StepperLabels::new(&format!("pulsos da {title}")),
            sound: format!("Timbre da {title}"),
            pitches: Pitch::ALL
                .map(|p| format!("Registro {} da {title}", p.label().to_lowercase())),
            volume: format!("Volume da {title}"),
        }
    }

    fn pitch(&self, pitch: Pitch) -> &str {
        &self.pitches[pitch.index()]
    }
}

static LAYER_A: LazyLock<LayerNames> = LazyLock::new(|| LayerNames::new("Camada A"));
static LAYER_B: LazyLock<LayerNames> = LazyLock::new(|| LayerNames::new("Camada B"));

/// Textos da tela que mudam, montados só quando a chave muda (U6-5).
#[derive(Default)]
struct PolyTexts {
    /// Nome do andamento sob o número.
    marking: MarkingCaption,
    /// “Ciclo N BPM (camada X) · s,ss s”, pelo BPM mostrado, a referência e os tempos do
    /// ciclo.
    cycle: Keyed<(Bpm, &'static str, u8), String>,
    /// Legenda da grade comum, pelas divisões do ciclo e se a grade cabe.
    grid: Keyed<(u32, bool), String>,
    /// Proporção e nomes dos anéis e da grade, pela forma desenhada (U7-9).
    shape: Keyed<PolyShape, PolyShapeTexts>,
}

impl PolyTexts {
    fn cycle(&mut self, bpm: Bpm, span: &'static str, beats: u8) -> &str {
        self.cycle.get((bpm, span, beats), |&(bpm, span, beats)| {
            let seconds = format!("{:.2}", cycle_seconds(bpm, beats)).replace('.', ",");
            format!("Ciclo {} BPM ({span}) · {seconds} s", bpm.rounded())
        })
    }

    fn shape(&mut self, shape: PolyShape) -> &PolyShapeTexts {
        self.shape.get(shape, |shape| PolyShapeTexts::of(*shape))
    }

    fn grid(&mut self, lcm: u32, fits: bool) -> &str {
        self.grid.get((lcm, fits), |&(lcm, fits)| {
            let divisions = Noun::new("divisão", "divisões").count(lcm);
            if fits {
                format!("Grade comum ({divisions} por ciclo) — onde os pulsos coincidem")
            } else {
                format!(
                    "Grade comum ({divisions} por ciclo — finas demais para desenhar): pulsos de cada camada ao longo do ciclo"
                )
            }
        })
    }
}

#[derive(Default)]
pub struct PolyScreen {
    texts: PolyTexts,
}

impl Screen for PolyScreen {
    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        let texts = &mut self.texts;
        screen_header(
            ui,
            &p,
            "Polirritmia",
            "Duas camadas de pulsos dividindo o mesmo ciclo, cada uma com seu timbre.",
            |_| {},
        );
        ui.add_space(8.0);
        columns(ui, RIGHT_COLUMN, |ui, side| match side {
            Side::Left => rings_card(ui, ctx, &p, texts),
            Side::Right => {
                ratios_card(ui, ctx, &p);
                ui.add_space(8.0);
                let a = LayerCard {
                    names: &LAYER_A,
                    id: "a",
                    color: p.accent_graphic,
                };
                a.show(ui, &p, &mut ctx.draft.poly.a);
                ui.add_space(8.0);
                let b = LayerCard {
                    names: &LAYER_B,
                    id: "b",
                    color: p.normal,
                };
                b.show(ui, &p, &mut ctx.draft.poly.b);
                ui.add_space(8.0);
                cycle_card(ui, ctx, &p);
            }
        });
    }
}

/// Duração em segundos de um ciclo de `beats` tempos a `bpm` (U7-10: a duração do tempo
/// é a do domain).
fn cycle_seconds(bpm: Bpm, beats: u8) -> f64 {
    bpm.beat_seconds() * f64::from(beats)
}

/// A quem o BPM se refere, regra única do título da seção e da linha do ciclo (U8-6): com
/// o ciclo de 1 compasso o BPM conta os pulsos da referência (“BPM (CAMADA B)”, como a
/// Prática grava: pulsos da referência); com o de 1 tempo, o próprio ciclo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BpmSpan {
    /// “camada B”, na linha “Ciclo N BPM (camada B) · s”.
    label: &'static str,
    /// “BPM (CAMADA B)”, o título da seção.
    title: &'static str,
}

impl BpmSpan {
    fn of(shape: PolyShape) -> Self {
        let (label, title) = match (shape.span(), shape.reference()) {
            (PolySpan::Beat, _) => ("ciclo de 1 tempo", "BPM (CICLO DE 1 TEMPO)"),
            (PolySpan::Bar, r @ PolyReference::A) => (layer_name(r), "BPM (CAMADA A)"),
            (PolySpan::Bar, r @ PolyReference::B) => (layer_name(r), "BPM (CAMADA B)"),
        };
        Self { label, title }
    }
}

/// Anéis e a seção de controle lado a lado (ou empilhados), a grade comum embaixo. Os
/// anéis, o ponteiro, a grade e a duração do ciclo são os da forma mostrada: tocando, a que
/// soa (até a virada do ciclo, a de antes); parado, a do rascunho (U7-3).
fn rings_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut PolyTexts) {
    let shape = ctx.shown_poly();
    card(ui, p, None, |ui| {
        let gap = 16.0;
        let rings_w = ui.available_width() - CONTROL_W - gap;
        let size = rings_w.clamp(RINGS_MIN, 380.0);
        if rings_w >= RINGS_MIN {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    vec2(rings_w, size),
                    Layout::top_down(Align::Center),
                    |ui| {
                        rings(ui, ctx, p, texts.shape(shape));
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(CONTROL_W, size),
                    Layout::top_down(Align::Center),
                    |ui| control_section(ui, ctx, p, texts, shape),
                );
            });
        } else {
            rings(ui, ctx, p, texts.shape(shape));
            control_section(ui, ctx, p, texts, shape);
        }
        ui.add_space(4.0);
        let lcm = shape.lcm();
        caption(
            ui,
            p,
            texts.grid(lcm, poly_grid_fits(lcm, ui.available_width())),
        );
        poly_grid(ui, p, texts.shape(shape));
    });
}

fn rings(ui: &mut Ui, ctx: &ScreenContext<'_, '_>, p: &Palette, shape: &PolyShapeTexts) {
    PolyRings {
        texts: shape,
        visual: ctx.view.visual,
        playing: ctx.playing_in(PlaybackMode::Poly),
        now: ctx.now,
        cycle_secs: cycle_seconds(ctx.shown_bpm(), shape.shape().cycle_beats()),
    }
    .show(ui, p);
}

/// BPM que soa (nome do andamento e duração do ciclo da forma `shape`), Play grande e
/// −5/−1/+1/+5.
fn control_section(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut PolyTexts,
    shape: PolyShape,
) {
    let shown = ctx.shown_bpm();
    let span = BpmSpan::of(shape);
    section_title(ui, p, span.title);
    BpmReadout {
        bpm: shown,
        // BPM dos pulsos da referência (ou do ciclo de 1 tempo), não de uma figura.
        unit: None,
        size: vec2(ui.available_width(), 92.0),
        number_font: 60.0,
        caption: texts.marking.get(shown),
        caption_font: bold(11.0),
        caption_color: p.accent_text,
    }
    .show(ui, p);
    let cycle = texts.cycle(shown, span.label, shape.cycle_beats());
    ui.label(RichText::new(cycle).font(font(12.0)).color(p.text2));
    ui.add_space(4.0);
    // O modo do Play e do Espaço desta tela (a poli), vindo do router (U11-7).
    if play_button(ui, p, ctx.play_state(), 72.0).clicked() {
        ctx.actions.push(ctx.play_or_stop());
    }
    ui.add_space(4.0);
    nudge_row(ui, ctx, p);
}

/// Botões de passo da seção de controle (a versão curta quando a coluna é estreita).
const NUDGE_SIZE: Vec2 = vec2(44.0, 34.0);
const NUDGE_GAP: f32 = 6.0;
const NUDGES_FULL: [BpmStep; 4] = [
    BpmStep::new("−5", "−5 BPM", -5, NUDGE_SIZE),
    BpmStep::new("−1", "−1 BPM", -1, NUDGE_SIZE),
    BpmStep::new("+1", "+1 BPM", 1, NUDGE_SIZE),
    BpmStep::new("+5", "+5 BPM", 5, NUDGE_SIZE),
];
const NUDGES_SHORT: [BpmStep; 2] = [NUDGES_FULL[0], NUDGES_FULL[3]];

/// −5 −1 +1 +5 (bloqueados com o treinador tocando).
fn nudge_row(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    let locked = ctx.view.trainer_locked;
    let full = BpmNudges::new(&NUDGES_FULL, locked);
    let nudges = if ui.available_width() >= full.width(NUDGE_GAP) {
        full
    } else {
        BpmNudges::new(&NUDGES_SHORT, locked)
    };
    if let Some(delta) = nudges.show_centered(ui, p, NUDGE_GAP) {
        ctx.actions.push(AppAction::NudgeBpm(delta));
    }
    BpmNudges::lock_hint(ui, p, locked);
}

/// Rótulos das proporções comuns (“3:2”…), montados uma vez só.
static RATIO_LABELS: LazyLock<Vec<String>> = LazyLock::new(|| {
    PolySettings::PRESETS
        .iter()
        .map(|(a, b)| format!("{a}:{b}"))
        .collect()
});

/// Proporções comuns numa grade de 4 colunas de mesma largura (como os compassos comuns
/// do Metrônomo — Q6).
fn ratios_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    card(ui, p, Some("PROPORÇÕES COMUNS"), |ui| {
        let poly = &mut ctx.draft.poly;
        let selected = PolySettings::PRESETS
            .iter()
            .position(|(a, b)| poly.a_pulses() == *a && poly.b_pulses() == *b);
        if let Some(&(a, b)) = ChipGrid::new(RATIO_LABELS.as_slice(), selected)
            .show(ui, p)
            .and_then(|i| PolySettings::PRESETS.get(i))
        {
            poly.a.pulses = Pulses::new(i32::from(a));
            poly.b.pulses = Pulses::new(i32::from(b));
        }
    });
}

/// Card de uma camada: pulsos, timbre, registro e volume.
struct LayerCard<'a> {
    /// Título e nomes falados dos controles (“Camada A”, “Volume da Camada A”…).
    names: &'static LayerNames,
    id: &'a str,
    color: Color32,
}

impl LayerCard<'_> {
    fn show(&self, ui: &mut Ui, p: &Palette, layer: &mut PolyLayer) {
        card(ui, p, None, |ui| {
            self.header(ui, p, layer);
            self.sound_row(ui, p, layer);
            self.pitch_row(ui, p, layer);
            volume_row(ui, p, "Volume", &self.names.volume, &mut layer.volume);
        });
    }

    /// Ponto da cor da camada, título e o stepper dos pulsos.
    fn header(&self, ui: &mut Ui, p: &Palette, layer: &mut PolyLayer) {
        HeaderBar::new(ui, self.id).left_min(120.0).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, self.color);
                    let title = RichText::new(&self.names.title).font(bold(15.0));
                    ui.label(title.color(p.text));
                });
            },
            |ui| {
                let mut n = layer.pulses.get();
                let pulses = &self.names.pulses;
                if Stepper::new(pulses, Pulses::MIN, Pulses::MAX).show(ui, p, &mut n) {
                    layer.pulses = Pulses::new(n);
                }
            },
        );
    }

    /// “Timbre” e a lista, nomeada com a camada (o rótulo visível é igual nos dois cards).
    fn sound_row(&self, ui: &mut Ui, p: &Palette, layer: &mut PolyLayer) {
        ui.horizontal(|ui| {
            caption(ui, p, "Timbre");
            let combo = egui::ComboBox::from_id_salt(("timbre-camada", self.id))
                .selected_text(layer.sound.label())
                .show_ui(ui, |ui| {
                    for s in SoundKind::SYNTHESIZED {
                        ui.selectable_value(&mut layer.sound, s, s.label());
                    }
                });
            hover::name(&combo.response, &self.names.sound);
        });
    }

    /// “Registro” e os chips, cada um com a camada no nome falado.
    fn pitch_row(&self, ui: &mut Ui, p: &Palette, layer: &mut PolyLayer) {
        ui.horizontal_wrapped(|ui| {
            caption(ui, p, "Registro");
            for pitch in Pitch::ALL {
                if Chip::new(pitch.label())
                    .accessible(self.names.pitch(pitch))
                    .selected(layer.pitch == pitch)
                    .show(ui, p)
                    .clicked()
                {
                    layer.pitch = pitch;
                }
            }
        });
    }
}

/// Com o ciclo de 1 tempo a referência não vale: a dica embaixo do card e o porquê dos
/// chips “BPM segue” bloqueados (U9-3).
const BEAT_SPAN_HINT: &str = "Com o ciclo de 1 tempo, as duas camadas dividem o tempo do BPM.";

/// Chips do card “Ciclo”: valor, rótulo visível e nome falado com o grupo (o rótulo curto
/// sozinho não diz a que se refere, U9-3).
const REFERENCE_CHIPS: [(PolyReference, &str, &str); 2] = [
    (PolyReference::B, "Camada B", "BPM segue a camada B"),
    (PolyReference::A, "Camada A", "BPM segue a camada A"),
];
const SPAN_CHIPS: [(PolySpan, &str, &str); 2] = [
    (PolySpan::Bar, "1 compasso", "Ciclo de 1 compasso"),
    (PolySpan::Beat, "1 tempo", "Ciclo de 1 tempo"),
];

fn cycle_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    card(ui, p, Some("CICLO"), |ui| {
        let poly = &mut ctx.draft.poly;
        let beat_span = poly.span == PolySpan::Beat;
        ui.horizontal_wrapped(|ui| {
            caption(ui, p, "BPM segue");
            ui.add_enabled_ui(!beat_span, |ui| {
                for (r, label, name) in REFERENCE_CHIPS {
                    if Chip::new(label)
                        .accessible(name)
                        .disabled_hint(BEAT_SPAN_HINT)
                        .selected(poly.reference == r)
                        .show(ui, p)
                        .clicked()
                    {
                        poly.reference = r;
                    }
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            caption(ui, p, "Ciclo dura");
            for (s, label, name) in SPAN_CHIPS {
                if Chip::new(label)
                    .accessible(name)
                    .selected(poly.span == s)
                    .show(ui, p)
                    .clicked()
                {
                    poly.span = s;
                }
            }
        });
        if beat_span {
            hint(ui, p, BEAT_SPAN_HINT);
        }
    });
}

#[cfg(test)]
mod tests {
    use application::view::VisualState;

    use super::*;
    use crate::testkit::{ScreenHarness, ViewTweak, controller, nodes_where};

    impl crate::testkit::ScreenKind for PolyScreen {
        const ID: Option<crate::router::ScreenId> = Some(crate::router::ScreenId::Poly);
    }

    /// Os chips do card “Ciclo” dizem o grupo no nome falado; com o ciclo de 1 tempo os
    /// de “BPM segue” ficam bloqueados e dizem por quê (U9-3).
    #[test]
    fn cycle_chips_say_their_group_and_why_they_are_locked() {
        let mut h = ScreenHarness::new(controller(), PolyScreen::default(), 1000.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for (_, _, name) in REFERENCE_CHIPS {
            assert_eq!(
                crate::testkit::is_disabled(&out, name),
                Some(false),
                "{name}"
            );
            assert_eq!(crate::testkit::description_of(&out, name), None, "{name}");
        }
        for (_, _, name) in SPAN_CHIPS {
            assert_eq!(
                crate::testkit::is_disabled(&out, name),
                Some(false),
                "{name}"
            );
        }
        let beat = crate::testkit::nodes_labeled(&out, "Ciclo de 1 tempo")[0];
        let actions = h.click(beat);
        h.dispatch(actions);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            crate::testkit::is_selected(&out, "Ciclo de 1 tempo"),
            Some(true)
        );
        for (_, _, name) in REFERENCE_CHIPS {
            assert_eq!(
                crate::testkit::is_disabled(&out, name),
                Some(true),
                "{name}"
            );
            assert_eq!(
                crate::testkit::description_of(&out, name).as_deref(),
                Some(BEAT_SPAN_HINT),
                "{name}"
            );
        }
    }

    /// Tocando com o treinador, o ciclo e o BPM vêm do que soa, não do rascunho (U2-7).
    #[test]
    fn control_section_shows_the_sounding_bpm() {
        let mut h = ScreenHarness::new(controller(), PolyScreen::default(), 1000.0, 900.0);
        let tweak = ViewTweak {
            playing: Some(true),
            visual: Some(VisualState {
                bpm: 137.0,
                sounded: true,
                ..VisualState::default()
            }),
            ..ViewTweak::default()
        };
        h.frame_with(&tweak);
        let out = h.frame_with(&tweak).1;
        let readout = nodes_where(&out, |l| l.starts_with("137 BPM"));
        assert_eq!(readout.len(), 1, "o BPM grande é o que soa");
        let cycle = nodes_where(&out, |l| l.starts_with("Ciclo 137 BPM"));
        assert_eq!(cycle.len(), 1, "e o ciclo também");
        let stopped = h.frame_with(&ViewTweak::default()).1;
        let preset = h.ctl.view(std::time::Instant::now()).preset.bpm.rounded();
        assert_eq!(
            nodes_where(&stopped, |l| l.starts_with(&format!("Ciclo {preset} BPM"))).len(),
            1,
            "parado, o do preset"
        );
    }

    /// Tocando `shape` (BPM 120) com o pulso `a` da camada A e o `b` da B acesos.
    fn poly_sounding(shape: PolyShape, a: u8, b: u8) -> ViewTweak {
        let flash = |index| application::view::Flash {
            index,
            sub: 0,
            at: std::time::Instant::now(),
            level: domain::AccentLevel::Normal,
            muted: false,
        };
        ViewTweak {
            playing: Some(true),
            visual: Some(VisualState {
                pulse_a: Some(flash(a)),
                pulse_b: Some(flash(b)),
                bar_start: Some(std::time::Instant::now()),
                bpm: 120.0,
                sounded: true,
                poly: shape,
                ..VisualState::default()
            }),
            ..ViewTweak::default()
        }
    }

    /// Pulsos pintados no anel da cor `color`, dentro da área dos anéis: (todos, acesos).
    fn ring_pulses(out: &egui::FullOutput, color: Color32) -> (usize, usize) {
        let area = nodes_where(out, |l| l.starts_with("Anéis da polirritmia"))[0];
        let circles: Vec<_> = crate::testkit::circle_shapes(out)
            .into_iter()
            .filter(|c| area.contains(c.center))
            .collect();
        let lit = circles
            .iter()
            .filter(|c| c.fill == color && c.radius >= 14.0)
            .count();
        let off = circles
            .iter()
            .filter(|c| c.stroke.color == color && (c.radius - 10.0).abs() < 0.01)
            .count();
        (lit + off, lit)
    }

    /// Com a troca de 3:2 para 4:3 pendente, os anéis, a grade e o ciclo são os da 3:2 que
    /// soa (U7-3): 3 pulsos no anel A com o 3º aceso, nenhum pulso fora da faixa aceso no
    /// anel B (o índice 2 não existe em 2 pulsos); parado, os do rascunho.
    #[test]
    fn rings_and_grid_follow_the_sounding_shape() {
        let ctl = crate::testkit::controller_in(PlaybackMode::Poly, |p| {
            p.poly.a.pulses = Pulses::new(4);
            p.poly.b.pulses = Pulses::new(3);
            p.poly.span = PolySpan::Beat;
        });
        let mut h = ScreenHarness::new(ctl, PolyScreen::default(), 1000.0, 900.0);
        let sounding = PolyShape::default();
        h.frame_with(&poly_sounding(sounding, 2, 2));
        let out = h.frame_with(&poly_sounding(sounding, 2, 2)).1;
        let p = Palette::DARK;
        assert_eq!(
            nodes_where(&out, |l| l
                == "Anéis da polirritmia 3:2: camada A com 3 pulsos, camada B com 2")
            .len(),
            1
        );
        assert_eq!(ring_pulses(&out, p.accent_graphic), (3, 1), "anel A da 3:2");
        assert_eq!(
            ring_pulses(&out, p.normal).1,
            0,
            "índice 2 fora dos 2 pulsos de B"
        );
        assert_eq!(
            nodes_where(&out, |l| l == "Camada A: 3 pulsos em 6 divisões do ciclo").len(),
            1
        );
        assert_eq!(
            nodes_where(&out, |l| l
                .starts_with("Grade comum (6 divisões por ciclo)"))
            .len(),
            1
        );
        assert_eq!(
            nodes_where(&out, |l| l == "Ciclo 120 BPM (camada B) · 1,00 s").len(),
            1,
            "ciclo de compasso da 3:2, não o de 1 tempo do rascunho"
        );
        let stopped = ViewTweak {
            playing: Some(false),
            ..ViewTweak::default()
        };
        let stopped = h.frame_with(&stopped).1;
        assert_eq!(
            nodes_where(&stopped, |l| l.starts_with("Anéis da polirritmia 4:3:")).len(),
            1,
            "parado, o rascunho"
        );
        assert_eq!(ring_pulses(&stopped, p.accent_graphic), (4, 0));
    }

    /// O ciclo e a legenda da grade só são refeitos quando a chave muda (U6-5).
    #[test]
    fn cycle_and_grid_texts_are_rebuilt_only_on_change() {
        let mut texts = PolyTexts::default();
        let cycle = texts.cycle(Bpm::new(120.0), "camada B", 2).as_ptr();
        assert_eq!(texts.cycle(Bpm::new(120.0), "camada B", 2).as_ptr(), cycle);
        assert_eq!(
            texts.cycle(Bpm::new(120.0), "camada B", 2),
            "Ciclo 120 BPM (camada B) · 1,00 s"
        );
        assert_eq!(
            texts.cycle(Bpm::new(90.0), "ciclo de 1 tempo", 1),
            "Ciclo 90 BPM (ciclo de 1 tempo) · 0,67 s"
        );
        let grid = texts.grid(6, true).as_ptr();
        assert_eq!(texts.grid(6, true).as_ptr(), grid);
        assert!(texts.grid(6, false).contains("finas demais"));
        assert!(
            texts
                .grid(1, true)
                .starts_with("Grade comum (1 divisão por ciclo)")
        );
        let shape = texts.shape(PolyShape::default()).ratio().as_ptr();
        assert_eq!(
            texts.shape(PolyShape::default()).ratio().as_ptr(),
            shape,
            "mesma forma: mesma proporção"
        );
        texts.shape(PolyShape::default());
        assert_eq!(texts.shape.builds(), 1, "montada uma vez");
    }

    /// O título da seção diz a quem o BPM se refere, pela mesma regra da linha do ciclo
    /// (U8-6): com o ciclo de 1 compasso, os pulsos da referência; com o de 1 tempo, o ciclo.
    #[test]
    fn bpm_title_names_what_the_bpm_counts() {
        let shape = |r, span| PolyShape::new(3, 2, r, span);
        for (shape, label, title) in [
            (
                shape(PolyReference::B, PolySpan::Bar),
                "camada B",
                "BPM (CAMADA B)",
            ),
            (
                shape(PolyReference::A, PolySpan::Bar),
                "camada A",
                "BPM (CAMADA A)",
            ),
            (
                shape(PolyReference::A, PolySpan::Beat),
                "ciclo de 1 tempo",
                "BPM (CICLO DE 1 TEMPO)",
            ),
        ] {
            assert_eq!(BpmSpan::of(shape), BpmSpan { label, title });
        }
        let ctl = crate::testkit::controller_editing(|p| p.poly.span = PolySpan::Beat);
        let mut h = ScreenHarness::new(ctl, PolyScreen::default(), 1000.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            nodes_where(&out, |l| l == "BPM (CICLO DE 1 TEMPO)").len(),
            1
        );
        assert!(nodes_where(&out, |l| l == "BPM DO CICLO").is_empty());
    }

    /// Os controles das duas camadas têm o mesmo rótulo visível; o nome falado diz a
    /// camada: timbre (U8-1), volume e registro (U8-2).
    #[test]
    fn layer_controls_name_their_layer() {
        let mut h = ScreenHarness::new(controller(), PolyScreen::default(), 1000.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let mut combos = crate::testkit::combo_names(&out);
        combos.sort();
        assert_eq!(combos, ["Timbre da Camada A", "Timbre da Camada B"]);
        for layer in ["A", "B"] {
            let volume = format!("Volume da Camada {layer}");
            assert!(
                crate::testkit::numeric_value(&out, &volume).is_some(),
                "{volume}"
            );
            for pitch in ["agudo", "médio", "grave"] {
                let name = format!("Registro {pitch} da Camada {layer}");
                assert_eq!(nodes_where(&out, |l| l == name).len(), 1, "{name}");
            }
        }
        assert!(crate::testkit::numeric_value(&out, "Volume").is_none());
        assert!(nodes_where(&out, |l| l == "Agudo").is_empty());
    }

    #[test]
    fn play_and_nudges_sit_beside_the_rings_not_in_the_header() {
        let mut h = ScreenHarness::new(controller(), PolyScreen::default(), 1000.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let title = nodes_where(&out, |l| l == "Polirritmia")[0];
        let play = nodes_where(&out, |l| l == "Iniciar metrônomo (Espaço)")[0];
        let rings = nodes_where(&out, |l| l.starts_with("Anéis da polirritmia"))[0];
        assert!(play.top() > title.bottom() + 20.0, "fora do cabeçalho");
        assert!(play.left() > rings.left() + 100.0, "ao lado dos anéis");
        for label in ["−5", "+5"] {
            assert_eq!(nodes_where(&out, |l| l == label).len(), 1, "{label}");
        }
    }
}
