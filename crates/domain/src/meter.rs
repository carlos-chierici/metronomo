//! Compasso, pulso, unidade do tempo, agrupamento e níveis de acento por tempo.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::lenient::{from_value_or_default, note_issue, number_of};
use crate::notation::{Figure, NoteValue};
use crate::rhythm::Subdivision;
use crate::tempo::Bpm;
use crate::unit_text::{SubdivisionText, UnitTexts};

/// Fórmula de compasso: numerador 1–16, denominador 2, 4, 8 ou 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct TimeSignature {
    num: u8,
    den: u8,
}

impl TimeSignature {
    pub const MAX_BEATS: u8 = 16;
    pub const DENOMINATORS: [u8; 4] = [2, 4, 8, 16];
    pub const PRESETS: [(u8, u8); 8] = [
        (2, 4),
        (3, 4),
        (4, 4),
        (5, 4),
        (6, 8),
        (7, 8),
        (9, 8),
        (12, 8),
    ];

    pub fn new(num: u8, den: u8) -> Self {
        let num = num.clamp(1, Self::MAX_BEATS);
        let den = Self::DENOMINATORS
            .into_iter()
            .min_by_key(|d| d.abs_diff(den))
            .unwrap_or(4);
        Self { num, den }
    }

    pub fn num(self) -> u8 {
        self.num
    }

    pub fn den(self) -> u8 {
        self.den
    }

    pub fn with_num(self, num: u8) -> Self {
        Self::new(num, self.den)
    }

    pub fn with_den(self, den: u8) -> Self {
        Self::new(self.num, den)
    }

    pub fn label(self) -> String {
        format!("{}/{}", self.num, self.den)
    }

    /// Figura de cada clique (o denominador).
    pub(crate) fn figure(self) -> Figure {
        Figure::of(self.den)
    }

    /// Compasso composto: numerador múltiplo de 3 a partir de 6 com figura rápida (6/8,
    /// 9/8, 12/8, 15/8 e os mesmos em /16). Só nele o tempo pode ser a figura pontuada.
    pub fn is_compound(self) -> bool {
        self.num >= 6 && self.num.is_multiple_of(3) && self.figure().is_fast()
    }
}

/// Pulso do compasso: o que vale um tempo. Num compasso composto o músico conta a figura
/// pontuada (6/8 = 2 tempos de semínima pontuada); fora dele vale sempre a figura.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pulse {
    /// Cada figura do denominador é um tempo (6/8 = 6 tempos de colcheia).
    #[default]
    Figure,
    /// Três figuras do denominador formam um tempo pontuado (6/8 = 2 tempos de ♩.).
    Dotted,
}

impl Pulse {
    pub const ALL: [Self; 2] = [Self::Figure, Self::Dotted];

    /// Figuras do denominador em cada tempo.
    pub(crate) fn figures_per_beat(self) -> u8 {
        match self {
            Self::Figure => 1,
            Self::Dotted => 3,
        }
    }

    /// Nome do pulso (coluna “Pulso” do CSV da Prática).
    pub fn label(self) -> &'static str {
        match self {
            Self::Figure => "Figura",
            Self::Dotted => "Pontuado",
        }
    }
}

/// Subdivisões do tempo pontuado: só o pulso, 3 e 6 notas por tempo.
const DOTTED_SUBDIVISIONS: [Subdivision; 3] = [
    Subdivision::Quarter,
    Subdivision::Triplet,
    Subdivision::Sextuplet,
];

/// Unidade de tempo: a figura do denominador, simples ou pontuada (o BPM conta esta
/// unidade). Só é pontuada em compasso composto (garantido por [`Meter`]). Os textos vêm
/// da tabela de `unit_text`, montada pela regra das figuras.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BeatUnit {
    figure: Figure,
    pulse: Pulse,
}

impl BeatUnit {
    /// As 4 figuras e as 2 pontuadas (só /8 e /16 têm compasso composto).
    pub(crate) const ALL: [Self; 6] = [
        Self::of(Figure::Half, Pulse::Figure),
        Self::of(Figure::Quarter, Pulse::Figure),
        Self::of(Figure::Eighth, Pulse::Figure),
        Self::of(Figure::Sixteenth, Pulse::Figure),
        Self::of(Figure::Eighth, Pulse::Dotted),
        Self::of(Figure::Sixteenth, Pulse::Dotted),
    ];

    const fn of(figure: Figure, pulse: Pulse) -> Self {
        Self { figure, pulse }
    }

    /// A unidade de uma figura com um pulso (o pontuado só existe nas figuras rápidas, as
    /// do compasso composto; numa lenta vale a figura).
    pub(crate) fn from_parts(figure: Figure, pulse: Pulse) -> Self {
        let pulse = if figure.is_fast() {
            pulse
        } else {
            Pulse::Figure
        };
        Self::of(figure, pulse)
    }

    /// Posição em [`Self::ALL`] (o pontuado só existe em figura rápida).
    pub(crate) fn index(self) -> usize {
        match (self.pulse, self.figure) {
            (Pulse::Figure, Figure::Half) => 0,
            (Pulse::Figure, Figure::Quarter) => 1,
            (Pulse::Figure, Figure::Eighth) => 2,
            (Pulse::Figure, Figure::Sixteenth) => 3,
            (Pulse::Dotted, Figure::Sixteenth) => 5,
            (Pulse::Dotted, _) => 4,
        }
    }

    fn texts(self) -> &'static UnitTexts {
        UnitTexts::of(self)
    }

    /// Figura do denominador (a nota de cada clique da subdivisão de 3 no pontuado).
    pub(crate) fn figure(self) -> Figure {
        self.figure
    }

    /// O pulso desta unidade (a figura, quando o pontuado não existe na figura).
    pub(crate) fn pulse(self) -> Pulse {
        self.pulse
    }

    pub fn is_dotted(self) -> bool {
        self.pulse == Pulse::Dotted
    }

    /// Figuras do denominador em cada tempo desta unidade (3 no pontuado).
    pub(crate) fn figures_per_beat(self) -> u8 {
        self.pulse.figures_per_beat()
    }

    /// Valor de nota do tempo: a figura, ou no pontuado o dobro dela (♩. soma 3 ♪).
    pub(crate) fn note(self) -> NoteValue {
        if self.is_dotted() {
            self.figure.note().doubled()
        } else {
            self.figure.note()
        }
    }

    /// “semínima”, “semínima pontuada” (6/8) ou “colcheia pontuada” (6/16).
    pub fn name(self) -> &'static str {
        self.texts().name()
    }

    /// Glifo na fonte de símbolos (“♩.” é o glifo da semínima mais o ponto); a mínima não
    /// tem glifo garantido.
    pub fn glyph(self) -> Option<&'static str> {
        self.texts().glyph()
    }

    /// Glifo, ou o nome quando não há glifo (legenda “♩. = 60”).
    pub fn symbol(self) -> &'static str {
        self.texts().symbol()
    }

    /// “♩. (semínima pontuada)” ou só “mínima”.
    pub fn label(self) -> &'static str {
        self.texts().label()
    }

    /// Texto curto de uma opção: “♩. semínima pontuada” (sem parênteses).
    pub fn choice_label(self) -> &'static str {
        self.texts().choice_label()
    }

    /// “Cada clique = ♪ (colcheia)” ou, no pontuado, “Cada tempo = ♩. (semínima pontuada)”.
    pub fn beat_line(self) -> &'static str {
        self.texts().beat_line()
    }

    /// Agrupa em 3 e 2 (figura rápida simples) ou em 4 e 3 (figuras lentas e o tempo
    /// pontuado, que já é a soma de 3 figuras).
    pub(crate) fn is_fast(self) -> bool {
        !self.is_dotted() && self.figure.is_fast()
    }

    /// Subdivisões que fazem sentido para esta unidade, na ordem do seletor.
    pub fn subdivisions(self) -> &'static [Subdivision] {
        if self.is_dotted() {
            &DOTTED_SUBDIVISIONS
        } else {
            &Subdivision::ALL
        }
    }

    pub(crate) fn allows(self, sub: Subdivision) -> bool {
        self.subdivisions().contains(&sub)
    }

    /// Subdivisão ao passar para esta unidade: colcheias (3 por tempo) no pontuado, para
    /// que a figura continue soando; 1 por tempo na figura (cada clique já é a figura).
    pub(crate) fn default_subdivision(self) -> Subdivision {
        if self.is_dotted() {
            Subdivision::Triplet
        } else {
            Subdivision::Quarter
        }
    }

    /// A própria subdivisão, se vale nesta unidade; senão a padrão da unidade.
    pub(crate) fn fit(self, sub: Subdivision) -> Subdivision {
        if self.allows(sub) {
            sub
        } else {
            self.default_subdivision()
        }
    }

    /// Textos da subdivisão nesta unidade (uma que não vale aqui usa a padrão da unidade,
    /// pela regra de [`Self::fit`]).
    pub fn subdivision_text(self, sub: Subdivision) -> SubdivisionText {
        self.texts().subdivision(sub)
    }
}

/// Fórmula efetiva: o compasso com o pulso. Decide quantos tempos o compasso tem, a
/// unidade que o BPM conta, o agrupamento e os textos — a regra única do pulso pontuado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Meter {
    signature: TimeSignature,
    pulse: Pulse,
}

impl Meter {
    /// Fora do compasso composto o pulso é sempre a figura.
    pub fn new(signature: TimeSignature, pulse: Pulse) -> Self {
        let pulse = if signature.is_compound() {
            pulse
        } else {
            Pulse::Figure
        };
        Self { signature, pulse }
    }

    pub fn signature(self) -> TimeSignature {
        self.signature
    }

    pub fn pulse(self) -> Pulse {
        self.pulse
    }

    pub fn is_compound(self) -> bool {
        self.signature.is_compound()
    }

    /// Tempos do compasso: o numerador, ou numerador ÷ 3 no pontuado.
    pub fn beats(self) -> u8 {
        self.signature.num() / self.pulse.figures_per_beat()
    }

    pub fn unit(self) -> BeatUnit {
        BeatUnit {
            figure: self.signature.figure(),
            pulse: self.pulse,
        }
    }

    /// Agrupamento sobre os tempos efetivos (6/8 pontuado: 2 tempos, simples).
    pub fn grouping(self) -> Grouping {
        Grouping::new(self.beats(), self.unit())
    }

    /// “6/8”, ou “6/8 (♩.)” no pontuado (tabelas, compacto, treinador).
    pub fn label(self) -> String {
        let label = self.signature.label();
        match self.unit().glyph().filter(|_| self.unit().is_dotted()) {
            Some(glyph) => format!("{label} ({glyph})"),
            None => label,
        }
    }

    /// No pontuado, “2 tempos de 3 colcheias”: o pontuado só existe a partir de 6/8, então
    /// são sempre 2 ou mais tempos de 3 figuras (plural nos dois).
    pub fn beat_summary(self) -> Option<String> {
        self.unit().is_dotted().then(|| {
            format!(
                "{} tempos de {} {}",
                self.beats(),
                self.pulse.figures_per_beat(),
                self.signature.figure().note().plural()
            )
        })
    }

    /// Outro pulso no mesmo compasso (ignorado fora do composto).
    pub fn with_pulse(self, pulse: Pulse) -> Self {
        Self::new(self.signature, pulse)
    }

    /// Outro compasso mantendo o pulso enquanto for composto (a troca crua).
    pub(crate) fn with_signature(self, signature: TimeSignature) -> Self {
        Self::new(signature, self.pulse)
    }

    /// Compasso escolhido pelo músico: entrar num composto vindo de um simples volta ao
    /// pulso `remembered` (o do último composto escolhido, `Measure::compound_pulse`; o
    /// pontuado, se nunca houve: 6/8 é contado em 2); entre compostos o pulso fica; sair do
    /// composto volta à figura. O BPM segue [`Self::convert_bpm`].
    pub(crate) fn chosen(self, signature: TimeSignature, remembered: Pulse) -> Self {
        let pulse = if signature.is_compound() && !self.is_compound() {
            remembered
        } else {
            self.pulse
        };
        Self::new(signature, pulse)
    }

    /// O BPM `bpm`, contado na unidade desta fórmula, ao passar para `to` (regra única da
    /// conversão, §4.6.7: preset, sessão do histórico e BPM que soa ao desligar o
    /// treinador). Converte só quando [`Self::converts_tempo_to`] (outro pulso na mesma
    /// figura), mantendo as figuras por minuto com as 2 casas do arquivo: ♪ = 180 ↔ ♩. =
    /// 60, 7/8 ♪ = 200 → 9/8 ♩. ≈ 66,67. Com outra figura (4/4 → 6/8) o número fica: o
    /// tempo continua com a mesma duração.
    pub fn convert_bpm(self, bpm: Bpm, to: Self) -> Bpm {
        if self.converts_tempo_to(to) {
            bpm.scaled(self.tempo_factor_to(to))
        } else {
            bpm
        }
    }

    /// Fator do BPM ao passar para `other` com a mesma figura (só `convert_bpm` o usa,
    /// depois de [`Self::converts_tempo_to`]): figuras por tempo de cá ÷ de lá.
    fn tempo_factor_to(self, other: Self) -> f64 {
        f64::from(self.pulse.figures_per_beat()) / f64::from(other.pulse.figures_per_beat())
    }

    /// Passar para `other` muda o número do BPM (outro pulso com a mesma figura)?
    pub fn converts_tempo_to(self, other: Self) -> bool {
        self.pulse != other.pulse && self.signature.figure() == other.signature.figure()
    }
}

impl TimeSignature {
    /// Compasso lido de números quaisquer (arquivo): arredonda e ajusta às faixas, contando
    /// a correção quando o valor lido não era o guardado.
    pub(crate) fn read(num: f64, den: f64) -> Self {
        let clamp_u8 = |v: f64| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let r = v.round().clamp(0.0, 255.0) as u8;
            r
        };
        let ts = Self::new(clamp_u8(num), clamp_u8(den));
        if f64::from(ts.num) != num || f64::from(ts.den) != den {
            note_issue();
        }
        ts
    }
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self { num: 4, den: 4 }
    }
}

impl<'de> Deserialize<'de> for TimeSignature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        let field = |name: &str| value.get(name).and_then(number_of);
        match (field("num"), field("den")) {
            (Some(n), Some(d)) => Ok(Self::read(n, d)),
            _ => {
                note_issue();
                Ok(Self::default())
            }
        }
    }
}

/// Divisão do compasso em grupos (ex.: 7/8 = 2 + 2 + 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grouping {
    groups: Vec<u8>,
}

impl Grouping {
    /// Regra geral (§4.6.7) sobre os tempos efetivos: até 4 tempos é simples; figuras
    /// rápidas (8 e 16) agrupam em 3 e 2, figuras lentas (2 e 4) e o tempo pontuado em 4 e 3.
    pub(crate) fn new(beats: u8, unit: BeatUnit) -> Self {
        let n = beats.clamp(1, TimeSignature::MAX_BEATS);
        let groups = if n <= 4 {
            vec![n]
        } else if unit.is_fast() {
            Self::fast(n)
        } else {
            Self::slow(n)
        };
        Self { groups }
    }

    /// Total de tempos (a soma dos grupos).
    pub fn beats(&self) -> u8 {
        self.groups.iter().sum()
    }

    /// Figuras rápidas (n ≥ 5): múltiplos de 3 em 3s; senão 3s com um ou dois 2 no fim
    /// (7 = 2 + 2 + 3, a forma usual).
    fn fast(n: u8) -> Vec<u8> {
        if n == 7 {
            return vec![2, 2, 3];
        }
        let twos = match n % 3 {
            0 => 0,
            2 => 1,
            _ => 2,
        };
        let mut groups = vec![3; usize::from((n - 2 * twos) / 3)];
        groups.extend(std::iter::repeat_n(2, usize::from(twos)));
        groups
    }

    /// Figuras lentas (n ≥ 5): 5 = 3 + 2, 6 = 3 + 3, 7 = 4 + 3; de 8 em diante grupos de 4
    /// com o resto no fim (resto 1 se junta ao último grupo).
    fn slow(n: u8) -> Vec<u8> {
        match n {
            5 => vec![3, 2],
            6 => vec![3, 3],
            7 => vec![4, 3],
            _ => {
                let mut g = vec![4; usize::from(n / 4)];
                match n % 4 {
                    0 => {}
                    1 => {
                        if let Some(last) = g.last_mut() {
                            *last += 1;
                        }
                    }
                    rest => g.push(rest),
                }
                g
            }
        }
    }

    /// Compasso sem agrupamento (um único grupo).
    pub fn is_simple(&self) -> bool {
        self.groups.len() <= 1
    }

    pub fn groups(&self) -> &[u8] {
        &self.groups
    }

    pub fn label(&self) -> String {
        if self.is_simple() {
            "Simples".to_owned()
        } else {
            self.groups
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(" + ")
        }
    }

    /// Índices dos tempos que iniciam um grupo.
    pub fn group_starts(&self) -> Vec<u8> {
        let mut starts = Vec::with_capacity(self.groups.len());
        let mut acc = 0u8;
        for g in &self.groups {
            starts.push(acc);
            acc = acc.saturating_add(*g);
        }
        starts
    }
}

/// Nível de um tempo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccentLevel {
    Accent,
    #[default]
    Normal,
    Soft,
    Mute,
}

impl AccentLevel {
    /// Próximo nível no ciclo Acento → Normal → Fraco → Mudo → Acento.
    pub fn next(self) -> Self {
        match self {
            Self::Accent => Self::Normal,
            Self::Normal => Self::Soft,
            Self::Soft => Self::Mute,
            Self::Mute => Self::Accent,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Accent => "Acento",
            Self::Normal => "Normal",
            Self::Soft => "Fraco",
            Self::Mute => "Mudo",
        }
    }

    /// Ganho relativo do nível (o Mudo não soa).
    pub fn gain(self) -> f32 {
        match self {
            Self::Accent => 1.0,
            Self::Normal => 0.75,
            Self::Soft => 0.4,
            Self::Mute => 0.0,
        }
    }

    pub fn is_audible(self) -> bool {
        self != Self::Mute
    }
}

/// Níveis de todos os tempos de um compasso; sempre 1–16 tempos.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct BeatPattern {
    levels: Vec<AccentLevel>,
}

impl BeatPattern {
    /// Acentos padrão de um agrupamento (um nível por tempo efetivo, RF-04): tempo 1 =
    /// Acento; 1º tempo de cada outro grupo = Normal; demais tempos agrupados = Fraco.
    pub(crate) fn for_grouping(grouping: &Grouping) -> Self {
        let starts = grouping.group_starts();
        let simple = grouping.is_simple();
        let levels = (0..grouping.beats())
            .map(|i| {
                if i == 0 {
                    AccentLevel::Accent
                } else if simple || starts.contains(&i) {
                    AccentLevel::Normal
                } else {
                    AccentLevel::Soft
                }
            })
            .collect();
        Self { levels }
    }

    pub fn len(&self) -> usize {
        self.levels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.levels.is_empty()
    }

    pub fn levels(&self) -> &[AccentLevel] {
        &self.levels
    }

    pub fn level(&self, index: usize) -> AccentLevel {
        self.levels.get(index).copied().unwrap_or_default()
    }

    /// Nível do tempo `index`, continuando o padrão além do fim do compasso: os tempos
    /// acrescentados repetem o ciclo dos níveis, com o Acento do tempo 1 como Normal (só o
    /// 1º tempo do compasso é a cabeça). Preenche os tempos que um numerador maior
    /// acrescenta ao compasso corrente antes de os acentos novos valerem (§4.5).
    pub fn continued_level(&self, index: usize) -> AccentLevel {
        let n = self.levels.len();
        if index < n || n == 0 {
            return self.level(index);
        }
        match self.levels[index % n] {
            AccentLevel::Accent if index.is_multiple_of(n) => AccentLevel::Normal,
            level => level,
        }
    }

    /// Alterna o nível do tempo `index` (ignora índices fora do compasso).
    pub fn cycle(&mut self, index: usize) {
        if let Some(level) = self.levels.get_mut(index) {
            *level = level.next();
        }
    }

    pub fn set(&mut self, index: usize, level: AccentLevel) {
        if let Some(l) = self.levels.get_mut(index) {
            *l = level;
        }
    }

    /// Garante um nível por tempo do agrupamento (usado ao ler arquivos); os que faltam
    /// vêm dos acentos padrão.
    pub(crate) fn fitted(mut self, grouping: &Grouping) -> Self {
        let n = usize::from(grouping.beats());
        if self.levels.len() != n {
            let defaults = Self::for_grouping(grouping);
            self.levels.truncate(n);
            while self.levels.len() < n {
                self.levels.push(defaults.level(self.levels.len()));
            }
        }
        self
    }
}

impl Default for BeatPattern {
    fn default() -> Self {
        Self::for_grouping(&Meter::default().grouping())
    }
}

impl<'de> Deserialize<'de> for BeatPattern {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        // Sem lista (ou vazia) é erro: quem lê usa os acentos padrão do próprio compasso.
        let Some(Value::Array(items)) = value.get("levels").cloned() else {
            return Err(serde::de::Error::custom("acentos sem lista de níveis"));
        };
        if items.is_empty() {
            return Err(serde::de::Error::custom("acentos vazios"));
        }
        let mut levels: Vec<AccentLevel> = items.into_iter().map(from_value_or_default).collect();
        if levels.len() > usize::from(TimeSignature::MAX_BEATS) {
            note_issue();
            levels.truncate(usize::from(TimeSignature::MAX_BEATS));
        }
        Ok(Self { levels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AccentLevel::{Accent as A, Normal as N, Soft as S};

    fn figure(num: u8, den: u8) -> Meter {
        Meter::new(TimeSignature::new(num, den), Pulse::Figure)
    }

    fn dotted(num: u8, den: u8) -> Meter {
        Meter::new(TimeSignature::new(num, den), Pulse::Dotted)
    }

    fn defaults(meter: Meter) -> BeatPattern {
        BeatPattern::for_grouping(&meter.grouping())
    }

    #[test]
    fn time_signature_is_read_leniently() {
        let read = |json: &str| {
            crate::lenient::count_issues(|| serde_json::from_str::<TimeSignature>(json).unwrap())
        };
        let (ts, n) = read(r#"{"num": "7", "den": 8}"#);
        assert_eq!((ts.num(), ts.den(), n), (7, 8, 0));
        let (ts, n) = read(r#"{"num": 7.4, "den": 6}"#);
        assert_eq!((ts.num(), n), (7, 1));
        assert!(TimeSignature::DENOMINATORS.contains(&ts.den()));
        let (ts, n) = read(r#"{"num": "x"}"#);
        assert_eq!((ts, n), (TimeSignature::default(), 1));
    }

    #[test]
    fn time_signature_is_clamped() {
        let ts = TimeSignature::new(30, 5);
        assert_eq!((ts.num(), ts.den()), (16, 4));
        assert_eq!(TimeSignature::new(0, 16).num(), 1);
    }

    #[test]
    fn groupings() {
        let g = |n, d| figure(n, d).grouping().label();
        assert_eq!(g(7, 8), "2 + 2 + 3");
        assert_eq!(g(5, 4), "3 + 2");
        assert_eq!(g(12, 8), "3 + 3 + 3 + 3");
        assert_eq!(g(6, 8), "3 + 3");
        assert_eq!(g(4, 4), "Simples");
        assert_eq!(g(3, 8), "Simples");
    }

    /// Figuras rápidas: 3s e um ou dois 2 no fim; até 4 tempos é simples (Q2).
    #[test]
    fn fast_figures_group_in_threes_and_twos() {
        for den in [8, 16] {
            let g = |n| figure(n, den).grouping().label();
            assert_eq!(g(4), "Simples", "4/{den}");
            assert_eq!(g(5), "3 + 2", "5/{den}");
            assert_eq!(g(6), "3 + 3");
            assert_eq!(g(7), "2 + 2 + 3");
            assert_eq!(g(8), "3 + 3 + 2");
            assert_eq!(g(9), "3 + 3 + 3");
            assert_eq!(g(10), "3 + 3 + 2 + 2");
            assert_eq!(g(11), "3 + 3 + 3 + 2");
            assert_eq!(g(13), "3 + 3 + 3 + 2 + 2");
            assert_eq!(g(16), "3 + 3 + 3 + 3 + 2 + 2");
        }
    }

    /// Figuras lentas: 3 + 2, 3 + 3, 4 + 3 e grupos de 4 com o resto no fim (Q2).
    #[test]
    fn slow_figures_group_in_fours_and_threes() {
        for den in [2, 4] {
            let g = |n| figure(n, den).grouping().label();
            assert_eq!(g(4), "Simples", "4/{den}");
            assert_eq!(g(5), "3 + 2", "5/{den}");
            assert_eq!(g(6), "3 + 3");
            assert_eq!(g(7), "4 + 3");
            assert_eq!(g(8), "4 + 4");
            assert_eq!(g(9), "4 + 5", "resto 1 junta ao último");
            assert_eq!(g(10), "4 + 4 + 2");
            assert_eq!(g(11), "4 + 4 + 3");
            assert_eq!(g(16), "4 + 4 + 4 + 4");
        }
    }

    /// Todo agrupamento soma os tempos efetivos, nos dois pulsos.
    #[test]
    fn groups_always_sum_to_the_beats() {
        for den in TimeSignature::DENOMINATORS {
            for n in 1..=TimeSignature::MAX_BEATS {
                for pulse in Pulse::ALL {
                    let meter = Meter::new(TimeSignature::new(n, den), pulse);
                    let sum: u8 = meter.grouping().groups().iter().sum();
                    assert_eq!(sum, meter.beats(), "{}", meter.label());
                }
            }
        }
    }

    #[test]
    fn figure_names_the_click() {
        // Com o pulso na figura, a unidade do tempo é a própria figura.
        let unit = |n, d| figure(n, d).unit();
        assert_eq!(unit(5, 16).label(), "♬ (semicolcheia)");
        assert_eq!(unit(6, 8).label(), "♪ (colcheia)");
        assert_eq!(unit(4, 4).symbol(), "♩");
        assert_eq!(unit(4, 2).symbol(), "mínima");
        assert_eq!(unit(4, 2).label(), "mínima");
        assert_eq!(unit(4, 2).choice_label(), "mínima");
        assert_eq!(unit(6, 8).choice_label(), "♪ colcheia");
    }

    #[test]
    fn continued_level_repeats_the_pattern_without_a_new_downbeat() {
        let six = defaults(figure(6, 8));
        assert_eq!(six.levels(), &[A, S, S, N, S, S]);
        let continued: Vec<AccentLevel> = (0..9).map(|i| six.continued_level(i)).collect();
        assert_eq!(continued, vec![A, S, S, N, S, S, N, S, S]);
        let four = defaults(figure(4, 4));
        assert_eq!(four.continued_level(5), N);
    }

    #[test]
    fn default_accents_follow_grouping() {
        assert_eq!(defaults(figure(7, 8)).levels(), &[A, S, N, S, N, S, S]);
        assert_eq!(defaults(figure(4, 4)).levels(), &[A, N, N, N]);
        assert_eq!(BeatPattern::default(), defaults(Meter::default()));
    }

    #[test]
    fn cycle_goes_round() {
        let mut p = BeatPattern::default();
        for _ in 0..4 {
            p.cycle(0);
        }
        assert_eq!(p.level(0), A);
        p.cycle(99);
        assert_eq!(p.len(), 4);
    }

    #[test]
    fn pattern_reads_tolerantly() {
        let p: BeatPattern =
            serde_json::from_str(r#"{"levels":["Accent","Bogus","Soft"]}"#).unwrap();
        assert_eq!(p.levels(), &[A, N, S]);
        let p = p.fitted(&figure(4, 4).grouping());
        assert_eq!(p.len(), 4);
    }

    /// Composto = numerador múltiplo de 3, ≥ 6, com /8 ou /16 (R1-1).
    #[test]
    fn compound_signatures() {
        let compound = |n, d| TimeSignature::new(n, d).is_compound();
        for (n, d) in [(6, 8), (9, 8), (12, 8), (15, 8), (6, 16), (9, 16), (12, 16)] {
            assert!(compound(n, d), "{n}/{d}");
        }
        for (n, d) in [
            (3, 8),
            (4, 4),
            (6, 4),
            (9, 4),
            (7, 8),
            (8, 8),
            (6, 2),
            (3, 16),
        ] {
            assert!(!compound(n, d), "{n}/{d}");
        }
    }

    /// Fora do composto o pulso é sempre a figura; no pontuado os tempos são num ÷ 3.
    #[test]
    fn dotted_pulse_counts_dotted_beats() {
        assert_eq!(dotted(6, 8).beats(), 2);
        assert_eq!(dotted(9, 8).beats(), 3);
        assert_eq!(dotted(12, 8).beats(), 4);
        assert_eq!(dotted(15, 8).beats(), 5);
        assert_eq!(dotted(9, 16).beats(), 3);
        let six_four = dotted(6, 4);
        assert_eq!((six_four.pulse(), six_four.beats()), (Pulse::Figure, 6));
        assert_eq!(figure(6, 8).beats(), 6);
        assert_eq!(dotted(7, 8).pulse(), Pulse::Figure);
    }

    /// “2 tempos de 3 colcheias” só no pontuado; /16 fala em semicolcheias (R1-5).
    #[test]
    fn beat_summary_names_the_dotted_beats() {
        let summary = |m: Meter| m.beat_summary();
        assert_eq!(
            summary(dotted(6, 8)).as_deref(),
            Some("2 tempos de 3 colcheias")
        );
        assert_eq!(
            summary(dotted(12, 8)).as_deref(),
            Some("4 tempos de 3 colcheias")
        );
        assert_eq!(
            summary(dotted(9, 16)).as_deref(),
            Some("3 tempos de 3 semicolcheias")
        );
        assert_eq!(summary(figure(6, 8)), None);
        assert_eq!(summary(Meter::default()), None);
    }

    /// A unidade do tempo pontuado: glifo composto, nome e as linhas do card.
    #[test]
    fn dotted_unit_names() {
        let unit = dotted(6, 8).unit();
        assert_eq!(unit.label(), "♩. (semínima pontuada)");
        assert_eq!(unit.symbol(), "♩.");
        assert_eq!(unit.choice_label(), "♩. semínima pontuada");
        assert_eq!(unit.beat_line(), "Cada tempo = ♩. (semínima pontuada)");
        assert_eq!(dotted(6, 16).unit().label(), "♪. (colcheia pontuada)");
        assert_eq!(
            figure(6, 8).unit().beat_line(),
            "Cada clique = ♪ (colcheia)"
        );
        assert_eq!(Meter::default().unit().symbol(), "♩");
        assert_eq!(dotted(3, 2).unit().symbol(), "mínima");
        assert_eq!(dotted(6, 8).label(), "6/8 (♩.)");
        assert_eq!(dotted(9, 16).label(), "9/16 (♪.)");
        assert_eq!(figure(6, 8).label(), "6/8");
    }

    /// Agrupamento e acentos sobre os tempos efetivos: 6/8 pontuado = 2 tempos simples
    /// (Acento, Normal); 15/8 pontuado = 3 + 2.
    #[test]
    fn grouping_and_accents_use_the_effective_beats() {
        let six = dotted(6, 8).grouping();
        assert_eq!((six.label(), six.beats()), ("Simples".to_owned(), 2));
        assert_eq!(BeatPattern::for_grouping(&six).levels(), &[A, N]);
        assert_eq!(dotted(12, 8).grouping().label(), "Simples");
        assert_eq!(dotted(15, 8).grouping().label(), "3 + 2");
        // O tempo pontuado (3 figuras) agrupa como as figuras lentas.
        assert!(!dotted(6, 8).unit().is_fast());
        assert!(figure(6, 8).unit().is_fast());
        assert_eq!(defaults(dotted(15, 8)).levels(), &[A, S, S, N, S]);
        // Com o pulso na figura, o 6/8 continua 3 + 3.
        assert_eq!(figure(6, 8).grouping().label(), "3 + 3");
    }

    /// Textos das subdivisões de uma unidade, na ordem de `Subdivision::ALL` (ou do
    /// seletor do pontuado): (glifo, curto, completo).
    fn texts(meter: Meter) -> Vec<(Option<&'static str>, &'static str, &'static str)> {
        let unit = meter.unit();
        unit.subdivisions()
            .iter()
            .map(|s| {
                let t = unit.subdivision_text(*s);
                (t.glyph, t.short, t.label)
            })
            .collect()
    }

    /// Modo figura com tempo de semínima: os nomes de sempre, no singular com 1 por tempo;
    /// o swing sem glifo (V5-1, E5-6, U6-10, V6-1).
    #[test]
    fn quarter_unit_subdivision_texts() {
        assert_eq!(
            texts(figure(4, 4)),
            vec![
                (Some("♩"), "Semínima", "Semínima (1 por tempo)"),
                (Some("♫"), "Colcheias", "Colcheias (2 por tempo)"),
                (Some("3"), "Tercinas", "Tercinas (3 por tempo)"),
                (Some("♬"), "Semicolch.", "Semicolcheias (4 por tempo)"),
                (Some("5"), "Quintinas", "Quintinas (5 por tempo)"),
                (Some("6"), "Sextinas", "Sextinas (6 por tempo)"),
                (Some("7"), "Septinas", "Septinas (7 por tempo)"),
                (None, "Swing", "Colcheias com swing"),
            ]
        );
    }

    /// Tempo de colcheia (6/8 na figura): 1, 2 e 4 por tempo são colcheia, semicolcheias e
    /// fusas, e o swing é de semicolcheias (V5-1).
    #[test]
    fn eighth_unit_subdivision_texts() {
        let t = texts(figure(6, 8));
        assert_eq!(t[0], (Some("♪"), "Colcheia", "Colcheia (1 por tempo)"));
        assert_eq!(
            t[1],
            (Some("♬"), "Semicolch.", "Semicolcheias (2 por tempo)")
        );
        assert_eq!(t[2], (Some("3"), "Tercinas", "Tercinas (3 por tempo)"));
        assert_eq!(t[3], (None, "Fusas", "Fusas (4 por tempo)"));
        assert_eq!(t[7], (None, "Swing", "Semicolcheias com swing"));
    }

    /// Tempo de mínima: mínima, semínimas e colcheias; sem glifo, só o nome (V6-1).
    #[test]
    fn half_unit_subdivision_texts() {
        let t = texts(figure(2, 2));
        assert_eq!(t[0], (None, "Mínima", "Mínima (1 por tempo)"));
        assert_eq!(t[1], (Some("♩♩"), "Semínimas", "Semínimas (2 por tempo)"));
        assert_eq!(t[3], (Some("♫"), "Colcheias", "Colcheias (4 por tempo)"));
        assert_eq!(t[7].2, "Semínimas com swing");
        assert_eq!(t[4], (Some("5"), "Quintinas", "Quintinas (5 por tempo)"));
    }

    /// Tempo de semicolcheia: semicolcheia, fusas e semifusas; o ♬ (duas ligadas) não
    /// mostra uma semicolcheia por tempo (E6-4).
    #[test]
    fn sixteenth_unit_subdivision_texts() {
        let t = texts(figure(5, 16));
        assert_eq!(t[0], (None, "Semicolch.", "Semicolcheia (1 por tempo)"));
        assert_eq!(t[1], (None, "Fusas", "Fusas (2 por tempo)"));
        assert_eq!(t[3], (None, "Semifusas", "Semifusas (4 por tempo)"));
        assert_eq!(t[7].2, "Fusas com swing");
        // A unidade continua com o ♬ da legenda.
        assert_eq!(figure(5, 16).unit().symbol(), "♬");
    }

    /// Sem glifo, o símbolo é o nome curto; com glifo, o glifo (V6-1).
    #[test]
    fn symbol_is_the_glyph_or_the_short_name() {
        let four = Meter::default().unit();
        assert_eq!(four.subdivision_text(Subdivision::Eighth).symbol(), "♫");
        assert_eq!(four.subdivision_text(Subdivision::Swing).symbol(), "Swing");
        let half = figure(2, 2).unit();
        assert_eq!(
            half.subdivision_text(Subdivision::Quarter).symbol(),
            "Mínima"
        );
    }

    /// No pontuado só 1, 3 e 6 por tempo: a unidade, a figura e metade dela (não
    /// “tercinas”); no /16, sem os glifos “3” e “6” (E5-5).
    #[test]
    fn dotted_subdivisions_and_their_names() {
        use Subdivision::{Eighth, Quarter, Sextuplet, Swing, Triplet};
        let unit = dotted(6, 8).unit();
        assert_eq!(unit.subdivisions(), &[Quarter, Triplet, Sextuplet]);
        assert!(!unit.allows(Swing) && !unit.allows(Eighth));
        assert_eq!(
            (unit.default_subdivision(), unit.fit(Swing)),
            (Triplet, Triplet)
        );
        // O texto falado do pontuado diz o nome, sem glifo (E6-3); ♬♬♬ são 3 pares de
        // semicolcheias (6 notas), e no /16 as 3 semicolcheias ficam sem glifo (E6-4).
        assert_eq!(
            texts(dotted(6, 8)),
            vec![
                (
                    Some("♩."),
                    "Semín. pont.",
                    "Semínima pontuada (1 por tempo)"
                ),
                (Some("♪♪♪"), "Colcheias", "Colcheias (3 por tempo)"),
                (Some("♬♬♬"), "Semicolch.", "Semicolcheias (6 por tempo)"),
            ]
        );
        let sixteen = texts(dotted(6, 16));
        assert_eq!(
            sixteen,
            vec![
                (
                    Some("♪."),
                    "Colch. pont.",
                    "Colcheia pontuada (1 por tempo)"
                ),
                (None, "Semicolch.", "Semicolcheias (3 por tempo)"),
                (None, "Fusas", "Fusas (6 por tempo)"),
            ]
        );
        assert!(
            sixteen
                .iter()
                .all(|(g, _, _)| g.is_none_or(|g| !["3", "6"].contains(&g)))
        );
        // Uma subdivisão que não vale usa os textos da padrão da unidade, também na tabela
        // (a regra de `fit`, não a 1ª entrada: E7-4).
        assert_eq!(unit.subdivision_text(Swing), unit.subdivision_text(Triplet));
        assert_eq!(
            UnitTexts::of(unit).subdivision(Swing),
            unit.subdivision_text(Triplet)
        );
        // Na figura, todas as subdivisões.
        let figure = Meter::default().unit();
        assert_eq!(figure.subdivisions(), &Subdivision::ALL);
        assert_eq!(figure.default_subdivision(), Quarter);
        assert_eq!(figure.fit(Swing), Swing);
    }

    /// A tabela tem uma entrada por unidade, com os textos da regra.
    #[test]
    fn every_unit_has_its_texts() {
        for unit in BeatUnit::ALL {
            assert_eq!(BeatUnit::ALL[unit.index()], unit);
            assert!(!unit.name().is_empty());
            for sub in unit.subdivisions() {
                let t = unit.subdivision_text(*sub);
                assert!(
                    !t.symbol().is_empty() && !t.short.is_empty(),
                    "{unit:?} {sub:?}"
                );
                assert!(
                    !t.label.contains(['♩', '♪', '♫', '♬']),
                    "o nome completo é falado: {}",
                    t.label
                );
                assert!(
                    t.label.contains(&format!("{} por tempo", sub.count()))
                        || *sub == Subdivision::Swing,
                    "{}",
                    t.label
                );
            }
        }
    }

    /// Escolher um composto vindo de um simples volta ao pulso lembrado (o pontuado, se
    /// nunca houve composto); entre compostos o pulso fica; sair do composto volta à figura.
    #[test]
    fn chosen_signature_enters_the_remembered_pulse() {
        let ts = TimeSignature::new;
        let six = Meter::default().chosen(ts(6, 8), Pulse::Dotted);
        assert_eq!(six.pulse(), Pulse::Dotted);
        assert_eq!(six.chosen(ts(12, 8), Pulse::Figure).pulse(), Pulse::Dotted);
        let figure = six.with_pulse(Pulse::Figure);
        assert_eq!(
            figure.chosen(ts(9, 8), Pulse::Dotted).pulse(),
            Pulse::Figure
        );
        assert_eq!(six.chosen(ts(7, 8), Pulse::Dotted).pulse(), Pulse::Figure);
        assert_eq!(
            Meter::default().chosen(ts(9, 8), Pulse::Figure).pulse(),
            Pulse::Figure,
            "o pulso lembrado"
        );
        assert_eq!(
            Meter::default().with_signature(ts(6, 8)).pulse(),
            Pulse::Figure,
            "a troca crua não escolhe o pulso"
        );
    }

    /// O fator do BPM: mesma figura converte (mesmas figuras por minuto); outra figura
    /// mantém o número (E5-11, pela regra de `converts_tempo_to`, E7-3).
    #[test]
    fn tempo_factor_keeps_the_figure_speed() {
        let ts = TimeSignature::new;
        let six = dotted(6, 8);
        let figure = six.with_pulse(Pulse::Figure);
        assert!((six.tempo_factor_to(figure) - 3.0).abs() < 1e-12);
        assert!((figure.tempo_factor_to(six) - 1.0 / 3.0).abs() < 1e-12);
        let seven = Meter::new(ts(7, 8), Pulse::Figure);
        let nine = seven.chosen(ts(9, 8), Pulse::Dotted);
        assert!((seven.tempo_factor_to(nine) - 1.0 / 3.0).abs() < 1e-12);
        assert!(seven.converts_tempo_to(nine));
        let four = Meter::default();
        let six_from_four = four.chosen(ts(6, 8), Pulse::Dotted);
        assert!(!four.converts_tempo_to(six_from_four));
        assert_eq!(
            four.convert_bpm(Bpm::new(120.0), six_from_four),
            Bpm::new(120.0)
        );
        assert!(!six.converts_tempo_to(six.chosen(ts(6, 16), Pulse::Dotted)));
        assert!(!six.converts_tempo_to(six.chosen(ts(6, 4), Pulse::Dotted)));
    }

    /// `convert_bpm`: mesma figura converte com as 2 casas do arquivo; outra figura ou o
    /// mesmo pulso mantêm o número exato.
    #[test]
    fn convert_bpm_follows_the_tempo_factor() {
        let eighths = figure(6, 8);
        let dotted = eighths.with_pulse(Pulse::Dotted);
        assert_eq!(
            eighths.convert_bpm(Bpm::new(100.0), dotted),
            Bpm::new(33.33)
        );
        assert_eq!(dotted.convert_bpm(Bpm::new(60.0), eighths), Bpm::new(180.0));
        let exact = Bpm::new(123.456);
        assert_eq!(Meter::default().convert_bpm(exact, dotted), exact);
        assert_eq!(eighths.convert_bpm(exact, figure(7, 8)), exact);
    }
}
