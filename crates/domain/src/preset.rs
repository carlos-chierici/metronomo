//! Preset: tudo o que configura um exercício.

use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::lenient::{lenient, lenient_option, note_issue};
use crate::meter::{AccentLevel, BeatPattern, Meter, Pulse, TimeSignature};
use crate::noun::Noun;
use crate::poly::PolySettings;
use crate::rhythm::{Subdivision, SubdivisionMask, Swing};
use crate::sound::{Mix, SoundKind};
use crate::tempo::Bpm;
use crate::training::{ExerciseTimer, GapSettings, RandomMute, TrainerPlan, TrainerSettings};
use crate::unit_text::SubdivisionText;

/// Modo de reprodução do preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackMode {
    #[default]
    Meter,
    Poly,
}

impl PlaybackMode {
    /// O substantivo da unidade que as rotinas contam neste modo (regra única, E12-1): no
    /// Compasso, o compasso; na polirritmia, o ciclo (que conta como compasso, E10-1).
    pub const fn bar_noun(self) -> Noun {
        match self {
            Self::Meter => Noun::BAR,
            Self::Poly => Noun::CYCLE,
        }
    }
}

/// Uma das quatro rotinas do treinador (as chaves da tela Treinador).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Routine {
    SpeedTrainer,
    Gap,
    RandomMute,
    Timer,
}

impl Routine {
    pub const ALL: [Self; 4] = [Self::SpeedTrainer, Self::Gap, Self::RandomMute, Self::Timer];

    /// Nome curto (status e dicas).
    pub fn short_label(self) -> &'static str {
        match self {
            Self::SpeedTrainer => "Aumento progressivo",
            Self::Gap => "Gap click",
            Self::RandomMute => "Silêncio aleatório",
            Self::Timer => "Timer",
        }
    }
}

/// Compasso, pulso e níveis dos tempos, com um nível por tempo efetivo (invariante). No
/// arquivo, o compasso e o pulso continuam em campos separados (`signature`, `pulse`).
///
/// Lembra também o pulso do último compasso composto (`compound_pulse`, gravado; ausente
/// nos arquivos antigos = pontuado): passar por um compasso simples no stepper do numerador
/// (12/8 ♪ → 11/8 → 10/8 → 9/8) volta ao pulso escolhido, sem saltar a velocidade (§4.6.7).
/// Num compasso composto ele é sempre o pulso em vigor (invariante).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Measure {
    meter: Meter,
    accents: BeatPattern,
    compound_pulse: Pulse,
}

impl Measure {
    /// Pulso lembrado antes de qualquer compasso composto: 6/8 é contado em 2.
    const FIRST_COMPOUND_PULSE: Pulse = Pulse::Dotted;

    /// Compasso com o pulso na figura e os acentos padrão.
    pub(crate) fn new(signature: TimeSignature) -> Self {
        Self::with_meter(Meter::new(signature, Pulse::Figure))
    }

    fn with_meter(meter: Meter) -> Self {
        Self::remembering(meter, BeatPattern::for_grouping(&meter.grouping()), None)
    }

    /// Monta com a invariante do pulso lembrado: no composto, o dele; senão `remembered`
    /// (ou o pontuado, se nunca houve).
    fn remembering(meter: Meter, accents: BeatPattern, remembered: Option<Pulse>) -> Self {
        let compound_pulse = if meter.is_compound() {
            meter.pulse()
        } else {
            remembered.unwrap_or(Self::FIRST_COMPOUND_PULSE)
        };
        Self {
            meter,
            accents,
            compound_pulse,
        }
    }

    /// Pulso do último compasso composto (o que vale ao entrar de novo num composto).
    pub(crate) fn compound_pulse(&self) -> Pulse {
        self.compound_pulse
    }

    pub fn signature(&self) -> TimeSignature {
        self.meter.signature()
    }

    /// Fórmula efetiva (compasso + pulso): tempos, unidade, agrupamento e textos.
    pub fn meter(&self) -> Meter {
        self.meter
    }

    pub fn pulse(&self) -> Pulse {
        self.meter.pulse()
    }

    /// Numerador do compasso.
    pub fn num(&self) -> u8 {
        self.signature().num()
    }

    pub fn den(&self) -> u8 {
        self.signature().den()
    }

    /// Tempos efetivos do compasso (6/8 pontuado = 2).
    pub fn beats(&self) -> u8 {
        self.meter.beats()
    }

    pub fn accents(&self) -> &BeatPattern {
        &self.accents
    }

    pub fn level(&self, beat: usize) -> AccentLevel {
        self.accents.level(beat)
    }

    /// Troca crua do compasso (o pulso fica enquanto for composto) com os acentos padrão
    /// (RF-04), para montar presets. A escolha do músico passa por
    /// [`Preset::choose_signature`], que também cuida do BPM e da subdivisão.
    pub(crate) fn set_signature(&mut self, signature: TimeSignature) {
        self.set_meter(self.meter.with_signature(signature));
    }

    /// Troca a fórmula efetiva; com outra, regenera os acentos padrão (o pulso lembrado
    /// continua, ou passa a ser o do composto novo).
    fn set_meter(&mut self, meter: Meter) {
        if meter != self.meter {
            let accents = BeatPattern::for_grouping(&meter.grouping());
            *self = Self::remembering(meter, accents, Some(self.compound_pulse));
        }
    }

    /// Alterna o nível de um tempo (RF-05).
    fn cycle_accent(&mut self, beat: usize) {
        self.accents.cycle(beat);
    }

    fn set_accent(&mut self, beat: usize, level: AccentLevel) {
        self.accents.set(beat, level);
    }
}

impl Default for Measure {
    fn default() -> Self {
        Self::new(TimeSignature::default())
    }
}

impl Serialize for Measure {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut s = serializer.serialize_struct("Measure", 4)?;
        s.serialize_field("signature", &self.meter.signature())?;
        s.serialize_field("pulse", &self.meter.pulse())?;
        s.serialize_field("accents", &self.accents)?;
        s.serialize_field("compound_pulse", &self.compound_pulse)?;
        s.end()
    }
}

impl<'de> Deserialize<'de> for Measure {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Data {
            #[serde(deserialize_with = "lenient")]
            signature: TimeSignature,
            /// Ausente nos arquivos anteriores ao pulso: vale a figura.
            #[serde(deserialize_with = "lenient")]
            pulse: Pulse,
            #[serde(deserialize_with = "lenient_option")]
            accents: Option<BeatPattern>,
            /// Ausente nos arquivos anteriores (vale o pontuado); num composto, o pulso dele.
            #[serde(deserialize_with = "lenient_option")]
            compound_pulse: Option<Pulse>,
        }
        let data = Data::deserialize(deserializer)?;
        let meter = Meter::new(data.signature, data.pulse);
        if meter.pulse() != data.pulse {
            // Pontuado fora de compasso composto.
            note_issue();
        }
        // Sem acentos (ou ilegíveis): os padrões do próprio compasso, não os de 4/4.
        let defaults = || BeatPattern::for_grouping(&meter.grouping());
        let accents = match data.accents {
            None => defaults(),
            Some(read) => {
                let accents = read.clone().fitted(&meter.grouping());
                if accents != read {
                    note_issue();
                }
                accents
            }
        };
        if meter.is_compound() && data.compound_pulse.is_some_and(|p| p != meter.pulse()) {
            // Num composto o pulso lembrado é o dele (a invariante corrige o lido).
            note_issue();
        }
        Ok(Self::remembering(meter, accents, data.compound_pulse))
    }
}

/// Configuração completa de um exercício.
///
/// O compasso, a subdivisão e a máscara só mudam pelos métodos (a subdivisão sempre vale
/// na unidade do tempo); a leitura do arquivo corrige uma combinação inválida.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(remote = "Self", default)]
pub struct Preset {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub mode: PlaybackMode,
    #[serde(deserialize_with = "lenient")]
    pub bpm: Bpm,
    #[serde(deserialize_with = "lenient")]
    measure: Measure,
    #[serde(deserialize_with = "lenient")]
    sub: Subdivision,
    #[serde(deserialize_with = "lenient")]
    mask: SubdivisionMask,
    #[serde(deserialize_with = "lenient")]
    pub swing: Swing,
    #[serde(deserialize_with = "lenient")]
    pub sound: SoundKind,
    #[serde(deserialize_with = "lenient")]
    pub mix: Mix,
    #[serde(deserialize_with = "lenient")]
    pub count_in: bool,
    #[serde(deserialize_with = "lenient")]
    pub trainer: TrainerSettings,
    #[serde(deserialize_with = "lenient")]
    pub gap: GapSettings,
    #[serde(deserialize_with = "lenient")]
    pub random_mute: RandomMute,
    #[serde(deserialize_with = "lenient")]
    pub timer: ExerciseTimer,
    #[serde(deserialize_with = "lenient")]
    pub poly: PolySettings,
    #[serde(deserialize_with = "lenient")]
    pub notes: String,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            name: String::new(),
            mode: PlaybackMode::Meter,
            bpm: Bpm::default(),
            measure: Measure::default(),
            sub: Subdivision::Eighth,
            mask: SubdivisionMask::default(),
            swing: Swing::default(),
            sound: SoundKind::Classic,
            mix: Mix::default(),
            count_in: true,
            trainer: TrainerSettings::default(),
            gap: GapSettings::default(),
            random_mute: RandomMute::default(),
            timer: ExerciseTimer::default(),
            poly: PolySettings::default(),
            notes: String::new(),
        }
    }
}

/// Gravado com os campos da struct (formato do arquivo).
impl Serialize for Preset {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}

/// Lido com os campos tolerantes e, depois, a subdivisão e a máscara corrigidas para a
/// unidade do tempo (no pontuado só 1, 3 e 6 por tempo; a máscara de outra subdivisão
/// volta a tudo ligado), cada correção contada.
impl<'de> Deserialize<'de> for Preset {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut preset = Self::deserialize(deserializer)?;
        let sub = preset.measure.meter().unit().fit(preset.sub);
        if sub != preset.sub {
            note_issue();
            preset.sub = sub;
            preset.mask = SubdivisionMask::default();
        }
        Ok(preset)
    }
}

impl Preset {
    /// Novo preset com nome e valores principais (pulso na figura).
    pub fn named(name: &str, bpm: f64, num: u8, den: u8, sub: Subdivision) -> Self {
        let mut p = Self {
            name: name.to_owned(),
            bpm: Bpm::new(bpm),
            sub,
            ..Self::default()
        };
        p.measure.set_signature(TimeSignature::new(num, den));
        p
    }

    /// Compasso, pulso e acentos (mudam por [`Self::choose_signature`],
    /// [`Self::set_pulse`], [`Self::cycle_accent`] e [`Self::set_accent`]).
    pub fn measure(&self) -> &Measure {
        &self.measure
    }

    /// Subdivisão em vigor (sempre uma que vale na unidade do tempo).
    pub fn sub(&self) -> Subdivision {
        self.sub
    }

    /// Posições ligadas da subdivisão (relativas à subdivisão em vigor).
    pub fn mask(&self) -> SubdivisionMask {
        self.mask
    }

    /// Alterna o nível de um tempo (RF-05).
    pub fn cycle_accent(&mut self, beat: usize) {
        self.measure.cycle_accent(beat);
    }

    pub fn set_accent(&mut self, beat: usize, level: AccentLevel) {
        self.measure.set_accent(beat, level);
    }

    /// Troca a subdivisão e religa todas as posições do padrão. Uma subdivisão que não vale
    /// na unidade do tempo (ex.: swing no 6/8 pontuado) é ignorada.
    pub fn set_subdivision(&mut self, sub: Subdivision) {
        if sub != self.sub && self.measure.meter().unit().allows(sub) {
            self.sub = sub;
            self.mask = SubdivisionMask::default();
        }
    }

    /// Liga/desliga uma posição da subdivisão em vigor (fora dela, nada muda).
    pub fn toggle_position(&mut self, position: u8) {
        if position < self.sub.count() {
            self.mask = self.mask.toggled(position);
        }
    }

    /// Compasso escolhido pelo músico (tela, chips, teclas 1–9). Entrar num composto vindo
    /// de um simples volta ao pulso do último composto (`Measure::compound_pulse`; o
    /// pontuado, se nunca houve), entre compostos o pulso fica e sair volta à figura; o BPM
    /// e o alvo do treinador seguem a regra de `Meter::convert_bpm` (mesma figura: mantém o
    /// andamento da figura, 7/8 ♪ = 200 → 9/8 ♩. ≈ 66,67; outra figura: o número fica,
    /// 4/4 → 6/8 ♩. = 120). A subdivisão segue a troca de pulso.
    pub fn choose_signature(&mut self, signature: TimeSignature) {
        let measure = &self.measure;
        self.change_meter(measure.meter().chosen(signature, measure.compound_pulse()));
    }

    /// Troca o pulso (só no compasso composto) sem mudar o andamento: o BPM e o alvo do
    /// treinador passam a contar a unidade nova (♪ = 180 ↔ ♩. = 60), limitados à faixa
    /// do BPM. O incremento do treinador fica (é em BPM do pulso).
    pub fn set_pulse(&mut self, pulse: Pulse) {
        self.change_meter(self.measure.meter().with_pulse(pulse));
    }

    /// Passa à fórmula efetiva `next`, convertendo o BPM e o alvo do treinador pela regra
    /// única do domain. Mudou o pulso: a subdivisão vai à padrão da unidade nova (3
    /// colcheias por tempo no pontuado, 1 por tempo na figura) com o padrão religado; os
    /// acentos voltam aos padrões da fórmula nova.
    fn change_meter(&mut self, next: Meter) {
        let current = self.measure.meter();
        if next == current {
            return;
        }
        self.bpm = current.convert_bpm(self.bpm, next);
        self.trainer.target = current.convert_bpm(self.trainer.target, next);
        self.measure.set_meter(next);
        if next.pulse() != current.pulse() {
            self.sub = next.unit().default_subdivision();
            self.mask = SubdivisionMask::default();
        }
    }

    /// Ir deste preset para `next` converte o BPM de unidade (outro pulso na mesma
    /// figura)? Com o treinador tocando, uma edição assim é recusada (§4.6.3).
    pub fn converts_tempo_to(&self, next: &Self) -> bool {
        self.measure.meter().converts_tempo_to(next.measure.meter())
    }

    /// Textos da subdivisão em vigor para o músico (dependem da unidade do tempo).
    pub fn subdivision_text(&self) -> SubdivisionText {
        self.measure.meter().unit().subdivision_text(self.sub)
    }

    pub fn trainer_plan(&self) -> TrainerPlan {
        self.trainer.plan(self.bpm)
    }

    /// Tempos do BPM em um compasso do programa do treinador no modo `mode` (regra única,
    /// E10-1): no Compasso, os tempos efetivos do compasso; na polirritmia o ciclo conta
    /// como compasso (o andamento muda por ciclo), com os tempos dele
    /// ([`PolySettings::cycle_beats`]: os pulsos da referência, ou 1 com o ciclo de 1 tempo).
    pub fn trainer_bar_beats_in(&self, mode: PlaybackMode) -> u8 {
        match mode {
            PlaybackMode::Meter => self.measure.beats(),
            PlaybackMode::Poly => self.poly.cycle_beats(),
        }
    }

    /// Duração estimada do programa do treinador deste preset tocado no modo `mode`, em
    /// segundos (com os tempos de [`Self::trainer_bar_beats_in`] e as posições de
    /// `TrainerPos::at`, como o motor; E11-1). A tela do treinador descreve o modo que o
    /// Play dela toca, que pode não ser o do preset parado (U11-1); por isso não há versão
    /// sem modo (E12-2): quem pergunta diz o modo que descreve.
    pub fn trainer_estimated_seconds_in(&self, mode: PlaybackMode) -> f64 {
        self.trainer_plan()
            .estimated_seconds(mode, self.trainer_bar_beats_in(mode))
    }

    /// Nome para exibição.
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            "Sem nome"
        } else {
            &self.name
        }
    }

    /// Coluna “Subdivisão” do setlist: glifo (ou o nome curto, sem glifo) ou “A:B” na
    /// polirritmia.
    pub fn sub_label(&self) -> String {
        match self.mode {
            PlaybackMode::Meter => self.subdivision_text().symbol().to_owned(),
            PlaybackMode::Poly => self.poly.ratio_label(),
        }
    }

    /// A rotina está ligada neste preset? (O silêncio aleatório liga com chance > 0%.)
    pub fn routine_on(&self, routine: Routine) -> bool {
        match routine {
            Routine::SpeedTrainer => self.trainer.enabled,
            Routine::Gap => self.gap.enabled,
            Routine::RandomMute => self.random_mute.get() > 0,
            Routine::Timer => self.timer.enabled,
        }
    }

    /// Rotinas ligadas, na ordem da tela Treinador.
    pub fn active_routines(&self) -> Vec<Routine> {
        Routine::ALL
            .into_iter()
            .filter(|r| self.routine_on(*r))
            .collect()
    }

    /// Resumo das rotinas ativas, para listas (vazio se nenhuma está ligada).
    pub fn trainer_summary(&self) -> String {
        self.active_routines()
            .into_iter()
            .map(|routine| self.routine_summary(routine))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Texto de uma rotina com os valores deste preset (o do treinador sai do programa:
    /// BPMs arredondados e incremento com o sinal da direção; a unidade do “a cada” pelo
    /// modo do preset, [`PlaybackMode::bar_noun`]: compassos no Compasso, ciclos na poli).
    pub fn routine_summary(&self, routine: Routine) -> String {
        match routine {
            Routine::SpeedTrainer => {
                let plan = self.trainer_plan();
                format!(
                    "{} {} → {}, {:+} a cada {}",
                    plan.mode().label(),
                    plan.start(),
                    plan.target(),
                    plan.signed_step(),
                    self.mode.bar_noun().count(plan.every())
                )
            }
            Routine::Gap => format!("Gap {} / {}", self.gap.play.get(), self.gap.mute.get()),
            Routine::RandomMute => format!("Silêncio {}%", self.random_mute.get()),
            Routine::Timer => format!("Timer {} min", self.timer.minutes.get()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lenient::count_issues;

    fn defaults(meter: Meter) -> BeatPattern {
        BeatPattern::for_grouping(&meter.grouping())
    }

    #[test]
    fn active_routines_follow_the_switches() {
        let mut p = Preset::default();
        assert!(p.active_routines().is_empty());
        assert!(p.trainer_summary().is_empty());
        p.gap.enabled = true;
        p.random_mute = RandomMute::new(20);
        assert_eq!(p.active_routines(), vec![Routine::Gap, Routine::RandomMute]);
        let gap = format!("Gap {} / {}", p.gap.play.get(), p.gap.mute.get());
        assert_eq!(p.trainer_summary(), format!("{gap} · Silêncio 20%"));
    }

    #[test]
    fn summary_lists_every_active_routine_in_order() {
        use crate::training::{EveryBars, GapBars, StepBpm, TimerMinutes};
        let mut p = Preset {
            bpm: Bpm::new(80.4),
            ..Preset::default()
        };
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(90.0);
        p.trainer.step = StepBpm::new(4);
        p.trainer.every_bars = EveryBars::new(2);
        p.gap.enabled = true;
        p.gap.play = GapBars::new(3);
        p.gap.mute = GapBars::new(1);
        p.random_mute = RandomMute::new(25);
        p.timer.enabled = true;
        p.timer.minutes = TimerMinutes::new(15);
        assert_eq!(p.active_routines(), Routine::ALL.to_vec());
        assert_eq!(
            p.trainer_summary(),
            "Degraus 80 → 90, +4 a cada 2 compassos · Gap 3 / 1 · Silêncio 25% · Timer 15 min"
        );
    }

    /// Tempos por compasso do treinador e a duração estimada por modo (E10-1): 60 → 60 a
    /// cada 2 compassos (2 compassos) a 60 BPM. No Compasso, os tempos do compasso (4/4:
    /// 8 s; 6/8 pontuado: 2 tempos, 4 s); na poli, os do ciclo, sem olhar a fórmula (3:2
    /// com a referência B: 2 tempos, 4 s; com a A: 3, 6 s; ciclo de 1 tempo: 2 s).
    #[test]
    fn trainer_bar_beats_follow_the_playback_mode() {
        use crate::poly::{PolyReference, PolySpan};
        let mut p = Preset {
            bpm: Bpm::new(60.0),
            ..Preset::default()
        };
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(60.0);
        p.trainer.every_bars = crate::training::EveryBars::new(2);
        let seconds = |p: &Preset| {
            (
                p.trainer_bar_beats_in(p.mode),
                p.trainer_estimated_seconds_in(p.mode),
            )
        };
        assert_eq!(seconds(&p), (4, 8.0));
        p.choose_signature(TimeSignature::new(6, 8));
        p.set_pulse(Pulse::Dotted);
        p.bpm = Bpm::new(60.0);
        p.trainer.target = Bpm::new(60.0);
        assert_eq!(seconds(&p), (2, 4.0), "6/8 pontuado: 2 tempos de ♩.");
        p.choose_signature(TimeSignature::new(7, 8));
        p.bpm = Bpm::new(60.0);
        p.trainer.target = Bpm::new(60.0);
        p.mode = PlaybackMode::Poly;
        assert_eq!(
            seconds(&p),
            (2, 4.0),
            "3:2, referência B: o ciclo, não o 7/8"
        );
        p.poly.reference = PolyReference::A;
        assert_eq!(seconds(&p), (3, 6.0));
        p.poly.span = PolySpan::Beat;
        assert_eq!(seconds(&p), (1, 2.0), "ciclo de 1 tempo");
        // Num modo pedido, não no do preset (a tela do treinador descreve o modo do Play
        // dela, U11-1): o 7/8 tocado no Compasso.
        assert_eq!(
            (
                p.trainer_bar_beats_in(PlaybackMode::Meter),
                p.trainer_estimated_seconds_in(PlaybackMode::Meter)
            ),
            (7, 14.0)
        );
    }

    /// Rampa 60 → 120, +10 a cada 1 (6 ciclos de rampa + 1 no alvo) na poli 3:2 com a
    /// referência B: cada ciclo inteiro no BPM do início dele (fração 0, como o motor), 2
    /// tempos por ciclo: 120 · (1/60 + 1/70 + … + 1/110 + 1/120) ≈ 9,84 s (E11-1).
    #[test]
    fn the_ramp_estimate_in_poly_uses_the_bpm_at_the_start_of_each_cycle() {
        use crate::poly::{PolyReference, PolySpan, Pulses};
        use crate::training::RampMode;
        let mut p = Preset {
            mode: PlaybackMode::Poly,
            bpm: Bpm::new(60.0),
            ..Preset::default()
        };
        p.poly.a.pulses = Pulses::new(3);
        p.poly.b.pulses = Pulses::new(2);
        p.poly.reference = PolyReference::B;
        p.poly.span = PolySpan::Bar;
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(120.0);
        p.trainer.step = crate::training::StepBpm::new(10);
        p.trainer.every_bars = crate::training::EveryBars::new(1);
        p.trainer.ramp = RampMode::Ramp;
        assert_eq!(p.trainer_bar_beats_in(p.mode), 2);
        let expected: f64 = (0..=6).map(|k| 120.0 / (60.0 + 10.0 * f64::from(k))).sum();
        let got = p.trainer_estimated_seconds_in(p.mode);
        assert!((got - expected).abs() < 1e-9, "{got} × {expected}");
        assert!((got - 9.84).abs() < 0.005, "{got}");
    }

    #[test]
    fn trainer_summary_signs_the_step_from_the_program() {
        let mut p = Preset::default();
        p.trainer.enabled = true;
        p.bpm = Bpm::new(100.0);
        p.trainer.target = Bpm::new(90.0);
        assert_eq!(
            p.routine_summary(Routine::SpeedTrainer),
            "Degraus 100 → 90, -4 a cada 4 compassos"
        );
        // Δ = 0 depois do arredondamento: nem “-4” nem “+4”.
        p.bpm = Bpm::new(120.4);
        p.trainer.target = Bpm::new(120.0);
        assert_eq!(
            p.routine_summary(Routine::SpeedTrainer),
            "Degraus 120 → 120, +0 a cada 4 compassos"
        );
        p.trainer.every_bars = crate::training::EveryBars::new(1);
        assert_eq!(
            p.routine_summary(Routine::SpeedTrainer),
            "Degraus 120 → 120, +0 a cada 1 compasso",
            "singular com 1 (U7-12)"
        );
    }

    /// Na polirritmia o “a cada” do treinador conta ciclos, no Compasso compassos, pela
    /// regra única [`PlaybackMode::bar_noun`] (E12-1): é o texto da tabela e do card do
    /// setlist.
    #[test]
    fn trainer_summary_counts_cycles_in_poly() {
        assert_eq!(PlaybackMode::Meter.bar_noun(), Noun::BAR);
        assert_eq!(PlaybackMode::Poly.bar_noun(), Noun::CYCLE);
        let mut p = Preset {
            mode: PlaybackMode::Poly,
            bpm: Bpm::new(100.0),
            ..Preset::default()
        };
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(120.0);
        assert_eq!(
            p.routine_summary(Routine::SpeedTrainer),
            "Degraus 100 → 120, +4 a cada 4 ciclos"
        );
        assert_eq!(p.trainer_summary(), "Degraus 100 → 120, +4 a cada 4 ciclos");
        p.trainer.every_bars = crate::training::EveryBars::new(1);
        assert_eq!(
            p.routine_summary(Routine::SpeedTrainer),
            "Degraus 100 → 120, +4 a cada 1 ciclo"
        );
        p.mode = PlaybackMode::Meter;
        assert_eq!(
            p.routine_summary(Routine::SpeedTrainer),
            "Degraus 100 → 120, +4 a cada 1 compasso"
        );
    }

    #[test]
    fn round_trip() {
        let mut p = Preset::named("Escala", 100.0, 7, 8, Subdivision::Triplet);
        p.cycle_accent(2);
        p.trainer.enabled = true;
        let json = serde_json::to_string(&p).unwrap();
        let back: Preset = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
    }

    fn six_eight(bpm: f64) -> Preset {
        let mut p = Preset::named("6/8", bpm, 6, 8, Subdivision::Quarter);
        p.trainer.target = Bpm::new(bpm + 30.0);
        p
    }

    /// Trocar o pulso mantém o andamento: ♪ = 180 → ♩. = 60 e volta (BPM e alvo do
    /// treinador); a subdivisão vai a 3 colcheias e volta a 1 por tempo (R1-3).
    #[test]
    fn pulse_change_keeps_the_tempo() {
        let mut p = six_eight(180.0);
        p.set_pulse(Pulse::Dotted);
        assert_eq!(p.measure().pulse(), Pulse::Dotted);
        assert_eq!((p.bpm.value(), p.trainer.target.value()), (60.0, 70.0));
        assert_eq!((p.measure().beats(), p.sub()), (2, Subdivision::Triplet));
        assert_eq!(
            p.measure().accents().levels(),
            &[AccentLevel::Accent, AccentLevel::Normal]
        );
        p.set_pulse(Pulse::Figure);
        assert_eq!((p.bpm.value(), p.trainer.target.value()), (180.0, 210.0));
        assert_eq!((p.measure().beats(), p.sub()), (6, Subdivision::Quarter));
        // O mesmo pulso não muda nada.
        let before = p.clone();
        p.set_pulse(Pulse::Figure);
        assert_eq!(p, before);
    }

    /// Fracionário com 2 casas: ♪ = 100 → ♩. = 33,33 sobrevive a gravar e reabrir, e a
    /// volta dá ♪ = 99,99, mostrado 100 (E5-4).
    #[test]
    fn fractional_pulse_bpm_survives_save_and_reopen() {
        let mut p = six_eight(100.0);
        p.set_pulse(Pulse::Dotted);
        assert_eq!(p.bpm.value(), 33.33);
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""bpm":33.33"#), "{json}");
        let (mut back, issues) = count_issues(|| serde_json::from_str::<Preset>(&json).unwrap());
        assert_eq!((&back, issues), (&p, 0));
        back.set_pulse(Pulse::Figure);
        assert_eq!((back.bpm.rounded(), back.bpm.value()), (100, 99.99));
    }

    /// A conversão fica na faixa do BPM (20–400) sem quebrar, também no alvo do treinador.
    #[test]
    fn pulse_change_is_clamped_to_the_bpm_range() {
        let mut p = six_eight(40.0);
        p.set_pulse(Pulse::Dotted);
        assert_eq!(p.bpm.value(), Bpm::MIN);
        let mut p = six_eight(150.0);
        p.set_pulse(Pulse::Dotted);
        p.bpm = Bpm::new(200.0);
        p.set_pulse(Pulse::Figure);
        assert_eq!(p.bpm.value(), Bpm::MAX);
        let mut p = six_eight(100.0);
        p.trainer.target = Bpm::new(45.0);
        p.set_pulse(Pulse::Dotted);
        assert_eq!(p.trainer.target.value(), Bpm::MIN, "alvo limitado");
        p.trainer.target = Bpm::new(150.0);
        p.set_pulse(Pulse::Figure);
        assert_eq!(p.trainer.target.value(), Bpm::MAX, "alvo limitado");
    }

    /// Mudar o pulso reinicia os acentos e a máscara (os tempos mudam).
    #[test]
    fn pulse_change_resets_accents_and_mask() {
        let mut p = six_eight(120.0);
        p.cycle_accent(1);
        p.toggle_position(0);
        assert!(!p.mask().is_on(0));
        p.set_pulse(Pulse::Dotted);
        assert_eq!(p.measure().accents(), &defaults(p.measure().meter()));
        assert_eq!(p.mask(), SubdivisionMask::default());
        p.toggle_position(2);
        p.cycle_accent(1);
        p.set_pulse(Pulse::Figure);
        assert_eq!(p.measure().accents(), &defaults(p.measure().meter()));
        assert_eq!(p.mask(), SubdivisionMask::default());
    }

    /// Fora do composto não há pulso pontuado: a troca é ignorada.
    #[test]
    fn pulse_is_ignored_outside_compound_meters() {
        let mut p = Preset::default();
        let before = p.clone();
        p.set_pulse(Pulse::Dotted);
        assert_eq!(p, before);
    }

    /// Escolher 6/8 vindo de 4/4 passa ao pontuado com o mesmo número de BPM e colcheias
    /// como subdivisão; sair para 7/8 (mesma figura) volta à figura mantendo o andamento
    /// da figura (R1-1, R1-2, E5-11).
    #[test]
    fn choosing_a_compound_meter_enters_the_dotted_pulse() {
        let mut p = Preset::default();
        p.choose_signature(TimeSignature::new(6, 8));
        assert_eq!(p.measure().pulse(), Pulse::Dotted);
        assert_eq!(p.bpm.value(), Bpm::DEFAULT, "outra figura: o número fica");
        assert_eq!((p.measure().beats(), p.sub()), (2, Subdivision::Triplet));
        p.choose_signature(TimeSignature::new(12, 8));
        assert_eq!(
            (p.measure().pulse(), p.measure().beats()),
            (Pulse::Dotted, 4)
        );
        assert_eq!(p.bpm.value(), Bpm::DEFAULT, "entre compostos o pulso fica");
        p.choose_signature(TimeSignature::new(7, 8));
        assert_eq!(p.measure().pulse(), Pulse::Figure);
        assert_eq!((p.measure().beats(), p.sub()), (7, Subdivision::Quarter));
        assert_eq!(p.bpm.value(), 360.0, "♩. = 120 → ♪ = 360");
        // 6/8 na figura → 9/8 continua na figura.
        let mut p = six_eight(120.0);
        p.set_subdivision(Subdivision::Eighth);
        p.choose_signature(TimeSignature::new(9, 8));
        assert_eq!(p.measure().pulse(), Pulse::Figure);
        assert_eq!(p.sub(), Subdivision::Eighth, "pulso igual: subdivisão fica");
        assert_eq!(p.bpm.value(), 120.0);
    }

    /// Mesma figura, entrando ou saindo do pontuado: o BPM converte como `set_pulse`
    /// (7/8 ♪ = 200 → 9/8 ♩. ≈ 66,67; 9/8 ♩. = 80 → 7/8 ♪ = 240), com o alvo junto (E5-11).
    #[test]
    fn same_figure_signature_change_keeps_the_figure_speed() {
        let mut p = Preset::named("7/8", 200.0, 7, 8, Subdivision::Quarter);
        p.trainer.target = Bpm::new(230.0);
        p.choose_signature(TimeSignature::new(9, 8));
        assert_eq!(p.measure().pulse(), Pulse::Dotted);
        assert_eq!((p.bpm.value(), p.trainer.target.value()), (66.67, 76.67));
        let mut p = Preset::named("9/8", 80.0, 4, 4, Subdivision::Quarter);
        p.choose_signature(TimeSignature::new(9, 8));
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Dotted, 80.0));
        p.choose_signature(TimeSignature::new(7, 8));
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Figure, 240.0));
    }

    /// 12/8 na figura → 11/8 → 10/8 → 9/8: o pulso escolhido (figura) volta no 9/8 e as
    /// colcheias seguem na mesma velocidade, sem saltar (E5-11, E6-7).
    #[test]
    fn stepping_the_numerator_down_keeps_the_chosen_pulse() {
        let mut p = Preset::named("12/8", 180.0, 12, 8, Subdivision::Quarter);
        assert_eq!(p.measure().pulse(), Pulse::Figure);
        let mut eighths_per_minute = Vec::new();
        for num in [11, 10, 9] {
            p.choose_signature(TimeSignature::new(num, 8));
            let per_beat = f64::from(p.measure().num()) / f64::from(p.measure().beats());
            eighths_per_minute.push((p.bpm.value() * per_beat).round());
        }
        assert_eq!(eighths_per_minute, vec![180.0, 180.0, 180.0]);
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Figure, 180.0));
        assert_eq!(p.sub(), Subdivision::Quarter, "o pulso não mudou");
        // E subindo de novo pelo pontuado: 9/8 ♩. → 10/8 → 12/8 volta a ♩., sem salto.
        p.set_pulse(Pulse::Dotted);
        for num in [10, 11, 12] {
            p.choose_signature(TimeSignature::new(num, 8));
        }
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Dotted, 60.0));
    }

    /// O pulso lembrado vai e volta no arquivo; ausente (arquivos antigos) vale o
    /// pontuado; num composto é sempre o pulso dele (E6-7).
    #[test]
    fn compound_pulse_is_remembered_and_read_leniently() {
        let mut p = Preset::named("9/8", 180.0, 9, 8, Subdivision::Quarter);
        p.choose_signature(TimeSignature::new(4, 4));
        assert_eq!(p.measure().compound_pulse(), Pulse::Figure);
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(r#""compound_pulse":"Figure""#), "{json}");
        let (back, issues) = count_issues(|| serde_json::from_str::<Preset>(&json).unwrap());
        assert_eq!((&back, issues), (&p, 0));
        let mut back = back;
        back.choose_signature(TimeSignature::new(6, 8));
        assert_eq!(back.measure().pulse(), Pulse::Figure);
        let old = r#"{"measure":{"signature":{"num":4,"den":4}}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(old).unwrap());
        assert_eq!((p.measure().compound_pulse(), issues), (Pulse::Dotted, 0));
        let wrong = r#"{"sub":"Triplet","measure":{"signature":{"num":6,"den":8},"pulse":"Dotted","compound_pulse":"Figure"}}"#;
        let coherent = wrong.replace(
            r#""compound_pulse":"Figure""#,
            r#""compound_pulse":"Dotted""#,
        );
        let (_, issues) = count_issues(|| serde_json::from_str::<Preset>(&coherent).unwrap());
        assert_eq!(issues, 0, "o lembrado igual ao do composto não é correção");
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(wrong).unwrap());
        assert_eq!(
            (p.measure().compound_pulse(), issues),
            (Pulse::Dotted, 1),
            "o do composto, contando a correção (E7-2)"
        );
        let bogus = r#"{"measure":{"signature":{"num":4,"den":4},"compound_pulse":5}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(bogus).unwrap());
        assert_eq!((p.measure().compound_pulse(), issues), (Pulse::Dotted, 1));
    }

    /// `choose_signature` por unidade: 6/8 ♩. → 6/16 mantém o pontuado e o número; 6/4 →
    /// 6/8 entra no pontuado com o número; 6/8 ♩. → 6/4 sai para a figura com o número.
    #[test]
    fn choose_signature_by_unit() {
        let mut p = Preset::named("6/4", 90.0, 6, 4, Subdivision::Quarter);
        p.choose_signature(TimeSignature::new(6, 8));
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Dotted, 90.0));
        p.choose_signature(TimeSignature::new(6, 16));
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Dotted, 90.0));
        assert_eq!(p.measure().meter().unit().symbol(), "♪.");
        p.choose_signature(TimeSignature::new(6, 8));
        p.choose_signature(TimeSignature::new(6, 4));
        assert_eq!((p.measure().pulse(), p.bpm.value()), (Pulse::Figure, 90.0));
        assert_eq!(p.sub(), Subdivision::Quarter);
        // O mesmo compasso não muda nada.
        let before = p.clone();
        p.choose_signature(TimeSignature::new(6, 4));
        assert_eq!(p, before);
        assert!(!before.converts_tempo_to(&p));
    }

    /// No pontuado o seletor só aceita 1, 3 e 6 por tempo; um arquivo com outra subdivisão
    /// usa a padrão da unidade (e o padrão religado), contando a correção (E5-1).
    #[test]
    fn dotted_pulse_restricts_the_subdivision() {
        let mut p = six_eight(60.0);
        p.set_pulse(Pulse::Dotted);
        p.set_subdivision(Subdivision::Swing);
        assert_eq!(p.sub(), Subdivision::Triplet);
        p.set_subdivision(Subdivision::Sextuplet);
        assert_eq!(p.sub(), Subdivision::Sextuplet);
        assert_eq!(p.subdivision_text().label, "Semicolcheias (6 por tempo)");
        assert_eq!(p.sub_label(), "♬♬♬");
        p.toggle_position(5);
        assert!(!p.mask().is_on(5), "máscara por posição da subdivisão");
        let json = r#"{"sub":"Swing","mask":2,"measure":{"signature":{"num":6,"den":8},"pulse":"Dotted"}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(json).unwrap());
        assert_eq!(p.sub(), Subdivision::Triplet);
        assert_eq!(p.mask(), SubdivisionMask::default());
        assert_eq!(issues, 1, "uma correção");
        // Válida no pontuado: nada a corrigir.
        let json = r#"{"sub":"Sextuplet","mask":2,"measure":{"signature":{"num":6,"den":8},"pulse":"Dotted"}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(json).unwrap());
        assert_eq!(
            (p.sub(), p.mask().bits(), issues),
            (Subdivision::Sextuplet, 2, 0)
        );
    }

    /// Presets anteriores ao pulso (sem o campo) continuam na figura; o pulso é gravado e
    /// lido de volta; pontuado fora do composto e acentos do tamanho antigo são corrigidos.
    #[test]
    fn pulse_is_read_leniently() {
        let old = r#"{"measure":{"signature":{"num":6,"den":8}}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(old).unwrap());
        assert_eq!(
            (p.measure().pulse(), p.measure().beats(), issues),
            (Pulse::Figure, 6, 0)
        );
        let mut dotted = six_eight(60.0);
        dotted.set_pulse(Pulse::Dotted);
        dotted.cycle_accent(1);
        let json = serde_json::to_string(&dotted).unwrap();
        assert!(
            json.contains(r#""measure":{"signature":{"num":6,"den":8},"pulse":"Dotted""#),
            "o formato do arquivo continua: {json}"
        );
        let back: Preset = serde_json::from_str(&json).unwrap();
        assert_eq!(back, dotted);
        let wrong = r#"{"measure":{"signature":{"num":4,"den":4},"pulse":"Dotted"}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(wrong).unwrap());
        assert_eq!((p.measure().pulse(), issues), (Pulse::Figure, 1));
        let six_levels = r#"{"sub":"Triplet","measure":{"signature":{"num":6,"den":8},"pulse":"Dotted","accents":{"levels":["Accent","Soft","Soft","Normal","Soft","Soft"]}}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(six_levels).unwrap());
        assert_eq!(p.measure().accents().len(), 2);
        assert_eq!(issues, 1);
        let bogus = r#"{"measure":{"signature":{"num":6,"den":8},"pulse":"Bogus"}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(bogus).unwrap());
        assert_eq!((p.measure().pulse(), issues), (Pulse::Figure, 1));
    }

    #[test]
    fn measure_is_fitted_on_read() {
        let json = r#"{"measure":{"signature":{"num":3,"den":4},"accents":{"levels":["Accent"]}}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(json).unwrap());
        assert_eq!(p.measure().accents().len(), 3);
        assert!(issues > 0);
    }

    #[test]
    fn missing_accents_use_the_signature_defaults() {
        let json = r#"{"measure":{"signature":{"num":7,"den":8}}}"#;
        let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(json).unwrap());
        let seven = Meter::new(TimeSignature::new(7, 8), Pulse::Figure);
        assert_eq!(p.measure().accents(), &defaults(seven));
        assert_eq!(issues, 0);
    }

    #[test]
    fn unreadable_accents_use_the_signature_defaults_and_count_once() {
        for accents in [r#"{"levels":[]}"#, "5"] {
            let json =
                format!(r#"{{"measure":{{"signature":{{"num":7,"den":8}},"accents":{accents}}}}}"#);
            let (p, issues) = count_issues(|| serde_json::from_str::<Preset>(&json).unwrap());
            let seven = Meter::new(TimeSignature::new(7, 8), Pulse::Figure);
            assert_eq!(p.measure().accents(), &defaults(seven), "{accents}");
            assert_eq!(issues, 1, "{accents}");
        }
    }

    #[test]
    fn mask_toggles_only_current_positions() {
        let mut p = Preset::default();
        p.set_subdivision(Subdivision::Triplet);
        p.toggle_position(5);
        assert_eq!(p.mask(), SubdivisionMask::default());
        p.toggle_position(2);
        assert!(!p.mask().is_on(2));
    }

    #[test]
    fn bad_fields_become_defaults() {
        let json =
            r#"{"name": 5, "bpm": "rápido", "sub": "Nope", "count_in": "x", "mode": "Poly"}"#;
        let p: Preset = serde_json::from_str(json).unwrap();
        assert_eq!(p.name, "");
        assert_eq!(p.bpm.rounded(), 120);
        assert_eq!(p.sub(), Subdivision::Eighth);
        assert_eq!(p.mode, PlaybackMode::Poly);
    }

    #[test]
    fn subdivision_change_resets_mask() {
        let mut p = Preset::default();
        p.toggle_position(1);
        p.set_subdivision(Subdivision::Sixteenth);
        assert_eq!(p.mask(), SubdivisionMask::default());
    }
}
