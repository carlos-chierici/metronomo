//! Planejadores de segmento: geram os ticks de um tempo, ciclo ou tempo de contagem.

use domain::{AccentLevel, Meter, PlaybackMode, PolyShape};

use crate::command::{EngineConfig, MAX_BEATS};
use crate::event::{Layer, TickKind};

/// Máximo de ticks num segmento: poli 16 + 16 (o Compasso usa até 7).
pub const MAX_TICKS: usize = 32;

/// Um tick planejado dentro do segmento (posição relativa `frac` em 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlannedTick {
    pub frac: f64,
    pub kind: TickKind,
    pub layer: Layer,
    pub index: u8,
    pub sub: u8,
    pub level: AccentLevel,
    pub muted: bool,
    pub count_in: bool,
}

impl PlannedTick {
    const EMPTY: Self = Self {
        frac: 0.0,
        kind: TickKind::Beat,
        layer: Layer::Main,
        index: 0,
        sub: 0,
        level: AccentLevel::Normal,
        muted: false,
        count_in: false,
    };
}

/// Ticks de um segmento, com cursor do próximo a emitir.
///
/// Também congela a forma do segmento (a fórmula com que os ticks soam, a forma da poli, os
/// tempos mostrados e a duração em tempos): mudanças “por segmento” e “por ciclo” e o
/// numerador ao vivo só valem no próximo plano (§4.5), e os ticks de um segmento nunca
/// misturam duas fórmulas nem duas formas de poli.
#[derive(Clone, Debug)]
pub struct SegmentPlan {
    ticks: [PlannedTick; MAX_TICKS],
    len: usize,
    cursor: usize,
    meter: Meter,
    poly: PolyShape,
    beats_in_bar: u8,
    beats_per_segment: u8,
}

impl Default for SegmentPlan {
    fn default() -> Self {
        Self {
            ticks: [PlannedTick::EMPTY; MAX_TICKS],
            len: 0,
            cursor: 0,
            meter: Meter::default(),
            poly: PolyShape::default(),
            beats_in_bar: 1,
            beats_per_segment: 1,
        }
    }
}

impl SegmentPlan {
    /// Esvazia o plano para um tempo do Compasso (ou da contagem do Compasso): os tempos
    /// mostrados são os tempos efetivos da própria fórmula.
    pub fn begin_beat(&mut self, cfg: &EngineConfig) {
        self.begin(cfg, cfg.poly_shape(), cfg.meter.beats(), 1);
    }

    /// Esvazia o plano para um ciclo da poli: mostra os pulsos da referência e dura o
    /// ciclo, pela forma congelada.
    pub fn begin_cycle(&mut self, cfg: &EngineConfig) {
        let shape = cfg.poly_shape();
        self.begin(cfg, shape, shape.reference_pulses(), shape.cycle_beats());
    }

    /// Esvazia o plano para um tempo da contagem da poli com a forma `poly`, congelada pelo
    /// agendador no início do compasso de contagem (`SegmentContext::count_in_poly`): os
    /// tempos mostrados são os da contagem dessa forma (`EngineConfig::poly_count_in_beats`:
    /// os pulsos da referência, ou 4 com o ciclo de um tempo), e o tick traz essa forma.
    pub fn begin_poly_count_in(&mut self, cfg: &EngineConfig, poly: PolyShape) {
        self.begin(cfg, poly, EngineConfig::poly_count_in_beats(poly), 1);
    }

    /// Esvazia o plano para um segmento novo, congelando a fórmula de `cfg`, a forma da poli
    /// `poly`, os tempos mostrados e a duração. Só a poli (o ciclo e a sua contagem) mostra
    /// outros tempos que os da fórmula.
    fn begin(
        &mut self,
        cfg: &EngineConfig,
        poly: PolyShape,
        beats_in_bar: u8,
        beats_per_segment: u8,
    ) {
        self.len = 0;
        self.cursor = 0;
        self.meter = cfg.meter;
        self.poly = poly;
        self.beats_in_bar = beats_in_bar.max(1);
        self.beats_per_segment = beats_per_segment.max(1);
    }

    /// Fórmula com que os ticks deste segmento soam (congelada no início dele).
    pub fn meter(&self) -> Meter {
        self.meter
    }

    /// Forma da poli congelada no início do segmento: a que soa no ciclo; na contagem da
    /// poli, a congelada no início do compasso de contagem (a que vai soar se não mudar de
    /// novo: uma troca no meio dele vale no compasso de contagem seguinte ou no 1º ciclo);
    /// no Compasso, só a do preset.
    pub fn poly(&self) -> PolyShape {
        self.poly
    }

    /// Tempos (ou pulsos da referência) mostrados no indicador durante este segmento. No
    /// Compasso, sempre `meter().beats()`; no ciclo da poli, `poly().reference_pulses()`; na
    /// contagem da poli, os da contagem de `poly()` (os pulsos da referência, ou 4 com
    /// `PolySpan::Beat`).
    pub fn beats_in_bar(&self) -> u8 {
        self.beats_in_bar
    }

    /// Duração do segmento em tempos do BPM (1, ou o ciclo da poli).
    pub fn beats_per_segment(&self) -> u8 {
        self.beats_per_segment
    }

    pub fn push(&mut self, tick: PlannedTick) {
        if self.len < MAX_TICKS {
            self.ticks[self.len] = tick;
            self.len += 1;
        }
    }

    /// Próximo tick ainda não emitido.
    pub fn peek(&self) -> Option<&PlannedTick> {
        (self.cursor < self.len).then(|| &self.ticks[self.cursor])
    }

    pub fn advance_cursor(&mut self) {
        self.cursor = (self.cursor + 1).min(self.len);
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Todos os ticks do segmento, mutáveis (para as regras de silêncio).
    pub fn ticks_mut(&mut self) -> &mut [PlannedTick] {
        &mut self.ticks[..self.len]
    }

    #[cfg(test)]
    pub fn ticks(&self) -> &[PlannedTick] {
        &self.ticks[..self.len]
    }

    /// Ordena por posição mantendo a ordem relativa (A antes de B em coincidências).
    fn sort(&mut self) {
        // Ordenação por inserção: sem alocação e estável; n ≤ MAX_TICKS.
        for i in 1..self.len {
            let mut j = i;
            while j > 0 && self.ticks[j - 1].frac > self.ticks[j].frac {
                self.ticks.swap(j - 1, j);
                j -= 1;
            }
        }
    }
}

/// Contexto do segmento a planejar.
#[derive(Clone, Copy, Debug)]
pub struct SegmentContext {
    /// Tempo do compasso (Compasso e contagem) ou 0 (ciclo da poli).
    pub beat: u8,
    /// Forma da poli do compasso de contagem corrente, congelada pelo agendador no início
    /// dele (só a contagem da poli a usa; os tempos mostrados saem dela).
    pub count_in_poly: PolyShape,
}

impl SegmentContext {
    /// Contexto de um segmento fora da contagem.
    #[cfg(test)]
    pub fn at_beat(beat: u8) -> Self {
        Self {
            beat,
            count_in_poly: PolyShape::default(),
        }
    }
}

/// Gera os ticks de um segmento.
pub trait SegmentPlanner {
    fn plan(&self, cfg: &EngineConfig, seg: &SegmentContext, out: &mut SegmentPlan);
}

/// Um tempo do modo Compasso: subdivisões, swing, máscara e nível.
#[derive(Clone, Copy, Debug, Default)]
pub struct MeterPlanner;

impl SegmentPlanner for MeterPlanner {
    fn plan(&self, cfg: &EngineConfig, seg: &SegmentContext, out: &mut SegmentPlan) {
        out.begin_beat(cfg);
        let beat = usize::from(seg.beat).min(MAX_BEATS - 1);
        let level = cfg.levels[beat];
        let n = cfg.sub_count.max(1);
        for k in 0..n {
            let frac = match (k, cfg.swing) {
                (1, Some(ratio)) if n == 2 => ratio,
                _ => f64::from(k) / f64::from(n),
            };
            out.push(PlannedTick {
                frac,
                kind: if k == 0 {
                    TickKind::Beat
                } else {
                    TickKind::Sub
                },
                layer: Layer::Main,
                index: seg.beat,
                sub: k,
                level,
                // Tempo Mudo cala também as subdivisões; a máscara cala posições.
                muted: !level.is_audible() || !cfg.mask.is_on(k),
                count_in: false,
            });
        }
    }
}

/// Um tempo da contagem inicial: só o tempo, Acento no 1, Normal nos demais.
#[derive(Clone, Copy, Debug, Default)]
pub struct CountInPlanner;

impl SegmentPlanner for CountInPlanner {
    fn plan(&self, cfg: &EngineConfig, seg: &SegmentContext, out: &mut SegmentPlan) {
        match cfg.mode {
            PlaybackMode::Meter => out.begin_beat(cfg),
            PlaybackMode::Poly => out.begin_poly_count_in(cfg, seg.count_in_poly),
        }
        out.push(PlannedTick {
            frac: 0.0,
            kind: TickKind::Beat,
            layer: Layer::Main,
            index: seg.beat,
            sub: 0,
            level: if seg.beat == 0 {
                AccentLevel::Accent
            } else {
                AccentLevel::Normal
            },
            muted: false,
            count_in: true,
        });
    }
}

/// Um ciclo da polirritmia: camada A em k/a e camada B em k/b.
#[derive(Clone, Copy, Debug, Default)]
pub struct PolyPlanner;

impl SegmentPlanner for PolyPlanner {
    fn plan(&self, cfg: &EngineConfig, _seg: &SegmentContext, out: &mut SegmentPlan) {
        out.begin_cycle(cfg);
        for (layer, pulses) in [(Layer::A, cfg.poly_a.pulses), (Layer::B, cfg.poly_b.pulses)] {
            let n = pulses.max(1);
            for k in 0..n {
                out.push(PlannedTick {
                    frac: f64::from(k) / f64::from(n),
                    kind: TickKind::Pulse,
                    layer,
                    index: k,
                    sub: 0,
                    level: if k == 0 {
                        AccentLevel::Accent
                    } else {
                        AccentLevel::Normal
                    },
                    muted: false,
                    count_in: false,
                });
            }
        }
        out.sort();
    }
}

/// Escolha do planejador (despacho estático).
#[derive(Clone, Copy, Debug)]
pub enum Planner {
    Meter(MeterPlanner),
    Poly(PolyPlanner),
    CountIn(CountInPlanner),
}

impl Planner {
    pub fn for_segment(mode: PlaybackMode, in_count_in: bool) -> Self {
        match (in_count_in, mode) {
            (true, _) => Self::CountIn(CountInPlanner),
            (false, PlaybackMode::Meter) => Self::Meter(MeterPlanner),
            (false, PlaybackMode::Poly) => Self::Poly(PolyPlanner),
        }
    }
}

impl SegmentPlanner for Planner {
    fn plan(&self, cfg: &EngineConfig, seg: &SegmentContext, out: &mut SegmentPlan) {
        match self {
            Self::Meter(p) => p.plan(cfg, seg, out),
            Self::Poly(p) => p.plan(cfg, seg, out),
            Self::CountIn(p) => p.plan(cfg, seg, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{PolyReference, Preset, Subdivision};

    #[test]
    fn meter_swing_and_mask() {
        let mut p = Preset::default();
        p.set_subdivision(Subdivision::Swing);
        p.toggle_position(0);
        let cfg = EngineConfig::from_preset(&p, 0);
        let mut plan = SegmentPlan::default();
        MeterPlanner.plan(&cfg, &SegmentContext::at_beat(1), &mut plan);
        let t = plan.ticks();
        assert_eq!(t.len(), 2);
        assert!((t[1].frac - 0.62).abs() < 1e-9);
        assert!(t[0].muted && !t[1].muted);
    }

    #[test]
    fn poly_is_sorted_with_a_first() {
        let mut p = Preset::default();
        p.poly.reference = PolyReference::B;
        let cfg = EngineConfig::from_preset(&p, 0);
        let mut plan = SegmentPlan::default();
        PolyPlanner.plan(&cfg, &SegmentContext::at_beat(0), &mut plan);
        let fr: Vec<(Layer, u8)> = plan.ticks().iter().map(|t| (t.layer, t.index)).collect();
        assert_eq!(
            fr,
            vec![
                (Layer::A, 0),
                (Layer::B, 0),
                (Layer::A, 1),
                (Layer::B, 1),
                (Layer::A, 2)
            ]
        );
        assert_eq!((plan.beats_in_bar(), plan.beats_per_segment()), (2, 2));
    }

    #[test]
    fn every_subdivision_count_plans_evenly() {
        for sub in Subdivision::ALL {
            let mut p = Preset::default();
            p.set_subdivision(sub);
            let cfg = EngineConfig::from_preset(&p, 0);
            let mut plan = SegmentPlan::default();
            MeterPlanner.plan(&cfg, &SegmentContext::at_beat(0), &mut plan);
            assert_eq!(plan.ticks().len(), usize::from(sub.count()), "{sub:?}");
            if sub != Subdivision::Swing {
                for (k, t) in plan.ticks().iter().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let expected = k as f64 / f64::from(sub.count());
                    assert!((t.frac - expected).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn count_in_shape_follows_mode() {
        let mut p = Preset::default();
        p.mode = domain::PlaybackMode::Poly;
        p.poly.span = domain::PolySpan::Beat;
        let cfg = EngineConfig::from_preset(&p, 1);
        let mut plan = SegmentPlan::default();
        let seg = SegmentContext {
            beat: 0,
            count_in_poly: cfg.poly_shape(),
        };
        CountInPlanner.plan(&cfg, &seg, &mut plan);
        assert_eq!(plan.beats_in_bar(), 4);
        assert_eq!(plan.poly(), cfg.poly_shape());
        assert_eq!(plan.ticks()[0].level, AccentLevel::Accent);
    }
}
