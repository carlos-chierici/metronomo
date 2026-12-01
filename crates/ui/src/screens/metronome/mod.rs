//! Tela 1 — Metrônomo: o cabeçalho ([`header`]), os tempos e o andamento na coluna da
//! esquerda (aqui) e, na da direita, os cards Compasso ([`meter_card`]), Subdivisão
//! ([`subdivision_card`]) e Som e mixagem ([`sound_card`]).
//!
//! Nenhum texto composto é montado a cada quadro sem mudança (U5-4, U6-5, U7-9): cada
//! texto que muda fica num [`Keyed`] da parte que o desenha, também os nomes da escala de
//! andamentos; as exceções (números simples do painter, nomes do `widget_info`) estão em
//! [`crate::widgets::cache`].

mod header;
mod meter_card;
mod sound_card;
mod subdivision_card;

use application::AppAction;
use domain::{BeatUnit, Bpm, IndicatorStyle, Meter, PlaybackMode};
use egui::{Align, Layout, RichText, Ui, Vec2, vec2};

use crate::context::ScreenContext;
use crate::screens::Screen;
use crate::screens::save_dialog::SavePresetDialog;
use crate::theme::{Palette, bold, font};
use crate::widgets::beat::{BeatCircle, BeatGrid, Pendulum, accent_legend};
use crate::widgets::tempo_scale::TempoScale;
use crate::widgets::{
    BpmNudges, BpmReadout, BpmStep, HeaderBar, Keyed, MarkingCaption, Noun, Side, Slider,
    TileButton, card, columns, hint_reserved, play_button, section_title,
};

use header::HeaderTexts;
use meter_card::MeterTexts;
use subdivision_card::SubdivisionTexts;

/// Largura da coluna da direita (compasso, subdivisão, som).
const RIGHT_COLUMN: f32 = 380.0;
/// Coluna dos rótulos das linhas de formulário da coluna da direita.
const CAPTION_W: f32 = 56.0;
/// Botões de BPM: os de passo 5 um pouco maiores que os de passo 1 (Q1).
const BPM_BUTTON_BIG: Vec2 = vec2(52.0, 52.0);
const BPM_BUTTON_SMALL: Vec2 = vec2(44.0, 44.0);
/// −5 −1 à esquerda do número, +1 +5 à direita.
const BPM_LEFT: [BpmStep; 2] = [
    BpmStep::new("−5", "−5 BPM", -5, BPM_BUTTON_BIG),
    BpmStep::new("−1", "−1 BPM", -1, BPM_BUTTON_SMALL),
];
const BPM_RIGHT: [BpmStep; 2] = [
    BpmStep::new("+1", "+1 BPM", 1, BPM_BUTTON_SMALL),
    BpmStep::new("+5", "+5 BPM", 5, BPM_BUTTON_BIG),
];
/// Altura da leitura grande do BPM (a linha inteira tem essa altura).
const BPM_READOUT_H: f32 = 112.0;
/// Espaço entre os cards da coluna da direita (a coluna mais alta da tela).
const RIGHT_GAP: f32 = 6.0;

const TAP_W: f32 = 140.0;
const PLAY_W: f32 = 80.0;
const COUNT_W: f32 = 170.0;
const TRANSPORT_GAP: f32 = 16.0;

/// Textos da coluna da esquerda, montados só quando a chave muda.
#[derive(Default)]
struct TempoTexts {
    /// “♩. = 60”, pela unidade e pelo número mostrado; “BPM” sem unidade (a poli tocando,
    /// U11-2).
    bpm_caption: Keyed<(Option<BeatUnit>, u16), String>,
    /// Nome do andamento acima do número.
    marking: MarkingCaption,
    /// Subtítulo do TAP, pelo número de toques.
    tap: Keyed<usize, String>,
    /// Subtítulo da contagem inicial, pelos compassos (`None`: desligada).
    count_in: Keyed<Option<i32>, String>,
    /// Nomes da escala de andamentos sob o slider, pela largura (U7-9).
    scale: TempoScale,
}

impl TempoTexts {
    fn bpm_caption(&mut self, unit: Option<BeatUnit>, bpm: Bpm) -> &str {
        self.bpm_caption
            .get((unit, bpm.rounded()), |(unit, n)| match unit {
                Some(unit) => format!("{} = {n}", unit.symbol()),
                None => "BPM".to_owned(),
            })
    }

    fn tap(&mut self, taps: usize) -> &str {
        self.tap.get(taps, |&taps| {
            if taps > 1 {
                format!("média de {taps} toques")
            } else {
                "ou tecla T".to_owned()
            }
        })
    }

    fn count_in(&mut self, bars: Option<i32>) -> &str {
        self.count_in.get(bars, |bars| match bars {
            Some(n) => format!("{} · ligada", Noun::BAR.count(*n)),
            None => "desligada".to_owned(),
        })
    }
}

#[derive(Default)]
pub struct MetronomeScreen {
    save: SavePresetDialog,
    header: HeaderTexts,
    /// Textos da fórmula do rascunho (título dos tempos e card Compasso).
    meter: Keyed<Meter, MeterTexts>,
    tempo: TempoTexts,
    subdivision: SubdivisionTexts,
}

impl Screen for MetronomeScreen {
    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        let Self {
            save,
            header,
            meter,
            tempo,
            subdivision,
        } = self;
        header::show(ui, ctx, &p, header, save);
        ui.add_space(8.0);
        columns(ui, RIGHT_COLUMN, |ui, side| match side {
            Side::Left => {
                beats_card(ui, ctx, &p, meter);
                ui.add_space(8.0);
                tempo_card(ui, ctx, &p, tempo);
            }
            Side::Right => {
                // Coluna mais densa: espaçamento menor entre as linhas (cabe sem rolar).
                ui.spacing_mut().item_spacing.y = 6.0;
                meter_card::show(ui, ctx, &p, meter);
                ui.add_space(RIGHT_GAP);
                subdivision_card::show(ui, ctx, &p, subdivision);
                ui.add_space(RIGHT_GAP);
                sound_card::show(ui, ctx, &p);
            }
        });
        let egui_ctx = ui.ctx().clone();
        save.show(&egui_ctx, ctx);
    }
}

fn beats_card(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    meter: &mut Keyed<Meter, MeterTexts>,
) {
    let view = ctx.view;
    let playing = ctx.playing_in(PlaybackMode::Meter);
    card(ui, p, None, |ui| {
        let texts = meter.get(ctx.draft.measure().meter(), |m| MeterTexts::of(*m));
        beats_title(ui, ctx, p, &texts.title);
        ui.add_space(8.0);
        indicator(ui, ctx, p, playing);
        let grid = BeatGrid {
            levels: ctx.draft.measure().accents().levels(),
            sub_count: ctx.draft.sub().count(),
            mask: ctx.draft.mask(),
            visual: view.visual,
            playing,
            now: ctx.now,
            bar_height: if view.settings.indicator == IndicatorStyle::Blocks {
                132.0
            } else {
                64.0
            },
            interactive: true,
        };
        if let Some(i) = grid.show(ui, p) {
            ctx.draft.cycle_accent(i);
        }
        ui.add_space(4.0);
        accent_legend(ui, p);
    });
}

fn beats_title(ui: &mut Ui, ctx: &ScreenContext<'_, '_>, p: &Palette, title: &str) {
    const HELP: &str = "Clique num tempo: Acento → Normal → Fraco → Mudo";
    // Só a contagem do Compasso: a da polirritmia não é destes tempos (U7-4).
    let text = if ctx.playing_in(PlaybackMode::Meter) && ctx.view.visual.count_in {
        "Contagem…"
    } else {
        HELP
    };
    HeaderBar::new(ui, "tempos").left_min(220.0).show(
        ui,
        |ui| {
            section_title(ui, p, title);
        },
        |ui| hint_reserved(ui, p, text, HELP),
    );
}

/// Pêndulo ou círculo acima dos blocos (os blocos sempre aparecem). Tocando, o círculo
/// tem os tempos do tick que soa (até a virada de uma troca de compasso, os de antes).
fn indicator(ui: &mut Ui, ctx: &ScreenContext<'_, '_>, p: &Palette, playing: bool) {
    let view = ctx.view;
    match view.settings.indicator {
        IndicatorStyle::Blocks => {}
        IndicatorStyle::Pendulum => Pendulum {
            visual: view.visual,
            playing,
            now: ctx.now,
            lead_in_beats: view.lead_in_beats(),
        }
        .show(ui, p),
        IndicatorStyle::Circle => BeatCircle {
            beats: ctx
                .sounding_meter()
                .unwrap_or_else(|| ctx.draft.measure().meter())
                .beats(),
            visual: view.visual,
            playing,
            now: ctx.now,
        }
        .show(ui, p),
    }
}

fn tempo_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut TempoTexts) {
    card(ui, p, None, |ui| {
        ui.vertical_centered(|ui| {
            let shown = ctx.shown_bpm();
            ui.label(
                RichText::new(texts.marking.get(shown))
                    .font(bold(13.0))
                    .color(p.accent_text)
                    .extra_letter_spacing(2.0),
            );
            bpm_row(ui, ctx, p, shown, texts);
            bpm_slider(ui, ctx, p, &mut texts.scale);
            ui.add_space(4.0);
            transport_row(ui, ctx, p, texts);
        });
    });
}

/// −5 −1 [BPM] +1 +5 (o número encolhe em cards estreitos). A linha tem a altura da
/// leitura desde o início, então os quatro botões ficam centralizados com o número.
fn bpm_row(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    shown: Bpm,
    texts: &mut TempoTexts,
) {
    let locked = ctx.view.trainer_locked;
    let (left, right) = (
        BpmNudges::new(&BPM_LEFT, locked),
        BpmNudges::new(&BPM_RIGHT, locked),
    );
    let spacing = ui.spacing().item_spacing.x;
    let buttons = left.buttons_width() + right.buttons_width();
    let number_w = (ui.available_width() - buttons - 6.0 * spacing).clamp(130.0, 240.0);
    // A unidade que o BPM mostrado conta (regra única, `ScreenContext::shown_unit`):
    // “♪ = 180” ou, no pontuado, “♩. = 60” (tocando, a do tick que soa, X5-3); com a poli
    // tocando, sem unidade (pulsos da referência, U11-2).
    let unit = ctx.shown_unit();
    let caption = texts.bpm_caption(unit, shown);
    let row = vec2(ui.available_width(), BPM_READOUT_H);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        let total = buttons + number_w + 4.0 * spacing;
        ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
        let mut nudge = left.show(ui, p);
        BpmReadout {
            bpm: shown,
            unit,
            size: vec2(number_w, BPM_READOUT_H),
            number_font: 100.0 * number_w / 240.0,
            caption,
            caption_font: font(13.0),
            caption_color: p.text2,
        }
        .show(ui, p);
        nudge = right.show(ui, p).or(nudge);
        if let Some(delta) = nudge {
            ctx.actions.push(AppAction::NudgeBpm(delta));
        }
    });
}

/// Slider de 20–400 com os nomes de andamento nas faixas reais. Com o treinador tocando, o
/// slider fica bloqueado e a dica do bloqueio ocupa a linha da escala (que só guia o
/// arrasto): a coluna não cresce e a tela mantém a folga de uma linha também com o círculo
/// (U8-7, §4.11). Bloqueado, o slider mostra o BPM que soa (o do treinador, como a leitura
/// grande), não o inicial do rascunho (U9-7).
fn bpm_slider(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, scale: &mut TempoScale) {
    let locked = ctx.view.trainer_locked;
    let shown = if locked {
        ctx.shown_bpm()
    } else {
        ctx.draft.bpm
    };
    #[allow(clippy::cast_possible_truncation)]
    let mut value = shown.value() as f32;
    let width = ui.available_width().min(600.0);
    #[allow(clippy::cast_possible_truncation)]
    let range = Bpm::MIN as f32..=Bpm::MAX as f32;
    if Slider::new("Andamento", range)
        .width(width)
        .color(p.accent_graphic)
        .enabled(!locked)
        .show(ui, p, &mut value)
        .changed()
    {
        ctx.draft.bpm = Bpm::new(f64::from(value));
    }
    if locked {
        let row = vec2(width, TempoScale::HEIGHT);
        ui.allocate_ui_with_layout(row, Layout::top_down(Align::Center), |ui| {
            ui.set_min_size(row);
            BpmNudges::lock_hint(ui, p, true);
        });
    } else {
        scale.show(ui, p, width);
    }
}

/// TAP · iniciar/parar · contagem inicial, centralizados.
fn transport_row(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut TempoTexts,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = TRANSPORT_GAP;
        let total = TAP_W + PLAY_W + COUNT_W + 2.0 * TRANSPORT_GAP;
        ui.add_space(((ui.available_width() - total) / 2.0 - TRANSPORT_GAP).max(0.0));
        tap_tile(ui, ctx, p, texts);
        meter_play_button(ui, ctx, p);
        count_in_tile(ui, ctx, p, texts);
    });
}

fn tap_tile(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut TempoTexts) {
    let view = ctx.view;
    if TileButton::new("TAP", texts.tap(view.tap_count), TAP_W)
        .enabled(!view.trainer_locked)
        .disabled_hint(BpmNudges::LOCKED_HINT)
        .title_color(p.normal)
        .show(ui, p)
        .clicked()
    {
        ctx.actions.push(AppAction::Tap);
    }
}

fn meter_play_button(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    // O modo do Play e do Espaço desta tela (o Compasso), vindo do router (U11-7).
    if play_button(ui, p, ctx.play_state(), PLAY_W).clicked() {
        ctx.actions.push(ctx.play_or_stop());
    }
}

fn count_in_tile(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut TempoTexts,
) {
    let bars = ctx
        .draft
        .count_in
        .then(|| ctx.view.settings.behavior.count_in_bars.get());
    // Nome fixo e o estado no AccessKit; o subtítulo vira a descrição (U9-4).
    if TileButton::new("Contagem inicial", texts.count_in(bars), COUNT_W)
        .toggled(ctx.draft.count_in)
        .show(ui, p)
        .clicked()
    {
        ctx.draft.count_in = !ctx.draft.count_in;
    }
}

/// Montagens comuns dos testes da tela.
#[cfg(test)]
mod fixtures {
    use application::view::{Flash, VisualState};
    use domain::{AccentLevel, Bpm, Meter, TimeSignature};

    use super::MetronomeScreen;
    use crate::testkit::{ScreenHarness, ViewTweak};

    pub fn harness(ctl: application::AppController) -> ScreenHarness<MetronomeScreen> {
        let mut h = ScreenHarness::new(ctl, MetronomeScreen::default(), 1024.0, 900.0);
        h.frame();
        h.frame();
        h
    }

    pub fn dotted_six_eight(p: &mut domain::Preset) {
        p.choose_signature(TimeSignature::new(6, 8));
        p.bpm = Bpm::new(60.0);
    }

    /// Tocando com `meter` no tick (tempo `index`, compasso `bar`, BPM `bpm` do motor).
    pub fn sounding_at(meter: Meter, bpm: f32, index: u8, bar: u32) -> ViewTweak {
        let beat = Flash {
            index,
            sub: 0,
            at: std::time::Instant::now(),
            level: AccentLevel::Normal,
            muted: false,
        };
        ViewTweak {
            playing: Some(true),
            visual: Some(VisualState {
                beat: Some(beat),
                bar,
                bpm,
                beats_in_bar: meter.beats(),
                meter,
                sounded: true,
                ..VisualState::default()
            }),
            ..ViewTweak::default()
        }
    }

    /// Tocando com `meter` no tick (tempo `index`, BPM `bpm` do motor).
    pub fn sounding(meter: Meter, bpm: f32, index: u8) -> ViewTweak {
        sounding_at(meter, bpm, index, 0)
    }

    /// Tocando em 4/4 no compasso `bar` (contado a partir de 0).
    pub fn playing_at(bar: u32) -> ViewTweak {
        sounding_at(Meter::default(), 120.0, 0, bar)
    }
}

#[cfg(test)]
mod tests {
    use application::view::Flash;
    use domain::{AccentLevel, Pulse, TimeSignature};

    use super::fixtures::{dotted_six_eight, harness, sounding};
    use super::*;
    use crate::testkit::{ViewTweak, controller, controller_editing, nodes_labeled, nodes_where};

    impl crate::testkit::ScreenKind for MetronomeScreen {
        const ID: Option<crate::router::ScreenId> = Some(crate::router::ScreenId::Metronome);
    }

    /// −5 e −1 na mesma altura de +1 e +5, centralizados com o número; os de passo 5 um
    /// pouco maiores (Q1).
    #[test]
    fn bpm_buttons_share_the_number_center() {
        let mut h = harness(controller());
        let out = h.frame_with(&ViewTweak::default()).1;
        let button = |l: &str| nodes_labeled(&out, l)[0];
        let readout = nodes_where(&out, |l| l.contains(" BPM de "))
            .into_iter()
            .find(|r| r.height() > 100.0)
            .expect("leitura grande");
        let all = ["−5", "−1", "+1", "+5"].map(button);
        for b in &all {
            assert!(
                (b.center().y - readout.center().y).abs() < 0.5,
                "centralizados com o número: {all:?} / {readout:?}"
            );
        }
        assert!(all[0].width() > all[1].width() + 4.0, "−5 maior que −1");
        assert!((all[0].width() - all[3].width()).abs() < 0.5, "−5 = +5");
        assert!((all[1].width() - all[2].width()).abs() < 0.5, "−1 = +1");
    }

    /// Com o treinador tocando, o TAP fica desabilitado e diz por quê (U8-4).
    #[test]
    fn locked_tap_says_why() {
        let mut h = harness(controller());
        let tap = "TAP — ou tecla T";
        let locked = ViewTweak {
            playing: Some(true),
            trainer_locked: Some(true),
            ..ViewTweak::default()
        };
        let out = h.frame_with(&locked).1;
        assert_eq!(crate::testkit::is_disabled(&out, tap), Some(true));
        assert_eq!(
            crate::testkit::description_of(&out, tap).as_deref(),
            Some(BpmNudges::LOCKED_HINT)
        );
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(crate::testkit::is_disabled(&out, tap), Some(false));
        assert_eq!(crate::testkit::description_of(&out, tap), None);
    }

    /// O Play só promete o Espaço quando o Espaço faz o mesmo: com a polirritmia tocando,
    /// o botão da tela Metrônomo troca de modo (e diz isso), e o Espaço só pararia (U10-2).
    #[test]
    fn play_button_promises_space_only_when_it_does_the_same() {
        let mut h = harness(crate::testkit::controller_in(PlaybackMode::Poly, |_| {}));
        let playing = ViewTweak {
            playing: Some(true),
            ..ViewTweak::default()
        };
        h.frame_with(&playing);
        let out = h.frame_with(&playing).1;
        let switch = crate::testkit::buttons_labeled(&out, "Tocar no modo Compasso");
        assert_eq!(switch.len(), 1, "o nome diz a troca de modo");
        assert!(
            nodes_where(&out, |l| l.contains("(Espaço)")).is_empty(),
            "sem prometer o Espaço"
        );
        assert!(
            crate::testkit::description_of(&out, "Tocar no modo Compasso")
                .is_some_and(|d| d.contains("o Espaço só para")),
            "a dica explica"
        );
        h.ui.click_events(switch[0].center(), true);
        h.frame_with(&playing);
        h.ui.click_events(switch[0].center(), false);
        let actions = h.frame_with(&playing).0;
        assert!(
            actions.contains(&AppAction::Play(PlaybackMode::Meter)),
            "{actions:?}"
        );
        // Parado, e tocando no modo da tela, o nome promete o Espaço.
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            crate::testkit::buttons_labeled(&out, "Iniciar metrônomo (Espaço)").len(),
            1
        );
        let mut h = harness(controller());
        let out = h.frame_with(&playing).1;
        assert_eq!(
            crate::testkit::buttons_labeled(&out, "Parar metrônomo (Espaço)").len(),
            1
        );
    }

    /// Com o treinador tocando, o slider bloqueado mostra o BPM que soa, não o inicial
    /// do rascunho (U9-7).
    #[test]
    fn locked_slider_shows_the_sounding_bpm() {
        let mut h = harness(controller());
        let draft = h.ctl.view(std::time::Instant::now()).preset.bpm.value();
        let sounding = draft + 37.0;
        #[allow(clippy::cast_possible_truncation)]
        let locked = ViewTweak {
            playing: Some(true),
            trainer_locked: Some(true),
            visual: Some(application::view::VisualState {
                bpm: sounding as f32,
                sounded: true,
                ..application::view::VisualState::default()
            }),
            ..ViewTweak::default()
        };
        let out = h.frame_with(&locked).1;
        assert_eq!(
            crate::testkit::numeric_value(&out, "Andamento"),
            Some(sounding)
        );
        assert_eq!(crate::testkit::is_disabled(&out, "Andamento"), Some(true));
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            crate::testkit::numeric_value(&out, "Andamento"),
            Some(draft)
        );
    }

    /// A contagem inicial é um botão alternável de nome fixo; o subtítulo é a descrição
    /// e o clique troca só o estado (U9-4).
    #[test]
    fn count_in_tile_is_a_toggle_with_a_fixed_name() {
        let mut h = harness(controller());
        let out = h.frame_with(&ViewTweak::default()).1;
        let tile = crate::testkit::buttons_labeled(&out, "Contagem inicial");
        assert_eq!(tile.len(), 1);
        assert_eq!(
            crate::testkit::is_selected(&out, "Contagem inicial"),
            Some(false)
        );
        assert_eq!(
            crate::testkit::description_of(&out, "Contagem inicial").as_deref(),
            Some("desligada")
        );
        let actions = h.click(tile[0]);
        h.dispatch(actions);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            crate::testkit::is_selected(&out, "Contagem inicial"),
            Some(true)
        );
        assert!(
            crate::testkit::description_of(&out, "Contagem inicial")
                .is_some_and(|d| d.ends_with("· ligada"))
        );
    }

    /// Os textos da coluna da esquerda só são refeitos quando a chave muda (U5-4, U6-5).
    #[test]
    fn tempo_texts_are_rebuilt_only_on_change() {
        let mut texts = TempoTexts::default();
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted).unit();
        let text = texts.bpm_caption(Some(dotted), Bpm::new(60.0)).as_ptr();
        assert_eq!(
            texts.bpm_caption(Some(dotted), Bpm::new(60.2)).as_ptr(),
            text,
            "mesmo número"
        );
        assert_eq!(texts.bpm_caption(Some(dotted), Bpm::new(61.0)), "♩. = 61");
        assert_eq!(
            texts.bpm_caption(Some(Meter::default().unit()), Bpm::new(61.0)),
            "♩ = 61"
        );
        let tap = texts.tap(3).as_ptr();
        assert_eq!(texts.tap(3).as_ptr(), tap, "mesmos toques");
        assert_eq!(texts.tap(3), "média de 3 toques");
        assert_eq!(texts.tap(1), "ou tecla T");
        let count = texts.count_in(Some(2)).as_ptr();
        assert_eq!(texts.count_in(Some(2)).as_ptr(), count, "mesma contagem");
        assert_eq!(texts.count_in(Some(2)), "2 compassos · ligada");
        assert_eq!(texts.count_in(Some(1)), "1 compasso · ligada");
        assert_eq!(texts.count_in(None), "desligada");
    }

    /// Anéis de realce do tempo atual pintados (contorno de fora, na cor do acento, em
    /// volta de um bloco alto).
    fn current_rings(out: &egui::FullOutput) -> usize {
        crate::testkit::rect_shapes(out)
            .iter()
            .filter(|r| {
                r.stroke.color == Palette::DARK.accent_graphic
                    && r.stroke_kind == egui::StrokeKind::Outside
                    && r.rect.height() > 50.0
            })
            .count()
    }

    /// Tocando, a legenda do BPM, os tempos do círculo e o realce dos blocos seguem o tick
    /// que soa, não o rascunho, até a virada do compasso (X5-3).
    #[test]
    fn playing_screen_follows_the_sounding_meter() {
        let mut ctl = controller_editing(dotted_six_eight);
        let now = std::time::Instant::now();
        let mut settings = ctl.view(now).settings.clone();
        settings.indicator = IndicatorStyle::Circle;
        ctl.dispatch(AppAction::EditSettings(Box::new(settings)), now);
        let mut h = harness(ctl);
        // Troca de pulso pendente: o motor ainda toca 6/8 ♪ = 180; o BPM mostrado é o do
        // rascunho (♩. = 60), com a unidade dele; o círculo tem os 6 tempos que soam e os
        // 2 blocos do rascunho ficam sem realce.
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let out = h.frame_with(&sounding(figure, 180.0, 4)).1;
        let shapes = crate::testkit::text_shapes(&out);
        assert!(shapes.iter().any(|t| t == "♩. = 60"), "{shapes:?}");
        assert_eq!(nodes_labeled(&out, "Círculo: tempo 5 de 6").len(), 1);
        assert_eq!(
            current_rings(&out),
            0,
            "6 tempos soando, 2 blocos: sem realce"
        );
        // Sem conversão (4/4 ♩ = 120 soando, rascunho 6/8 ♩.): o BPM que soa, com a unidade
        // do tick.
        let out = h.frame_with(&sounding(Meter::default(), 120.0, 1)).1;
        let shapes = crate::testkit::text_shapes(&out);
        assert!(shapes.iter().any(|t| t == "♩ = 120"), "{shapes:?}");
        assert_eq!(
            nodes_labeled(&out, "120 BPM de semínima, Allegro").len(),
            1,
            "leitura com a unidade do tick"
        );
        assert_eq!(nodes_labeled(&out, "Círculo: tempo 2 de 4").len(), 1);
        assert_eq!(
            current_rings(&out),
            0,
            "4 tempos soando, 2 blocos: sem realce"
        );
        // Virado o compasso, o tick tem a fórmula do rascunho: realce de volta.
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let out = h.frame_with(&sounding(dotted, 60.0, 1)).1;
        assert_eq!(nodes_labeled(&out, "Círculo: tempo 2 de 2").len(), 1);
        assert!(current_rings(&out) > 0, "mesma fórmula: realce");
    }

    /// “Contagem…” no card dos tempos só com o Compasso na contagem: a da polirritmia
    /// não é destes tempos (U7-4).
    #[test]
    fn count_in_hint_only_for_the_meter_mode() {
        let counting = |mode| {
            let mut h = harness(crate::testkit::controller_in(mode, |_| {}));
            let mut tweak = sounding(Meter::default(), 120.0, 0);
            if let Some(visual) = tweak.visual.as_mut() {
                visual.count_in = true;
            }
            h.frame_with(&tweak);
            let out = h.frame_with(&tweak).1;
            nodes_labeled(&out, "Contagem…").len()
        };
        assert_eq!(counting(PlaybackMode::Meter), 1, "contagem do Compasso");
        assert_eq!(counting(PlaybackMode::Poly), 0, "contagem da poli");
    }

    /// A leitura grande diz a unidade pela regra do modo descrito (U11-2): com a poli
    /// tocando, o BPM conta os pulsos da referência (“BPM”, sem “♩. = 84”); parada com o
    /// preset em poli, a do Compasso, o modo do Play e do Espaço desta tela.
    #[test]
    fn big_readout_unit_follows_the_described_mode() {
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let ctl = crate::testkit::controller_in(PlaybackMode::Poly, |p| {
            p.choose_signature(TimeSignature::new(6, 8));
            p.set_pulse(Pulse::Dotted);
            p.bpm = Bpm::new(84.0);
        });
        let mut h = harness(ctl);
        let tweak = sounding(dotted, 84.0, 0);
        h.frame_with(&tweak);
        let out = h.frame_with(&tweak).1;
        let shapes = crate::testkit::text_shapes(&out);
        assert!(!shapes.iter().any(|t| t == "♩. = 84"), "{shapes:?}");
        assert!(shapes.iter().any(|t| t == "BPM"), "{shapes:?}");
        assert!(
            nodes_where(&out, |l| l.starts_with("84 BPM, ")).len() == 1
                && nodes_where(&out, |l| l.contains(" BPM de ")).is_empty(),
            "leitura sem a figura"
        );
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let shapes = crate::testkit::text_shapes(&out);
        assert!(shapes.iter().any(|t| t == "♩. = 84"), "parada: {shapes:?}");
        assert_eq!(
            nodes_where(&out, |l| l.starts_with("84 BPM de semínima pontuada")).len(),
            1
        );
    }

    /// Pontos acesos da subdivisão (preenchidos na cor do texto, um pouco maiores).
    fn lit_dots(out: &egui::FullOutput) -> usize {
        crate::testkit::circle_shapes(out)
            .iter()
            .filter(|c| c.fill == Palette::DARK.text)
            .count()
    }

    /// Tocando `meter` com a 2ª subdivisão do tempo 1 acesa.
    fn sub_lit(meter: Meter, count_in: bool) -> ViewTweak {
        let mut tweak = sounding(meter, 120.0, 0);
        if let Some(visual) = tweak.visual.as_mut() {
            visual.count_in = count_in;
            visual.sub = Some(Flash {
                index: 0,
                sub: 1,
                at: std::time::Instant::now(),
                level: AccentLevel::Normal,
                muted: false,
            });
        }
        tweak
    }

    /// Os pontos da subdivisão seguem a regra do realce dos blocos (U6-1): acendem tocando
    /// com os tempos do tick iguais aos blocos, e não na contagem nem com uma troca de
    /// compasso pendente (6 tempos soando, 2 blocos do rascunho).
    #[test]
    fn subdivision_dots_follow_the_highlight_rule() {
        let mut h = harness(controller_editing(|p| {
            p.set_subdivision(domain::Subdivision::Eighth);
        }));
        let four = Meter::default();
        let out = h.frame_with(&sub_lit(four, false)).1;
        assert_eq!(lit_dots(&out), 1, "tocando: o ponto da subdivisão acende");
        let out = h.frame_with(&sub_lit(four, true)).1;
        assert_eq!(lit_dots(&out), 0, "na contagem, nada acende");
        let mut h = harness(controller_editing(dotted_six_eight));
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let out = h.frame_with(&sub_lit(figure, false)).1;
        assert_eq!(lit_dots(&out), 0, "troca pendente: nada acende");
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let out = h.frame_with(&sub_lit(dotted, false)).1;
        assert_eq!(lit_dots(&out), 1, "virado o compasso, acende");
    }
}
