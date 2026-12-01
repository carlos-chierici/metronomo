//! Tela 2 — Treinador (speed trainer, gap click, silêncio aleatório, timer).
//!
//! As rotinas mudam o metrônomo sozinhas enquanto ele toca. O cabeçalho explica isso,
//! mostra um status útil e tem o próprio Play (modo Compasso, o mesmo do Espaço nesta
//! tela); cada card diz se a rotina dele está ligada.

use std::sync::LazyLock;
use std::time::Duration;

use application::view::AppView;
use domain::TrainerSettings;
use domain::training::{EveryBars, GapBars, RandomMute, StepBpm, TimerMinutes};
use domain::{
    BeatUnit, Bpm, FinishAction, GapKind, Meter, PlaybackMode, PolyShape, Preset, RampMode,
    Routine, TrainerPlan,
};
use egui::{Align, Layout, RichText, Ui};

use crate::context::{BarWord, ScreenContext};
use crate::screens::routines::RoutineSummary;
use crate::screens::{Screen, mmss};
use crate::theme::{Palette, bold};
use crate::widgets::charts::{GapNouns, TrainerChart, gap_strip};
use crate::widgets::{
    BpmNudges, Card, Chip, Guide, HeaderBar, Keyed, Noun, Segment, Segmented, Side, Slider,
    StatusPill, Stepper, StepperLabels, caption, card_title, columns, field_box, hint, play_button,
    screen_header, state_badge, switch,
};

const RIGHT_COLUMN: f32 = 380.0;
/// Largura a partir da qual os quatro campos do speed trainer ficam numa linha.
const FOUR_FIELDS_MIN: f32 = 700.0;
/// Status mais largo que o cabeçalho pode mostrar (a pílula reserva essa largura), com a
/// unidade do pontuado (U6-4); na poli, “Ciclo”/“ciclos” são mais curtos (U11-3).
const STATUS_WIDEST: &str = "Compasso 0000 · Agora 000 BPM (♩.) · próximo degrau em 00 compassos";

/// “1 degrau”, “4 degraus” (U7-1).
const STEPS: Noun = Noun::new("degrau", "degraus");

/// Card-guia “Como usar” (Q4).
const GUIDE_TITLE: &str = "Como usar";
const GUIDE_STEPS: [&str; 3] = [
    "Ligue as rotinas que quiser pela chave de cada card",
    "Ajuste os valores",
    "Aperte Play (ou Espaço)",
];
const GUIDE_NOTE: &str = "As rotinas valem sempre que o metrônomo toca, também nas telas Metrônomo e Polirritmia e no modo compacto. São salvas no preset atual (e num item do setlist, ao salvar).";

/// Tipos de silêncio do gap click em uma linha, com rótulos curtos (o nome completo fica
/// no leitor de tela e na dica).
const GAP_KIND_SEGMENTS: [Segment<'static>; 3] = [
    Segment::new("Tudo", "Tudo mudo"),
    Segment::new("Subdivisões", "Só subdivisões"),
    Segment::new("Só o 1", "Só o tempo 1"),
];

/// Nomes dos steppers da tela, montados uma vez (U6-5). Os rótulos curtos que só se
/// entendem pelo campo (“Incremento”, “A cada”) têm um nome falado com o contexto (U7-7).
static START_BPM: LazyLock<StepperLabels> = LazyLock::new(|| StepperLabels::new("BPM inicial"));
static TARGET_BPM: LazyLock<StepperLabels> = LazyLock::new(|| StepperLabels::new("BPM alvo"));
static STEP: LazyLock<StepperLabels> =
    LazyLock::new(|| StepperLabels::captioned("Incremento", "incremento de BPM por degrau"));
static TIMER: LazyLock<StepperLabels> = LazyLock::new(|| StepperLabels::new("minutos do timer"));

/// Nomes falados dos chips de modo e de ação final, com o grupo (“Modo: degraus”, “Ao
/// terminar: parar”): o rótulo visível sozinho não diz a que se refere (U9-3). Montados uma
/// vez, na ordem de `RampMode::ALL` e `FinishAction::ALL`.
static RAMP_NAMES: LazyLock<[String; 3]> =
    LazyLock::new(|| RampMode::ALL.map(|m| format!("Modo: {}", m.label().to_lowercase())));
static FINISH_NAMES: LazyLock<[String; 3]> = LazyLock::new(|| {
    FinishAction::ALL.map(|f| format!("Ao terminar: {}", f.label().to_lowercase()))
});

/// Textos da tela que dependem do modo descrito (`ScreenContext::bar_word`, U11-3, U12-2),
/// montados uma vez por modo: as palavras do que o programa conta ([`BarWord`]: “A cada”,
/// os steppers e a faixa do gap, as ajudas do gap e do timer) e as ajudas que falam do que
/// cada modo toca (na polirritmia não há subdivisões: o gap e o aleatório agem nos pulsos
/// das duas camadas, §4.6.4).
struct ModeTexts {
    /// O que conta como compasso (“compassos”, “ciclos”).
    word: BarWord,
    /// O stepper “A cada” (“compassos por degrau”, “ciclos por degrau”).
    every: StepperLabels,
    /// Os steppers do gap (tocados, mudos).
    gap: [StepperLabels; 2],
    /// A faixa do gap (“1 compasso tocado”, “2 ciclos mudos”).
    gap_nouns: GapNouns,
    /// “Compassos mudos treinam o tempo interno.” (“Ciclos mudos…” na poli).
    gap_help: String,
    /// O que os tipos de silêncio fazem quando não é o óbvio (na poli; `None` no Compasso,
    /// em que o nome completo de cada um basta).
    gap_kinds: Option<&'static str>,
    /// A dica do silêncio aleatório: o que é sorteado.
    random_help: &'static str,
    /// A dica do timer (“1º compasso”, “1º ciclo”).
    timer_help: String,
}

impl ModeTexts {
    const POLY_GAP_KINDS: &'static str = "Na polirritmia não há subdivisões: “Subdivisões” deixa tudo audível; “Só o 1” deixa só o 1º pulso das duas camadas.";
    const METER_RANDOM: &'static str =
        "Chance de cada tempo (com as subdivisões) ficar mudo. 0% desliga.";
    const POLY_RANDOM: &'static str = "Chance de cada pulso de cada camada ficar mudo. 0% desliga.";

    fn of(word: BarWord) -> Self {
        let noun = word.noun();
        let gap_nouns = GapNouns::of(noun);
        let [played, muted] = gap_nouns.stepper_names();
        let (gap_kinds, random_help) = match word.mode() {
            PlaybackMode::Meter => (None, Self::METER_RANDOM),
            PlaybackMode::Poly => (Some(Self::POLY_GAP_KINDS), Self::POLY_RANDOM),
        };
        Self {
            word,
            every: StepperLabels::captioned("A cada", &format!("{} por degrau", noun.plural())),
            gap: [StepperLabels::new(&played), StepperLabels::new(&muted)],
            gap_nouns,
            gap_help: format!("{} mudos treinam o tempo interno.", word.plural_title()),
            gap_kinds,
            random_help,
            timer_help: format!(
                "Conta a partir do 1º {} após a contagem; ao terminar, para e avisa.",
                noun.of(1_u8)
            ),
        }
    }
}

/// O que conta como compasso do programa, pelo modo que a tela descreve
/// (`ScreenContext::described_mode`, U11-1): a fórmula no Compasso; a forma da poli na
/// polirritmia, em que o ciclo conta como compasso (os tempos de cada um saem de
/// `Preset::trainer_bar_beats_in`, E10-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlanBasis {
    Meter(Meter),
    Poly(PolyShape),
}

impl PlanBasis {
    fn of(preset: &Preset, mode: PlaybackMode) -> Self {
        match mode {
            PlaybackMode::Meter => Self::Meter(preset.measure().meter()),
            PlaybackMode::Poly => Self::Poly(preset.poly.shape()),
        }
    }

    fn mode(self) -> PlaybackMode {
        match self {
            Self::Meter(_) => PlaybackMode::Meter,
            Self::Poly(_) => PlaybackMode::Poly,
        }
    }

    /// “6/8 (♩.)” no Compasso; a proporção (“3:2”) na polirritmia.
    fn label(self) -> String {
        match self {
            Self::Meter(meter) => meter.label(),
            Self::Poly(shape) => shape.ratio_label(),
        }
    }
}

/// O que o programa do treinador depende do preset: treinador, BPM e o que conta como
/// compasso ([`PlanBasis`]: o modo descrito, a fórmula ou a forma da poli).
type PlanKey = (TrainerSettings, Bpm, PlanBasis);

/// Programa do treinador já calculado: o plano, a curva, a duração estimada e a linha de
/// resumo embaixo do gráfico, todos da mesma chave ([`PlanKey`]), refeitos só quando o
/// treinador, o BPM, o modo, a fórmula ou a forma da poli mudam (até milhares de `decide`
/// por quadro sem o cache).
struct PlanView {
    plan: TrainerPlan,
    curve: Vec<(f64, f64)>,
    /// “4 degraus · 16 compassos · ≈ 01:20 em 6/8 (♩.)” (sem parênteses aninhados); na
    /// polirritmia, “… · 16 ciclos · … em 3:2”.
    summary: String,
    /// “compasso 1” e “compasso 16” (“ciclo 1”, “ciclo 16” na poli): o eixo do gráfico
    /// (U9-10, U11-3).
    axis: [String; 2],
    /// O que o programa conta (o gráfico diz no nome falado).
    noun: Noun,
}

impl PlanView {
    /// A chave do programa de `preset` descrito no modo `mode`.
    fn key(preset: &Preset, mode: PlaybackMode) -> PlanKey {
        (preset.trainer, preset.bpm, PlanBasis::of(preset, mode))
    }

    fn of(preset: &Preset, basis: PlanBasis) -> Self {
        let plan = preset.trainer_plan();
        let mode = basis.mode();
        let noun = mode.bar_noun();
        // A duração pela regra do domain, no modo descrito: na poli, os tempos do ciclo
        // (E10-1, U11-1).
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let total = preset.trainer_estimated_seconds_in(mode).round() as u64;
        let summary = format!(
            "{} · {} · ≈ {} em {}",
            STEPS.count(plan.steps() + 1),
            noun.count(plan.total_bars()),
            mmss(total),
            basis.label()
        );
        Self {
            curve: plan.curve(),
            axis: TrainerChart::axis_labels(&plan, noun),
            plan,
            summary,
            noun,
        }
    }
}

/// Unidades dos BPMs da tela: “BPM do preset”, “BPM” e “BPM por degrau” nos campos do
/// speed trainer; no pontuado com o glifo da unidade (“BPM (♩.) do preset”), para não
/// parecer o BPM da figura (U5-8); na polirritmia só “BPM” (pulsos da referência, U10-8).
/// O status e o gráfico usam a mesma palavra (U6-4).
struct BpmFieldUnits {
    /// “BPM” ou “BPM (♩.)”.
    bpm: String,
    texts: [String; 3],
}

impl BpmFieldUnits {
    /// Regra única: o BPM de uma unidade pontuada diz o glifo dela; o da figura e o da
    /// polirritmia (`None`, pulsos da referência) dizem só “BPM”.
    fn word(unit: Option<BeatUnit>) -> String {
        match unit.filter(|u| u.is_dotted()) {
            Some(unit) => format!("BPM ({})", unit.symbol()),
            None => "BPM".to_owned(),
        }
    }

    /// Textos da unidade `unit`, a de `ScreenContext::shown_unit` (`None` quando a tela
    /// descreve a polirritmia, como o ciclo de `Preset::trainer_bar_beats_in`).
    fn of(unit: Option<BeatUnit>) -> Self {
        let bpm = Self::word(unit);
        Self {
            texts: [
                format!("{bpm} do preset"),
                bpm.clone(),
                format!("{bpm} por degrau"),
            ],
            bpm,
        }
    }
}

/// O que o status do cabeçalho mostra (RF-13, Q5): a chave do texto, que só é refeito
/// quando ela muda (U6-5).
#[derive(Clone, Copy, Debug, PartialEq)]
enum StatusKey {
    /// Parado: o que falta fazer, pelas rotinas ligadas.
    Idle([bool; 4]),
    /// Tocando, antes do 1º tick da geração corrente (`ScreenContext::has_sounded`, U13-1),
    /// sem contagem no preset: ainda não há compasso nem BPM que soe para mostrar. Com
    /// contagem (`AppView::lead_in_beats`, a regra do motor) o status já é o
    /// [`Self::CountIn`], sem trocar de texto quando o 1º tick dela chega.
    Starting,
    CountIn,
    /// O treinador tocando: compasso (ou ciclo) dele, BPM que soa, compassos até o
    /// próximo degrau.
    Trainer {
        bar: u32,
        bpm: i32,
        next: u32,
        unit: Option<BeatUnit>,
        word: BarWord,
    },
    /// Tocando sem o treinador (`none`: nenhuma rotina ligada).
    Free {
        bar: u32,
        bpm: i32,
        none: bool,
        unit: Option<BeatUnit>,
        word: BarWord,
    },
}

impl StatusKey {
    /// Rotinas ligadas, na ordem de [`Routine::ALL`].
    fn routines(preset: &Preset) -> [bool; 4] {
        Routine::ALL.map(|r| preset.routine_on(r))
    }

    /// O BPM mostrado, a unidade dele e o que conta como compasso saem das regras únicas
    /// das telas (`ScreenContext::shown_bpm`, `ScreenContext::shown_unit` e
    /// `ScreenContext::bar_word`, U10-4): o que soa, tocando, como a leitura grande e o
    /// compacto; tocando, o compasso conta o modo que soa (o ciclo na poli, U11-3). O
    /// compasso só aparece depois de um tick da geração corrente
    /// (`ScreenContext::has_sounded`, U13-1).
    fn of(ctx: &ScreenContext<'_, '_>) -> Self {
        let view = ctx.view;
        let s = view.visual;
        let routines = Self::routines(view.preset);
        if !view.playing {
            return Self::Idle(routines);
        }
        if !ctx.has_sounded() {
            return if view.lead_in_beats() > 0 {
                Self::CountIn
            } else {
                Self::Starting
            };
        }
        if s.count_in {
            return Self::CountIn;
        }
        let (unit, word) = (ctx.shown_unit(), ctx.bar_word());
        #[allow(clippy::cast_possible_truncation)]
        let bpm = ctx.shown_bpm().value().round() as i32;
        // Tocando com o treinador (a leitura do app, U10-4).
        if view.trainer_locked {
            Self::Trainer {
                bar: s.trainer_bar + 1,
                bpm,
                next: s.bars_to_next,
                unit,
                word,
            }
        } else {
            Self::Free {
                bar: s.bar + 1,
                bpm,
                none: !routines.contains(&true),
                unit,
                word,
            }
        }
    }

    /// O texto do status (`preset` dá os nomes das rotinas do status parado).
    fn text(self, preset: &Preset) -> String {
        match self {
            Self::Idle(_) => RoutineSummary::of(preset).idle_status(),
            Self::Starting => "Iniciando…".to_owned(),
            Self::CountIn => "Contagem…".to_owned(),
            Self::Trainer {
                bar,
                bpm,
                next,
                unit,
                word,
            } => {
                let bpm_word = BpmFieldUnits::word(unit);
                let next = if next > 0 {
                    format!(" · próximo degrau em {}", word.noun().count(next))
                } else {
                    String::new()
                };
                format!("{} {bar} · Agora {bpm} {bpm_word}{next}", word.title())
            }
            Self::Free {
                bar,
                bpm,
                none,
                unit,
                word,
            } => {
                let bpm_word = BpmFieldUnits::word(unit);
                let none = if none {
                    " · nenhuma rotina ligada"
                } else {
                    ""
                };
                format!("{} {bar} · {bpm} {bpm_word}{none}", word.title())
            }
        }
    }
}

/// Textos da tela que mudam, montados só quando a chave muda (U5-4, U6-5).
#[derive(Default)]
struct TrainerTexts {
    plan: Keyed<PlanKey, PlanView>,
    /// Unidades dos campos e do gráfico, pela unidade do BPM mostrado (por modo, U10-8).
    units: Keyed<Option<BeatUnit>, BpmFieldUnits>,
    status: Keyed<StatusKey, String>,
    /// Nomes das rotinas ligadas (dica do status), pelas rotinas ligadas.
    names: Keyed<[bool; 4], String>,
    /// Palavras e ajudas pelo modo descrito (U12-2).
    words: Keyed<BarWord, ModeTexts>,
    /// “N%” do silêncio aleatório.
    random: Keyed<i32, String>,
    /// Tempo que falta no timer (mm:ss), pelos segundos começados.
    remaining: Keyed<u64, String>,
}

impl TrainerTexts {
    /// Status e os nomes das rotinas ligadas (a dica dele), pelo contexto da tela
    /// ([`StatusKey::of`]).
    fn status(&mut self, ctx: &ScreenContext<'_, '_>) -> (&str, &str) {
        let preset = ctx.view.preset;
        let text = self.status.get(StatusKey::of(ctx), |key| key.text(preset));
        let names = self.names.get(StatusKey::routines(preset), |_| {
            RoutineSummary::of(preset).names()
        });
        (text, names)
    }

    /// Palavras e ajudas do modo que conta `word`.
    fn words(&mut self, word: BarWord) -> &ModeTexts {
        self.words.get(word, |word| ModeTexts::of(*word))
    }

    fn random(&mut self, pct: i32) -> &str {
        self.random.get(pct, |pct| format!("{pct}%"))
    }

    /// O tempo que falta conta o segundo começado (U7-6): 299,2 s mostram “05:00” e o
    /// último segundo mostra “00:01” até acabar, como um timer de cozinha.
    fn remaining(&mut self, left: Duration) -> &str {
        let started = left.as_millis().div_ceil(1000);
        let secs = u64::try_from(started).unwrap_or(u64::MAX);
        self.remaining.get(secs, |secs| mmss(*secs))
    }
}

#[derive(Default)]
pub struct TrainerScreen {
    texts: TrainerTexts,
}

impl Screen for TrainerScreen {
    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        let playing = ctx.view.playing;
        let play_state = ctx.play_state();
        let play = ctx.play_or_stop();
        let mut action = None;
        let (status, names) = self.texts.status(ctx);
        screen_header(
            ui,
            &p,
            "Treinador",
            "Rotinas que mudam o metrônomo enquanto você toca: subir o BPM aos poucos, compassos mudos, silêncio aleatório e tempo de exercício.",
            |ui| {
                StatusPill::new(status, playing)
                    .reserve(STATUS_WIDEST)
                    .hint(names)
                    .show(ui, &p);
                // O Play toca no modo da tela (o Compasso, RF-28), o mesmo do Espaço.
                if play_button(ui, &p, play_state, 44.0).clicked() {
                    action = Some(play);
                }
            },
        );
        ctx.actions.extend(action);
        ui.add_space(8.0);
        Guide::new(GUIDE_TITLE, &GUIDE_STEPS)
            .note(GUIDE_NOTE)
            .show(ui, &p);
        ui.add_space(8.0);
        let texts = &mut self.texts;
        columns(ui, RIGHT_COLUMN, |ui, side| match side {
            Side::Left => speed_card(ui, ctx, &p, texts),
            Side::Right => {
                gap_card(ui, ctx, &p, texts);
                ui.add_space(8.0);
                random_card(ui, ctx, &p, texts);
                ui.add_space(8.0);
                timer_card(ui, ctx, &p, texts);
            }
        });
    }
}

/// Largura mínima do título e da explicação ao lado do selo e do interruptor: na coluna
/// da direita (380 px) o selo e a chave ficam embaixo do título, como no arranjo aprovado.
const CARD_TITLE_MIN: f32 = 210.0;

/// Cabeçalho de card: título, explicação, o selo ligado/desligado e o interruptor.
fn card_header(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    title: &str,
    help: &str,
    on: &mut bool,
    switch_label: &str,
) {
    HeaderBar::new(ui, id).left_min(CARD_TITLE_MIN).show(
        ui,
        |ui| {
            card_title(ui, p, title);
            if !help.is_empty() {
                hint(ui, p, help);
            }
        },
        |ui| {
            state_badge(ui, p, *on);
            switch(ui, p, on, switch_label);
        },
    );
}

fn speed_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut TrainerTexts) {
    let on = ctx.draft.trainer.enabled;
    Card::new().active(on).show(ui, p, |ui| {
        card_header(
            ui,
            p,
            "aumento",
            "Aumento progressivo de BPM",
            "Speed trainer: comece confortável e chegue ao alvo.",
            &mut ctx.draft.trainer.enabled,
            "Ativar aumento progressivo",
        );
        ui.add_space(4.0);
        let TrainerTexts {
            plan, units, words, ..
        } = texts;
        // A unidade e o que conta como compasso pelo modo que a tela descreve (regra única,
        // U10-8, U11-1): na poli, só “BPM” e ciclos.
        let mode = ctx.described_mode();
        let units = units.get(ctx.shown_unit(), |u| BpmFieldUnits::of(*u));
        let words = words.get(ctx.bar_word(), |w| ModeTexts::of(*w));
        speed_fields(ui, ctx, p, &units.texts, words);
        ui.add_space(4.0);
        speed_modes(ui, ctx, p);
        ui.add_space(4.0);
        let plan = plan.get(PlanView::key(ctx.draft, mode), |(_, _, basis)| {
            PlanView::of(ctx.draft, *basis)
        });
        speed_chart(ui, ctx, p, plan, &units.bpm);
    });
}

/// Um campo numérico do speed trainer (caixa com stepper). Os BPMs aparecem arredondados
/// (o preset pode ter 2 casas: ♩. = 33,33 mostra 33).
struct SpeedField<'a> {
    labels: &'a StepperLabels,
    unit: &'a str,
    range: (i32, i32),
    step: i32,
    enabled: bool,
    value: i32,
    changed: bool,
}

impl<'a> SpeedField<'a> {
    fn new(labels: &'a StepperLabels, unit: &'a str, range: (i32, i32), value: i32) -> Self {
        Self {
            labels,
            unit,
            range,
            step: 1,
            enabled: true,
            value,
            changed: false,
        }
    }

    fn show(&mut self, ui: &mut Ui, p: &Palette) {
        field_box(ui, p, self.labels.caption(), self.unit, |ui| {
            // Bloqueado só pelo treinador tocando (o “BPM inicial”): os botões dizem por quê
            // (U6-3).
            self.changed = Stepper::new(self.labels, self.range.0, self.range.1)
                .step(self.step)
                .enabled(self.enabled)
                .disabled_hint(BpmNudges::LOCKED_HINT)
                .show(ui, p, &mut self.value);
        });
    }
}

/// BPM inicial (= BPM do preset, D11), alvo, incremento e “a cada”; `units` são as
/// unidades dos três campos de BPM ([`BpmFieldUnits`]) e `words`, o que o “a cada” conta.
fn read_speed_fields<'a>(
    ctx: &ScreenContext<'_, '_>,
    units: &'a [String; 3],
    words: &'a ModeTexts,
) -> [SpeedField<'a>; 4] {
    let t = &ctx.draft.trainer;
    // A faixa do BPM é a do domain.
    #[allow(clippy::cast_possible_truncation)]
    let bpm_range = (Bpm::MIN as i32, Bpm::MAX as i32);
    let [start_unit, target_unit, step_unit] = units;
    [
        SpeedField {
            step: 5,
            enabled: !ctx.view.trainer_locked,
            ..SpeedField::new(
                &START_BPM,
                start_unit,
                bpm_range,
                i32::from(ctx.draft.bpm.rounded()),
            )
        },
        SpeedField {
            step: 5,
            ..SpeedField::new(
                &TARGET_BPM,
                target_unit,
                bpm_range,
                i32::from(t.target.rounded()),
            )
        },
        SpeedField::new(&STEP, step_unit, (StepBpm::MIN, StepBpm::MAX), t.step.get()),
        SpeedField::new(
            &words.every,
            words.word.noun().plural(),
            (EveryBars::MIN, EveryBars::MAX),
            t.every_bars.get(),
        ),
    ]
}

fn write_speed_fields(ctx: &mut ScreenContext<'_, '_>, fields: &[SpeedField<'_>; 4]) {
    let [start, target, step, every] = fields;
    let t = &mut ctx.draft.trainer;
    if target.changed {
        t.target = Bpm::new(f64::from(target.value));
    }
    if step.changed {
        t.step = StepBpm::new(step.value);
    }
    if every.changed {
        t.every_bars = EveryBars::new(every.value);
    }
    if start.changed {
        ctx.draft.bpm = Bpm::new(f64::from(start.value));
    }
}

/// Os quatro campos numa linha (janela larga) ou em 2×2.
fn speed_fields(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    units: &[String; 3],
    words: &ModeTexts,
) {
    let per_row = if ui.available_width() >= FOUR_FIELDS_MIN {
        4
    } else {
        2
    };
    let mut fields = read_speed_fields(ctx, units, words);
    for row in fields.chunks_mut(per_row) {
        ui.columns(per_row, |cols| {
            for (col, field) in cols.iter_mut().zip(row.iter_mut()) {
                field.show(col, p);
            }
        });
    }
    write_speed_fields(ctx, &fields);
}

fn speed_modes(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    let t = &mut ctx.draft.trainer;
    // Duas linhas fixas (modo e ação final): nada quebra no meio de um grupo.
    ui.horizontal(|ui| {
        caption(ui, p, "Modo");
        for (m, name) in RampMode::ALL.into_iter().zip(RAMP_NAMES.iter()) {
            if Chip::new(m.label())
                .accessible(name)
                .selected(t.ramp == m)
                .show(ui, p)
                .clicked()
            {
                t.ramp = m;
            }
        }
    });
    ui.horizontal(|ui| {
        caption(ui, p, "Ao terminar");
        for (f, name) in FinishAction::ALL.into_iter().zip(FINISH_NAMES.iter()) {
            if Chip::new(f.label())
                .accessible(name)
                .selected(t.on_finish == f)
                .show(ui, p)
                .clicked()
            {
                t.on_finish = f;
            }
        }
    });
}

/// Posição atual no programa (em compassos), se o treinador está tocando
/// (`AppView::trainer_locked`, U10-4): a do motor (`VisualState::trainer_pos`, a regra e
/// os tempos em que a rampa avaliou; U9-8), sem ponto na contagem.
fn trainer_position(view: &AppView<'_>) -> Option<f64> {
    view.trainer_locked
        .then(|| view.visual.trainer_pos(view.preset.mode))
        .flatten()
        .map(domain::TrainerPos::bars)
}

/// Gráfico do programa e o resumo; `bpm` é a unidade dos BPMs (“BPM (♩.)” no pontuado).
fn speed_chart(ui: &mut Ui, ctx: &ScreenContext<'_, '_>, p: &Palette, plan: &PlanView, bpm: &str) {
    let position = trainer_position(ctx.view);
    egui::Frame::new()
        .fill(p.sidebar)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            TrainerChart {
                plan: &plan.plan,
                curve: &plan.curve,
                axis: &plan.axis,
                noun: plan.noun,
                bpm,
            }
            .show(ui, p, position);
            hint(ui, p, &plan.summary);
        });
}

/// Card do gap click (P4): nada quebra em várias linhas — os dois steppers numa linha e
/// os três tipos de silêncio num controle segmentado da largura da coluna.
fn gap_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut TrainerTexts) {
    let on = ctx.draft.gap.enabled;
    // Na poli o gap cala ciclos (U11-3) e não há subdivisões (U12-2).
    let words = texts.words(ctx.bar_word());
    let [play_labels, mute_labels] = &words.gap;
    Card::new().active(on).show(ui, p, |ui| {
        let g = &mut ctx.draft.gap;
        card_header(
            ui,
            p,
            "gap",
            "Gap click",
            &words.gap_help,
            &mut g.enabled,
            "Ativar gap click",
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (k, (label, labels, value)) in [
                ("Tocar", play_labels, &mut g.play),
                ("Mudo", mute_labels, &mut g.mute),
            ]
            .into_iter()
            .enumerate()
            {
                if k > 0 {
                    ui.add_space(12.0);
                }
                caption(ui, p, label);
                let mut n = value.get();
                if Stepper::new(labels, GapBars::MIN, GapBars::MAX)
                    .value_width(32.0)
                    .show(ui, p, &mut n)
                {
                    *value = GapBars::new(n);
                }
            }
        });
        gap_strip(ui, p, g, words.gap_nouns);
        caption(ui, p, "No silêncio");
        let selected = GapKind::ALL.iter().position(|k| *k == g.kind);
        let mut kinds = Segmented::new(&GAP_KIND_SEGMENTS, selected);
        if let Some(why) = words.gap_kinds {
            kinds = kinds.hint(why);
        }
        if let Some(i) = kinds.show(ui, p)
            && let Some(kind) = GapKind::ALL.get(i)
        {
            g.kind = *kind;
        }
    });
}

fn random_card(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut TrainerTexts,
) {
    let on = ctx.draft.random_mute.get() > 0;
    Card::new().active(on).show(ui, p, |ui| {
        HeaderBar::new(ui, "aleatorio").left_min(180.0).show(
            ui,
            |ui| {
                card_title(ui, p, "Silêncio aleatório");
            },
            |ui| state_badge(ui, p, on),
        );
        ui.horizontal(|ui| {
            #[allow(clippy::cast_precision_loss)]
            let mut v = ctx.draft.random_mute.get() as f32;
            let w = ui.available_width() - 56.0;
            #[allow(clippy::cast_precision_loss)]
            let range = RandomMute::MIN as f32..=RandomMute::MAX as f32;
            if Slider::new("Probabilidade de silêncio", range)
                .step(5.0)
                .width(w)
                .show(ui, p, &mut v)
                .changed()
            {
                #[allow(clippy::cast_possible_truncation)]
                let pct = v.round() as i32;
                ctx.draft.random_mute = RandomMute::new(pct);
            }
            ui.label(
                RichText::new(texts.random(ctx.draft.random_mute.get()))
                    .font(bold(15.0))
                    .color(p.text),
            );
        });
        let help = texts.words(ctx.bar_word()).random_help;
        hint(ui, p, help);
    });
}

fn timer_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut TrainerTexts) {
    let remaining = ctx.view.timer_remaining;
    let on = ctx.draft.timer.enabled;
    Card::new().active(on).show(ui, p, |ui| {
        let timer = &mut ctx.draft.timer;
        card_header(
            ui,
            p,
            "timer",
            "Timer do exercício",
            "",
            &mut timer.enabled,
            "Ativar timer do exercício",
        );
        ui.horizontal(|ui| {
            // Editável com o timer desligado, como os campos das outras rotinas (U7-5).
            let mut minutes = timer.minutes.get();
            if Stepper::new(&TIMER, TimerMinutes::MIN, TimerMinutes::MAX).show(ui, p, &mut minutes)
            {
                timer.minutes = TimerMinutes::new(minutes);
            }
            caption(ui, p, "min");
            if let Some(left) = remaining.filter(|_| timer.enabled) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(texts.remaining(left))
                            .font(bold(22.0))
                            .color(p.text),
                    );
                });
            }
        });
        hint(ui, p, &texts.words(ctx.bar_word()).timer_help);
    });
}

#[cfg(test)]
mod tests {
    use application::view::{Flash, VisualState};
    use domain::AccentLevel;

    use super::*;
    use crate::testkit::{
        ScreenHarness, ViewTweak, controller, controller_editing, node_ids_labeled, nodes,
        nodes_labeled, numeric_value, with_context,
    };

    impl crate::testkit::ScreenKind for TrainerScreen {
        const ID: Option<crate::router::ScreenId> = Some(crate::router::ScreenId::Trainer);
    }

    /// A chave do programa de `preset` descrito no modo dele.
    fn plan_key(preset: &Preset) -> PlanKey {
        PlanView::key(preset, preset.mode)
    }

    /// O programa de `preset` descrito no modo dele.
    fn plan_of(preset: &Preset) -> PlanView {
        PlanView::of(preset, PlanBasis::of(preset, preset.mode))
    }

    #[test]
    fn plan_is_recomputed_only_when_its_inputs_change() {
        let mut cache: Keyed<PlanKey, PlanView> = Keyed::default();
        let mut plan = |preset: &Preset| {
            cache
                .get(plan_key(preset), |_| plan_of(preset))
                .curve
                .as_ptr()
        };
        let mut preset = Preset::default();
        preset.trainer.enabled = true;
        let first = plan(&preset);
        preset.notes = "não muda o programa".to_owned();
        assert_eq!(plan(&preset), first, "mesma curva");
        preset.bpm = Bpm::new(preset.bpm.value() + 10.0);
        assert_ne!(plan(&preset), first, "BPM novo recalcula");
    }

    /// Na polirritmia o ciclo conta como compasso: com a 3:2 de referência B (ciclo de 2
    /// tempos) a duração estimada é a metade da do 4/4, o resumo diz a proporção, e o modo e
    /// a forma da poli fazem parte da chave do cache (E10-1).
    #[test]
    fn poly_summary_counts_the_cycle_and_names_the_ratio() {
        let mut meter = Preset::default();
        meter.trainer.enabled = true;
        meter.trainer.target = Bpm::new(meter.bpm.value() + 20.0);
        let mut poly = meter.clone();
        poly.mode = PlaybackMode::Poly;
        assert_eq!(poly.poly.ratio_label(), "3:2");
        assert_eq!(poly.poly.cycle_beats(), 2, "referência B");
        let summary = plan_of(&meter).summary;
        assert!(summary.ends_with(" em 4/4"), "{summary}");
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let half = (meter.trainer_estimated_seconds_in(PlaybackMode::Meter) / 2.0).round() as u64;
        let summary = plan_of(&poly).summary;
        assert!(
            summary.ends_with(&format!("≈ {} em 3:2", mmss(half))),
            "{summary}"
        );
        let mut cache: Keyed<PlanKey, PlanView> = Keyed::default();
        let mut text = |preset: &Preset| {
            cache
                .get(plan_key(preset), |_| plan_of(preset))
                .summary
                .clone()
        };
        assert!(text(&meter).ends_with("4/4"));
        assert!(text(&poly).ends_with("3:2"), "o modo muda a chave");
        poly.poly.a.pulses = domain::poly::Pulses::new(5);
        assert!(text(&poly).ends_with("5:2"), "a forma da poli muda a chave");
    }

    /// O eixo (“compasso 1” … “compasso N”) vem pronto do programa em cache, com o total
    /// dele (U9-10); na poli, “ciclo 1” … “ciclo N” (U11-3).
    #[test]
    fn axis_labels_are_cached_with_the_plan() {
        let mut cache: Keyed<PlanKey, PlanView> = Keyed::default();
        let mut preset = Preset::default();
        preset.trainer.enabled = true;
        let total = preset.trainer_plan().total_bars();
        let view = cache.get(plan_key(&preset), |_| plan_of(&preset));
        assert_eq!(
            view.axis,
            ["compasso 1".to_owned(), format!("compasso {total}")]
        );
        let first = view.axis[1].as_ptr();
        let again = cache.get(plan_key(&preset), |_| plan_of(&preset));
        assert_eq!(again.axis[1].as_ptr(), first, "sem montar de novo");
        preset.mode = PlaybackMode::Poly;
        let poly = cache.get(plan_key(&preset), |_| plan_of(&preset));
        assert_eq!(
            poly.axis,
            ["ciclo 1".to_owned(), format!("ciclo {total}")],
            "o modo muda a chave"
        );
    }

    /// O texto do status, pela chave dele, no contexto da tela sobre `view`.
    fn status_of(view: &AppView<'_>) -> String {
        with_context(view, crate::router::ScreenId::Trainer.play_mode(), |c| {
            StatusKey::of(c).text(view.preset)
        })
    }

    #[test]
    fn status_tells_what_to_do_when_stopped() {
        let ctl = controller();
        let now = std::time::Instant::now();
        let view = ctl.view(now);
        assert_eq!(status_of(&view), "Nenhuma rotina ligada · ligue uma abaixo");
        let mut preset = view.preset.clone();
        preset.gap.enabled = true;
        preset.timer.enabled = true;
        let ready = status_of(&AppView {
            preset: &preset,
            ..ctl.view(now)
        });
        assert_eq!(ready, "2 rotinas ligadas · aperte Play ou Espaço");
    }

    /// O status e a dica dele só são refeitos quando a chave muda, e o tempo que falta no
    /// timer e a probabilidade do silêncio aleatório também (U6-5).
    #[test]
    fn status_and_values_are_rebuilt_only_on_change() {
        let ctl = controller();
        let now = std::time::Instant::now();
        let mut texts = TrainerTexts::default();
        let mut status = |view: &AppView<'_>| {
            with_context(view, None, |c| {
                let (status, names) = texts.status(c);
                (status.as_ptr(), names.as_ptr())
            })
        };
        let first = status(&ctl.view(now));
        assert_eq!(status(&ctl.view(now)), first);
        let remaining = texts.remaining(Duration::from_secs(75)).as_ptr();
        assert_eq!(
            texts.remaining(Duration::from_millis(74_400)).as_ptr(),
            remaining,
            "mesmo segundo começado"
        );
        assert_eq!(texts.remaining(Duration::from_secs(74)), "01:14");
        let random = texts.random(30).as_ptr();
        assert_eq!(texts.random(30).as_ptr(), random, "mesma porcentagem");
        assert_eq!(texts.random(35), "35%");
    }

    /// O resumo do programa e o status concordam em número: “1 degrau · 1 compasso”,
    /// “próximo degrau em 1 compasso”, “2 compassos” (U7-1).
    #[test]
    fn summary_and_status_agree_in_number() {
        let mut preset = Preset::default();
        preset.trainer.target = preset.bpm;
        preset.trainer.every_bars = EveryBars::new(1);
        let summary = plan_of(&preset).summary;
        assert!(summary.starts_with("1 degrau · 1 compasso · "), "{summary}");
        preset.trainer.every_bars = EveryBars::new(2);
        preset.trainer.target = Bpm::new(preset.bpm.value() + f64::from(preset.trainer.step.get()));
        let summary = plan_of(&preset).summary;
        assert!(
            summary.starts_with("2 degraus · 4 compassos · "),
            "{summary}"
        );
        let next = |next| {
            StatusKey::Trainer {
                bar: 1,
                bpm: 60,
                next,
                unit: None,
                word: BarWord::of(PlaybackMode::Meter),
            }
            .text(&preset)
        };
        assert_eq!(
            next(1),
            "Compasso 1 · Agora 60 BPM · próximo degrau em 1 compasso"
        );
        assert_eq!(
            next(2),
            "Compasso 1 · Agora 60 BPM · próximo degrau em 2 compassos"
        );
    }

    /// O tempo que falta no timer conta o segundo começado (U7-6).
    #[test]
    fn timer_countdown_rounds_up() {
        let mut texts = TrainerTexts::default();
        assert_eq!(texts.remaining(Duration::from_millis(299_200)), "05:00");
        assert_eq!(texts.remaining(Duration::from_millis(400)), "00:01");
        assert_eq!(texts.remaining(Duration::from_secs(60)), "01:00");
        assert_eq!(texts.remaining(Duration::ZERO), "00:00");
    }

    /// Os minutos do timer são editáveis com o timer desligado, como os campos das
    /// outras rotinas (U7-5), e os steppers de rótulo curto dizem o contexto no nome
    /// falado, com o rótulo visível curto (U7-7).
    #[test]
    fn steppers_are_editable_and_named_with_context() {
        let ctl = controller();
        assert!(!ctl.view(std::time::Instant::now()).preset.timer.enabled);
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for name in [
            "Aumentar minutos do timer",
            "Aumentar compassos por degrau",
            "Diminuir compassos por degrau",
            "Aumentar incremento de BPM por degrau",
            "Diminuir incremento de BPM por degrau",
        ] {
            assert_eq!(
                crate::testkit::is_disabled(&out, name),
                Some(false),
                "{name}"
            );
        }
        assert!(numeric_value(&out, "compassos por degrau").is_some());
        assert!(numeric_value(&out, "incremento de BPM por degrau").is_some());
        for caption in ["A cada", "Incremento"] {
            assert_eq!(nodes_labeled(&out, caption).len(), 1, "{caption} visível");
        }
        assert!(nodes_labeled(&out, "Aumentar A cada").is_empty());
        let actions = h.click(nodes_labeled(&out, "Aumentar minutos do timer")[0]);
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, application::AppAction::EditPreset(_))),
            "{actions:?}"
        );
    }

    /// Os chips de modo e de ação final dizem o grupo no nome falado; o selecionado
    /// continua marcado (U9-3).
    #[test]
    fn mode_and_finish_chips_say_their_group() {
        let mut h = ScreenHarness::new(controller(), TrainerScreen::default(), 1004.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for name in [
            "Modo: degraus",
            "Modo: rampa contínua",
            "Modo: sobe e desce",
            "Ao terminar: manter",
            "Ao terminar: parar",
            "Ao terminar: recomeçar",
        ] {
            assert_eq!(nodes_labeled(&out, name).len(), 1, "{name}");
        }
        assert_eq!(
            crate::testkit::is_selected(&out, "Modo: degraus"),
            Some(true)
        );
        assert!(
            nodes_labeled(&out, "Parar").is_empty(),
            "sem o rótulo solto"
        );
    }

    /// O card-guia “Como usar” fica logo abaixo do cabeçalho, antes dos cards (Q4).
    #[test]
    fn guide_sits_between_the_header_and_the_cards() {
        let mut h = ScreenHarness::new(controller(), TrainerScreen::default(), 1004.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let guide = nodes_labeled(&out, GUIDE_TITLE);
        assert_eq!(guide.len(), 1);
        let title = nodes_labeled(&out, "Treinador")[0];
        let first_card = nodes_labeled(&out, "Aumento progressivo de BPM")[0];
        assert!(guide[0].top() > title.bottom() && guide[0].bottom() < first_card.top());
        for step in GUIDE_STEPS {
            assert_eq!(nodes_labeled(&out, step).len(), 1, "{step}");
        }
        let note = nodes_labeled(&out, GUIDE_NOTE);
        assert_eq!(note.len(), 1);
        assert!(
            note[0].bottom() - guide[0].top() < 80.0,
            "compacto: {guide:?} {note:?}"
        );
    }

    /// O ponto do gráfico é a posição do motor (`TrainerPos`, com os tempos em que a
    /// rampa avaliou), não a fração do compasso ao vivo; sem tocar, ou na contagem, não há
    /// ponto (U9-8).
    #[test]
    fn chart_position_is_the_engine_position() {
        let ctl = controller_editing(|p| p.trainer.enabled = true);
        let flash = Flash {
            index: 3,
            sub: 0,
            at: std::time::Instant::now(),
            level: AccentLevel::Normal,
            muted: false,
        };
        let state = VisualState {
            beat: Some(flash),
            trainer_bar: 2,
            trainer_beats: 4,
            beats_in_bar: 5,
            ..VisualState::default()
        };
        let mut view = ctl.view(std::time::Instant::now());
        view.visual = &state;
        assert_eq!(trainer_position(&view), None, "parado");
        view.playing = true;
        assert_eq!(
            trainer_position(&view),
            None,
            "tocando sem o treinador no controle"
        );
        view.trainer_locked = true;
        let at = trainer_position(&view).expect("tocando");
        assert!((at - 2.75).abs() < 1e-9, "3/4 dos tempos da rampa: {at}");
        let counting = VisualState {
            count_in: true,
            ..state.clone()
        };
        view.visual = &counting;
        assert_eq!(trainer_position(&view), None, "na contagem");
    }

    /// Tocando no compasso `bar` (o treinador no mesmo compasso).
    fn playing_at(bar: u32) -> ViewTweak {
        let flash = Flash {
            index: 0,
            sub: 0,
            at: std::time::Instant::now(),
            level: AccentLevel::Accent,
            muted: false,
        };
        ViewTweak {
            playing: Some(true),
            visual: Some(VisualState {
                beat: Some(flash),
                bar,
                trainer_bar: bar,
                bars_to_next: 3,
                bpm: 120.0,
                beats_in_bar: 4,
                sounded: true,
                ..VisualState::default()
            }),
            ..ViewTweak::default()
        }
    }

    /// Tocando no compasso `bar` com o treinador no controle do BPM.
    fn locked_at(bar: u32) -> ViewTweak {
        ViewTweak {
            trainer_locked: Some(true),
            ..playing_at(bar)
        }
    }

    /// O status do treinador segue a leitura do app (`AppView::trainer_locked`), não uma
    /// cópia da regra: com o treinador ligado mas fora do controle, é o status livre (U10-4).
    #[test]
    fn status_follows_the_trainer_lock_of_the_view() {
        let ctl = controller_editing(|p| p.trainer.enabled = true);
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        let status = |out: &egui::FullOutput, prefix: &str| {
            crate::testkit::nodes_where(out, |l| l.starts_with(prefix)).len()
        };
        h.frame_with(&playing_at(0));
        let out = h.frame_with(&playing_at(0)).1;
        assert_eq!(status(&out, "Compasso 1 · 120 BPM"), 1, "livre");
        let out = h.frame_with(&locked_at(0)).1;
        assert_eq!(status(&out, "Compasso 1 · Agora 120 BPM"), 1, "treinador");
    }

    /// Tocando antes do 1º tick da geração corrente (`ScreenContext::has_sounded`, U13-1),
    /// o status não inventa “Compasso 1 · <BPM do rascunho>”: “Contagem…” com a contagem
    /// do preset, “Iniciando…” sem ela. Depois, no mesmo harness, o compasso anda no texto
    /// com os ticks.
    #[test]
    fn status_waits_for_the_first_tick() {
        let tick_less = ViewTweak {
            playing: Some(true),
            visual: Some(VisualState::default()),
            ..ViewTweak::default()
        };
        let status = |out: &egui::FullOutput, text: &str| nodes_labeled(out, text).len();
        let starts = |out: &egui::FullOutput, prefix: &str| {
            crate::testkit::nodes_where(out, |l| l.starts_with(prefix)).len()
        };
        for (count_in, text) in [(true, "Contagem…"), (false, "Iniciando…")] {
            let ctl = controller_editing(|p| p.count_in = count_in);
            let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
            h.frame_with(&tick_less);
            let out = h.frame_with(&tick_less).1;
            assert_eq!(starts(&out, "Compasso "), 0, "sem tick, sem compasso");
            assert_eq!(status(&out, text), 1, "{text}");
            for bar in 0..=2 {
                let out = h.frame_with(&playing_at(bar)).1;
                let text = format!("Compasso {} · 120 BPM", bar + 1);
                assert_eq!(starts(&out, &text), 1, "{text}");
            }
        }
    }

    /// A ~950 px de janela (a área da tela tem 950 − barra − margens), o status que muda a
    /// cada compasso não faz o cabeçalho alternar de arranjo nem muda os ids (U2-6).
    #[test]
    fn dynamic_status_keeps_the_header_arrangement_and_ids() {
        let width = 950.0 - crate::widgets::chrome::SIDEBAR_WIDTH - 56.0;
        let mut h = ScreenHarness::new(controller(), TrainerScreen::default(), width, 900.0);
        let mut seen = Vec::new();
        for tweak in [
            ViewTweak::default(),
            playing_at(0),
            playing_at(9),
            playing_at(99),
            playing_at(999),
        ] {
            let mut out = h.frame_with(&tweak).1;
            for _ in 0..3 {
                out = h.frame_with(&tweak).1;
            }
            let switch = node_ids_labeled(&out, "Ativar gap click");
            assert_eq!(switch.len(), 1);
            let title = nodes_labeled(&out, "Treinador")[0];
            let play = nodes(&out)
                .into_iter()
                .find(|n| {
                    n.label
                        .as_deref()
                        .is_some_and(|l| l.contains("metrônomo (Espaço)"))
                })
                .map(|n| n.rect)
                .expect("play no cabeçalho");
            let single = (play.center().y - title.center().y).abs() < 30.0;
            seen.push((single, switch[0]));
        }
        assert!(
            seen.windows(2).all(|w| w[0] == w[1]),
            "arranjo e ids estáveis: {seen:?}"
        );
    }

    /// No pontuado, a linha do programa diz “em 6/8 (♩.)” sem parênteses aninhados e os
    /// campos de BPM dizem a unidade; o BPM fracionário do preset aparece arredondado
    /// (U5-8).
    #[test]
    fn speed_trainer_names_the_dotted_unit() {
        let ctl = controller_editing(|p| {
            p.choose_signature(domain::TimeSignature::new(6, 8));
            p.bpm = Bpm::new(33.33);
            p.trainer.enabled = true;
        });
        let view = ctl.view(std::time::Instant::now());
        let plan = view.preset.trainer_plan();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let total = view
            .preset
            .trainer_estimated_seconds_in(PlaybackMode::Meter)
            .round() as u64;
        let line = format!(
            "{} degraus · {} compassos · ≈ {} em 6/8 (♩.)",
            plan.steps() + 1,
            plan.total_bars(),
            mmss(total)
        );
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(nodes_labeled(&out, &line).len(), 1, "{line}");
        for unit in ["BPM (♩.) do preset", "BPM (♩.)", "BPM (♩.) por degrau"] {
            assert_eq!(nodes_labeled(&out, unit).len(), 1, "{unit}");
        }
        assert_eq!(
            numeric_value(&out, "BPM inicial"),
            Some(33.0),
            "arredondado"
        );
        // Na figura, as unidades de sempre.
        let mut h = ScreenHarness::new(controller(), TrainerScreen::default(), 1004.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for unit in ["BPM do preset", "BPM", "BPM por degrau"] {
            assert_eq!(nodes_labeled(&out, unit).len(), 1, "{unit}");
        }
    }

    #[test]
    fn field_units_are_rebuilt_only_when_the_unit_changes() {
        let mut cache: Keyed<Option<BeatUnit>, BpmFieldUnits> = Keyed::default();
        let unit = domain::Meter::default().unit();
        let first = cache.get(Some(unit), |u| BpmFieldUnits::of(*u)).texts[0].as_ptr();
        assert_eq!(
            cache.get(Some(unit), |_| unreachable!()).texts[0].as_ptr(),
            first
        );
        let dotted =
            domain::Meter::new(domain::TimeSignature::new(6, 16), domain::Pulse::Dotted).unit();
        assert_eq!(
            cache.get(Some(dotted), |u| BpmFieldUnits::of(*u)).texts[1],
            "BPM (♪.)"
        );
        assert_eq!(
            cache.get(None, |u| BpmFieldUnits::of(*u)).texts[0],
            "BPM do preset"
        );
        assert_eq!(BpmFieldUnits::word(Some(unit)), "BPM");
        assert_eq!(
            BpmFieldUnits::word(None),
            "BPM",
            "poli: pulsos da referência"
        );
    }

    /// Com o preset em poli e a fórmula em 6/8 pontuado, a tela descreve o modo que o Play
    /// e o Espaço dela tocam (U11-1): parada, o Compasso (campos “BPM (♩.)”, resumo
    /// “compassos … em 6/8 (♩.)”, “A cada … compassos”); tocando a poli, a poli — o BPM conta
    /// os pulsos da referência (só “BPM”, U10-8) e o programa conta ciclos (“ciclos … em
    /// 3:2”, “Ciclo 1”, “ciclos por degrau”, U11-3).
    #[test]
    fn poly_trainer_texts_follow_the_described_mode() {
        let ctl = crate::testkit::controller_in(PlaybackMode::Poly, |p| {
            p.choose_signature(domain::TimeSignature::new(6, 8));
            p.bpm = Bpm::new(60.0);
            p.trainer.enabled = true;
            p.trainer.target = Bpm::new(80.0);
        });
        let view = ctl.view(std::time::Instant::now());
        assert_eq!(view.preset.mode, PlaybackMode::Poly);
        assert!(
            view.preset.measure().meter().unit().is_dotted(),
            "6/8 pontuado"
        );
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        let where_ = |out: &egui::FullOutput, f: &dyn Fn(&str) -> bool| {
            crate::testkit::nodes_where(out, |l| f(l)).len()
        };
        // Parada: o Compasso, o modo do Play e do Espaço da tela.
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for unit in ["BPM (♩.) do preset", "BPM (♩.)", "BPM (♩.) por degrau"] {
            assert_eq!(nodes_labeled(&out, unit).len(), 1, "{unit}");
        }
        assert_eq!(
            where_(&out, &|l| l
                .starts_with("Programa do treinador: de 60 a 80 BPM (♩.) em ")
                && l.ends_with(" compassos")),
            1,
            "gráfico no Compasso"
        );
        assert_eq!(
            where_(&out, &|l| l.contains(" compassos · ")
                && l.ends_with(" em 6/8 (♩.)")),
            1,
            "resumo na fórmula"
        );
        assert!(numeric_value(&out, "compassos por degrau").is_some());
        assert_eq!(
            nodes_labeled(&out, "compassos").len(),
            1,
            "unidade do “A cada”"
        );
        assert_eq!(
            crate::testkit::buttons_labeled(&out, "Iniciar metrônomo (Espaço)").len(),
            1,
            "o Play promete o Espaço: os dois tocam o Compasso"
        );
        // Tocando a poli: a poli.
        let playing = poly_playing();
        h.frame_with(&playing);
        let out = h.frame_with(&playing).1;
        for unit in ["BPM do preset", "BPM", "BPM por degrau"] {
            assert_eq!(nodes_labeled(&out, unit).len(), 1, "{unit}");
        }
        assert_eq!(
            where_(&out, &|l| l.contains("(♩.)")),
            0,
            "sem a unidade da fórmula"
        );
        assert_eq!(
            where_(&out, &|l| l
                .starts_with("Programa do treinador: de 60 a 80 BPM em ")
                && l.ends_with(" ciclos")),
            1,
            "gráfico em ciclos com “BPM”"
        );
        assert_eq!(
            where_(&out, &|l| l.contains(" ciclos · ")
                && l.ends_with(" em 3:2")),
            1,
            "resumo pela proporção"
        );
        assert!(numeric_value(&out, "ciclos por degrau").is_some());
        assert_eq!(
            nodes_labeled(&out, "ciclos").len(),
            1,
            "unidade do “A cada”"
        );
        assert_eq!(
            where_(&out, &|l| l
                .starts_with("Ciclo 1 · Agora 60 BPM · próximo degrau em ")
                && l.ends_with(" ciclos")),
            1,
            "status em ciclos"
        );
        assert!(
            numeric_value(&out, "ciclos tocados").is_some(),
            "gap em ciclos"
        );
        assert_eq!(
            where_(&out, &|l| l.contains(" ciclos mudos, em repetição")),
            1,
            "faixa do gap em ciclos"
        );
    }

    /// As ajudas do gap, do silêncio aleatório e do timer falam do modo descrito (U12-2):
    /// parada (o Compasso do Play da tela), compassos, tempos e subdivisões; tocando a
    /// poli, ciclos e pulsos das camadas, e os tipos de silêncio dizem o que fazem sem
    /// subdivisões (§4.6.4). Os textos ficam em cache por modo.
    #[test]
    fn trainer_help_follows_the_described_mode() {
        let ctl = crate::testkit::controller_in(PlaybackMode::Poly, |p| p.trainer.enabled = true);
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        let meter = [
            "Compassos mudos treinam o tempo interno.",
            ModeTexts::METER_RANDOM,
            "Conta a partir do 1º compasso após a contagem; ao terminar, para e avisa.",
        ];
        let poly = [
            "Ciclos mudos treinam o tempo interno.",
            ModeTexts::POLY_RANDOM,
            "Conta a partir do 1º ciclo após a contagem; ao terminar, para e avisa.",
        ];
        let kinds = |out: &egui::FullOutput| {
            ["Tudo mudo", "Só subdivisões", "Só o tempo 1"]
                .map(|kind| crate::testkit::description_of(out, kind))
        };
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        for text in meter {
            assert_eq!(nodes_labeled(&out, text).len(), 1, "{text}");
        }
        assert_eq!(kinds(&out), [None, None, None], "no Compasso, o nome basta");
        let playing = poly_playing();
        h.frame_with(&playing);
        let out = h.frame_with(&playing).1;
        for text in poly {
            assert_eq!(nodes_labeled(&out, text).len(), 1, "{text}");
        }
        for text in meter {
            assert!(nodes_labeled(&out, text).is_empty(), "{text}");
        }
        let why = Some(ModeTexts::POLY_GAP_KINDS.to_owned());
        assert_eq!(kinds(&out), [why.clone(), why.clone(), why]);
        let builds = h.screen.texts.words.builds();
        h.frame_with(&playing);
        assert_eq!(h.screen.texts.words.builds(), builds, "em cache pelo modo");
    }

    /// Tocando a poli com o treinador no controle, no ciclo 1 (3 até o próximo degrau).
    fn poly_playing() -> ViewTweak {
        let mut tweak = locked_at(0);
        if let Some(visual) = tweak.visual.as_mut() {
            visual.bpm = 60.0;
        }
        tweak
    }

    /// O Play da tela e o Espaço tocam o mesmo modo (o Compasso, RF-28), qualquer que seja
    /// o do preset, e o programa parado descreve esse modo: a duração estimada e o resumo
    /// são os do Compasso, não os da poli do preset (U11-1, U11-7).
    #[test]
    fn stopped_trainer_describes_what_play_and_space_play() {
        let ctl = crate::testkit::controller_in(PlaybackMode::Poly, |p| {
            p.trainer.enabled = true;
            p.trainer.target = Bpm::new(p.bpm.value() + 20.0);
        });
        let preset = ctl.view(std::time::Instant::now()).preset.clone();
        let space = crate::router::ScreenId::Trainer.play_mode();
        assert_eq!(space, Some(PlaybackMode::Meter), "Espaço nesta tela");
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        h.frame();
        let (_, out) = h.frame_with(&ViewTweak::default());
        let play = crate::testkit::buttons_labeled(&out, "Iniciar metrônomo (Espaço)");
        assert_eq!(play.len(), 1);
        let actions = h.click(play[0]);
        assert!(
            actions.contains(&application::AppAction::Play(PlaybackMode::Meter)),
            "o botão toca o modo do Espaço: {actions:?}"
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let meter = preset
            .trainer_estimated_seconds_in(PlaybackMode::Meter)
            .round() as u64;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let poly = preset
            .trainer_estimated_seconds_in(PlaybackMode::Poly)
            .round() as u64;
        assert_ne!(meter, poly, "o cenário distingue os modos");
        let summary = format!("≈ {} em {}", mmss(meter), preset.measure().meter().label());
        assert_eq!(
            crate::testkit::nodes_where(&out, |l| l.ends_with(&summary)).len(),
            1,
            "{summary}"
        );
    }

    /// Tocando 6/8 pontuado, os campos de BPM bloqueados pelo treinador dizem por quê nos
    /// botões (U6-3); o “BPM alvo” continua livre.
    #[test]
    fn locked_start_field_says_why() {
        let ctl = controller_editing(|p| {
            p.trainer.enabled = true;
        });
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        let tweak = locked_at(3);
        h.frame_with(&tweak);
        let out = h.frame_with(&tweak).1;
        for name in ["Diminuir BPM inicial", "Aumentar BPM inicial"] {
            assert_eq!(
                crate::testkit::is_disabled(&out, name),
                Some(true),
                "{name}"
            );
            assert_eq!(
                crate::testkit::description_of(&out, name).as_deref(),
                Some(BpmNudges::LOCKED_HINT),
                "{name}"
            );
        }
        assert_eq!(
            crate::testkit::is_disabled(&out, "Aumentar BPM alvo"),
            Some(false)
        );
    }

    /// No pontuado, o status do cabeçalho e o gráfico do programa dizem a unidade do BPM
    /// (“Agora 60 BPM (♩.)”, “de 60 a 80 BPM (♩.)”); na figura, só “BPM” (U6-4).
    #[test]
    fn status_and_chart_name_the_dotted_unit() {
        let dotted = domain::Meter::new(domain::TimeSignature::new(6, 8), domain::Pulse::Dotted);
        let ctl = controller_editing(|p| {
            p.choose_signature(domain::TimeSignature::new(6, 8));
            p.bpm = Bpm::new(60.0);
            p.trainer.enabled = true;
            p.trainer.target = Bpm::new(80.0);
        });
        let mut h = ScreenHarness::new(ctl, TrainerScreen::default(), 1004.0, 900.0);
        let mut tweak = locked_at(0);
        if let Some(visual) = tweak.visual.as_mut() {
            visual.bpm = 60.0;
            visual.meter = dotted;
            visual.beats_in_bar = 2;
        }
        h.frame_with(&tweak);
        let out = h.frame_with(&tweak).1;
        assert_eq!(
            nodes_labeled(
                &out,
                "Compasso 1 · Agora 60 BPM (♩.) · próximo degrau em 3 compassos"
            )
            .len(),
            1
        );
        let chart = crate::testkit::nodes_where(&out, |l| {
            l.starts_with("Programa do treinador: de 60 a 80 BPM (♩.) em ")
        });
        assert_eq!(chart.len(), 1);
        let elided = crate::testkit::elided_texts(&out);
        assert!(elided.is_empty(), "status cabe: {elided:?}");
        // Na figura, a palavra de sempre.
        let mut h = ScreenHarness::new(
            controller_editing(|p| p.trainer.enabled = true),
            TrainerScreen::default(),
            1004.0,
            900.0,
        );
        h.frame_with(&locked_at(0));
        let out = h.frame_with(&locked_at(0)).1;
        assert_eq!(
            crate::testkit::nodes_where(&out, |l| l.starts_with("Compasso 1 · Agora 120 BPM · "))
                .len(),
            1
        );
    }
}
