//! RNF-02: `Engine::apply` e `Engine::process` não alocam memória.
//!
//! Alocador contador por thread, ativo só em volta das chamadas medidas. Um único teste
//! neste arquivo (binário próprio), com um sink de array fixo definido aqui.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use domain::training::{EveryBars, GapBars, RandomMute, StepBpm};
use domain::{
    Bpm, FinishAction, GapKind, PlaybackMode, Preset, Pulse, RampMode, SoundKind, Subdivision,
    TimeSignature,
};
use metronomo_engine::{
    ControlEvent, Engine, EngineCommand, EngineConfig, EngineSnapshot, EventSink, SoundBank,
    TickEvent,
};

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAlloc;

// SAFETY: delega ao alocador do sistema; só incrementa um contador por thread.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
        }
        // SAFETY: mesmo contrato de `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
        }
        // SAFETY: `ptr` veio de `System.alloc` com o mesmo `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
        }
        // SAFETY: mesmo contrato de `GlobalAlloc::realloc`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

/// Sink sem heap: guarda só contadores e o último snapshot visto.
#[derive(Default)]
struct FixedSink {
    ticks: usize,
    controls: usize,
    finished: usize,
    snapshot: Option<EngineSnapshot>,
}

impl EventSink for FixedSink {
    fn tick(&mut self, event: TickEvent) {
        self.ticks += 1;
        if event.snapshot.is_some() {
            self.snapshot = event.snapshot;
        }
    }

    fn control(&mut self, event: ControlEvent) {
        self.controls += 1;
        if matches!(event, ControlEvent::Finished { .. }) {
            self.finished += 1;
        }
    }
}

fn measured<R>(f: impl FnOnce() -> R) -> (R, usize) {
    ALLOCS.with(|c| c.set(0));
    COUNTING.with(|c| c.set(true));
    let r = f();
    COUNTING.with(|c| c.set(false));
    (r, ALLOCS.with(Cell::get))
}

/// Pares (configuração, variante) de cada cenário.
fn configs() -> Vec<(EngineConfig, EngineConfig)> {
    let mut meter = Preset::default();
    meter.bpm = Bpm::new(240.0);
    meter.choose_signature(TimeSignature::new(7, 8));
    meter.set_subdivision(Subdivision::Sixteenth);
    meter.gap.enabled = true;
    meter.gap.play = GapBars::new(1);
    meter.gap.mute = GapBars::new(1);
    meter.gap.kind = GapKind::SubsMuted;
    meter.random_mute = RandomMute::new(30);
    meter.trainer.enabled = true;
    meter.trainer.ramp = RampMode::Ramp;
    meter.sound = SoundKind::Voice;

    let mut poly = Preset::default();
    poly.mode = PlaybackMode::Poly;
    poly.poly.a.pulses = domain::poly::Pulses::new(16);
    poly.poly.b.pulses = domain::poly::Pulses::new(15);
    poly.bpm = Bpm::new(400.0);

    let mut swing = Preset::default();
    swing.set_subdivision(Subdivision::Swing);
    swing.trainer.enabled = true;
    swing.trainer.ramp = RampMode::UpDown;
    swing.trainer.on_finish = FinishAction::Restart;

    // Degraus curtos que terminam com Parar (caminho `Finished` + fade no meio do buffer).
    let mut steps = Preset::default();
    steps.bpm = Bpm::new(300.0);
    steps.count_in = false;
    steps.trainer.enabled = true;
    steps.trainer.ramp = RampMode::Steps;
    steps.trainer.target = Bpm::new(320.0);
    steps.trainer.step = StepBpm::new(10);
    steps.trainer.every_bars = EveryBars::new(1);
    steps.trainer.on_finish = FinishAction::Stop;
    steps.gap.enabled = true;
    steps.gap.kind = GapKind::AllMuted;

    // Compasso sem treinador: o `Update` de BPM reajusta a fase (retime).
    let mut plain = Preset::default();
    plain.choose_signature(TimeSignature::new(5, 4));
    plain.set_subdivision(Subdivision::Septuplet);
    plain.gap.enabled = true;
    plain.gap.kind = GapKind::OnlyFirst;

    // 6/8 pontuado com 6 semicolcheias por tempo; a variante (7/4, pela regra de escolha
    // do domain) sai do pontuado com o mesmo número de BPM (outra figura) e 1 por tempo, e
    // essa forma espera o próximo compasso (ou o próximo compasso de contagem).
    let mut dotted = Preset::default();
    dotted.choose_signature(TimeSignature::new(6, 8));
    dotted.set_subdivision(Subdivision::Sextuplet);
    dotted.bpm = Bpm::new(60.0);

    // Poli densa (16:16 num tempo a 400 BPM, Cowbell longo): passa de 32 vozes e rouba.
    let mut dense = Preset::default();
    dense.mode = PlaybackMode::Poly;
    dense.bpm = Bpm::new(400.0);
    dense.poly.span = domain::PolySpan::Beat;
    dense.poly.a.pulses = domain::poly::Pulses::new(16);
    dense.poly.b.pulses = domain::poly::Pulses::new(16);
    dense.poly.a.sound = SoundKind::Cowbell;
    dense.poly.b.sound = SoundKind::Cowbell;

    // Poli com gap e silêncio aleatório (as regras também por pulso).
    let mut poly_rules = Preset::default();
    poly_rules.mode = PlaybackMode::Poly;
    poly_rules.gap.enabled = true;
    poly_rules.gap.kind = GapKind::OnlyFirst;
    poly_rules.random_mute = RandomMute::new(50);

    // Poli 3:2 com o treinador (rampa curta, Recomeçar) e contagem: o andamento muda por
    // ciclo (E10-2), e a variante (outro alvo) reinicia o programa na virada.
    let mut poly_trainer = Preset::default();
    poly_trainer.mode = PlaybackMode::Poly;
    poly_trainer.bpm = Bpm::new(300.0);
    poly_trainer.trainer.enabled = true;
    poly_trainer.trainer.ramp = RampMode::Ramp;
    poly_trainer.trainer.target = Bpm::new(320.0);
    poly_trainer.trainer.step = StepBpm::new(10);
    poly_trainer.trainer.every_bars = EveryBars::new(1);
    poly_trainer.trainer.on_finish = FinishAction::Restart;

    // 6/8 ♩. = 200 com 2 compassos de contagem; buffers de 441 quadros a 48 kHz (≈ 9,19 ms
    // cada). A variante volta à figura (♪ = 600, limitado a 400) e chega no 1º compasso de
    // contagem (i = 50; 2 tempos de ♩. = 200, 0,6 s): a forma vale no 2º (i ≈ 65), que
    // toca 6 ♪ = 400 (0,9 s, até i ≈ 163); o `Update` de i = 100 a desfaz ainda nele
    // (E6-1) e o de i = 600 a refaz tocando (E6-8).
    let mut dotted_count_in = Preset::default();
    dotted_count_in.choose_signature(TimeSignature::new(6, 8));
    dotted_count_in.bpm = Bpm::new(200.0);
    let mut back_to_figure = dotted_count_in.clone();
    back_to_figure.set_pulse(Pulse::Figure);

    // 7/8 ♪ = 200 → 9/8 na mesma figura: entra no pontuado com o BPM convertido (♩. ≈
    // 66,67), a conversão na mesma figura do domain.
    let mut seven = Preset::default();
    seven.count_in = false;
    seven.bpm = Bpm::new(200.0);
    seven.choose_signature(TimeSignature::new(7, 8));
    let mut nine = seven.clone();
    nine.choose_signature(TimeSignature::new(9, 8));

    let mut scenarios: Vec<(Preset, u8, Preset)> = [
        (meter, 2),
        (poly, 1),
        (swing, 0),
        (steps, 0),
        (plain, 1),
        (dotted, 1),
        (dense, 0),
        (poly_rules, 1),
        (poly_trainer, 1),
    ]
    .into_iter()
    .map(|(preset, count_in)| {
        let v = variant(&preset);
        (preset, count_in, v)
    })
    .collect();
    scenarios.push((dotted_count_in, 2, back_to_figure));
    scenarios.push((seven, 0, nine));
    scenarios
        .into_iter()
        .map(|(preset, count_in, variant)| {
            (
                EngineConfig::from_preset(&preset, count_in),
                EngineConfig::from_preset(&variant, count_in),
            )
        })
        .collect()
}

/// O mesmo preset com fórmula (numerador e denominador), gap e alvo do treinador trocados:
/// o `Update` dele passa pelas pendências do compasso e reinicia o programa.
fn variant(p: &Preset) -> Preset {
    let mut v = p.clone();
    let ts = p.measure().signature();
    let den = if ts.den() == 8 { 4 } else { 8 };
    v.choose_signature(TimeSignature::new(
        ts.num() % TimeSignature::MAX_BEATS + 1,
        den,
    ));
    v.gap.enabled = !p.gap.enabled;
    v.gap.play = GapBars::new(p.gap.play.get() + 1);
    v.trainer.target = Bpm::new(p.trainer.target.value() + 10.0);
    v
}

#[test]
fn engine_does_not_allocate() {
    let words = vec![vec![0.3f32; 2000]; 16];
    let bank = Arc::new(SoundBank::build(48_000, Some((&words, 22_050))));
    let mut engine = Engine::new(bank);
    let mut sink = FixedSink::default();
    let mut buffer = vec![0.0f32; 2 * 441];
    let configs = configs();

    let ((), allocs) = measured(|| {
        for (g, (config, variant)) in configs.iter().enumerate() {
            let generation = u32::try_from(g).unwrap() + 1;
            let finished_before = sink.finished;
            engine.apply(
                EngineCommand::Start {
                    generation,
                    config: *config,
                    seed: 5,
                    resume: None,
                },
                &mut sink,
            );
            for i in 0..1200 {
                // Fórmula, gap e alvo trocados no meio do compasso: durante a contagem (50)
                // e depois dela (600), com as pendências aplicadas na virada.
                if i == 50 || i == 600 {
                    engine.apply(EngineCommand::Update(*variant), &mut sink);
                }
                if i == 100 {
                    let mut changed = *config;
                    changed.bpm = 77.0;
                    changed.mix.master = 0.3;
                    engine.apply(EngineCommand::Update(changed), &mut sink);
                }
                if i == 200 {
                    engine.apply(
                        EngineCommand::Preview {
                            sound: SoundKind::Cowbell,
                            pitch: domain::Pitch::Low,
                            gain: 1.0,
                        },
                        &mut sink,
                    );
                    engine.apply(EngineCommand::Notify, &mut sink);
                }
                engine.process(&mut buffer, 2, &mut sink);
            }
            let snapshot = sink.snapshot.filter(|s| s.generation == generation);
            assert!(
                snapshot.is_some() || sink.finished > finished_before,
                "config {g}: sem snapshot"
            );
            // Retomada com o programa do treinador da variante: ele recomeça no 0.
            engine.apply(
                EngineCommand::Start {
                    generation: generation + 10,
                    config: *variant,
                    seed: 6,
                    resume: snapshot,
                },
                &mut sink,
            );
            for _ in 0..50 {
                engine.process(&mut buffer, 2, &mut sink);
            }
            engine.apply(EngineCommand::Stop, &mut sink);
            engine.process(&mut buffer, 2, &mut sink);
        }
    });

    assert_eq!(allocs, 0, "o motor alocou {allocs} vezes");
    assert!(sink.ticks > 150, "{} ticks", sink.ticks);
    assert!(sink.controls >= 10);
    assert!(sink.finished >= 1, "o programa com Parar não terminou");
}
