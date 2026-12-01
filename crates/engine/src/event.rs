//! Eventos emitidos pelo motor.

use domain::{AccentLevel, Meter, PolyShape};

use crate::command::EngineSnapshot;

/// O que tocou.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TickKind {
    /// Tempo do compasso (inclui os tempos da contagem).
    Beat,
    /// Subdivisão de um tempo.
    Sub,
    /// Pulso de uma camada da polirritmia.
    Pulse,
}

/// Camada do tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Main,
    A,
    B,
}

/// Um tick agendado, com o quadro absoluto em que soa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickEvent {
    pub generation: u32,
    pub frame: u64,
    pub kind: TickKind,
    pub layer: Layer,
    /// Índice do tempo no compasso, ou do pulso na camada.
    pub index: u8,
    /// Posição da subdivisão no tempo (0 = o próprio tempo).
    pub sub: u8,
    pub level: AccentLevel,
    pub muted: bool,
    pub count_in: bool,
    pub bpm: f32,
    /// Fórmula com que o tick soa, congelada no início do segmento (`SegmentPlan::meter`):
    /// até a virada, a de antes de uma troca de pulso ou de denominador (§4.5). No
    /// Compasso, `bpm` conta a unidade dela e `meter.beats() == beats_in_bar`. Na
    /// polirritmia é só a fórmula do preset: o `bpm` conta os pulsos da referência, não a
    /// figura nem o pulso (o histórico grava a sessão de poli no pulso da figura).
    pub meter: Meter,
    /// Forma da poli com que o tick soa (pulsos A/B, referência e duração do ciclo),
    /// congelada no início do segmento (`SegmentPlan::poly`): a poli trocada tocando vale na
    /// virada do ciclo (§4.5), e até ela o tick traz a de antes (as telas desenham por ela).
    /// Na contagem da poli, a congelada no início do compasso de contagem (uma troca no
    /// meio dele vale no seguinte, ou no 1º ciclo), coerente com `beats_in_bar`. No
    /// Compasso é só a forma do preset.
    pub poly: PolyShape,
    /// Tempos do compasso (Compasso: sempre os de `meter`), pulsos da referência de `poly`
    /// (ciclo da poli) ou, na contagem da poli, os tempos da contagem de `poly` (os pulsos da
    /// referência, ou 4 com `PolySpan::Beat`). Só na poli difere de `meter.beats()`.
    pub beats_in_bar: u8,
    /// Compasso real (0-based); durante a contagem, o índice do compasso de contagem.
    pub bar: u32,
    pub trainer_bar: u32,
    /// Tempos do compasso em que a rampa do treinador avaliou o segmento deste tick: os da
    /// virada (um numerador trocado no meio do compasso não muda a base). Com `index` e o
    /// modo, dá a posição no programa pela regra única `TrainerPos::at` (o gráfico da tela
    /// do treinador desenha o ponto onde a rampa avaliou; U9-8). Só vale fora da contagem
    /// (nela a rampa não avalia: toca o início do programa); na polirritmia o ciclo é o
    /// compasso e a fração é 0, então o valor não muda a posição (E10-3).
    pub trainer_beats: u8,
    pub bars_to_next: u32,
    pub snapshot: Option<EngineSnapshot>,
}

/// Eventos de controle (nunca descartados pela UI).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlEvent {
    Started { generation: u32 },
    Stopped { generation: u32 },
    Finished { generation: u32 },
}

/// Destino dos eventos do motor (fila de tempo real em produção, array em testes).
pub trait EventSink {
    fn tick(&mut self, event: TickEvent);
    fn control(&mut self, event: ControlEvent);
}

/// Sink de teste que guarda tudo (aloca; não usar no teste de alocação).
#[cfg(any(test, feature = "testing"))]
#[derive(Debug, Default)]
pub struct ArraySink {
    pub ticks: Vec<TickEvent>,
    pub controls: Vec<ControlEvent>,
}

#[cfg(any(test, feature = "testing"))]
impl EventSink for ArraySink {
    fn tick(&mut self, event: TickEvent) {
        self.ticks.push(event);
    }

    fn control(&mut self, event: ControlEvent) {
        self.controls.push(event);
    }
}
