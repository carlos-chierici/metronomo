//! Polirritmia: duas camadas de pulsos dividindo o mesmo ciclo.

use serde::{Deserialize, Serialize};

use crate::lenient::{Ranged, lenient};
use crate::sound::{Pitch, SoundKind, Volume};

pub type Pulses = Ranged<1, 16, 3>;

/// Uma camada da polirritmia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct PolyLayer {
    #[serde(deserialize_with = "lenient")]
    pub pulses: Pulses,
    #[serde(deserialize_with = "lenient")]
    pub sound: SoundKind,
    #[serde(deserialize_with = "lenient")]
    pub pitch: Pitch,
    #[serde(deserialize_with = "lenient")]
    pub volume: Volume,
}

impl Default for PolyLayer {
    fn default() -> Self {
        Self {
            pulses: Pulses::new(3),
            sound: SoundKind::Woodblock,
            pitch: Pitch::High,
            volume: Volume::new(85),
        }
    }
}

/// Qual camada segue o BPM.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PolyReference {
    A,
    #[default]
    B,
}

impl PolyReference {
    /// Escolhe o valor da camada de referência.
    pub fn select<T>(self, a: T, b: T) -> T {
        match self {
            Self::A => a,
            Self::B => b,
        }
    }
}

/// Duração do ciclo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PolySpan {
    /// Ciclo = pulsos da camada de referência × tempo do BPM.
    #[default]
    Bar,
    /// Ciclo = 1 tempo do BPM (as duas camadas dividem o tempo).
    Beat,
}

impl PolySpan {
    /// Duração do ciclo em tempos do BPM, dados os pulsos da camada de referência.
    pub fn cycle_beats(self, reference_pulses: u8) -> u8 {
        match self {
            Self::Bar => reference_pulses,
            Self::Beat => 1,
        }
    }
}

/// Configuração da polirritmia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct PolySettings {
    #[serde(deserialize_with = "lenient")]
    pub a: PolyLayer,
    #[serde(deserialize_with = "lenient")]
    pub b: PolyLayer,
    #[serde(deserialize_with = "lenient")]
    pub reference: PolyReference,
    #[serde(deserialize_with = "lenient")]
    pub span: PolySpan,
}

impl Default for PolySettings {
    fn default() -> Self {
        Self {
            a: PolyLayer::default(),
            b: PolyLayer {
                pulses: Pulses::new(2),
                sound: SoundKind::Clave,
                pitch: Pitch::Low,
                volume: Volume::new(70),
            },
            reference: PolyReference::B,
            span: PolySpan::Bar,
        }
    }
}

impl PolySettings {
    pub const PRESETS: [(u8, u8); 8] = [
        (3, 2),
        (2, 3),
        (4, 3),
        (3, 4),
        (5, 4),
        (5, 3),
        (7, 4),
        (5, 2),
    ];

    /// A forma rítmica destas camadas (sem os timbres).
    pub fn shape(&self) -> PolyShape {
        PolyShape {
            a: self.a.pulses,
            b: self.b.pulses,
            reference: self.reference,
            span: self.span,
        }
    }

    pub fn a_pulses(&self) -> u8 {
        self.shape().a_pulses()
    }

    pub fn b_pulses(&self) -> u8 {
        self.shape().b_pulses()
    }

    pub fn ratio_label(&self) -> String {
        self.shape().ratio_label()
    }

    /// Mínimo múltiplo comum dos pulsos (divisões da grade comum).
    pub fn lcm(&self) -> u32 {
        self.shape().lcm()
    }

    /// Pulsos da camada que segue o BPM.
    pub fn reference_pulses(&self) -> u8 {
        self.shape().reference_pulses()
    }

    /// Duração do ciclo em tempos do BPM.
    pub fn cycle_beats(&self) -> u8 {
        self.shape().cycle_beats()
    }
}

/// Forma rítmica da polirritmia: os pulsos das duas camadas, a camada que segue o BPM e a
/// duração do ciclo, sem os timbres (`Copy`, tamanho fixo). É o que o motor congela em cada
/// ciclo (e, na contagem da poli, no início de cada compasso de contagem) e leva no tick
/// (`TickEvent::poly`): até essa virada, a que soa difere da do preset. Fonte única das
/// regras do ciclo (`PolySettings` delega a ela).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PolyShape {
    a: Pulses,
    b: Pulses,
    reference: PolyReference,
    span: PolySpan,
}

impl PolyShape {
    /// Forma com os pulsos limitados à faixa de [`Pulses`].
    pub fn new(a: u8, b: u8, reference: PolyReference, span: PolySpan) -> Self {
        Self {
            a: Pulses::new(i32::from(a)),
            b: Pulses::new(i32::from(b)),
            reference,
            span,
        }
    }

    pub fn a_pulses(self) -> u8 {
        self.a.as_u8()
    }

    pub fn b_pulses(self) -> u8 {
        self.b.as_u8()
    }

    pub fn reference(self) -> PolyReference {
        self.reference
    }

    pub fn span(self) -> PolySpan {
        self.span
    }

    /// “3:2”.
    pub fn ratio_label(self) -> String {
        format!("{}:{}", self.a_pulses(), self.b_pulses())
    }

    /// Mínimo múltiplo comum dos pulsos (divisões da grade comum).
    pub fn lcm(self) -> u32 {
        let (a, b) = (u32::from(self.a_pulses()), u32::from(self.b_pulses()));
        a / gcd(a, b) * b
    }

    /// Pulsos da camada que segue o BPM.
    pub fn reference_pulses(self) -> u8 {
        self.reference.select(self.a_pulses(), self.b_pulses())
    }

    /// Duração do ciclo em tempos do BPM.
    pub fn cycle_beats(self) -> u8 {
        self.span.cycle_beats(self.reference_pulses())
    }
}

/// A forma do preset padrão (3:2, referência B, ciclo de compasso).
impl Default for PolyShape {
    fn default() -> Self {
        PolySettings::default().shape()
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcm_and_cycle() {
        let mut p = PolySettings::default();
        assert_eq!(p.ratio_label(), "3:2");
        assert_eq!(p.lcm(), 6);
        assert_eq!(p.cycle_beats(), 2);
        p.reference = PolyReference::A;
        assert_eq!(p.cycle_beats(), 3);
        p.span = PolySpan::Beat;
        assert_eq!(p.cycle_beats(), 1);
        p.a.pulses = Pulses::new(7);
        p.b.pulses = Pulses::new(4);
        assert_eq!(p.lcm(), 28);
    }

    /// A forma tem as regras do ciclo sem os timbres, com os pulsos na faixa.
    #[test]
    fn shape_carries_the_cycle_rules() {
        let shape = PolyShape::new(7, 4, PolyReference::A, PolySpan::Bar);
        assert_eq!(
            (shape.ratio_label(), shape.lcm(), shape.cycle_beats()),
            ("7:4".to_owned(), 28, 7)
        );
        assert_eq!(
            PolyShape::new(0, 40, PolyReference::B, PolySpan::Beat).ratio_label(),
            "1:16"
        );
        assert_eq!(PolyShape::default(), PolySettings::default().shape());
        let mut p = PolySettings::default();
        p.a.sound = SoundKind::Cowbell;
        assert_eq!(p.shape(), PolyShape::default(), "o timbre não é forma");
    }
}
