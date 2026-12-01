//! Tela 5 — Prática e histórico.

use std::sync::LazyLock;

use application::AppAction;
use chrono::{Datelike, NaiveDate};
use domain::practice::SpeedUnit;
use domain::settings::DailyGoalMinutes;
use domain::{BeatUnit, ExerciseKey, HistoryEntry, Period, PracticeLog, Totals};
use egui::{Align, RichText, Ui};

use crate::context::ScreenContext;
use crate::screens::Screen;
use crate::theme::{Palette, bold, font};
use crate::widgets::charts::{DAY_BARS_HEIGHT, EVOLUTION_HEIGHT, day_bars, evolution};
use crate::widgets::icons::Icon;
use crate::widgets::layout::{columns_equal, remaining_height};
use crate::widgets::table::{Cell, Column, Table};
use crate::widgets::{
    Button, Card, Chip, HeaderBar, Keyed, Noun, Side, StatCard, Stepper, StepperLabels,
    beside_title, card, card_grid, card_title, card_title_hinted, hint, screen_header,
};

const RIGHT_COLUMN: f32 = 420.0;
/// Largura mínima de um card de número (cabem o stepper da meta e o valor grande).
const STAT_CARD_MIN: f32 = 220.0;
/// Sessões mostradas no histórico.
const HISTORY_ROWS: usize = 50;
/// Pontos da evolução do BPM.
const EVOLUTION_POINTS: usize = 20;
/// Largura máxima de um chip de exercício (nomes longos são cortados com “…”).
const EXERCISE_CHIP_MAX: f32 = 180.0;
/// Altura de uma linha do histórico.
const HISTORY_ROW: f32 = 24.0;

const HISTORY_COLUMNS: [Column; 5] = [
    Column::fixed("DATA", 96.0, Align::Min),
    Column::flex("EXERCÍCIO", 140.0),
    Column::fixed("DURAÇÃO", 80.0, Align::Min),
    // Cabe “100 → 140 (pontuado)”: o BPM conta a unidade do pulso da sessão.
    Column::fixed("BPM INÍCIO → FIM", 148.0, Align::Min),
    Column::fixed("MODO", 128.0, Align::Min),
];

const HISTORY_TABLE: Table<'static> = Table::new(&HISTORY_COLUMNS, 0.0);

/// Subtítulo do cabeçalho, com o registro ligado ou desligado.
const SUBTITLE: &str = "Registro automático de cada sessão com o metrônomo tocando.";
const SUBTITLE_OFF: &str = "Registro automático de cada sessão com o metrônomo tocando \
     (registro desligado em Configurações).";

/// O lápis do card “Hoje” abre e fecha o stepper da meta: o nome diz o que ele faz agora
/// (U6-12).
const GOAL_EDIT: &str = "Editar meta diária";
const GOAL_CLOSE: &str = "Fechar edição da meta";

/// Nomes falados dos chips do período, com o grupo (“Período: tudo”, U10-3), na ordem de
/// `Period::ALL`.
static PERIOD_NAMES: LazyLock<[String; 3]> =
    LazyLock::new(|| Period::ALL.map(|p| format!("Período: {}", p.label().to_lowercase())));

/// Nomes do stepper da meta diária.
static GOAL: LazyLock<StepperLabels> = LazyLock::new(|| StepperLabels::new("meta diária"));

/// Rótulos e dica de “Maior BPM tocado” e da evolução, na unidade em que o exercício se
/// compara (`PracticeLog::speed_unit`): “(colcheias)”, “(semínimas)”, “(pulsos da
/// referência)”.
#[derive(Debug, PartialEq)]
struct SpeedTexts {
    best: String,
    evolution: String,
    hint: String,
}

impl SpeedTexts {
    fn of(unit: Option<SpeedUnit>) -> Self {
        let Some(unit) = unit else {
            return Self {
                best: "Maior BPM tocado".to_owned(),
                evolution: "Evolução do BPM".to_owned(),
                hint: "Sem sessões deste exercício ainda.".to_owned(),
            };
        };
        let plural = unit.plural();
        let hint = match unit {
            SpeedUnit::Figures { .. } => format!(
                "Contado em {plural} por minuto, a figura das sessões mais recentes do \
                 exercício, para comparar sessões em pulsos diferentes (♩. = 60 no 6/8 vale \
                 180 colcheias); sessões em outra figura ficam de fora."
            ),
            SpeedUnit::ReferencePulses => format!(
                "Contado em {plural} por minuto: a sessão mais recente do exercício é de \
                 polirritmia, e só as de polirritmia se comparam."
            ),
        };
        Self {
            best: format!("Maior BPM tocado ({plural})"),
            evolution: format!("Evolução do BPM ({plural})"),
            hint,
        }
    }
}

fn duration_label(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

fn weekday(d: NaiveDate, today: NaiveDate) -> String {
    if d == today {
        return "hoje".to_owned();
    }
    const NAMES: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
    NAMES[d.weekday().num_days_from_monday() as usize].to_owned()
}

/// Uma sessão já formatada para a tabela.
struct HistoryRow {
    date: String,
    exercise: String,
    duration: String,
    range: String,
    mode: String,
    accessible: String,
}

impl HistoryRow {
    fn of(e: &HistoryEntry) -> Self {
        // Os BPMs guardam 2 casas (♩. = 33,33); a tabela mostra arredondado.
        let (start, end) = (e.bpm_start.rounded(), e.bpm_end.rounded());
        let bpm = if start == end {
            start.to_string()
        } else {
            format!("{start} → {end}")
        };
        // Os BPMs da sessão contam a unidade dela (RF-20, regra única `HistoryEntry::unit`):
        // a linha marca a unidade pontuada (a poli conta pulsos da referência e uma figura
        // lenta nunca é pontuada: nenhuma das duas diz “pontuado”), e o leitor de tela ouve
        // o nome da unidade (`HistoryEntry::unit_label`, U9-9).
        let dotted = e.unit().is_some_and(BeatUnit::is_dotted);
        let range = if dotted {
            format!("{bpm} (pontuado)")
        } else {
            bpm.clone()
        };
        let date = e.start.format("%d/%m %H:%M").to_string();
        let duration = duration_label(u64::from(e.secs));
        let mode = e.mode.label();
        let accessible = format!(
            "{date}, {}, {duration}, BPM {bpm} de {}, {mode}",
            e.exercise,
            e.unit_label()
        );
        Self {
            date,
            exercise: e.exercise.clone(),
            duration,
            range,
            mode,
            accessible,
        }
    }
}

/// Estatísticas do histórico que não dependem do exercício escolhido, com os textos dos
/// cards já montados (U6-5).
#[derive(Default)]
struct PeriodStats {
    exercises: Vec<(ExerciseKey, String)>,
    today_min: u64,
    /// Total do período (“1 h 15 min”) e “N sessões”.
    total: String,
    sessions: String,
    /// Sequência e recorde (“3 dias”, “recorde: 5 dias”).
    streak: String,
    record: String,
    days: Vec<(String, u64)>,
    history: Vec<HistoryRow>,
}

impl PeriodStats {
    fn compute(log: &PracticeLog, today: NaiveDate, period: Period) -> Self {
        let totals: Totals = log.totals(period, today);
        Self {
            exercises: log.exercises(),
            today_min: log.day_secs(today) / 60,
            total: duration_label(totals.secs),
            sessions: Noun::new("sessão", "sessões").count(totals.sessions),
            streak: days_label(log.streak(today)),
            record: format!("recorde: {}", days_label(log.record_streak())),
            days: log
                .minutes_by_day(today, 7)
                .into_iter()
                .map(|(d, m)| (weekday(d, today), m))
                .collect(),
            history: log.recent(HISTORY_ROWS).map(HistoryRow::of).collect(),
        }
    }

    fn name_of(&self, key: Option<&ExerciseKey>) -> &str {
        key.and_then(|k| self.exercises.iter().find(|(e, _)| e == k))
            .map_or("—", |(_, n)| n.as_str())
    }
}

/// Estatísticas do exercício escolhido, com os textos na unidade em que ele se compara.
struct ExerciseStats {
    /// “180 BPM” ou “—”.
    best: String,
    evolution: Vec<u16>,
    texts: SpeedTexts,
}

impl Default for ExerciseStats {
    fn default() -> Self {
        Self::of(None, None, Vec::new())
    }
}

impl ExerciseStats {
    fn of(unit: Option<SpeedUnit>, best: Option<u16>, evolution: Vec<u16>) -> Self {
        Self {
            best: best.map_or_else(|| "—".to_owned(), |b| format!("{b} BPM")),
            evolution,
            texts: SpeedTexts::of(unit),
        }
    }

    fn compute(log: &PracticeLog, key: &ExerciseKey) -> Self {
        Self::of(
            log.speed_unit(key),
            log.max_bpm(key),
            log.evolution(key, EVOLUTION_POINTS),
        )
    }
}

/// Cache das estatísticas: refeito quando o histórico cresce, o dia vira, o período ou o
/// exercício mudam (nunca a cada quadro).
#[derive(Default)]
struct StatsCache {
    /// Pelo tamanho do histórico, o dia e o período.
    period: Keyed<(usize, NaiveDate, Period), PeriodStats>,
    /// Pelo tamanho do histórico e o exercício (`None`: nenhum).
    exercise: Keyed<Option<(usize, ExerciseKey)>, ExerciseStats>,
}

impl StatsCache {
    /// Estatísticas do período e do exercício escolhido; `chosen` vira o escolhido, se
    /// ainda existe, senão o mais recente.
    fn get(
        &mut self,
        log: &PracticeLog,
        today: NaiveDate,
        period: Period,
        chosen: &mut Option<ExerciseKey>,
    ) -> (&PeriodStats, &ExerciseStats) {
        let len = log.entries().len();
        let stats = self.period.get((len, today, period), |_| {
            PeriodStats::compute(log, today, period)
        });
        let exercises = &stats.exercises;
        *chosen = chosen
            .take()
            .filter(|k| exercises.iter().any(|(e, _)| e == k))
            .or_else(|| exercises.first().map(|(k, _)| k.clone()));
        let key = chosen.as_ref();
        let exercise = self.exercise.get_or(
            |stored| stored.as_ref().map(|(n, k)| (*n, k)) == key.map(|k| (len, k)),
            || {
                let stats =
                    key.map_or_else(ExerciseStats::default, |k| ExerciseStats::compute(log, k));
                (key.map(|k| (len, k.clone())), stats)
            },
        );
        (stats, exercise)
    }
}

/// Textos do card “Hoje” (“N min”, “meta diária: M min”), pelos minutos de hoje e pela
/// meta (U6-5).
#[derive(Default)]
struct TodayTexts {
    texts: Keyed<(u64, i32), (String, String)>,
}

impl TodayTexts {
    fn get(&mut self, today_min: u64, goal: i32) -> (&str, &str) {
        let (value, detail) = self.texts.get((today_min, goal), |&(today, goal)| {
            (format!("{today} min"), format!("meta diária: {goal} min"))
        });
        (value, detail)
    }
}

#[derive(Default)]
pub struct PracticeScreen {
    period: Period,
    exercise: Option<ExerciseKey>,
    editing_goal: bool,
    stats: StatsCache,
    today: TodayTexts,
}

impl Screen for PracticeScreen {
    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        header(ui, ctx, &p, &mut self.period);
        ui.add_space(8.0);
        let view = ctx.view;
        let (stats, exercise) =
            self.stats
                .get(view.log, view.today, self.period, &mut self.exercise);
        let board = Board {
            stats,
            exercise,
            period: self.period,
        };
        let today = &mut self.today;
        board.stat_cards(
            ui,
            ctx,
            &p,
            self.exercise.as_ref(),
            &mut self.editing_goal,
            today,
        );
        ui.add_space(8.0);
        board.charts(ui, ctx, &p, &mut self.exercise);
        ui.add_space(8.0);
        board.history_card(ui, ctx, &p);
    }
}

fn header(ui: &mut Ui, ctx: &ScreenContext<'_, '_>, p: &Palette, period: &mut Period) {
    let subtitle = if ctx.view.settings.behavior.track_sessions {
        SUBTITLE
    } else {
        SUBTITLE_OFF
    };
    screen_header(ui, p, "Prática", subtitle, |ui| {
        for (candidate, name) in Period::ALL.into_iter().zip(PERIOD_NAMES.iter()) {
            if Chip::new(candidate.label())
                .accessible(name)
                .selected(*period == candidate)
                .show(ui, p)
                .clicked()
            {
                *period = candidate;
            }
        }
    });
}

/// Estatísticas do quadro, já calculadas pelo cache.
struct Board<'a> {
    stats: &'a PeriodStats,
    exercise: &'a ExerciseStats,
    period: Period,
}

impl Board<'_> {
    /// Hoje · período · sequência · maior BPM (4 numa linha ou 2×2), da mesma altura em
    /// cada linha.
    fn stat_cards(
        &self,
        ui: &mut Ui,
        ctx: &mut ScreenContext<'_, '_>,
        p: &Palette,
        exercise: Option<&ExerciseKey>,
        editing_goal: &mut bool,
        today: &mut TodayTexts,
    ) {
        let stats = self.stats;
        let best = self.exercise;
        card_grid(
            ui,
            "estatisticas",
            4,
            STAT_CARD_MIN,
            |ui, i, fill| match i {
                0 => today_card(ui, ctx, p, stats.today_min, editing_goal, today, fill),
                1 => {
                    StatCard::new(self.period.title(), &stats.total, &stats.sessions, p.text)
                        .show(ui, p, fill)
                        .natural_height
                }
                2 => {
                    StatCard::new("Sequência", &stats.streak, &stats.record, p.text)
                        .show(ui, p, fill)
                        .natural_height
                }
                _ => {
                    let name = stats.name_of(exercise);
                    StatCard::new(&best.texts.best, &best.best, name, p.accent_text)
                        .title_hint(&best.texts.hint)
                        .show(ui, p, fill)
                        .natural_height
                }
            },
        );
    }

    fn charts(
        &self,
        ui: &mut Ui,
        ctx: &ScreenContext<'_, '_>,
        p: &Palette,
        chosen: &mut Option<ExerciseKey>,
    ) {
        let goal = u64::from(ctx.view.settings.daily_goal_min.as_u32());
        // O gráfico de cada card cresce até a altura da linha: os dois terminam no mesmo
        // ponto, com a margem de baixo igual à de cima (Q10).
        columns_equal(ui, "graficos", RIGHT_COLUMN, |ui, side, fill| match side {
            Side::Left => {
                Card::new()
                    .fill_height(fill)
                    .show(ui, p, |ui| {
                        let top = ui.cursor().top();
                        ui.horizontal_wrapped(|ui| {
                            let texts = &self.exercise.texts;
                            card_title_hinted(ui, p, &texts.evolution, &texts.hint);
                            for (key, name) in self.stats.exercises.iter().take(5) {
                                if Chip::new(name)
                                    .selected(chosen.as_ref() == Some(key))
                                    .max_width(EXERCISE_CHIP_MAX)
                                    .show(ui, p)
                                    .clicked()
                                {
                                    *chosen = Some(key.clone());
                                }
                            }
                        });
                        let height = ChartHeight::below(ui, top, fill, EVOLUTION_HEIGHT);
                        evolution(ui, p, &self.exercise.evolution, height.chart);
                        height.natural
                    })
                    .inner
            }
            Side::Right => {
                Card::new()
                    .fill_height(fill)
                    .show(ui, p, |ui| {
                        let top = ui.cursor().top();
                        let title = card_title(ui, p, "Minutos por dia");
                        beside_title(ui, title.rect, |ui| {
                            hint(ui, p, "Linha tracejada: meta diária.");
                        });
                        let height = ChartHeight::below(ui, top, fill, DAY_BARS_HEIGHT);
                        day_bars(ui, p, &self.stats.days, goal, height.chart);
                        height.natural
                    })
                    .inner
            }
        });
    }

    fn history_card(&self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
        let view = ctx.view;
        card(ui, p, None, |ui| {
            let mut export = false;
            HeaderBar::new(ui, "historico").left_min(200.0).show(
                ui,
                |ui| {
                    card_title(ui, p, "Histórico de sessões");
                },
                |ui| {
                    export = Button::new("Exportar CSV")
                        .enabled(!view.dialog_busy && !view.log.entries().is_empty())
                        .show(ui, p)
                        .clicked();
                },
            );
            if export {
                ctx.actions.push(AppAction::ExportCsv);
            }
            history_table(ui, p, &self.stats.history);
        });
    }
}

/// Altura de um gráfico que completa o card até a altura da linha.
struct ChartHeight {
    /// Altura a desenhar (nunca menor que a padrão).
    chart: f32,
    /// Altura natural do conteúdo do card (com o gráfico na altura padrão).
    natural: f32,
}

impl ChartHeight {
    /// `top` é o topo do conteúdo do card; `fill`, a altura da linha; `base`, a padrão.
    fn below(ui: &Ui, top: f32, fill: f32, base: f32) -> Self {
        let used = ui.cursor().top() - top;
        Self {
            chart: base.max(fill - used),
            natural: used + base,
        }
    }
}

/// Card “Hoje” com o lápis (na linha do rótulo) que abre o stepper da meta diária (D9);
/// devolve a altura natural do conteúdo.
fn today_card(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    today_min: u64,
    editing: &mut bool,
    texts: &mut TodayTexts,
    fill: f32,
) -> f32 {
    let goal = ctx.view.settings.daily_goal_min.get();
    let (value, detail) = texts.get(today_min, goal);
    if *editing {
        return goal_editor(ui, ctx, p, value, editing, fill);
    }
    let response = StatCard::new("Hoje", value, detail, p.text)
        .action(Icon::Pencil, GOAL_EDIT)
        .show(ui, p, fill);
    if response.action_clicked {
        *editing = true;
    }
    response.natural_height
}

/// O card “Hoje” editando a meta: o stepper no lugar do detalhe (o lápis, agora “Fechar
/// edição da meta”, fecha); `today` são os minutos de hoje já formatados.
fn goal_editor(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    today: &str,
    editing: &mut bool,
    fill: f32,
) -> f32 {
    let mut goal = ctx.view.settings.daily_goal_min.get();
    Card::new()
        .fill_height(fill)
        .show(ui, p, |ui| {
            let label = ui.add(
                egui::Label::new(RichText::new("Hoje").font(font(12.0)).color(p.text3)).truncate(),
            );
            if StatCard::label_action(ui, p, label.rect, Icon::Pencil, GOAL_CLOSE) {
                *editing = false;
            }
            ui.label(RichText::new(today).font(bold(28.0)).color(p.text));
            if Stepper::new(&GOAL, DailyGoalMinutes::MIN, DailyGoalMinutes::MAX)
                .step(5)
                .show(ui, p, &mut goal)
            {
                ctx.actions.push(AppAction::SetDailyGoal(goal));
            }
        })
        .natural_height
}

fn history_table(ui: &mut Ui, p: &Palette, rows: &[HistoryRow]) {
    if rows.is_empty() {
        hint(
            ui,
            p,
            "Nenhuma sessão registrada ainda (mínimo de 30 s tocando).",
        );
        return;
    }
    HISTORY_TABLE.show(ui, "historico", |ui, resolved| {
        HISTORY_TABLE.header(ui, p, resolved);
        // A página cabe na janela padrão: a lista rola por dentro do card.
        let row_h = HISTORY_ROW + ui.spacing().item_spacing.y;
        let max_h = remaining_height(ui, 20.0, 5.0 * row_h);
        egui::ScrollArea::vertical()
            .id_salt("historico-linhas")
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for row in rows {
                    let cells = [
                        history_cell(&row.date, p.text2, false),
                        history_cell(&row.exercise, p.text, true),
                        history_cell(&row.duration, p.text, false),
                        history_cell(&row.range, p.text, false),
                        history_cell(&row.mode, p.text2, false),
                    ];
                    HISTORY_TABLE.row(ui, p, resolved, HISTORY_ROW, &cells, &row.accessible);
                }
            });
    });
}

fn history_cell(text: &str, color: egui::Color32, strong: bool) -> Cell<'_> {
    Cell::plain(text, if strong { bold(13.0) } else { font(13.0) }, color)
}

/// “1 dia”, “2 dias”.
fn days_label(n: u32) -> String {
    Noun::new("dia", "dias").count(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    impl crate::testkit::ScreenKind for PracticeScreen {
        const ID: Option<crate::router::ScreenId> = Some(crate::router::ScreenId::Practice);
    }

    /// Passa o mouse sobre a 1ª linha do histórico e espera a dica; devolve o nome da
    /// linha e quantos nós têm esse texto (a linha e, com a dica aberta, o tooltip).
    fn hovered_history_row(log: PracticeLog) -> (String, usize) {
        use crate::testkit::{ScreenHarness, ViewTweak, nodes};
        let mut h = ScreenHarness::new(
            crate::testkit::controller_with(log),
            PracticeScreen::default(),
            760.0,
            1400.0,
        );
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let row = nodes(&out)
            .into_iter()
            .find(|n| n.role == egui::accesskit::Role::Row)
            .expect("linha do histórico");
        let name = row.label.clone().unwrap_or_default();
        h.ui.push(egui::Event::PointerMoved(row.rect.center()));
        let mut out = h.frame_with(&ViewTweak::default()).1;
        // O tooltip só abre com o mouse parado (o tempo do egui anda 1/60 s por quadro).
        for _ in 0..60 {
            out = h.frame_with(&ViewTweak::default()).1;
        }
        let count = crate::testkit::nodes_labeled(&out, &name).len();
        (name, count)
    }

    /// Um nome de exercício cortado no histórico mostra a linha inteira no hover; sem
    /// corte, nenhuma dica (U10-5).
    #[test]
    fn cut_history_rows_show_the_full_text_on_hover() {
        let (name, count) = hovered_history_row(crate::testkit::sample_log());
        assert!(name.contains("acentos deslocados"), "{name}");
        assert_eq!(count, 2, "a linha e a dica com o texto completo");
        let (_, count) = hovered_history_row(crate::testkit::long_log(3));
        assert_eq!(count, 1, "sem corte, sem dica");
    }

    /// Os chips do período dizem o grupo no nome falado (“Período: tudo”, U10-3).
    #[test]
    fn period_chips_say_their_group() {
        let mut h = crate::testkit::ScreenHarness::new(
            crate::testkit::controller(),
            PracticeScreen::default(),
            1004.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&crate::testkit::ViewTweak::default()).1;
        for name in ["Período: semana", "Período: mês", "Período: tudo"] {
            assert_eq!(crate::testkit::nodes_labeled(&out, name).len(), 1, "{name}");
        }
        assert!(crate::testkit::nodes_labeled(&out, "Tudo").is_empty());
    }

    /// Os textos do card “Hoje” só são refeitos quando os minutos ou a meta mudam (U6-5).
    #[test]
    fn today_texts_are_rebuilt_only_on_change() {
        let mut texts = TodayTexts::default();
        let (value, detail) = texts.get(12, 30);
        let ptrs = (value.as_ptr(), detail.as_ptr());
        let (value, detail) = texts.get(12, 30);
        assert_eq!((value.as_ptr(), detail.as_ptr()), ptrs);
        assert_eq!(texts.get(13, 45), ("13 min", "meta diária: 45 min"));
    }

    #[test]
    fn day_counts_are_pluralized() {
        assert_eq!(days_label(1), "1 dia");
        assert_eq!(days_label(0), "0 dias");
        assert_eq!(days_label(3), "3 dias");
    }

    /// “1 sessão”, “2 sessões” no card do período (U7-1).
    #[test]
    fn session_counts_are_pluralized() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 21).unwrap_or_default();
        let sessions =
            |n| PeriodStats::compute(&crate::testkit::long_log(n), today, Period::All).sessions;
        assert_eq!(sessions(1), "1 sessão");
        assert_eq!(sessions(2), "2 sessões");
    }

    #[test]
    fn stats_are_recomputed_only_when_the_key_changes() {
        let log = crate::testkit::sample_log();
        let today = NaiveDate::from_ymd_opt(2026, 11, 21).unwrap_or_default();
        let mut cache = StatsCache::default();
        let mut chosen = None;
        let total = cache
            .get(&log, today, Period::Week, &mut chosen)
            .0
            .total
            .as_ptr();
        assert!(chosen.is_some(), "o mais recente é escolhido");
        let (stats, exercise) = cache.get(&log, today, Period::Week, &mut chosen);
        assert_eq!(stats.total.as_ptr(), total, "mesma chave: sem recalcular");
        let best = exercise.best.as_ptr();
        assert_eq!(
            cache
                .get(&log, today, Period::Week, &mut chosen)
                .1
                .best
                .as_ptr(),
            best
        );
        let len = log.entries().len();
        cache.get(&log, today, Period::Month, &mut chosen);
        assert_eq!(
            cache.period.key(),
            Some(&(len, today, Period::Month)),
            "período invalida"
        );
        let tomorrow = today.succ_opt().unwrap_or(today);
        cache.get(&log, tomorrow, Period::Month, &mut chosen);
        assert_eq!(
            cache.period.key(),
            Some(&(len, tomorrow, Period::Month)),
            "dia novo invalida"
        );
    }

    #[test]
    fn weekday_names_today() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 21).unwrap_or_default();
        assert_eq!(weekday(d, d), "hoje");
        assert_eq!(weekday(d, d.succ_opt().unwrap_or(d)), "sáb");
    }
}

#[cfg(test)]
mod layout_tests {
    use std::time::Instant;

    use application::AppAction;

    use crate::router::ScreenId;
    use crate::testkit::{AppHarness, controller_with, rect_shapes, sample_log};
    use crate::widgets::card::Card;

    /// A tela Prática na janela padrão, já assentada; devolve as linhas de cards (de cima
    /// para baixo, cada uma da esquerda para a direita).
    fn practice_rows() -> (AppHarness, egui::FullOutput, Vec<Vec<egui::Rect>>) {
        let mut ctl = controller_with(sample_log());
        let now = Instant::now();
        ctl.dispatch(
            AppAction::SetScreen(ScreenId::Practice.key().to_owned()),
            now,
        );
        let mut h = AppHarness::new(ctl, egui::vec2(1280.0, 860.0));
        let out = h.settle();
        let p = h.shell.palette();
        let cards: Vec<egui::Rect> = rect_shapes(&out)
            .into_iter()
            .filter(|r| {
                r.fill == p.card && r.corner_radius == egui::CornerRadius::same(Card::RADIUS)
            })
            .map(|r| r.rect)
            .collect();
        let mut rows: Vec<Vec<egui::Rect>> = Vec::new();
        for card in cards {
            match rows
                .iter_mut()
                .find(|row| (row[0].top() - card.top()).abs() < 1.0)
            {
                Some(row) => row.push(card),
                None => rows.push(vec![card]),
            }
        }
        rows.sort_by(|a, b| a[0].top().total_cmp(&b[0].top()));
        for row in &mut rows {
            row.sort_by(|a, b| a.left().total_cmp(&b.left()));
        }
        (h, out, rows)
    }

    /// Nós do AccessKit dentro de `card` (de cima para baixo), do papel dado ou de todos.
    fn inside(
        out: &egui::FullOutput,
        card: egui::Rect,
        role: Option<egui::accesskit::Role>,
    ) -> Vec<egui::Rect> {
        let mut rects: Vec<egui::Rect> = crate::testkit::nodes(out)
            .into_iter()
            .filter(|n| role.is_none_or(|r| n.role == r))
            .filter(|n| card.contains_rect(n.rect) && n.rect != card)
            .map(|n| n.rect)
            .collect();
        rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
        rects
    }

    /// Os quatro números com rótulo, valor e detalhe nas mesmas alturas, o lápis do “Hoje”
    /// sem empurrar nada, e a margem de baixo igual à de cima (Q9/Q10).
    #[test]
    fn stat_cards_share_one_vertical_structure() {
        let (_, out, rows) = practice_rows();
        let stats = &rows[0];
        assert_eq!(stats.len(), 4, "{rows:?}");
        let lines: Vec<Vec<egui::Rect>> = stats
            .iter()
            .map(|c| inside(&out, *c, Some(egui::accesskit::Role::Label)))
            .collect();
        for (card, l) in stats.iter().zip(&lines) {
            assert_eq!(l.len(), 3, "rótulo, valor e detalhe em {card:?}: {l:?}");
            let top = l[0].top() - card.top();
            let bottom = card.bottom() - l[2].bottom();
            assert!(
                (top - bottom).abs() <= 1.0,
                "margens {top} × {bottom} em {card:?}"
            );
        }
        for k in 0..3 {
            let y = lines[0][k].top();
            assert!(
                lines.iter().all(|l| (l[k].top() - y).abs() <= 1.0),
                "linha {k} desalinhada: {lines:?}"
            );
        }
        let pencil = crate::testkit::nodes_labeled(&out, "Editar meta diária");
        assert_eq!(pencil.len(), 1);
        assert!(
            (pencil[0].center().y - lines[0][0].center().y).abs() <= 1.0,
            "lápis na linha do rótulo"
        );
    }

    /// O lápis abre o stepper da meta no lugar do detalhe; o “+” grava a meta nova.
    #[test]
    fn pencil_opens_the_goal_stepper() {
        let (mut h, out, _) = practice_rows();
        let goal = |h: &AppHarness| {
            h.shell
                .controller()
                .view(Instant::now())
                .settings
                .daily_goal_min
                .get()
        };
        let before = goal(&h);
        h.click(crate::testkit::nodes_labeled(&out, "Editar meta diária")[0]);
        let out = h.settle();
        let plus = crate::testkit::nodes_labeled(&out, "Aumentar meta diária");
        assert_eq!(plus.len(), 1, "stepper aberto");
        h.click(plus[0]);
        assert_eq!(goal(&h), before + 5);
    }

    /// Os dois gráficos terminam no mesmo ponto, com a margem de baixo igual à de cima.
    #[test]
    fn chart_cards_end_with_the_top_margin() {
        let (_, out, rows) = practice_rows();
        let charts = &rows[1];
        assert_eq!(charts.len(), 2, "{rows:?}");
        let mut bottoms = Vec::new();
        for card in charts {
            let content = inside(&out, *card, None);
            let first = content.first().expect("conteúdo");
            let chart = inside(&out, *card, Some(egui::accesskit::Role::Image));
            let chart = chart.last().expect("gráfico");
            let top = content.iter().map(|r| r.top()).fold(first.top(), f32::min) - card.top();
            let bottom = card.bottom() - chart.bottom();
            assert!(
                (top - bottom).abs() <= 1.0,
                "margens {top} × {bottom} em {card:?}"
            );
            bottoms.push(chart.bottom());
        }
        assert!((bottoms[0] - bottoms[1]).abs() <= 1.0, "{bottoms:?}");
    }

    /// Cards da mesma linha com a mesma altura (P8): os quatro números e os dois gráficos.
    #[test]
    fn cards_in_a_row_have_the_same_height() {
        let mut ctl = controller_with(sample_log());
        let now = Instant::now();
        ctl.dispatch(
            AppAction::SetScreen(ScreenId::Practice.key().to_owned()),
            now,
        );
        let mut h = AppHarness::new(ctl, egui::vec2(1280.0, 860.0));
        let out = h.settle();
        let p = h.shell.palette();
        let cards: Vec<egui::Rect> = rect_shapes(&out)
            .into_iter()
            .filter(|r| {
                r.fill == p.card && r.corner_radius == egui::CornerRadius::same(Card::RADIUS)
            })
            .map(|r| r.rect)
            .collect();
        let mut rows: Vec<Vec<egui::Rect>> = Vec::new();
        for card in cards {
            match rows
                .iter_mut()
                .find(|row| (row[0].top() - card.top()).abs() < 1.0)
            {
                Some(row) => row.push(card),
                None => rows.push(vec![card]),
            }
        }
        rows.sort_by(|a, b| a[0].top().total_cmp(&b[0].top()));
        assert_eq!(rows[0].len(), 4, "os quatro números numa linha: {rows:?}");
        assert_eq!(rows[1].len(), 2, "os dois gráficos numa linha: {rows:?}");
        for row in &rows[..2] {
            let h0 = row[0].height();
            assert!(
                row.iter().all(|r| (r.height() - h0).abs() < 1.0),
                "alturas diferentes na linha: {row:?}"
            );
        }
    }

    /// “(pontuado)” segue a unidade da sessão (`HistoryEntry::unit`): o pulso pontuado
    /// gravado numa figura lenta (4/4) ou na poli não marca a linha (U9-9).
    #[test]
    fn dotted_mark_follows_the_session_unit() {
        let mut e = sample_log().entries()[0].clone();
        e.mode = domain::SessionMode::Free;
        e.pulse = domain::Pulse::Dotted;
        e.den = 8;
        assert!(super::HistoryRow::of(&e).range.ends_with("(pontuado)"));
        e.den = 4;
        assert!(
            !super::HistoryRow::of(&e).range.contains("pontuado"),
            "figura lenta"
        );
        e.den = 8;
        e.mode = domain::SessionMode::Poly { a: 3, b: 2 };
        assert!(
            !super::HistoryRow::of(&e).range.contains("pontuado"),
            "poli"
        );
    }

    /// “Maior BPM tocado” e a evolução dizem a unidade em que o exercício se compara
    /// (`PracticeLog::speed_unit`: as colcheias de uma sessão em 6/8), com a dica; o
    /// histórico marca a sessão pontuada, e o leitor de tela ouve a unidade por extenso
    /// (U5-7, X5-2).
    #[test]
    fn practice_names_the_bpm_units() {
        let mut log = sample_log();
        let mut dotted = log.entries()[0].clone();
        dotted.exercise = "Shuffle".to_owned();
        dotted.pulse = domain::Pulse::Dotted;
        dotted.den = 8;
        dotted.bpm_start = domain::Bpm::new(60.0);
        dotted.bpm_end = domain::Bpm::new(72.0);
        dotted.bpm_max = domain::Bpm::new(72.0);
        // A sessão mais recente: o shuffle é o exercício escolhido.
        let latest = log
            .entries()
            .iter()
            .map(|e| e.start)
            .max()
            .expect("histórico");
        dotted.start = latest + chrono::Duration::days(1);
        log.add(dotted);
        let mut ctl = controller_with(log);
        ctl.dispatch(
            AppAction::SetScreen(ScreenId::Practice.key().to_owned()),
            Instant::now(),
        );
        let mut h = AppHarness::new(ctl, egui::vec2(1280.0, 860.0));
        let out = h.settle();
        // O exercício mais recente (o shuffle) é o escolhido: 72 ♩. = 216 colcheias.
        for title in [
            "Maior BPM tocado (colcheias)",
            "Evolução do BPM (colcheias)",
        ] {
            let hint = crate::testkit::description_of(&out, title);
            assert!(
                hint.as_deref()
                    .is_some_and(|h| h.starts_with("Contado em colcheias por minuto")),
                "{title}: {hint:?}"
            );
        }
        let texts = crate::testkit::text_shapes(&out);
        assert!(texts.iter().any(|t| t == "60 → 72 (pontuado)"), "{texts:?}");
        assert!(
            texts.iter().any(|t| t == "96 → 132"),
            "na figura, sem marca"
        );
        assert!(
            !texts.iter().any(|t| t == "96 → 132 (pontuado)"),
            "a poli nunca diz pontuado"
        );
        // Livre, treinador e gap na figura; a poli em pulsos da referência.
        for (spoken, rows) in [
            ("BPM 60 → 72 de semínima pontuada,", 1),
            ("BPM 96 → 132 de semínima,", 3),
            ("BPM 96 → 132 de pulso da referência,", 1),
        ] {
            assert_eq!(
                crate::testkit::nodes_where(&out, |l| l.contains(spoken)).len(),
                rows,
                "{spoken}"
            );
        }
        let elided = crate::testkit::elided_texts(&out);
        assert!(
            !elided.iter().any(|t| t.contains("pontuado")),
            "coluna do BPM cabe: {elided:?}"
        );
    }

    /// Os rótulos e a dica seguem a unidade do exercício (U6 — pedido do domain).
    #[test]
    fn speed_texts_follow_the_exercise_unit() {
        let figures = super::SpeedTexts::of(Some(domain::practice::SpeedUnit::Figures { den: 4 }));
        assert_eq!(figures.best, "Maior BPM tocado (semínimas)");
        assert_eq!(figures.evolution, "Evolução do BPM (semínimas)");
        let poly = super::SpeedTexts::of(Some(domain::practice::SpeedUnit::ReferencePulses));
        assert_eq!(poly.best, "Maior BPM tocado (pulsos da referência)");
        assert!(poly.hint.contains("polirritmia"));
        assert_eq!(super::SpeedTexts::of(None).best, "Maior BPM tocado");
    }

    /// O lápis diz o que faz agora: “Editar meta diária” fechado, “Fechar edição da meta”
    /// aberto (U6-12).
    #[test]
    fn goal_pencil_is_named_by_its_state() {
        let (mut h, out, _) = practice_rows();
        assert!(crate::testkit::nodes_labeled(&out, super::GOAL_CLOSE).is_empty());
        h.click(crate::testkit::nodes_labeled(&out, super::GOAL_EDIT)[0]);
        let out = h.settle();
        assert!(crate::testkit::nodes_labeled(&out, super::GOAL_EDIT).is_empty());
        let close = crate::testkit::nodes_labeled(&out, super::GOAL_CLOSE);
        assert_eq!(close.len(), 1, "aberto, o lápis fecha");
        h.click(close[0]);
        let out = h.settle();
        assert_eq!(
            crate::testkit::nodes_labeled(&out, super::GOAL_EDIT).len(),
            1
        );
        assert!(
            crate::testkit::nodes_labeled(&out, "Aumentar meta diária").is_empty(),
            "fechou"
        );
    }
}
