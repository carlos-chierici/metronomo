//! Relógio visual: entrega cada tick na hora em que ele soa (com a compensação do usuário).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use domain::{AccentLevel, Meter, PlaybackMode, PolyShape, TrainerPos};
use engine::{ControlEvent, Layer, TickKind};

use crate::ports::{TimedTick, TransportObserver};

/// Um tick já visível: índice e o instante (ajustado) em que acendeu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
    pub index: u8,
    pub sub: u8,
    pub at: Instant,
    pub level: AccentLevel,
    pub muted: bool,
}

/// O que a interface desenha (posição, BPM e status do treinador incluídos), na hora
/// em que soa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisualState {
    pub count_in: bool,
    pub beats_in_bar: u8,
    pub beat: Option<Flash>,
    pub sub: Option<Flash>,
    pub pulse_a: Option<Flash>,
    pub pulse_b: Option<Flash>,
    /// Instante do último tempo 1 (para piscar a borda).
    pub bar_start: Option<Instant>,
    pub bar: u32,
    pub bpm: f32,
    /// Fórmula do tick que soa (unidade de `bpm`, tempos efetivos): até a virada de uma
    /// troca de pulso ou de denominador, difere da do preset (as telas desenham a legenda,
    /// o círculo e o realce por ela).
    pub meter: Meter,
    /// Forma da poli do tick que soa (pulsos A/B, referência e tempos do ciclo): a poli
    /// trocada tocando só vale na virada do ciclo, e até ela a que soa difere da do preset
    /// (as telas desenham os anéis e a grade por ela). Só tem sentido na polirritmia.
    pub poly: PolyShape,
    pub trainer_bar: u32,
    /// Tempos do compasso em que a rampa do treinador avaliou o tick que soa (os da
    /// virada, `TickEvent::trainer_beats`): a base do ponto do gráfico ([`Self::trainer_pos`]).
    pub trainer_beats: u8,
    pub bars_to_next: u32,
    /// Algum tick da geração corrente já soou (foi entregue). Até lá os outros campos são
    /// os padrões ou os de um tick da geração anterior que ainda soa (Stop + Play). Lido
    /// por [`Self::has_sounded`].
    pub sounded: bool,
}

impl VisualState {
    /// Regra única do “já soou”: algum tick da geração corrente chegou ao relógio visual
    /// (a contagem inicial incluída). Antes dele, tocando, as telas mostram o rascunho (o
    /// BPM, o compasso e a forma do preset), não o que o estado guarda (U13-1).
    pub fn has_sounded(&self) -> bool {
        self.sounded
    }

    /// Duração de um tempo em segundos, pelo BPM do último tick.
    pub fn beat_seconds(&self) -> f64 {
        if self.bpm > 0.0 {
            60.0 / f64::from(self.bpm)
        } else {
            0.5
        }
    }

    /// Posição do tick que soa no programa do treinador, pela regra e pela base do motor
    /// (`TrainerPos::at` com o compasso do programa, o tempo que soa e os tempos em que a
    /// rampa avaliou): o gráfico desenha o ponto onde a rampa está (U9-8). `mode` é o modo
    /// de reprodução tocando. `None` na contagem: nela a rampa não avalia e não há posição
    /// no programa (E10-3).
    pub fn trainer_pos(&self, mode: PlaybackMode) -> Option<TrainerPos> {
        if self.count_in {
            return None;
        }
        let beat = self.beat.map_or(0, |f| f.index);
        Some(TrainerPos::at(
            mode,
            self.trainer_bar,
            beat,
            self.trainer_beats,
        ))
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct VisualClock {
    pending: VecDeque<TimedTick>,
    /// Geração corrente (a do último Start enviado).
    generation: u32,
    offset_ms: i32,
    latency_ms: f32,
    state: VisualState,
}

impl VisualClock {
    const MAX_PENDING: usize = 8192;

    pub fn set_offset_ms(&mut self, offset_ms: i32) {
        self.offset_ms = offset_ms;
    }

    pub fn set_latency_ms(&mut self, latency_ms: f32) {
        self.latency_ms = latency_ms.max(0.0);
    }

    /// Compensação efetiva: o negativo não passa da latência medida (RF-23).
    pub fn effective_offset_ms(&self) -> i32 {
        #[allow(clippy::cast_possible_truncation)]
        let min = -(self.latency_ms.round() as i32);
        self.offset_ms.max(min)
    }

    /// A compensação pedida foi limitada?
    pub fn offset_is_limited(&self) -> bool {
        self.effective_offset_ms() != self.offset_ms
    }

    /// Nova geração (Play): os ticks antigos já agendados continuam (vão soar); a posição
    /// mostrada recomeça e só um tick de `generation` conta como “já soou”.
    pub fn begin_generation(&mut self, generation: u32) {
        self.generation = generation;
        self.state = VisualState::default();
    }

    /// Recriação do stream: os ticks pendentes podem não ter soado.
    pub fn discard_pending(&mut self) {
        self.pending.clear();
    }

    fn shifted(&self, at: Instant) -> Instant {
        let ms = self.effective_offset_ms();
        let d = Duration::from_millis(u64::from(ms.unsigned_abs()));
        if ms >= 0 {
            at + d
        } else {
            at.checked_sub(d).unwrap_or(at)
        }
    }

    /// Entrega os ticks vencidos.
    pub fn deliver(&mut self, now: Instant) {
        while let Some(front) = self.pending.front() {
            let at = self.shifted(front.at);
            if at > now {
                break;
            }
            if let Some(t) = self.pending.pop_front() {
                self.apply(&t.tick, at);
            }
        }
    }

    fn apply(&mut self, t: &engine::TickEvent, at: Instant) {
        let flash = Flash {
            index: t.index,
            sub: t.sub,
            at,
            level: t.level,
            muted: t.muted,
        };
        let s = &mut self.state;
        s.count_in = t.count_in;
        s.beats_in_bar = t.beats_in_bar;
        s.bar = t.bar;
        s.bpm = t.bpm;
        s.meter = t.meter;
        s.poly = t.poly;
        s.trainer_bar = t.trainer_bar;
        s.trainer_beats = t.trainer_beats;
        s.bars_to_next = t.bars_to_next;
        s.sounded |= t.generation == self.generation;
        match (t.kind, t.layer) {
            (TickKind::Beat, _) => {
                s.beat = Some(flash);
                s.sub = Some(flash);
                if t.index == 0 {
                    s.bar_start = Some(at);
                }
            }
            (TickKind::Sub, _) => s.sub = Some(flash),
            (TickKind::Pulse, Layer::A) => {
                s.pulse_a = Some(flash);
                if t.index == 0 {
                    s.bar_start = Some(at);
                }
            }
            (TickKind::Pulse, _) => s.pulse_b = Some(flash),
        }
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.pending.front().map(|t| self.shifted(t.at))
    }

    pub fn state(&self) -> &VisualState {
        &self.state
    }
}

impl TransportObserver for VisualClock {
    fn on_tick(&mut self, tick: &TimedTick) {
        if self.pending.len() >= Self::MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back(*tick);
    }

    fn on_control(&mut self, _event: &ControlEvent, _now: Instant) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::TickEvent;

    fn tick(at: Instant, index: u8) -> TimedTick {
        TimedTick {
            tick: TickEvent {
                generation: 1,
                frame: 0,
                kind: TickKind::Beat,
                layer: Layer::Main,
                index,
                sub: 0,
                level: AccentLevel::Normal,
                muted: false,
                count_in: false,
                bpm: 120.0,
                meter: Meter::default(),
                poly: PolyShape::default(),
                beats_in_bar: 4,
                bar: 0,
                trainer_bar: 0,
                trainer_beats: 4,
                bars_to_next: 0,
                snapshot: None,
            },
            at,
        }
    }

    #[test]
    fn delivers_with_offset_limited_by_latency() {
        let t0 = Instant::now();
        let mut c = VisualClock::default();
        c.set_latency_ms(20.0);
        c.set_offset_ms(-100);
        assert_eq!(c.effective_offset_ms(), -20);
        assert!(c.offset_is_limited());
        c.on_tick(&tick(t0 + Duration::from_millis(100), 1));
        c.deliver(t0 + Duration::from_millis(70));
        assert!(c.state().beat.is_none());
        c.deliver(t0 + Duration::from_millis(80));
        assert_eq!(c.state().beat.unwrap().index, 1);
    }

    /// O ponto do treinador usa os tempos em que a rampa avaliou, não os do compasso ao
    /// vivo: com o numerador 4 → 5 no meio do compasso, o tempo 3 fica em 3/4 (U9-8).
    #[test]
    fn trainer_position_uses_the_beats_the_ramp_used() {
        let t0 = Instant::now();
        let mut c = VisualClock::default();
        let mut t = tick(t0, 3);
        t.tick.trainer_bar = 2;
        t.tick.beats_in_bar = 5;
        c.on_tick(&t);
        c.deliver(t0);
        let pos = c
            .state()
            .trainer_pos(PlaybackMode::Meter)
            .expect("fora da contagem");
        assert_eq!(pos, TrainerPos::at(PlaybackMode::Meter, 2, 3, 4));
        assert!((pos.bars() - 2.75).abs() < 1e-12);
        let poly = c.state().trainer_pos(PlaybackMode::Poly).unwrap();
        assert!((poly.bars() - 2.0).abs() < 1e-12);
    }

    /// Na contagem não há posição no programa (a rampa não avalia), qualquer que seja o
    /// modo; o 1º tick real volta a dar a posição (E10-3).
    #[test]
    fn there_is_no_trainer_position_during_the_count_in() {
        let t0 = Instant::now();
        let mut c = VisualClock::default();
        let mut counting = tick(t0, 2);
        counting.tick.count_in = true;
        c.on_tick(&counting);
        c.deliver(t0);
        assert_eq!(c.state().trainer_pos(PlaybackMode::Meter), None);
        assert_eq!(c.state().trainer_pos(PlaybackMode::Poly), None);
        c.on_tick(&tick(t0 + Duration::from_millis(500), 0));
        c.deliver(t0 + Duration::from_millis(500));
        assert_eq!(
            c.state().trainer_pos(PlaybackMode::Meter),
            Some(TrainerPos::at(PlaybackMode::Meter, 0, 0, 4))
        );
    }

    /// A forma da poli que soa vem do tick, na hora em que ele soa (a do ciclo antigo até a
    /// virada), e um Play novo volta à padrão (U7-3).
    #[test]
    fn sounding_poly_shape_follows_the_tick() {
        use domain::{PolyReference, PolySpan};
        let t0 = Instant::now();
        let mut c = VisualClock::default();
        let pulse = |at: Instant, a: u8, b: u8| {
            let mut t = tick(at, 0);
            t.tick.kind = TickKind::Pulse;
            t.tick.layer = Layer::A;
            t.tick.poly = PolyShape::new(a, b, PolyReference::A, PolySpan::Beat);
            t
        };
        c.on_tick(&pulse(t0, 4, 3));
        c.on_tick(&pulse(t0 + Duration::from_millis(500), 5, 4));
        c.deliver(t0);
        let old = PolyShape::new(4, 3, PolyReference::A, PolySpan::Beat);
        assert_eq!(c.state().poly, old, "o ciclo antigo ainda soa");
        assert_eq!(
            (
                c.state().poly.cycle_beats(),
                c.state().poly.reference_pulses()
            ),
            (1, 4)
        );
        c.deliver(t0 + Duration::from_millis(500));
        assert_eq!(c.state().poly.ratio_label(), "5:4");
        c.begin_generation(2);
        assert_eq!(c.state().poly, PolyShape::default());
    }

    /// Só um tick da geração corrente conta como “já soou”: o da anterior, ainda agendado
    /// depois de um Stop + Play, aparece mas não conta; um Play novo recomeça (U13-1).
    #[test]
    fn has_sounded_only_after_a_tick_of_the_current_generation() {
        let t0 = Instant::now();
        let mut c = VisualClock::default();
        c.begin_generation(2);
        assert!(!c.state().has_sounded(), "nenhum tick");
        c.on_tick(&tick(t0, 1));
        c.deliver(t0);
        assert_eq!(c.state().beat.map(|f| f.index), Some(1), "o antigo soa");
        assert!(!c.state().has_sounded(), "mas é da geração 1");
        let mut current = tick(t0, 0);
        current.tick.generation = 2;
        current.tick.count_in = true;
        c.on_tick(&current);
        c.deliver(t0);
        assert!(c.state().has_sounded(), "a contagem conta");
        c.begin_generation(3);
        assert!(!c.state().has_sounded());
    }

    #[test]
    fn positive_offset_delays() {
        let t0 = Instant::now();
        let mut c = VisualClock::default();
        c.set_offset_ms(50);
        c.on_tick(&tick(t0, 0));
        assert_eq!(c.next_deadline(), Some(t0 + Duration::from_millis(50)));
        c.deliver(t0 + Duration::from_millis(50));
        assert!(c.state().bar_start.is_some());
    }
}
