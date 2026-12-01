//! Andamento: `Bpm`, nomes de andamento e tap tempo.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::lenient::{note_issue, number_of};

/// Batidas por minuto, sempre em 20–400 e finito. Conta a unidade do tempo: a figura do
/// denominador, ou a figura pontuada no compasso composto com pulso pontuado.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Bpm(f64);

impl Bpm {
    pub const MIN: f64 = 20.0;
    pub const MAX: f64 = 400.0;
    pub const DEFAULT: f64 = 120.0;
    /// Casas decimais gravadas no arquivo (o BPM convertido de pulso é fracionário).
    const STORED_SCALE: f64 = 100.0;

    /// Cria um BPM limitado à faixa; NaN e infinito viram o padrão.
    pub fn new(value: f64) -> Self {
        if value.is_finite() {
            Self(value.clamp(Self::MIN, Self::MAX))
        } else {
            Self(Self::DEFAULT)
        }
    }

    pub fn value(self) -> f64 {
        self.0
    }

    /// Como [`Self::new`], com as casas decimais que o arquivo guarda (o BPM `f32` que o
    /// motor tocou vai ao histórico assim: 33,33, não 33,330002).
    pub fn with_file_precision(value: f64) -> Self {
        Self::new(Self::stored(value))
    }

    /// Valor inteiro mostrado na tela.
    pub fn rounded(self) -> u16 {
        // A faixa 20–400 cabe em u16.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = self.0.round() as u16;
        v
    }

    /// Novo BPM inteiro somando `delta` ao valor arredondado.
    pub fn offset(self, delta: i32) -> Self {
        Self::new(f64::from(i32::from(self.rounded()) + delta))
    }

    pub fn marking(self) -> TempoMarking {
        TempoMarking::from_bpm(self)
    }

    /// Mesmo andamento contado noutra unidade (× fator), limitado à faixa, com as casas
    /// decimais que o arquivo guarda (♪ = 100 → ♩. = 33,33 → ♪ = 99,99, mostrado 100): o
    /// preset convertido é o mesmo antes e depois de gravar e reabrir.
    pub(crate) fn scaled(self, factor: f64) -> Self {
        Self::with_file_precision(self.0 * factor)
    }

    /// Valor com as casas decimais do arquivo.
    fn stored(value: f64) -> f64 {
        (value * Self::STORED_SCALE).round() / Self::STORED_SCALE
    }

    /// Duração de um tempo em segundos.
    pub fn beat_seconds(self) -> f64 {
        60.0 / self.0
    }
}

impl Default for Bpm {
    fn default() -> Self {
        Self(Self::DEFAULT)
    }
}

/// Gravado com até 2 casas decimais: inteiro como número inteiro (`120`), fracionário
/// como decimal (`33.33`).
impl Serialize for Bpm {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let stored = Self::stored(self.0);
        if stored.fract() == 0.0 {
            serializer.serialize_u16(self.rounded())
        } else {
            serializer.serialize_f64(stored)
        }
    }
}

impl<'de> Deserialize<'de> for Bpm {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match number_of(&value) {
            Some(v) => {
                // O arquivo guarda até 2 casas: fora da faixa ou com mais casas é corrigido.
                let stored = Self::stored(v);
                if !(Self::MIN..=Self::MAX).contains(&v) || (stored - v).abs() > 1e-9 {
                    note_issue();
                }
                Ok(Self::new(stored))
            }
            None => {
                note_issue();
                Ok(Self::default())
            }
        }
    }
}

/// Indicação de andamento italiana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoMarking {
    Grave,
    Largo,
    Larghetto,
    Adagio,
    Andante,
    Moderato,
    Allegro,
    Vivace,
    Presto,
    Prestissimo,
}

impl TempoMarking {
    pub fn from_bpm(bpm: Bpm) -> Self {
        let b = bpm.value().round();
        match b {
            b if b < 40.0 => Self::Grave,
            b if b < 60.0 => Self::Largo,
            b if b < 66.0 => Self::Larghetto,
            b if b < 76.0 => Self::Adagio,
            b if b < 108.0 => Self::Andante,
            b if b < 120.0 => Self::Moderato,
            b if b < 168.0 => Self::Allegro,
            b if b < 176.0 => Self::Vivace,
            b if b < 200.0 => Self::Presto,
            _ => Self::Prestissimo,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Grave => "Grave",
            Self::Largo => "Largo",
            Self::Larghetto => "Larghetto",
            Self::Adagio => "Adagio",
            Self::Andante => "Andante",
            Self::Moderato => "Moderato",
            Self::Allegro => "Allegro",
            Self::Vivace => "Vivace",
            Self::Presto => "Presto",
            Self::Prestissimo => "Prestissimo",
        }
    }
}

/// Tap tempo: média dos intervalos dos últimos até 8 toques. Recebe instantes em segundos
/// de uma origem qualquer (o domínio não lê relógio).
#[derive(Clone, Debug, Default)]
pub struct TapTempo {
    taps: Vec<f64>,
}

impl TapTempo {
    pub const MAX_TAPS: usize = 8;
    /// Sem toque por este tempo, a contagem recomeça.
    pub const RESET_SECONDS: f64 = 3.5;
    const MIN_INTERVAL: f64 = 60.0 / Bpm::MAX;
    const MAX_INTERVAL: f64 = 60.0 / Bpm::MIN;

    /// Registra um toque no instante `at` (segundos). Devolve o BPM quando há ≥ 2 toques.
    pub fn tap(&mut self, at: f64) -> Option<Bpm> {
        if let Some(&last) = self.taps.last() {
            let interval = at - last;
            if interval < 0.0 || interval > Self::RESET_SECONDS {
                self.taps.clear();
            } else if interval < Self::MIN_INTERVAL {
                // Toque duplicado/rápido demais: ignora.
                return self.estimate();
            } else if interval > Self::MAX_INTERVAL {
                // Lento demais para 20 BPM: recomeça a partir deste toque.
                self.taps.clear();
            }
        }
        self.taps.push(at);
        if self.taps.len() > Self::MAX_TAPS {
            self.taps.remove(0);
        }
        self.estimate()
    }

    /// Quantidade de toques considerados.
    pub fn count(&self) -> usize {
        self.taps.len()
    }

    /// Instante (mesma origem de `tap`) em que a contagem recomeça sem novo toque.
    pub fn expires_at(&self) -> Option<f64> {
        self.taps.last().map(|last| last + Self::RESET_SECONDS)
    }

    /// Descarta os toques se o último ficou velho demais.
    pub fn expire(&mut self, now: f64) {
        if let Some(&last) = self.taps.last()
            && now - last > Self::RESET_SECONDS
        {
            self.taps.clear();
        }
    }

    fn estimate(&self) -> Option<Bpm> {
        let (first, last) = (self.taps.first()?, self.taps.last()?);
        let intervals = self.taps.len().checked_sub(1).filter(|n| *n > 0)?;
        #[allow(clippy::cast_precision_loss)]
        let avg = (last - first) / intervals as f64;
        Some(Bpm::new((60.0 / avg).round()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bpm_saturates_and_rejects_nan() {
        assert_eq!(Bpm::new(10.0).value(), 20.0);
        assert_eq!(Bpm::new(999.0).value(), 400.0);
        assert_eq!(Bpm::new(f64::NAN).value(), 120.0);
        assert_eq!(Bpm::new(f64::INFINITY).value(), 120.0);
        assert_eq!(Bpm::new(120.4).rounded(), 120);
        assert_eq!(Bpm::new(399.0).offset(5).value(), 400.0);
    }

    /// Inteiro continua gravado como inteiro; o fracionário guarda 2 casas e volta igual.
    #[test]
    fn bpm_is_stored_with_two_decimals() {
        assert_eq!(serde_json::to_string(&Bpm::new(120.0)).unwrap(), "120");
        let third = Bpm::new(100.0).scaled(1.0 / 3.0);
        assert_eq!(serde_json::to_string(&third).unwrap(), "33.33");
        let back: Bpm = serde_json::from_str("33.33").unwrap();
        assert_eq!(back, third);
        let again = back.scaled(3.0);
        assert_eq!((again.value(), again.rounded()), (99.99, 100));
        assert_eq!(serde_json::to_string(&Bpm::new(87.456)).unwrap(), "87.46");
        let from_engine = Bpm::with_file_precision(f64::from(33.33_f32));
        assert_eq!(from_engine, Bpm::new(33.33));
    }

    #[test]
    fn markings() {
        assert_eq!(Bpm::new(30.0).marking(), TempoMarking::Grave);
        assert_eq!(Bpm::new(120.0).marking(), TempoMarking::Allegro);
        assert_eq!(Bpm::new(119.0).marking(), TempoMarking::Moderato);
        assert_eq!(Bpm::new(250.0).marking(), TempoMarking::Prestissimo);
    }

    #[test]
    fn bpm_reads_tolerantly() {
        let read = |json: &str| {
            crate::lenient::count_issues(|| serde_json::from_str::<Bpm>(json).unwrap())
        };
        assert_eq!(read("130.6"), (Bpm::new(130.6), 0));
        assert_eq!(read("33.333"), (Bpm::new(33.33), 1), "mais de 2 casas");
        let b: Bpm = serde_json::from_str("130.6").unwrap();
        assert_eq!(b.rounded(), 131);
        let b: Bpm = serde_json::from_str("\"x\"").unwrap();
        assert_eq!(b.rounded(), 120);
        let b: Bpm = serde_json::from_str("-5").unwrap();
        assert_eq!(b.rounded(), 20);
    }

    #[test]
    fn tap_averages_up_to_eight() {
        let mut t = TapTempo::default();
        assert!(t.tap(0.0).is_none());
        for i in 1..12 {
            let r = t.tap(f64::from(i) * 0.5);
            assert_eq!(r.unwrap().rounded(), 120);
        }
        assert_eq!(t.count(), TapTempo::MAX_TAPS);
    }

    #[test]
    fn tap_resets_after_timeout_and_accepts_slow_tempo() {
        let mut t = TapTempo::default();
        t.tap(0.0);
        t.tap(0.5);
        // 4 s depois: recomeça.
        assert!(t.tap(4.5).is_none());
        // 3 s de intervalo = 20 BPM é aceito.
        assert_eq!(t.tap(7.5).unwrap().rounded(), 20);
    }

    #[test]
    fn tap_ignores_outliers() {
        let mut t = TapTempo::default();
        t.tap(0.0);
        t.tap(0.5);
        // Toque duplicado (10 ms) é ignorado.
        assert_eq!(t.tap(0.51).unwrap().rounded(), 120);
        assert_eq!(t.count(), 2);
    }
}
