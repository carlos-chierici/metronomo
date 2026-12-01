//! Histórico de prática e estatísticas.

use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::Versioned;
use crate::lenient::{lenient, lenient_option, lenient_vec, note_issue, number_of};
use crate::meter::{BeatUnit, Meter, Pulse, TimeSignature};
use crate::notation::Figure;
use crate::preset::{PlaybackMode, Preset};
use crate::tempo::Bpm;

/// Modo da sessão, com os parâmetros relevantes. Os BPMs do speed trainer contam a unidade
/// do pulso da sessão (`HistoryEntry::pulse`) e guardam as 2 casas do preset (♩. = 33,33;
/// os arquivos antigos, com inteiros, leem igual).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SessionMode {
    #[default]
    Free,
    SpeedTrainer {
        start: Bpm,
        target: Bpm,
    },
    Gap {
        play: u8,
        mute: u8,
    },
    Poly {
        a: u8,
        b: u8,
    },
}

impl SessionMode {
    /// Modo de um preset, pela prioridade Poly > SpeedTrainer > Gap > Free.
    pub fn of(preset: &Preset) -> Self {
        if preset.mode == PlaybackMode::Poly {
            Self::Poly {
                a: preset.poly.a_pulses(),
                b: preset.poly.b_pulses(),
            }
        } else if preset.trainer.enabled {
            Self::SpeedTrainer {
                start: preset.bpm,
                target: preset.trainer.target,
            }
        } else if preset.gap.enabled {
            Self::Gap {
                play: preset.gap.play.as_u8(),
                mute: preset.gap.mute.as_u8(),
            }
        } else {
            Self::Free
        }
    }

    /// O mesmo modo depois de o compasso passar de `from` para `to` no meio da reprodução
    /// (a sessão é dividida): o início e o alvo do speed trainer seguem a conversão do BPM
    /// do domain (`Meter::convert_bpm`, do valor com as 2 casas, sem arredondar antes), para
    /// contarem a unidade da sessão nova.
    pub fn for_meter_change(self, from: Meter, to: Meter) -> Self {
        match self {
            Self::SpeedTrainer { start, target } => Self::SpeedTrainer {
                start: from.convert_bpm(start, to),
                target: from.convert_bpm(target, to),
            },
            other => other,
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Free => "Livre".to_owned(),
            Self::SpeedTrainer { .. } => "Speed trainer".to_owned(),
            Self::Gap { play, mute } => format!("Gap click {play}/{mute}"),
            Self::Poly { a, b } => format!("Polirritmia {a}:{b}"),
        }
    }
}

/// Unidade em que as sessões de um exercício se comparam (“Maior BPM tocado”, evolução;
/// RF-21): figuras do denominador por minuto (o pontuado conta as 3 figuras do tempo: ♩. =
/// 70 no 6/8 vale 210 colcheias), ou, na polirritmia, pulsos da referência por minuto (o
/// BPM da poli conta os pulsos da referência, não a figura).
///
/// Figuras diferentes não se comparam: a regra do domain mantém o número do BPM ao trocar de
/// figura (`Meter::convert_bpm`: 4/4 ♩ = 120 → 6/8 ♩. = 120), o que não é uma equivalência de
/// andamento (o mesmo 4/4 também iria a 6/8 ♪ = 120). Por isso as estatísticas de um
/// exercício usam só as sessões na unidade da mais recente.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpeedUnit {
    /// Figuras do denominador `den` por minuto.
    Figures { den: u8 },
    /// Pulsos da camada de referência da polirritmia por minuto.
    ReferencePulses,
}

impl SpeedUnit {
    /// O que se conta por minuto, no plural: “colcheias”, “semínimas”, “pulsos da
    /// referência”.
    pub fn plural(self) -> &'static str {
        match self {
            Self::Figures { den } => Figure::of(den).note().plural(),
            Self::ReferencePulses => "pulsos da referência",
        }
    }
}

/// Uma sessão registrada.
///
/// O início guarda o fuso em que a sessão aconteceu: a data local fica fixa no arquivo e não
/// depende do fuso da máquina que lê (horário de verão, viagem). Os BPMs guardam as 2 casas
/// que o motor tocou (♩. = 33,33), e só a tela arredonda; os arquivos antigos, com inteiros,
/// leem igual. A leitura é tolerante (`StoredEntry`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredEntry")]
pub struct HistoryEntry {
    pub start: DateTime<FixedOffset>,
    pub secs: u32,
    pub item_id: Option<u64>,
    pub exercise: String,
    pub mode: SessionMode,
    pub bpm_start: Bpm,
    pub bpm_end: Bpm,
    pub bpm_max: Bpm,
    /// Pulso em que a sessão tocou: os BPMs contam a unidade dele (♩. no pontuado). Ausente
    /// nos arquivos anteriores ao pulso: a figura. Na polirritmia, sempre a figura (o BPM
    /// conta os pulsos da referência).
    pub pulse: Pulse,
    /// Denominador do compasso da sessão (a figura que os BPMs contam, com o pulso). Ausente
    /// nos arquivos anteriores: 4, ou 8 com o pulso pontuado (que só existe em /8 e /16).
    pub den: u8,
    /// Execução contínua de que esta sessão é um pedaço (a troca de pulso ou de figura
    /// tocando a divide, RF-20): os pedaços de uma execução têm a mesma marca e contam como
    /// uma sessão só nas estatísticas. `None` = a sessão é a execução inteira (também nos
    /// arquivos anteriores à marca). Quem dá a marca é [`PracticeLog::add_run`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
}

/// Forma lida do arquivo, com os campos tolerantes; vira [`HistoryEntry`] pela regra do
/// denominador ausente ou incoerente com o pulso.
#[derive(Deserialize)]
struct StoredEntry {
    start: DateTime<FixedOffset>,
    #[serde(default, deserialize_with = "lenient")]
    secs: u32,
    #[serde(default, deserialize_with = "lenient_option")]
    item_id: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    exercise: String,
    #[serde(default, deserialize_with = "lenient")]
    mode: SessionMode,
    #[serde(default, deserialize_with = "lenient")]
    bpm_start: Bpm,
    #[serde(default, deserialize_with = "lenient")]
    bpm_end: Bpm,
    #[serde(default, deserialize_with = "lenient")]
    bpm_max: Bpm,
    #[serde(default, deserialize_with = "lenient")]
    pulse: Pulse,
    /// `None`: ausente ou ilegível (decidido pelo pulso).
    #[serde(default, deserialize_with = "lenient_den")]
    den: Option<u8>,
    #[serde(default, deserialize_with = "lenient_option")]
    run: Option<u64>,
}

/// Lê o denominador pela regra do compasso (um inválido vale o válido mais próximo, contando
/// a correção); ilegível conta a correção e fica `None`, como o ausente.
fn lenient_den<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u8>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(match number_of(&value) {
        Some(den) => Some(TimeSignature::read(1.0, den).den()),
        None => {
            note_issue();
            None
        }
    })
}

impl StoredEntry {
    /// Denominador dos arquivos anteriores ao campo: o pontuado só existe no compasso
    /// composto, que tem figura rápida (6/8 é o usual); a figura vale o 4 de antes.
    fn default_den(pulse: Pulse) -> u8 {
        match pulse {
            Pulse::Dotted => 8,
            Pulse::Figure => TimeSignature::default().den(),
        }
    }
}

impl From<StoredEntry> for HistoryEntry {
    fn from(s: StoredEntry) -> Self {
        let den = s.den.unwrap_or_else(|| StoredEntry::default_den(s.pulse));
        // A regra do pulso que existe na figura é a da unidade (`BeatUnit::from_parts`:
        // pontuado numa figura lenta vale a figura); um pulso trocado conta a correção.
        let pulse = BeatUnit::from_parts(Figure::of(den), s.pulse).pulse();
        if pulse != s.pulse {
            note_issue();
        }
        Self {
            start: s.start,
            secs: s.secs,
            item_id: s.item_id,
            exercise: s.exercise,
            mode: s.mode,
            bpm_start: s.bpm_start,
            bpm_end: s.bpm_end,
            bpm_max: s.bpm_max,
            pulse,
            den,
            run: s.run,
        }
    }
}

impl HistoryEntry {
    pub fn date(&self) -> NaiveDate {
        self.start.date_naive()
    }

    /// Unidade em que esta sessão se compara com as outras do exercício.
    pub fn speed_unit(&self) -> SpeedUnit {
        match self.mode {
            SessionMode::Poly { .. } => SpeedUnit::ReferencePulses,
            _ => SpeedUnit::Figures { den: self.den },
        }
    }

    /// Unidade que os BPMs contam (regra única de [`Self::max_speed`] e
    /// [`Self::unit_label`]): a figura do denominador com o pulso, que só é pontuado numa
    /// figura rápida (`BeatUnit::from_parts`); `None` na poli (pulsos da referência).
    pub fn unit(&self) -> Option<BeatUnit> {
        match self.speed_unit() {
            SpeedUnit::Figures { den } => Some(BeatUnit::from_parts(Figure::of(den), self.pulse)),
            SpeedUnit::ReferencePulses => None,
        }
    }

    /// BPM máximo na [`SpeedUnit`] da sessão, arredondado (♩. = 60 no 6/8 vale 180
    /// colcheias; ♩. = 33,33 vale 100, não 99): a medida comum entre pulsos. Na poli, o
    /// próprio BPM (pulsos da referência), mesmo num arquivo antigo que gravou o pulso
    /// pontuado do preset.
    pub fn max_speed(&self) -> u16 {
        let per_beat = self.unit().map_or(1, BeatUnit::figures_per_beat);
        // BPM ≤ 400 × 3 cabe em u16.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let speed = (self.bpm_max.value() * f64::from(per_beat)).round() as u16;
        speed
    }

    /// Nome da unidade dos BPMs (coluna “Unidade” do CSV): “semínima pontuada”,
    /// “colcheia”; na poli, “pulso da referência”.
    pub fn unit_label(&self) -> &'static str {
        self.unit().map_or("pulso da referência", BeatUnit::name)
    }

    pub fn key(&self) -> ExerciseKey {
        match self.item_id {
            Some(id) => ExerciseKey::Item(id),
            None => ExerciseKey::Name(self.exercise.clone()),
        }
    }
}

/// Identidade de um exercício para agregações.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ExerciseKey {
    Item(u64),
    Name(String),
}

/// Período das estatísticas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    Week,
    Month,
    All,
}

impl Period {
    pub const ALL: [Self; 3] = [Self::Week, Self::Month, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::Week => "Semana",
            Self::Month => "Mês",
            Self::All => "Tudo",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Week => "Esta semana",
            Self::Month => "Este mês",
            Self::All => "Total",
        }
    }

    fn contains(self, date: NaiveDate, today: NaiveDate) -> bool {
        match self {
            Self::Week => {
                let monday =
                    today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
                date >= monday && date <= today
            }
            Self::Month => {
                date.year() == today.year() && date.month() == today.month() && date <= today
            }
            Self::All => true,
        }
    }
}

/// Totais de um período.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Tempo tocado no período (todos os pedaços que caem nele).
    pub secs: u64,
    /// Sessões (execuções contínuas) que começaram no período: os pedaços de uma execução
    /// dividida (`HistoryEntry::run`) contam uma vez, no período do 1º pedaço.
    pub sessions: usize,
}

/// Histórico de sessões (agregado) e suas estatísticas. Entradas em ordem cronológica.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "LogFile")]
pub struct PracticeLog {
    entries: Vec<HistoryEntry>,
}

/// Forma gravada em arquivo (a versão do formato fica com o repositório).
#[derive(Default, Deserialize)]
#[serde(default)]
struct LogFile {
    #[serde(deserialize_with = "lenient_vec")]
    entries: Vec<HistoryEntry>,
}

impl From<LogFile> for PracticeLog {
    fn from(file: LogFile) -> Self {
        let mut entries = file.entries;
        // Arquivo editado à mão pode vir fora de ordem: as estatísticas dependem dela.
        entries.sort_by_key(|e| e.start);
        Self { entries }
    }
}

impl Versioned for PracticeLog {
    const CURRENT_VERSION: u32 = 1;
}

impl PracticeLog {
    /// Sessões mais curtas que isto não são registradas.
    pub const MIN_SECS: u32 = 30;

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// Acrescenta uma sessão (ignora as curtas demais). Devolve se registrou.
    pub fn add(&mut self, entry: HistoryEntry) -> bool {
        self.add_run(vec![entry])
    }

    /// Acrescenta os pedaços de uma execução contínua (a sessão dividida pela troca de pulso,
    /// RF-20): o mínimo de [`Self::MIN_SECS`] vale para a soma, e entram todos ou nenhum
    /// (21 s + 29 s registram os dois). Com mais de um pedaço, todos recebem a mesma marca
    /// de execução nova (`HistoryEntry::run`, a maior do histórico + 1); um pedaço só é a
    /// execução inteira (sem marca). Devolve se registrou.
    pub fn add_run(&mut self, mut pieces: Vec<HistoryEntry>) -> bool {
        let total: u64 = pieces.iter().map(|e| u64::from(e.secs)).sum();
        if pieces.is_empty() || total < u64::from(Self::MIN_SECS) {
            return false;
        }
        let run = (pieces.len() > 1).then(|| self.next_run());
        for piece in &mut pieces {
            piece.run = run;
        }
        self.entries.extend(pieces);
        self.entries.sort_by_key(|e| e.start);
        true
    }

    /// Marca de uma execução nova: nenhuma do histórico a tem.
    fn next_run(&self) -> u64 {
        self.entries
            .iter()
            .filter_map(|e| e.run)
            .max()
            .map_or(1, |last| last.saturating_add(1))
    }

    pub fn day_secs(&self, day: NaiveDate) -> u64 {
        self.entries
            .iter()
            .filter(|e| e.date() == day)
            .map(|e| u64::from(e.secs))
            .sum()
    }

    /// Cada entrada com o número da sessão (execução contínua) a que pertence, de 1 em
    /// diante na ordem cronológica: os pedaços de uma execução dividida
    /// (`HistoryEntry::run`) têm o mesmo número, dado no 1º deles. Regra única das sessões
    /// de [`Self::totals`] e da coluna “Sessão” do CSV.
    pub fn sessions(&self) -> impl Iterator<Item = (usize, &HistoryEntry)> {
        let mut numbers: HashMap<u64, usize> = HashMap::new();
        let mut count = 0;
        self.entries.iter().map(move |e| {
            let number = match e.run {
                Some(run) => *numbers.entry(run).or_insert_with(|| {
                    count += 1;
                    count
                }),
                None => {
                    count += 1;
                    count
                }
            };
            (number, e)
        })
    }

    /// Tempo e sessões do período ([`Totals`]: uma execução dividida conta uma sessão, no
    /// período do 1º pedaço).
    pub fn totals(&self, period: Period, today: NaiveDate) -> Totals {
        let mut last = 0;
        let mut totals = Totals::default();
        for (number, e) in self.sessions() {
            // Número novo = 1º pedaço da sessão (conta mesmo fora do período).
            let starts_a_session = number > last;
            last = last.max(number);
            if period.contains(e.date(), today) {
                totals.secs += u64::from(e.secs);
                totals.sessions += usize::from(starts_a_session);
            }
        }
        totals
    }

    fn practiced_days(&self) -> Vec<NaiveDate> {
        let mut days: Vec<NaiveDate> = self.entries.iter().map(HistoryEntry::date).collect();
        days.sort_unstable();
        days.dedup();
        days
    }

    /// Dias consecutivos com prática até hoje (ou até ontem, se hoje ainda não houve).
    pub fn streak(&self, today: NaiveDate) -> u32 {
        let days = self.practiced_days();
        let mut cursor = if days.contains(&today) {
            today
        } else {
            today - Duration::days(1)
        };
        let mut count = 0;
        while days.binary_search(&cursor).is_ok() {
            count += 1;
            cursor -= Duration::days(1);
        }
        count
    }

    /// Maior sequência de dias consecutivos do histórico.
    pub fn record_streak(&self) -> u32 {
        let days = self.practiced_days();
        let mut best = 0;
        let mut run = 0;
        let mut prev: Option<NaiveDate> = None;
        for d in days {
            run = match prev {
                Some(p) if d - p == Duration::days(1) => run + 1,
                _ => 1,
            };
            best = best.max(run);
            prev = Some(d);
        }
        best
    }

    /// Minutos por dia nos últimos `days` dias, do mais antigo para hoje.
    pub fn minutes_by_day(&self, today: NaiveDate, days: u32) -> Vec<(NaiveDate, u64)> {
        (0..days)
            .rev()
            .map(|back| {
                let d = today - Duration::days(i64::from(back));
                (d, self.day_secs(d) / 60)
            })
            .collect()
    }

    /// Exercícios distintos, do mais recente ao mais antigo, com o último nome usado.
    pub fn exercises(&self) -> Vec<(ExerciseKey, String)> {
        let mut out: Vec<(ExerciseKey, String)> = Vec::new();
        for e in self.entries.iter().rev() {
            let key = e.key();
            if !out.iter().any(|(k, _)| *k == key) {
                out.push((key, e.exercise.clone()));
            }
        }
        out
    }

    /// Unidade das estatísticas do exercício: a da sessão mais recente dele.
    pub fn speed_unit(&self, key: &ExerciseKey) -> Option<SpeedUnit> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.key() == *key)
            .map(HistoryEntry::speed_unit)
    }

    /// Entradas do exercício na unidade das estatísticas dele, com o número da sessão
    /// ([`Self::sessions`]), em ordem cronológica.
    fn comparable(&self, key: &ExerciseKey) -> impl Iterator<Item = (usize, &HistoryEntry)> {
        let unit = self.speed_unit(key);
        self.sessions()
            .filter(move |(_, e)| e.key() == *key && Some(e.speed_unit()) == unit)
    }

    /// Maior BPM do exercício na unidade de [`Self::speed_unit`]
    /// (`HistoryEntry::max_speed`: sessões em pulsos diferentes da mesma figura comparadas
    /// em figuras por minuto; as de outra figura ficam de fora).
    pub fn max_bpm(&self, key: &ExerciseKey) -> Option<u16> {
        self.comparable(key).map(|(_, e)| e.max_speed()).max()
    }

    /// BPM máximo de cada uma das últimas `limit` sessões do exercício na unidade de
    /// [`Self::speed_unit`], em ordem cronológica (a mesma medida de [`Self::max_bpm`]): um
    /// ponto por sessão ([`Self::sessions`]), com o maior `max_speed` dos pedaços dela que
    /// estão na unidade (E8-2).
    pub fn evolution(&self, key: &ExerciseKey, limit: usize) -> Vec<u16> {
        let mut points: Vec<u16> = Vec::new();
        let mut index: HashMap<usize, usize> = HashMap::new();
        for (number, e) in self.comparable(key) {
            let speed = e.max_speed();
            match index.get(&number) {
                Some(&i) => points[i] = points[i].max(speed),
                None => {
                    index.insert(number, points.len());
                    points.push(speed);
                }
            }
        }
        points.split_off(points.len().saturating_sub(limit))
    }

    /// Sessões mais recentes primeiro.
    pub fn recent(&self, limit: usize) -> impl Iterator<Item = &HistoryEntry> {
        self.entries.iter().rev().take(limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// Fuso fixo de −03:00 (os testes não dependem do fuso da máquina).
    fn brt() -> FixedOffset {
        FixedOffset::west_opt(3 * 3600).unwrap()
    }

    fn entry(
        y: i32,
        m: u32,
        d: u32,
        h: u32,
        secs: u32,
        item: Option<u64>,
        bpm: u16,
    ) -> HistoryEntry {
        HistoryEntry {
            start: brt().with_ymd_and_hms(y, m, d, h, 0, 0).single().unwrap(),
            secs,
            item_id: item,
            exercise: "Ex".into(),
            mode: SessionMode::Free,
            bpm_start: Bpm::new(f64::from(bpm)),
            bpm_end: Bpm::new(f64::from(bpm)),
            bpm_max: Bpm::new(f64::from(bpm)),
            pulse: Pulse::Figure,
            den: 4,
            run: None,
        }
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn short_sessions_are_ignored() {
        let mut log = PracticeLog::default();
        assert!(!log.add(entry(2026, 11, 20, 10, 29, None, 100)));
        assert!(log.add(entry(2026, 11, 20, 10, 30, None, 100)));
    }

    #[test]
    fn streak_counts_until_yesterday_and_today() {
        let mut log = PracticeLog::default();
        for d in [17, 18, 19, 20] {
            log.add(entry(2026, 11, d, 20, 600, None, 100));
        }
        assert_eq!(log.streak(day(2026, 11, 21)), 4);
        log.add(entry(2026, 11, 21, 8, 600, None, 100));
        assert_eq!(log.streak(day(2026, 11, 21)), 5);
        assert_eq!(log.streak(day(2026, 11, 23)), 0);
        assert_eq!(log.record_streak(), 5);
    }

    #[test]
    fn session_before_midnight_counts_for_that_day() {
        let mut log = PracticeLog::default();
        log.add(entry(2026, 11, 20, 23, 1800, None, 100));
        assert_eq!(log.day_secs(day(2026, 11, 20)), 1800);
        assert_eq!(log.day_secs(day(2026, 11, 21)), 0);
    }

    #[test]
    fn streak_across_dst_change() {
        // Sessões às 23:30 antes e depois de uma troca de −03:00 para −02:00: a data de cada
        // uma é a do fuso em que aconteceu, então a sequência não se parte nem se duplica.
        let summer = FixedOffset::west_opt(2 * 3600).unwrap();
        let at = |tz: FixedOffset, d: u32| HistoryEntry {
            start: tz
                .with_ymd_and_hms(2026, 10, d, 23, 30, 0)
                .single()
                .unwrap(),
            ..entry(2026, 10, d, 12, 600, None, 100)
        };
        let mut log = PracticeLog::default();
        log.add(at(brt(), 3));
        log.add(at(summer, 4));
        log.add(at(summer, 5));
        assert_eq!(log.streak(day(2026, 10, 5)), 3);
        assert_eq!(log.day_secs(day(2026, 10, 4)), 600);
    }

    #[test]
    fn unsorted_file_is_sorted_on_read() {
        let mut log = PracticeLog::default();
        log.add(entry(2026, 11, 18, 9, 600, Some(1), 90));
        log.add(entry(2026, 11, 19, 9, 600, Some(1), 100));
        let mut value = serde_json::to_value(&log).unwrap();
        value["entries"].as_array_mut().unwrap().reverse();
        let back: PracticeLog = serde_json::from_value(value).unwrap();
        assert_eq!(back, log);
        assert_eq!(back.evolution(&ExerciseKey::Item(1), 5), vec![90, 100]);
    }

    #[test]
    fn totals_by_period() {
        let mut log = PracticeLog::default();
        log.add(entry(2026, 11, 16, 9, 600, None, 100)); // segunda
        log.add(entry(2026, 11, 15, 9, 600, None, 100)); // domingo anterior
        log.add(entry(2026, 10, 30, 9, 600, None, 100));
        let today = day(2026, 11, 21);
        assert_eq!(log.totals(Period::Week, today).sessions, 1);
        assert_eq!(log.totals(Period::Month, today).sessions, 2);
        assert_eq!(log.totals(Period::All, today).sessions, 3);
    }

    #[test]
    fn evolution_by_item() {
        let mut log = PracticeLog::default();
        log.add(entry(2026, 11, 1, 9, 600, Some(7), 100));
        log.add(entry(2026, 11, 2, 9, 600, Some(7), 108));
        log.add(entry(2026, 11, 3, 9, 600, Some(8), 90));
        let key = ExerciseKey::Item(7);
        assert_eq!(log.evolution(&key, 10), vec![100, 108]);
        assert_eq!(log.max_bpm(&key), Some(108));
        assert_eq!(log.exercises().len(), 2);
    }

    /// Sessões em pulsos diferentes da mesma figura comparam em figuras por minuto: ♩. =
    /// 70 (210 ♪/min) vence ♪ = 180 (X5-2).
    #[test]
    fn max_and_evolution_compare_in_figures_per_minute() {
        let mut log = PracticeLog::default();
        log.add(HistoryEntry {
            den: 8,
            ..entry(2026, 11, 1, 9, 600, Some(7), 180)
        });
        log.add(HistoryEntry {
            pulse: Pulse::Dotted,
            den: 8,
            ..entry(2026, 11, 2, 9, 600, Some(7), 70)
        });
        let key = ExerciseKey::Item(7);
        assert_eq!(log.evolution(&key, 10), vec![180, 210]);
        assert_eq!(log.max_bpm(&key), Some(210));
        assert_eq!(log.speed_unit(&key), Some(SpeedUnit::Figures { den: 8 }));
        assert_eq!(SpeedUnit::Figures { den: 8 }.plural(), "colcheias");
    }

    /// Outra figura não se compara: 4/4 ♩ = 120 e depois 6/8 ♩. = 120 não viram “120 →
    /// 360”; as estatísticas usam a figura da sessão mais recente (E6-6).
    #[test]
    fn other_figures_are_not_compared() {
        let mut log = PracticeLog::default();
        log.add(entry(2026, 11, 1, 9, 600, Some(7), 150));
        log.add(HistoryEntry {
            pulse: Pulse::Dotted,
            den: 8,
            ..entry(2026, 11, 2, 9, 600, Some(7), 120)
        });
        let key = ExerciseKey::Item(7);
        assert_eq!(log.evolution(&key, 10), vec![360]);
        assert_eq!(log.max_bpm(&key), Some(360));
        log.add(entry(2026, 11, 3, 9, 600, Some(7), 130));
        assert_eq!(log.evolution(&key, 10), vec![150, 130]);
        assert_eq!(log.max_bpm(&key), Some(150));
        assert_eq!(log.speed_unit(&key), Some(SpeedUnit::Figures { den: 4 }));
    }

    /// Na polirritmia o BPM conta os pulsos da referência: um arquivo antigo que gravou o
    /// pulso pontuado do preset não vira × 3, e a poli não se compara com o Compasso (E6-2).
    #[test]
    fn poly_sessions_count_reference_pulses() {
        let poly = HistoryEntry {
            mode: SessionMode::Poly { a: 3, b: 2 },
            pulse: Pulse::Dotted,
            den: 8,
            ..entry(2026, 11, 2, 9, 600, Some(7), 90)
        };
        assert_eq!(poly.max_speed(), 90);
        assert_eq!(poly.speed_unit(), SpeedUnit::ReferencePulses);
        assert_eq!(poly.unit_label(), "pulso da referência");
        let mut log = PracticeLog::default();
        log.add(entry(2026, 11, 1, 9, 600, Some(7), 200));
        log.add(poly);
        let key = ExerciseKey::Item(7);
        assert_eq!(
            (log.max_bpm(&key), log.evolution(&key, 10)),
            (Some(90), vec![90])
        );
    }

    /// O BPM fracionário vai inteiro à comparação: ♩. = 33,33 vale 100 colcheias, não 99
    /// (A6-3); a unidade por extenso sai da regra das figuras.
    #[test]
    fn fractional_bpm_is_normalized_before_rounding() {
        let dotted = HistoryEntry {
            pulse: Pulse::Dotted,
            den: 8,
            bpm_max: Bpm::new(33.33),
            ..entry(2026, 11, 2, 9, 600, None, 33)
        };
        assert_eq!(dotted.max_speed(), 100);
        assert_eq!(dotted.unit_label(), "semínima pontuada");
        assert_eq!(
            entry(2026, 11, 2, 9, 600, None, 60).unit_label(),
            "semínima"
        );
        let json = serde_json::to_string(&dotted).unwrap();
        assert!(json.contains(r#""bpm_max":33.33"#), "{json}");
        let back: HistoryEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(back, dotted);
    }

    /// Uma execução dividida em pedaços entra inteira se a soma passa de 30 s (21 s + 29 s)
    /// e nenhum pedaço entra se não passa (A6-1).
    #[test]
    fn a_run_counts_its_total() {
        let mut log = PracticeLog::default();
        assert!(log.add_run(vec![
            entry(2026, 11, 20, 10, 21, None, 100),
            entry(2026, 11, 20, 11, 29, None, 100),
        ]));
        assert_eq!(log.entries().len(), 2);
        assert!(!log.add_run(vec![
            entry(2026, 11, 21, 10, 10, None, 100),
            entry(2026, 11, 21, 11, 19, None, 100),
        ]));
        assert!(!log.add_run(Vec::new()));
        assert_eq!(log.entries().len(), 2);
    }

    /// Arquivos anteriores ao pulso leem como figura (e o denominador como 4, os BPMs
    /// inteiros como antes); o pulso vai e volta no JSON.
    #[test]
    fn pulse_is_read_leniently() {
        let old = r#"{"entries":[{"start":"2026-11-20T10:00:00-03:00","secs":60,"bpm_max":90}]}"#;
        let (log, issues) =
            crate::lenient::count_issues(|| serde_json::from_str::<PracticeLog>(old).unwrap());
        let read = &log.entries()[0];
        assert_eq!(
            (read.pulse, read.den, read.bpm_max, issues),
            (Pulse::Figure, 4, Bpm::new(90.0), 0)
        );
        let mut log = PracticeLog::default();
        log.add(HistoryEntry {
            pulse: Pulse::Dotted,
            den: 8,
            ..entry(2026, 11, 2, 9, 600, None, 60)
        });
        let json = serde_json::to_string(&log).unwrap();
        assert!(!json.contains("run"), "sem marca de execução: {json}");
        let (back, issues) =
            crate::lenient::count_issues(|| serde_json::from_str::<PracticeLog>(&json).unwrap());
        assert_eq!((back, issues), (log, 0));
        let bogus = old.replace(r#""bpm_max":90"#, r#""bpm_max":90,"pulse":"X""#);
        let (log, issues) =
            crate::lenient::count_issues(|| serde_json::from_str::<PracticeLog>(&bogus).unwrap());
        assert_eq!((log.entries()[0].pulse, issues), (Pulse::Figure, 1));
        let read_den = |den: &str| {
            let json = old.replace(r#""bpm_max":90"#, &format!(r#""bpm_max":90,"den":{den}"#));
            let (log, issues) = crate::lenient::count_issues(|| {
                serde_json::from_str::<PracticeLog>(&json).unwrap()
            });
            (log.entries()[0].den, issues)
        };
        assert_eq!(read_den("8"), (8, 0));
        assert_eq!(read_den("6"), (4, 1), "o válido mais próximo");
        assert_eq!(read_den(r#""x""#), (4, 1));
    }

    /// Um arquivo anterior ao denominador com o pulso pontuado é /8 (o pontuado só existe
    /// no composto): ♩. = 60 vale 180 colcheias e a unidade é “semínima pontuada”, pela
    /// mesma `BeatUnit` nas duas leituras (E7-1).
    #[test]
    fn old_dotted_session_reads_as_eighths() {
        let read = |extra: &str| {
            let json = format!(
                r#"{{"start":"2026-11-20T10:00:00-03:00","secs":60,"bpm_max":60,"pulse":"Dotted"{extra}}}"#
            );
            crate::lenient::count_issues(|| serde_json::from_str::<HistoryEntry>(&json).unwrap())
        };
        let (old, issues) = read("");
        assert_eq!((old.pulse, old.den, issues), (Pulse::Dotted, 8, 0));
        assert_eq!(
            (old.max_speed(), old.unit_label()),
            (180, "semínima pontuada")
        );
        assert_eq!(old.speed_unit(), SpeedUnit::Figures { den: 8 });
        let (unreadable, issues) = read(r#","den":"x""#);
        assert_eq!((unreadable.den, issues), (8, 1));
        // Pontuado numa figura lenta não existe: a figura, contando a correção.
        let (slow, issues) = read(r#","den":4"#);
        assert_eq!((slow.pulse, slow.den, issues), (Pulse::Figure, 4, 1));
        assert_eq!((slow.max_speed(), slow.unit_label()), (60, "semínima"));
        // Em memória, a mesma regra decide as duas leituras (sem × 3 numa figura lenta).
        let literal = HistoryEntry {
            pulse: Pulse::Dotted,
            ..entry(2026, 11, 2, 9, 600, None, 60)
        };
        assert_eq!(
            (literal.max_speed(), literal.unit_label()),
            (60, "semínima")
        );
    }

    /// Os pedaços de uma execução dividida recebem a mesma marca, nova a cada execução, e
    /// contam uma sessão só, no período do 1º pedaço; a sessão inteira fica sem marca
    /// (A7-4).
    #[test]
    fn a_split_run_counts_as_one_session() {
        let mut log = PracticeLog::default();
        assert!(log.add(entry(2026, 11, 15, 9, 600, None, 100)));
        // Domingo 23:59 → segunda: começou na semana anterior.
        let late = |m: u32| HistoryEntry {
            start: brt()
                .with_ymd_and_hms(2026, 11, 15, 23, m, 0)
                .single()
                .unwrap(),
            ..entry(2026, 11, 15, 23, 20, None, 100)
        };
        assert!(log.add_run(vec![late(58), entry(2026, 11, 16, 0, 40, None, 100)]));
        assert!(log.add_run(vec![
            entry(2026, 11, 17, 9, 300, None, 100),
            entry(2026, 11, 17, 10, 300, None, 100),
            entry(2026, 11, 17, 11, 300, None, 100),
        ]));
        let runs: Vec<Option<u64>> = log.entries().iter().map(|e| e.run).collect();
        assert_eq!(
            runs,
            vec![None, Some(1), Some(1), Some(2), Some(2), Some(2)]
        );
        let numbers: Vec<usize> = log.sessions().map(|(n, _)| n).collect();
        assert_eq!(numbers, vec![1, 2, 2, 3, 3, 3]);
        let today = day(2026, 11, 21);
        assert_eq!(
            log.totals(Period::Week, today),
            Totals {
                secs: 40 + 900,
                sessions: 1
            }
        );
        assert_eq!(log.totals(Period::All, today).sessions, 3);
        let back: PracticeLog =
            serde_json::from_str(&serde_json::to_string(&log).unwrap()).unwrap();
        assert_eq!(back, log, "a marca vai e volta no arquivo");
        let bogus = r#"{"entries":[{"start":"2026-11-20T10:00:00-03:00","run":"x"}]}"#;
        let (log, issues) =
            crate::lenient::count_issues(|| serde_json::from_str::<PracticeLog>(bogus).unwrap());
        assert_eq!((log.entries()[0].run, issues), (None, 1));
    }

    /// A evolução tem um ponto por sessão: os 3 pedaços de uma execução dividida viram um
    /// ponto, com o maior BPM deles na unidade do exercício (E8-2).
    #[test]
    fn evolution_has_one_point_per_session() {
        let mut log = PracticeLog::default();
        assert!(log.add(entry(2026, 11, 16, 9, 600, Some(7), 90)));
        assert!(log.add_run(vec![
            entry(2026, 11, 17, 9, 300, Some(7), 100),
            entry(2026, 11, 17, 10, 300, Some(7), 112),
            entry(2026, 11, 17, 11, 300, Some(7), 104),
        ]));
        assert!(log.add(entry(2026, 11, 18, 9, 600, Some(7), 108)));
        let key = ExerciseKey::Item(7);
        assert_eq!(log.evolution(&key, 10), vec![90, 112, 108]);
        assert_eq!(log.evolution(&key, 2), vec![112, 108]);
        assert_eq!(log.max_bpm(&key), Some(112));
    }

    /// Num log relido com as marcas 1 e 2, a execução nova recebe a 3 e as sessões
    /// continuam a numeração (E8-5).
    #[test]
    fn a_reread_log_continues_the_run_marks() {
        let mut log = PracticeLog::default();
        for d in [16, 17] {
            assert!(log.add_run(vec![
                entry(2026, 11, d, 9, 20, None, 100),
                entry(2026, 11, d, 10, 20, None, 100),
            ]));
        }
        assert!(log.add(entry(2026, 11, 18, 9, 600, None, 100)));
        let mut back: PracticeLog =
            serde_json::from_str(&serde_json::to_string(&log).unwrap()).unwrap();
        assert!(back.add_run(vec![
            entry(2026, 11, 19, 9, 20, None, 100),
            entry(2026, 11, 19, 10, 20, None, 100),
        ]));
        let runs: Vec<Option<u64>> = back.entries().iter().map(|e| e.run).collect();
        assert_eq!(
            runs,
            vec![Some(1), Some(1), Some(2), Some(2), None, Some(3), Some(3)]
        );
        let numbers: Vec<usize> = back.sessions().map(|(n, _)| n).collect();
        assert_eq!(numbers, vec![1, 1, 2, 2, 3, 4, 4]);
        assert_eq!(back.totals(Period::All, day(2026, 11, 21)).sessions, 4);
    }

    /// O speed trainer dos arquivos antigos (inteiros) lê igual (A6-3).
    #[test]
    fn old_speed_trainer_mode_reads() {
        let mode: SessionMode =
            serde_json::from_str(r#"{"SpeedTrainer":{"start":96,"target":132}}"#).unwrap();
        assert_eq!(
            mode,
            SessionMode::SpeedTrainer {
                start: Bpm::new(96.0),
                target: Bpm::new(132.0)
            }
        );
        assert_eq!(
            serde_json::to_string(&mode).unwrap(),
            r#"{"SpeedTrainer":{"start":96,"target":132}}"#
        );
    }

    /// Ao dividir a sessão pela troca de pulso, o speed trainer passa à unidade nova pela
    /// regra do domain (mesma figura converte; outra figura mantém).
    #[test]
    fn session_mode_follows_the_meter_change() {
        use crate::meter::TimeSignature;
        let figure = Meter::new(TimeSignature::new(6, 8), Pulse::Figure);
        let dotted = figure.with_pulse(Pulse::Dotted);
        let mode = SessionMode::SpeedTrainer {
            start: Bpm::new(180.0),
            target: Bpm::new(210.0),
        };
        assert_eq!(
            mode.for_meter_change(figure, dotted),
            SessionMode::SpeedTrainer {
                start: Bpm::new(60.0),
                target: Bpm::new(70.0)
            }
        );
        // Do valor não arredondado: ♩. = 33,33 volta a ♪ = 99,99, não 99 (A6-3).
        let third = SessionMode::SpeedTrainer {
            start: Bpm::new(33.33),
            target: Bpm::new(40.0),
        };
        assert_eq!(
            third.for_meter_change(dotted, figure),
            SessionMode::SpeedTrainer {
                start: Bpm::new(99.99),
                target: Bpm::new(120.0)
            }
        );
        let four = Meter::default();
        let six = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        assert_eq!(
            mode.for_meter_change(four, six),
            mode,
            "outra figura: o número fica"
        );
        let gap = SessionMode::Gap { play: 2, mute: 1 };
        assert_eq!(gap.for_meter_change(figure, dotted), gap);
    }
}
