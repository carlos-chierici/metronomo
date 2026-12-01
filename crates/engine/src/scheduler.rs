//! Agendador: transforma configuração + posição em ticks com quadro exato.
//!
//! Compõe a linha do tempo (`Timeline`), a política das classes de parâmetro
//! (`ParameterPolicy`), o transporte musical, a estratégia de andamento, os planejadores,
//! as regras de silêncio e o mapeamento de vozes (`VoiceMapper`).

use domain::{Bpm, FinishAction, PlaybackMode, PolyShape, TrainerPlan, TrainerPos};

use crate::command::{EngineConfig, EngineSnapshot};
use crate::event::{ControlEvent, TickEvent};
use crate::parameters::ParameterPolicy;
use crate::planner::{PlannedTick, Planner, SegmentContext, SegmentPlan, SegmentPlanner};
use crate::rules::{TickContext, TickRules};
use crate::tempo_program::TempoStrategy;
use crate::timeline::{Timeline, to_frame};
use crate::transport::{Step, Transport};
use crate::voicing::{VoiceMapper, VoiceRequest};

/// Um tick emitido: deslocamento no buffer, evento e voz (se audível).
#[derive(Clone, Copy, Debug)]
pub struct Emission {
    pub offset: u32,
    pub event: TickEvent,
    pub voice: Option<VoiceRequest>,
}

/// Destino das emissões do agendador.
pub trait ScheduleOutput {
    fn emit(&mut self, emission: Emission);
    fn control(&mut self, event: ControlEvent);
    /// A reprodução parou (fim do treinador, Stop do usuário ou o Stop implícito de um
    /// Start que reinicia): o que soa some com fade a partir de `offset`. Dentro de `run`, o
    /// deslocamento é relativo ao início do buffer corrente; fora dele (Stop e Start chegam
    /// entre buffers), ao próximo buffer renderizado (0 = desde o início dele).
    fn stopped_at(&mut self, offset: u32);
}

/// Limite de segmentos por chamada (defesa contra laço infinito).
const MAX_SEGMENTS_PER_RUN: u32 = 100_000;

#[derive(Clone, Debug)]
pub struct Scheduler {
    sample_rate: f64,
    cfg: EngineConfig,
    policy: ParameterPolicy,
    playing: bool,
    generation: u32,
    transport: Transport,
    tempo: TempoStrategy,
    rules: TickRules,
    timeline: Timeline,
    segment_serial: u64,
    plan: SegmentPlan,
    bpm: f64,
    bars_to_next: u32,
    /// Tempos do compasso em que a rampa avaliou o segmento corrente (os da virada,
    /// `ParameterPolicy::bar_beats`); vão no tick para o gráfico usar a mesma base (U9-8).
    /// Fora da contagem; na poli a fração é 0 e o valor não conta (E10-3).
    trainer_beats: u8,
    /// Forma da poli do compasso de contagem corrente, congelada no início dele (só a
    /// contagem da poli a usa: os tempos dela e a forma dos ticks saem desta, não da
    /// configuração ao vivo; E8-3).
    count_in_poly: PolyShape,
}

impl Scheduler {
    pub fn new(sample_rate: u32) -> Self {
        let cfg = EngineConfig::default();
        Self {
            sample_rate: f64::from(sample_rate.max(1)),
            cfg,
            policy: ParameterPolicy::new(&cfg),
            playing: false,
            generation: 0,
            transport: Transport::fresh(0),
            tempo: TempoStrategy::new(None),
            rules: TickRules::new(cfg.gap, 0.0, 1),
            timeline: Timeline::default(),
            segment_serial: 0,
            plan: SegmentPlan::default(),
            bpm: cfg.bpm,
            bars_to_next: 0,
            trainer_beats: cfg.meter.beats(),
            count_in_poly: cfg.poly_shape(),
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Inicia (ou reinicia, se já tocava) a reprodução a partir do quadro `now`.
    pub fn start(
        &mut self,
        generation: u32,
        config: EngineConfig,
        seed: u64,
        resume: Option<EngineSnapshot>,
        now: u64,
        out: &mut impl ScheduleOutput,
    ) {
        if self.playing {
            // Stop implícito: fade do que soava e `Stopped` da geração antiga.
            out.control(ControlEvent::Stopped {
                generation: self.generation,
            });
            out.stopped_at(0);
        }
        let cfg = config.sanitized();
        self.cfg = cfg;
        self.policy.reset(&cfg);
        self.generation = generation;
        self.playing = true;
        self.tempo = TempoStrategy::new(cfg.trainer);
        self.rules = TickRules::new(cfg.gap, cfg.random_mute, seed);
        self.transport = match resume {
            Some(snapshot) => {
                let mut transport = Transport::resumed(&snapshot);
                // Programa trocado (ou treinador ligado) antes da queda: recomeça no 0.
                if !snapshot.same_trainer(cfg.trainer.as_ref()) {
                    transport.restart_trainer();
                }
                transport
            }
            None => Transport::fresh(cfg.count_in_bars),
        };
        self.count_in_poly = cfg.poly_shape();
        self.segment_serial = 0;
        out.control(ControlEvent::Started { generation });
        if !self.transport.in_count_in() && !self.on_new_bar(out) {
            out.stopped_at(0);
            return;
        }
        self.bpm = self.decide_tempo();
        self.plan_segment();
        self.timeline = Timeline::starting_at(now, self.segment_frames(self.bpm));
    }

    pub fn stop(&mut self, out: &mut impl ScheduleOutput) {
        if self.playing {
            self.playing = false;
            out.control(ControlEvent::Stopped {
                generation: self.generation,
            });
            out.stopped_at(0);
        }
    }

    /// Aplica uma nova configuração respeitando as classes de parâmetro (§4.5 do plano).
    pub fn update(&mut self, config: EngineConfig, now: u64) {
        let new = config.sanitized();
        if !self.playing {
            self.cfg = new;
            return;
        }
        let effects = self.policy.update(&mut self.cfg, &new);
        if effects.trainer_replaced {
            self.tempo = TempoStrategy::new(self.cfg.trainer);
        }
        if let Some(bpm) = effects.retime_bpm {
            self.bpm = bpm;
            self.timeline.retime(now, self.segment_frames(bpm));
        }
    }

    /// Emite os ticks que caem em `[start, start + frames)`.
    pub fn run(&mut self, start: u64, frames: u32, out: &mut impl ScheduleOutput) {
        if !self.playing || frames == 0 {
            return;
        }
        let end = start + u64::from(frames);
        let offset_of = |frame: u64| u32::try_from(frame.saturating_sub(start)).unwrap_or(u32::MAX);
        let mut segments = 0;
        while self.playing {
            while let Some(tick) = self.plan.peek().copied() {
                let frame = to_frame(self.timeline.position(tick.frac)).max(start);
                if frame >= end {
                    return;
                }
                let first = self.plan.cursor() == 0;
                self.plan.advance_cursor();
                out.emit(self.emission(&tick, frame, offset_of(frame), first));
            }
            let boundary = to_frame(self.timeline.segment_end()).max(start);
            if boundary >= end {
                return;
            }
            if !self.advance(out) {
                out.stopped_at(offset_of(boundary));
                return;
            }
            segments += 1;
            if segments > MAX_SEGMENTS_PER_RUN {
                self.playing = false;
                out.control(ControlEvent::Stopped {
                    generation: self.generation,
                });
                out.stopped_at(offset_of(boundary));
                return;
            }
        }
    }

    // ---- durações ------------------------------------------------------------------

    fn beat_frames(&self, bpm: f64) -> f64 {
        self.sample_rate * 60.0 / bpm.clamp(Bpm::MIN, Bpm::MAX)
    }

    /// Duração do segmento planejado (a forma vem congelada no plano).
    fn segment_frames(&self, bpm: f64) -> f64 {
        self.beat_frames(bpm) * f64::from(self.plan.beats_per_segment())
    }

    /// Tempos do compasso de contagem corrente. No Compasso os tempos efetivos seguem o
    /// numerador ao vivo também na contagem (§4.5), e um pulso trocado vale no compasso de
    /// contagem seguinte (`ParameterPolicy::apply_at_count_in_bar`); na poli, saem da forma
    /// congelada no início do compasso de contagem (`count_in_poly`: os pulsos novos valem
    /// no próximo), a mesma que os ticks dele trazem.
    fn count_in_bar_beats(&self) -> u8 {
        match self.cfg.mode {
            PlaybackMode::Meter => self.cfg.count_in_beats(),
            PlaybackMode::Poly => EngineConfig::poly_count_in_beats(self.count_in_poly),
        }
    }

    /// Segmentos do compasso corrente (1 na polirritmia: cada ciclo é um compasso).
    fn segments_in_bar(&self) -> u8 {
        if self.transport.in_count_in() {
            self.count_in_bar_beats()
        } else {
            match self.cfg.mode {
                PlaybackMode::Meter => self.cfg.beats(),
                PlaybackMode::Poly => 1,
            }
        }
    }

    // ---- avanço --------------------------------------------------------------------

    fn advance(&mut self, out: &mut impl ScheduleOutput) -> bool {
        match self.transport.step(self.segments_in_bar()) {
            Step::BarStarted if !self.on_new_bar(out) => return false,
            Step::CountInStarted => {
                self.policy.apply_at_count_in_bar(&mut self.cfg);
                self.count_in_poly = self.cfg.poly_shape();
            }
            Step::BarStarted | Step::Continue => {}
        }
        self.bpm = self.decide_tempo();
        self.plan_segment();
        self.timeline.advance(self.segment_frames(self.bpm));
        true
    }

    /// Início de compasso real: aplica pendências e trata o fim do treinador.
    /// Devolve `false` se a reprodução parou.
    fn on_new_bar(&mut self, out: &mut impl ScheduleOutput) -> bool {
        if let Some(effects) = self.policy.apply_at_bar(&mut self.cfg) {
            self.rules.reconfigure(self.cfg.gap, self.cfg.random_mute);
            if effects.restart_trainer {
                self.transport.restart_trainer();
            }
            self.tempo = TempoStrategy::new(self.cfg.trainer);
        }
        let Some(plan) = self.tempo.plan().copied() else {
            return true;
        };
        let decision = plan.decide(TrainerPos {
            bar: self.transport.trainer_bar(),
            bar_fraction: 0.0,
        });
        if decision.finished {
            match plan.finish_action() {
                FinishAction::Hold => {}
                FinishAction::Stop => {
                    self.playing = false;
                    out.control(ControlEvent::Finished {
                        generation: self.generation,
                    });
                    return false;
                }
                FinishAction::Restart => self.transport.restart_trainer(),
            }
        }
        true
    }

    /// BPM do segmento que começa. A contagem toca no BPM do preset, ou com o treinador no
    /// início do programa (o mesmo BPM do compasso 0, já arredondado pelo `TrainerPlan`),
    /// sem avaliar a rampa: os `trainer_beats` dos ticks dela não dão posição. Fora dela, a
    /// posição é `TrainerPos::at` (na poli, fração 0: o ciclo inteiro num BPM; E10-3).
    fn decide_tempo(&mut self) -> f64 {
        self.trainer_beats = self.policy.bar_beats();
        if self.transport.in_count_in() {
            self.bars_to_next = 0;
            return self.tempo.plan().map_or(self.cfg.bpm, TrainerPlan::start);
        }
        let decision = self.tempo.tempo_at(
            TrainerPos::at(
                self.cfg.mode,
                self.transport.trainer_bar(),
                self.transport.beat(),
                self.trainer_beats,
            ),
            self.cfg.bpm,
        );
        self.bars_to_next = decision.bars_to_next;
        if decision.bpm.is_finite() {
            decision.bpm.clamp(Bpm::MIN, Bpm::MAX)
        } else {
            self.cfg.bpm
        }
    }

    fn plan_segment(&mut self) {
        let in_count_in = self.transport.in_count_in();
        let planner = Planner::for_segment(self.cfg.mode, in_count_in);
        planner.plan(
            &self.cfg,
            &SegmentContext {
                beat: self.transport.beat(),
                count_in_poly: self.count_in_poly,
            },
            &mut self.plan,
        );
        if !in_count_in {
            let ctx = TickContext {
                mode: self.cfg.mode,
                bar: self.transport.bar(),
                segment: self.segment_serial,
            };
            self.rules.apply_all(&ctx, self.plan.ticks_mut());
        }
        self.segment_serial = self.segment_serial.wrapping_add(1);
    }

    // ---- emissão -------------------------------------------------------------------

    fn emission(
        &self,
        tick: &PlannedTick,
        frame: u64,
        offset: u32,
        first_of_segment: bool,
    ) -> Emission {
        let bar_start = !tick.count_in && first_of_segment && self.transport.beat() == 0;
        let snapshot = bar_start.then_some(EngineSnapshot {
            generation: self.generation,
            bar: self.transport.bar(),
            trainer_bar: self.transport.trainer_bar(),
            trainer: self.cfg.trainer,
        });
        let bar = if tick.count_in {
            u32::from(self.transport.count_in_bar())
        } else {
            self.transport.bar()
        };
        #[allow(clippy::cast_possible_truncation)]
        let event = TickEvent {
            generation: self.generation,
            frame,
            kind: tick.kind,
            layer: tick.layer,
            index: tick.index,
            sub: tick.sub,
            level: tick.level,
            muted: tick.muted,
            count_in: tick.count_in,
            bpm: self.bpm as f32,
            meter: self.plan.meter(),
            poly: self.plan.poly(),
            beats_in_bar: self.plan.beats_in_bar(),
            bar,
            trainer_bar: self.transport.trainer_bar(),
            trainer_beats: self.trainer_beats,
            bars_to_next: self.bars_to_next,
            snapshot,
        };
        Emission {
            offset,
            event,
            voice: VoiceMapper::new(&self.cfg, self.beat_frames(self.bpm)).voice_for(tick),
        }
    }
}

#[cfg(test)]
mod tests;
