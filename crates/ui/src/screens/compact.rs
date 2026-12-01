//! Tela 7 — Modo compacto (420×260, sempre no topo por padrão).
//!
//! Tudo fica no fluxo de uma coluna só, sem nada flutuando por cima: os arquivos
//! protegidos viram um selo na linha do título e o aviso mais recente uma faixa de uma
//! linha embaixo dos blocos, então BPM, −/+, Play e voltar nunca ficam cobertos.

use domain::{BeatUnit, Bpm, Meter, PlaybackMode, PolyReference, Preset, Subdivision};
use egui::{Align, Layout, RichText, Ui, Vec2, vec2};

use application::AppAction;

use crate::context::ScreenContext;
use crate::screens::Screen;
use crate::theme::{Palette, bold, font};
use crate::widgets::beat::{BlockTerms, MiniBlocks};
use crate::widgets::charts::layer_name;
use crate::widgets::chrome::{ReadOnlyTexts, compact_notice};
use crate::widgets::icons::Icon;
use crate::widgets::{
    BpmNudges, BpmReadout, BpmStep, Button, Keyed, MarkingCaption, TARGET, Tone, play_button,
};

const STEP_BUTTON: Vec2 = vec2(44.0, 44.0);
const PLAY_SIZE: f32 = 64.0;
/// Leitura do BPM: largura de “400” no corpo 60 em negrito e do andamento mais longo
/// (“PRESTISSIMO”), com folga; a altura é a da linha − BPM + Play.
const READOUT_WIDTH: f32 = 140.0;
const READOUT_HEIGHT: f32 = 86.0;
/// − e + de 1 BPM em volta do número.
const STEP_DOWN: [BpmStep; 1] = [BpmStep::new("−", "Diminuir 1 BPM", -1, STEP_BUTTON)];
const STEP_UP: [BpmStep; 1] = [BpmStep::new("+", "Aumentar 1 BPM", 1, STEP_BUTTON)];

/// De que o título “exercício · compasso · subdivisão” sai.
#[derive(Debug, PartialEq)]
struct TitleKey {
    name: String,
    meter: Meter,
    mode: PlaybackMode,
    sub: Subdivision,
    ratio: (u8, u8),
}

impl TitleKey {
    fn ratio(preset: &Preset) -> (u8, u8) {
        (preset.poly.a_pulses(), preset.poly.b_pulses())
    }

    /// O título guardado ainda é o deste preset? (Compara sem alocar.)
    fn matches(&self, preset: &Preset) -> bool {
        self.name == preset.display_name()
            && self.meter == preset.measure().meter()
            && self.mode == preset.mode
            && self.sub == preset.sub()
            && self.ratio == Self::ratio(preset)
    }

    fn of(preset: &Preset) -> Self {
        Self {
            name: preset.display_name().to_owned(),
            meter: preset.measure().meter(),
            mode: preset.mode,
            sub: preset.sub(),
            ratio: Self::ratio(preset),
        }
    }
}

/// Textos do compacto, refeitos só quando mudam (U6-5).
#[derive(Default)]
struct CompactTexts {
    title: Keyed<TitleKey, String>,
    marking: MarkingCaption,
    read_only: ReadOnlyTexts,
}

impl CompactTexts {
    fn title(&mut self, preset: &Preset) -> &str {
        self.title.get_or(
            |key| key.matches(preset),
            || {
                let title = format!(
                    "{} · {} · {}",
                    preset.display_name(),
                    preset.measure().meter().label(),
                    preset.sub_label()
                );
                (TitleKey::of(preset), title)
            },
        )
    }
}

#[derive(Default)]
pub struct CompactScreen {
    texts: CompactTexts,
}

impl Screen for CompactScreen {
    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        title_row(ui, ctx, &p, &mut self.texts);
        ui.add_space(4.0);
        tempo_row(ui, ctx, &p, &mut self.texts.marking);
        ui.add_space(6.0);
        beat_blocks(ui, ctx, &p);
        if let Some(choice) = compact_notice(ui, &p, ctx.view.notices) {
            ctx.actions.push(choice.into_action());
        }
    }
}

/// “exercício · compasso · subdivisão” (cortado com “…”), o selo de arquivo protegido e
/// os botões pino/voltar.
/// Nome do pino do compacto (botão alternável, U9-4).
const PIN_NAME: &str = "Sempre no topo";

fn title_row(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut CompactTexts) {
    let preset = ctx.view.preset;
    let protected = ctx.view.read_only_files;
    // Linha da altura dos botões (um `right_to_left` solto ocuparia a janela toda e
    // empurraria o BPM e os blocos para fora do compacto).
    ui.horizontal(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        let buttons = if protected.is_empty() { 2.0 } else { 3.0 };
        let title_w = (ui.available_width() - buttons * (TARGET + spacing)).max(40.0);
        ui.allocate_ui(vec2(title_w, TARGET), |ui| {
            // Ocupa a largura toda: pino e voltar ficam encostados à direita.
            ui.set_min_width(title_w);
            ui.set_max_width(title_w);
            let title = texts.title(preset);
            ui.add(
                egui::Label::new(RichText::new(title).font(font(12.0)).color(p.text2)).truncate(),
            );
        });
        texts.read_only.badge(ui, p, protected);
        // Nome fixo (a ação) e o estado no AccessKit (U9-4); o tom mostra o estado.
        let tone = if ctx.pinned {
            Tone::Primary
        } else {
            Tone::Normal
        };
        if Button::icon(Icon::Pin, PIN_NAME)
            .toggled(ctx.pinned)
            .tone(tone)
            .show(ui, p)
            .clicked()
        {
            ctx.requests.toggle_pin = true;
        }
        if Button::icon(Icon::Expand, "Voltar à janela completa")
            .show(ui, p)
            .clicked()
        {
            ctx.requests.leave_compact = true;
        }
    });
}

/// − BPM +, nome do andamento e iniciar/parar.
fn tempo_row(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    marking: &mut MarkingCaption,
) {
    let view = ctx.view;
    let locked = view.trainer_locked;
    let shown = ctx.shown_bpm();
    let (down, up) = (
        BpmNudges::new(&STEP_DOWN, locked),
        BpmNudges::new(&STEP_UP, locked),
    );
    // A linha já nasce com a altura da leitura: centralizados nela, −, BPM, + e Play
    // ficam na mesma altura (numa `horizontal` solta o − seria centralizado na altura
    // da linha antes de a leitura entrar, mais alto que o +).
    let row = vec2(ui.available_width(), READOUT_HEIGHT);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        let gap = ui.spacing().item_spacing.x;
        // − BPM + juntos, centralizados no espaço à esquerda do Play.
        let group = down.buttons_width() + READOUT_WIDTH + up.buttons_width() + 2.0 * gap;
        let free = ui.available_width() - PLAY_SIZE - gap;
        let side = ((free - group) / 2.0).max(0.0);
        ui.add_space(side);
        let mut nudge = down.show(ui, p);
        // A unidade só no modo Compasso (regra única, U10-4).
        bpm_display(
            ui,
            p,
            shown,
            ctx.shown_unit(),
            READOUT_WIDTH,
            marking.get(shown),
        );
        nudge = up.show(ui, p).or(nudge);
        if let Some(delta) = nudge {
            ctx.actions.push(AppAction::NudgeBpm(delta));
        }
        ui.add_space(side);
        // O compacto não tem modo próprio: toca no do preset (U11-7).
        if play_button(ui, p, ctx.play_state(), PLAY_SIZE).clicked() {
            ctx.actions.push(ctx.play_or_stop());
        }
    });
}

fn bpm_display(
    ui: &mut Ui,
    p: &Palette,
    bpm: Bpm,
    unit: Option<BeatUnit>,
    width: f32,
    marking: &str,
) {
    BpmReadout {
        bpm,
        unit,
        size: vec2(width, READOUT_HEIGHT),
        number_font: 60.0,
        caption: marking,
        caption_font: bold(11.0),
        caption_color: p.accent_text,
    }
    .show(ui, p);
}

/// Tempos (ou pulsos da referência, em poli), o que contam e o flash correspondente, os
/// do tick que soa (X5-3, U6-2, U7-3): até a virada de uma troca de compasso ou de poli,
/// os de antes; parado, os do rascunho. Na poli os blocos são sempre os pulsos da camada
/// de referência num ciclo, também com o ciclo de 1 tempo (U8-6).
fn blocks_source<'v>(
    ctx: &ScreenContext<'_, 'v>,
) -> (u8, BlockTerms, Option<&'v application::view::Flash>) {
    let visual = ctx.view.visual;
    match ctx.described_mode() {
        PlaybackMode::Meter => {
            let meter = ctx
                .sounding_meter()
                .unwrap_or_else(|| ctx.draft.measure().meter());
            (meter.beats(), BlockTerms::Beats, visual.beat.as_ref())
        }
        PlaybackMode::Poly => {
            let shape = ctx.shown_poly();
            let reference = shape.reference();
            let flash = match reference {
                PolyReference::A => visual.pulse_a.as_ref(),
                PolyReference::B => visual.pulse_b.as_ref(),
            };
            let terms = BlockTerms::Pulses {
                layer: layer_name(reference),
            };
            (shape.reference_pulses(), terms, flash)
        }
    }
}

fn beat_blocks(ui: &mut Ui, ctx: &ScreenContext<'_, '_>, p: &Palette) {
    let view = ctx.view;
    let (beats, terms, flash) = blocks_source(ctx);
    MiniBlocks {
        beats,
        terms,
        flash,
        playing: view.playing,
        count_in: view.visual.count_in,
        now: ctx.now,
        height: 24.0,
    }
    .show(ui, p);
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use application::AppAction;
    use application::view::FileKind;
    use egui::{Event, Key, Modifiers, Order, Pos2, Rect};

    use crate::testkit::{
        AppHarness, ScreenHarness, TestController, ViewTweak, controller, controller_editing,
        nodes_labeled,
    };

    impl crate::testkit::ScreenKind for super::CompactScreen {
        const ID: Option<crate::router::ScreenId> = None;
    }

    const WINDOW: egui::Vec2 = egui::vec2(420.0, 260.0);

    fn enter_compact(h: &mut AppHarness) -> egui::FullOutput {
        h.settle();
        h.push(Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        });
        h.frame();
        h.push(crate::testkit::key_event(Key::M, false, false));
        h.settle()
    }

    fn window() -> Rect {
        Rect::from_min_size(Pos2::ZERO, WINDOW)
    }

    const CONTROLS: [&str; 4] = [
        "Iniciar metrônomo (Espaço)",
        "Diminuir 1 BPM",
        "Aumentar 1 BPM",
        "Voltar à janela completa",
    ];

    #[test]
    fn compact_window_shows_tempo_play_and_buttons_inside_420x260() {
        let mut h = AppHarness::new(controller(), WINDOW);
        let out = enter_compact(&mut h);
        for label in CONTROLS {
            let rects = nodes_labeled(&out, label);
            assert_eq!(rects.len(), 1, "{label}");
            assert!(
                window().contains_rect(rects[0]),
                "{label} fora do compacto: {:?}",
                rects[0]
            );
        }
        let back = nodes_labeled(&out, "Voltar à janela completa")[0];
        assert!(
            back.right() > 420.0 - 60.0,
            "botões encostados à direita: {back:?}"
        );
    }

    /// − e + na mesma altura, centralizados com o número, e encostados na leitura do BPM
    /// (pedido do usuário: o − ficava mais alto que o + e os dois longe do número).
    #[test]
    fn step_buttons_are_aligned_and_close_to_the_bpm() {
        let mut h = AppHarness::new(controller(), WINDOW);
        let out = enter_compact(&mut h);
        let down = nodes_labeled(&out, "Diminuir 1 BPM")[0];
        let up = nodes_labeled(&out, "Aumentar 1 BPM")[0];
        let readout = crate::testkit::nodes_where(&out, |l| l.contains(" BPM"))
            .into_iter()
            .find(|r| r.height() > 60.0)
            .expect("leitura do BPM");
        assert!(
            (down.center().y - up.center().y).abs() < 0.5,
            "− e + na mesma altura: {down:?} / {up:?}"
        );
        assert!(
            (down.center().y - readout.center().y).abs() < 0.5,
            "centralizados com a leitura: {down:?} / {readout:?}"
        );
        let gaps = [readout.left() - down.right(), up.left() - readout.right()];
        assert!(
            gaps.iter().all(|g| (0.0..=12.0).contains(g)),
            "encostados na leitura: {gaps:?}"
        );
        // A leitura não estica até o Play: os botões ficam perto do número, simétricos.
        let reach = [
            readout.center().x - down.center().x,
            up.center().x - readout.center().x,
        ];
        assert!(
            reach.iter().all(|d| *d < 110.0) && (reach[0] - reach[1]).abs() < 0.5,
            "perto do número e simétricos: {reach:?}"
        );
    }

    /// O pino tem nome fixo e expõe o estado (botão alternável): clicar troca só o
    /// estado, não o nome (U9-4).
    #[test]
    fn pin_keeps_its_name_and_exposes_its_state() {
        let mut h = AppHarness::new(controller(), WINDOW);
        let out = enter_compact(&mut h);
        let pin = crate::testkit::buttons_labeled(&out, super::PIN_NAME);
        assert_eq!(pin.len(), 1);
        let before = crate::testkit::is_selected(&out, super::PIN_NAME).expect("alternável");
        h.click(pin[0]);
        let out = h.settle();
        assert_eq!(
            crate::testkit::buttons_labeled(&out, super::PIN_NAME).len(),
            1
        );
        assert_eq!(
            crate::testkit::is_selected(&out, super::PIN_NAME),
            Some(!before)
        );
    }

    /// 6/8 pontuado no compacto: o título diz “6/8 (♩.)” e o glifo das colcheias, e os
    /// blocos são os 2 tempos pontuados (R1-5).
    #[test]
    fn compact_shows_the_dotted_meter() {
        let mut ctl = controller();
        let now = Instant::now();
        let mut preset = ctl.view(now).preset.clone();
        preset.choose_signature(domain::TimeSignature::new(6, 8));
        ctl.dispatch(AppAction::EditPreset(Box::new(preset)), now);
        let mut h = AppHarness::new(ctl, WINDOW);
        let out = enter_compact(&mut h);
        let title = crate::testkit::nodes_where(&out, |l| l.ends_with(" · 6/8 (♩.) · ♪♪♪"));
        assert_eq!(title.len(), 1, "título com o pulso e a subdivisão");
        assert_eq!(nodes_labeled(&out, "2 tempos por compasso").len(), 1);
    }

    /// Tocando `meter` no tempo `index` (BPM 120).
    fn sounding(meter: domain::Meter, index: u8) -> ViewTweak {
        ViewTweak {
            playing: Some(true),
            visual: Some(application::view::VisualState {
                beat: Some(application::view::Flash {
                    index,
                    sub: 0,
                    at: Instant::now(),
                    level: domain::AccentLevel::Normal,
                    muted: false,
                }),
                bpm: 120.0,
                sounded: true,
                beats_in_bar: meter.beats(),
                meter,
                ..application::view::VisualState::default()
            }),
            ..ViewTweak::default()
        }
    }

    /// Os blocos do compacto seguem o tick que soa (U6-2): com a troca de 6/8 ♪ para ♩.
    /// pendente, 6 blocos e “Tempo 5 de 6”, nunca “Tempo 5 de 2”; virado o compasso, os 2
    /// do preset; parado, os do preset.
    #[test]
    fn compact_blocks_follow_the_sounding_meter() {
        use domain::{Meter, Pulse, TimeSignature};
        let ctl = controller_editing(|p| p.choose_signature(TimeSignature::new(6, 8)));
        let mut h = ScreenHarness::new(ctl, super::CompactScreen::default(), 392.0, 232.0);
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        h.frame_with(&sounding(figure, 4));
        let out = h.frame_with(&sounding(figure, 4)).1;
        assert_eq!(nodes_labeled(&out, "Tempo 5 de 6").len(), 1);
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let out = h.frame_with(&sounding(dotted, 1)).1;
        assert_eq!(nodes_labeled(&out, "Tempo 2 de 2").len(), 1);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(nodes_labeled(&out, "2 tempos por compasso").len(), 1);
    }

    /// Tocando `shape` com o pulso `index` da camada A aceso (BPM 120).
    fn poly_sounding(shape: domain::PolyShape, index: u8) -> ViewTweak {
        ViewTweak {
            playing: Some(true),
            visual: Some(application::view::VisualState {
                pulse_a: Some(application::view::Flash {
                    index,
                    sub: 0,
                    at: Instant::now(),
                    level: domain::AccentLevel::Normal,
                    muted: false,
                }),
                bpm: 120.0,
                sounded: true,
                poly: shape,
                ..application::view::VisualState::default()
            }),
            ..ViewTweak::default()
        }
    }

    /// Na polirritmia, os blocos do compacto são os pulsos da referência da forma que soa
    /// (U7-3), lidos como pulsos (U8-6): com a troca para 3:4 (referência B) pendente, os 3
    /// pulsos da camada A que soa e “Pulso 3 de 3”; parado, os 4 da referência do rascunho,
    /// também com o ciclo de 1 tempo.
    #[test]
    fn compact_blocks_follow_the_sounding_poly() {
        use domain::{PolyReference, PolyShape, PolySpan};
        let ctl = crate::testkit::controller_in(domain::PlaybackMode::Poly, |p| {
            p.poly.a.pulses = domain::poly::Pulses::new(3);
            p.poly.b.pulses = domain::poly::Pulses::new(4);
            p.poly.reference = PolyReference::B;
        });
        let mut h = ScreenHarness::new(ctl, super::CompactScreen::default(), 392.0, 232.0);
        let sounding = PolyShape::new(3, 2, PolyReference::A, PolySpan::Bar);
        h.frame_with(&poly_sounding(sounding, 2));
        let out = h.frame_with(&poly_sounding(sounding, 2)).1;
        assert_eq!(nodes_labeled(&out, "Pulso 3 de 3").len(), 1);
        let stopped = ViewTweak {
            playing: Some(false),
            ..ViewTweak::default()
        };
        let out = h.frame_with(&stopped).1;
        assert_eq!(
            nodes_labeled(&out, "4 pulsos da camada B por ciclo").len(),
            1
        );
        let ctl = crate::testkit::controller_in(domain::PlaybackMode::Poly, |p| {
            p.poly.span = PolySpan::Beat;
        });
        let mut h = ScreenHarness::new(ctl, super::CompactScreen::default(), 392.0, 232.0);
        h.frame_with(&stopped);
        let out = h.frame_with(&stopped).1;
        assert_eq!(
            nodes_labeled(&out, "2 pulsos da camada B por ciclo").len(),
            1,
            "ciclo de 1 tempo: os pulsos da referência"
        );
    }

    /// O título do compacto só é refeito quando o preset muda o que ele mostra (U6-5).
    #[test]
    fn compact_title_is_rebuilt_only_on_change() {
        let mut texts = super::CompactTexts::default();
        let mut preset = domain::Preset::default();
        let first = texts.title(&preset).as_ptr();
        preset.notes = "não muda o título".to_owned();
        assert_eq!(texts.title(&preset).as_ptr(), first);
        preset.choose_signature(domain::TimeSignature::new(6, 8));
        assert!(texts.title(&preset).contains(" · 6/8 (♩.) · "));
    }

    /// Com arquivos protegidos e dois avisos: nada cobre os controles, que continuam
    /// dentro da janela e respondem ao clique (U2-5).
    #[test]
    fn protected_files_and_notices_never_cover_the_controls() {
        let ctl = TestController::new()
            .protect(FileKind::Settings)
            .protect(FileKind::History)
            .build();
        let mut h = AppHarness::new(ctl, WINDOW);
        let now = Instant::now();
        h.dispatch(AppAction::RestoreSampleSetlist, now);
        h.dispatch(AppAction::RestoreSampleSetlist, now);
        let notices = h.shell.controller().view(now).notices.len();
        assert!(notices >= 2, "dois avisos ou mais: {notices}");
        let out = enter_compact(&mut h);
        assert!(h.shell.is_compact());
        let summary =
            crate::testkit::nodes_where(&out, |l| l.starts_with("2 arquivos não serão salvos"));
        assert_eq!(
            summary.len(),
            1,
            "selo dos arquivos protegidos na linha do título"
        );
        assert_eq!(
            nodes_labeled(&out, "Dispensar aviso").len(),
            1,
            "só o aviso mais recente"
        );
        for label in CONTROLS {
            let rects = nodes_labeled(&out, label);
            assert_eq!(rects.len(), 1, "{label}");
            let r = rects[0];
            assert!(window().contains_rect(r), "{label} fora do compacto: {r:?}");
            let top = h.ctx().layer_id_at(r.center()).map(|l| l.order);
            assert_eq!(top, Some(Order::Background), "{label} coberto por {top:?}");
        }
        let bpm = |h: &AppHarness| h.shell.controller().view(Instant::now()).preset.bpm;
        let before = bpm(&h);
        h.click(nodes_labeled(&out, "Aumentar 1 BPM")[0]);
        assert!(bpm(&h).value() > before.value(), "+ respondeu");
        h.click(nodes_labeled(&out, "Diminuir 1 BPM")[0]);
        assert_eq!(bpm(&h), before, "− respondeu");
        h.click(nodes_labeled(&out, "Iniciar metrônomo (Espaço)")[0]);
        assert!(
            h.shell.controller().view(Instant::now()).playing,
            "Play respondeu"
        );
        let out = h.settle();
        h.click(nodes_labeled(&out, "Voltar à janela completa")[0]);
        h.settle();
        assert!(!h.shell.is_compact(), "voltar respondeu");
    }
}
