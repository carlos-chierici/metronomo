use super::*;
use crate::command::EngineConfig;
use crate::event::{Layer, TickKind};
use domain::XorShift64;
use domain::{
    Bpm, FinishAction, GapKind, PolyReference, PolySpan, Preset, RampMode, Subdivision,
    TimeSignature,
    training::{EveryBars, GapBars, RandomMute, StepBpm},
};

#[derive(Default)]
struct Collect {
    em: Vec<Emission>,
    ctl: Vec<ControlEvent>,
    stopped: Vec<u32>,
}

impl ScheduleOutput for Collect {
    fn emit(&mut self, emission: Emission) {
        self.em.push(emission);
    }
    fn control(&mut self, event: ControlEvent) {
        self.ctl.push(event);
    }
    fn stopped_at(&mut self, offset: u32) {
        self.stopped.push(offset);
    }
}

impl Collect {
    fn beats(&self) -> Vec<&TickEvent> {
        self.em
            .iter()
            .map(|e| &e.event)
            .filter(|e| e.kind == TickKind::Beat)
            .collect()
    }
}

fn preset(f: impl FnOnce(&mut Preset)) -> Preset {
    let mut p = Preset::default();
    p.count_in = false;
    p.set_subdivision(Subdivision::Quarter);
    f(&mut p);
    p
}

fn cfg(f: impl FnOnce(&mut Preset)) -> EngineConfig {
    EngineConfig::from_preset(&preset(f), 0)
}

/// Compasso com o pulso na figura e o mesmo número de BPM (a escolha do domain entraria
/// no pontuado num composto).
fn on_figure(p: &mut Preset, num: u8, den: u8) {
    let bpm = p.bpm;
    p.choose_signature(TimeSignature::new(num, den));
    p.set_pulse(domain::Pulse::Figure);
    p.bpm = bpm;
}

fn started(sr: u32, config: EngineConfig) -> (Scheduler, Collect) {
    let mut s = Scheduler::new(sr);
    let mut out = Collect::default();
    s.start(1, config, 7, None, 0, &mut out);
    (s, out)
}

fn run(s: &mut Scheduler, out: &mut Collect, from: u64, to: u64, window: u32) {
    let mut at = from;
    while at < to {
        let n = u32::try_from((to - at).min(u64::from(window))).unwrap();
        s.run(at, n, out);
        at += u64::from(n);
    }
}

/// Saída leve que só guarda os quadros dos tempos.
struct BeatFrames(Vec<u64>);

impl ScheduleOutput for BeatFrames {
    fn emit(&mut self, e: Emission) {
        if e.event.kind == TickKind::Beat {
            self.0.push(e.event.frame);
        }
    }
    fn control(&mut self, _: ControlEvent) {}
    fn stopped_at(&mut self, _: u32) {}
}

#[test]
fn exact_positions_match_integer_reference() {
    for sr in [44_100u32, 48_000] {
        for bpm in 20u32..=400 {
            let config = cfg(|p| p.bpm = Bpm::new(f64::from(bpm)));
            let mut s = Scheduler::new(sr);
            let mut out = BeatFrames(Vec::with_capacity(10_000));
            s.start(1, config, 1, None, 0, &mut out);
            let mut at = 0u64;
            while out.0.len() < 10_000 {
                s.run(at, 1 << 22, &mut out);
                at += 1 << 22;
            }
            for (i, frame) in out.0.iter().take(10_000).enumerate() {
                let num = 2 * i as u128 * u128::from(sr) * 60;
                let den = 2 * u128::from(bpm);
                let reference = (num + u128::from(bpm)) / den;
                let tie = num % den == u128::from(bpm);
                let diff = (*frame as i128 - reference as i128).abs();
                assert!(
                    diff == 0 || (tie && diff <= 1),
                    "sr {sr} bpm {bpm} beat {i}: {frame} vs {reference}"
                );
            }
        }
    }
}

#[test]
fn no_drift_in_ten_hours() {
    let config = cfg(|p| p.bpm = Bpm::new(120.0));
    let mut s = Scheduler::new(48_000);
    let mut out = BeatFrames(Vec::new());
    s.start(1, config, 1, None, 0, &mut out);
    let total = 48_000u64 * 3600 * 10;
    let mut at = 0;
    while at < total {
        s.run(at, 1 << 24, &mut out);
        at += 1 << 24;
    }
    let beats = 72_000usize;
    assert_eq!(out.0[beats], beats as u64 * 24_000);
}

fn signature(out: &Collect) -> Vec<(u64, TickKind, Layer, u8, u8)> {
    out.em
        .iter()
        .map(|e| {
            (
                e.event.frame,
                e.event.kind,
                e.event.layer,
                e.event.index,
                e.event.sub,
            )
        })
        .collect()
}

#[test]
fn random_buffers_match_single_window_with_tempo_changes() {
    let base = |b: f64| {
        cfg(|p| {
            p.bpm = Bpm::new(b);
            p.set_subdivision(Subdivision::Triplet);
            p.choose_signature(TimeSignature::new(5, 4));
        })
    };
    let changes: [(u64, f64); 4] = [
        (30_011, 97.0),
        (91_337, 181.0),
        (150_000, 61.0),
        (260_123, 133.0),
    ];
    let total = 400_000u64;
    let drive = |random: bool| {
        let (mut s, mut out) = started(48_000, base(120.0));
        let mut rng = XorShift64::new(99);
        let mut at = 0u64;
        let mut next_change = 0;
        while at < total {
            let limit = changes.get(next_change).map_or(total, |c| c.0);
            let max = (limit - at).min(if random {
                1 + rng.next_u64() % 2048
            } else {
                u64::MAX
            });
            let n = u32::try_from(max.min(u64::from(u32::MAX))).unwrap();
            s.run(at, n, &mut out);
            at += u64::from(n);
            if next_change < changes.len() && at == changes[next_change].0 {
                s.update(base(changes[next_change].1), at);
                next_change += 1;
            }
        }
        out
    };
    let reference = drive(false);
    let chunked = drive(true);
    assert_eq!(signature(&reference), signature(&chunked));
    let sig = signature(&chunked);
    assert!(
        sig.windows(2).all(|w| w[0].0 <= w[1].0),
        "quadros não decrescentes"
    );
    // Cada tempo tem exatamente 3 ticks (sem perdas nem duplicatas).
    let beats = sig.iter().filter(|t| t.1 == TickKind::Beat).count();
    assert_eq!(sig.len(), beats * 3 - (3 - sig.len() % 3) % 3);
}

#[test]
fn tempo_change_preserves_phase() {
    let (mut s, mut out) = started(48_000, cfg(|p| p.bpm = Bpm::new(120.0)));
    run(&mut s, &mut out, 0, 12_000, 4096);
    s.update(cfg(|p| p.bpm = Bpm::new(60.0)), 12_000);
    run(&mut s, &mut out, 12_000, 200_000, 4096);
    let frames: Vec<u64> = out.beats().iter().map(|e| e.frame).collect();
    assert_eq!(&frames[..3], &[0, 36_000, 84_000]);
}

#[test]
fn swing_and_mask_and_mute_level() {
    let config = cfg(|p| {
        p.set_subdivision(Subdivision::Swing);
        p.set_accent(1, domain::AccentLevel::Mute);
        p.toggle_position(0);
    });
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 48_000, 1024);
    let e: Vec<&Emission> = out.em.iter().collect();
    assert_eq!(e[1].event.frame, 14_880);
    // Posição 1 (o tempo) desligada pela máscara; a subdivisão soa.
    assert!(e[0].event.muted && e[0].voice.is_none());
    assert!(!e[1].event.muted && e[1].voice.is_some());
    // Tempo 2 Mudo cala o tempo e a subdivisão, mas gera eventos.
    assert!(e[2].event.muted && e[3].event.muted);
}

#[test]
fn numerator_changes_mid_bar() {
    let four = cfg(|p| p.choose_signature(TimeSignature::new(4, 4)));
    let with_num = |n| cfg(|p| p.choose_signature(TimeSignature::new(n, 4)));
    // Diminuir para 3 durante o 3º tempo: o compasso fecha ao fim dele.
    let (mut s, mut out) = started(48_000, four);
    run(&mut s, &mut out, 0, 50_000, 1000);
    s.update(with_num(3), 50_000);
    run(&mut s, &mut out, 50_000, 200_000, 1000);
    let seq: Vec<(u32, u8)> = out
        .beats()
        .iter()
        .map(|e| (e.bar, e.index))
        .take(6)
        .collect();
    assert_eq!(seq, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]);
    // Diminuir para 2 durante o 3º tempo: idem.
    let (mut s, mut out) = started(48_000, four);
    run(&mut s, &mut out, 0, 50_000, 1000);
    s.update(with_num(2), 50_000);
    run(&mut s, &mut out, 50_000, 150_000, 1000);
    let seq: Vec<(u32, u8)> = out
        .beats()
        .iter()
        .map(|e| (e.bar, e.index))
        .take(5)
        .collect();
    assert_eq!(seq, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]);
    // Aumentar para 6: estende o compasso.
    let (mut s, mut out) = started(48_000, four);
    run(&mut s, &mut out, 0, 50_000, 1000);
    s.update(with_num(6), 50_000);
    run(&mut s, &mut out, 50_000, 200_000, 1000);
    let idx: Vec<u8> = out.beats().iter().map(|e| e.index).take(7).collect();
    assert_eq!(idx, vec![0, 1, 2, 3, 4, 5, 0]);
}

#[test]
fn level_change_applies_on_next_segment() {
    let (mut s, mut out) = started(48_000, cfg(|_| {}));
    run(&mut s, &mut out, 0, 1000, 1000);
    s.update(cfg(|p| p.set_accent(1, domain::AccentLevel::Soft)), 1000);
    run(&mut s, &mut out, 1000, 30_000, 1000);
    assert_eq!(out.beats()[1].level, domain::AccentLevel::Soft);
}

fn trainer_cfg(finish: FinishAction, ramp: RampMode) -> EngineConfig {
    cfg(|p| {
        p.bpm = Bpm::new(80.0);
        p.choose_signature(TimeSignature::new(2, 4));
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(90.0);
        p.trainer.step = StepBpm::new(4);
        p.trainer.every_bars = EveryBars::new(1);
        p.trainer.ramp = ramp;
        p.trainer.on_finish = finish;
    })
}

fn bar_bpms(out: &Collect) -> Vec<f32> {
    out.beats()
        .iter()
        .filter(|e| e.index == 0)
        .map(|e| e.bpm)
        .collect()
}

#[test]
fn trainer_steps_and_finish_actions() {
    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Hold, RampMode::Steps));
    run(&mut s, &mut out, 0, 48_000 * 12, 4096);
    assert_eq!(&bar_bpms(&out)[..6], &[80.0, 84.0, 88.0, 90.0, 90.0, 90.0]);

    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Stop, RampMode::Steps));
    run(&mut s, &mut out, 0, 48_000 * 12, 4096);
    assert_eq!(bar_bpms(&out), vec![80.0, 84.0, 88.0, 90.0]);
    assert_eq!(
        out.ctl.last(),
        Some(&ControlEvent::Finished { generation: 1 })
    );
    assert!(!s.is_playing());

    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Restart, RampMode::Steps));
    run(&mut s, &mut out, 0, 48_000 * 12, 4096);
    assert_eq!(&bar_bpms(&out)[..6], &[80.0, 84.0, 88.0, 90.0, 80.0, 84.0]);
}

#[test]
fn trainer_ramp_and_up_down() {
    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Hold, RampMode::Ramp));
    run(&mut s, &mut out, 0, 48_000 * 10, 4096);
    let bpms: Vec<f32> = out.beats().iter().map(|e| e.bpm).take(4).collect();
    assert!((bpms[1] - 81.666_67).abs() < 0.01, "{bpms:?}");
    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Hold, RampMode::UpDown));
    run(&mut s, &mut out, 0, 48_000 * 16, 4096);
    assert_eq!(
        &bar_bpms(&out)[..8],
        &[80.0, 84.0, 88.0, 90.0, 88.0, 84.0, 80.0, 80.0]
    );
}

#[test]
fn trainer_descends() {
    let config = cfg(|p| {
        p.bpm = Bpm::new(100.0);
        p.choose_signature(TimeSignature::new(1, 4));
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(90.0);
        p.trainer.step = StepBpm::new(5);
        p.trainer.every_bars = EveryBars::new(1);
    });
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 48_000 * 3, 4096);
    assert_eq!(&bar_bpms(&out)[..3], &[100.0, 95.0, 90.0]);
}

#[test]
fn finish_action_change_does_not_restart() {
    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Hold, RampMode::Steps));
    run(&mut s, &mut out, 0, 48_000 * 2 + 100, 4096);
    s.update(
        trainer_cfg(FinishAction::Stop, RampMode::Steps),
        48_000 * 2 + 100,
    );
    run(&mut s, &mut out, 48_000 * 2 + 100, 48_000 * 12, 4096);
    assert_eq!(bar_bpms(&out), vec![80.0, 84.0, 88.0, 90.0]);
    assert!(out.ctl.contains(&ControlEvent::Finished { generation: 1 }));
}

#[test]
fn trainer_enable_and_disable_while_playing() {
    let plain = cfg(|p| {
        p.bpm = Bpm::new(80.0);
        p.choose_signature(TimeSignature::new(2, 4));
    });
    let (mut s, mut out) = started(48_000, plain);
    run(&mut s, &mut out, 0, 40_000, 4096);
    s.update(trainer_cfg(FinishAction::Hold, RampMode::Steps), 40_000);
    run(&mut s, &mut out, 40_000, 48_000 * 6, 4096);
    // Liga no compasso seguinte, a partir do BPM do preset.
    assert_eq!(&bar_bpms(&out)[..4], &[80.0, 80.0, 84.0, 88.0]);
    // Desligar: a aplicação grava o BPM corrente no preset e o motor segue nele.
    let at = 48_000 * 6;
    let current = f64::from(out.em.last().unwrap().event.bpm);
    let mut off = plain;
    off.bpm = current;
    s.update(off, at);
    run(&mut s, &mut out, at, at + 48_000 * 4, 4096);
    let bpms = bar_bpms(&out);
    assert!((f64::from(*bpms.last().unwrap()) - current).abs() < 1e-3);
    // ↑ no mesmo compasso do desligamento vale na virada, sem salto posterior.
    let at = at + 48_000 * 4;
    let mut on = trainer_cfg(FinishAction::Hold, RampMode::Steps);
    on.bpm = current;
    s.update(on, at);
    run(&mut s, &mut out, at, at + 48_000 * 3, 4096);
    let at = at + 48_000 * 3;
    let mut off = plain;
    off.bpm = current;
    s.update(off, at);
    off.bpm = current + 1.0;
    s.update(off, at + 10);
    run(&mut s, &mut out, at + 10, at + 48_000 * 4, 4096);
    let last = f64::from(*bar_bpms(&out).last().unwrap());
    assert!((last - (current + 1.0)).abs() < 1e-3, "{last}");
}

fn gap_cfg(kind: GapKind, mode: domain::PlaybackMode) -> EngineConfig {
    cfg(|p| {
        p.mode = mode;
        p.set_subdivision(Subdivision::Eighth);
        p.gap.enabled = true;
        p.gap.play = GapBars::new(1);
        p.gap.mute = GapBars::new(1);
        p.gap.kind = kind;
    })
}

#[test]
fn gap_kinds_in_meter_mode() {
    let audible = |kind| {
        let (mut s, mut out) = started(48_000, gap_cfg(kind, domain::PlaybackMode::Meter));
        run(&mut s, &mut out, 0, 48_000 * 4, 4096);
        out.em
            .iter()
            .filter(|e| e.event.bar == 1)
            .map(|e| !e.event.muted)
            .collect::<Vec<bool>>()
    };
    assert!(audible(GapKind::AllMuted).iter().all(|a| !a));
    assert_eq!(
        audible(GapKind::SubsMuted),
        vec![true, false, true, false, true, false, true, false]
    );
    assert_eq!(
        audible(GapKind::OnlyFirst),
        vec![true, false, false, false, false, false, false, false]
    );
}

#[test]
fn gap_kinds_in_poly_mode() {
    let audible = |kind| {
        let (mut s, mut out) = started(48_000, gap_cfg(kind, domain::PlaybackMode::Poly));
        run(&mut s, &mut out, 0, 48_000 * 4, 4096);
        out.em
            .iter()
            .filter(|e| e.event.bar == 1)
            .map(|e| (e.event.index, !e.event.muted))
            .collect::<Vec<_>>()
    };
    assert!(audible(GapKind::AllMuted).iter().all(|(_, a)| !*a));
    assert!(audible(GapKind::SubsMuted).iter().all(|(_, a)| *a));
    assert!(
        audible(GapKind::OnlyFirst)
            .iter()
            .all(|(i, a)| *a == (*i == 0))
    );
}

#[test]
fn random_mute_probabilities() {
    let ratio = |pct: i32| {
        let config = cfg(|p| {
            p.bpm = Bpm::new(400.0);
            p.random_mute = RandomMute::new(pct);
        });
        let mut s = Scheduler::new(48_000);
        let mut out = Collect::default();
        s.start(1, config, 1234, None, 0, &mut out);
        run(&mut s, &mut out, 0, 7200 * 10_000, 1 << 20);
        let beats = out.beats();
        let muted = beats.iter().take(10_000).filter(|e| e.muted).count();
        muted as f64 / 10_000.0
    };
    assert_eq!(ratio(0), 0.0);
    assert!((ratio(50) - 0.5).abs() < 0.05);
    assert!((ratio(90) - 0.9).abs() < 0.05);
}

#[test]
fn count_in_ignores_rules() {
    for bars in [1u8, 2] {
        let mut p = preset(|p| {
            p.random_mute = RandomMute::new(90);
            p.set_accent(0, domain::AccentLevel::Mute);
            p.gap.enabled = true;
            p.gap.play = GapBars::new(1);
            p.gap.mute = GapBars::new(1);
            p.gap.kind = GapKind::AllMuted;
        });
        p.count_in = true;
        let config = EngineConfig::from_preset(&p, bars);
        let (mut s, mut out) = started(48_000, config);
        run(&mut s, &mut out, 0, 24_000 * 12, 4096);
        let beats = out.beats();
        let n = usize::from(bars) * 4;
        assert!(beats[..n].iter().all(|e| e.count_in && !e.muted));
        assert_eq!(beats[0].level, domain::AccentLevel::Accent);
        assert!(!beats[n].count_in);
        assert_eq!(beats[n].bar, 0);
    }
}

#[test]
fn poly_cycles() {
    let make = |a: i32, b: i32, span: PolySpan| {
        cfg(|p| {
            p.mode = domain::PlaybackMode::Poly;
            p.poly.a.pulses = domain::poly::Pulses::new(a);
            p.poly.b.pulses = domain::poly::Pulses::new(b);
            p.poly.reference = PolyReference::B;
            p.poly.span = span;
        })
    };
    for (a, b) in [(3, 2), (4, 3), (7, 4)] {
        let (mut s, mut out) = started(48_000, make(a, b, PolySpan::Bar));
        let cycle = 24_000 * u64::try_from(b).unwrap();
        run(&mut s, &mut out, 0, cycle, 4096);
        let a_frames: Vec<u64> = out
            .em
            .iter()
            .filter(|e| e.event.layer == Layer::A)
            .map(|e| e.event.frame)
            .collect();
        let b_frames: Vec<u64> = out
            .em
            .iter()
            .filter(|e| e.event.layer == Layer::B)
            .map(|e| e.event.frame)
            .collect();
        assert_eq!(a_frames.len(), usize::try_from(a).unwrap());
        assert_eq!(b_frames.len(), usize::try_from(b).unwrap());
        assert_eq!(b_frames[1], 24_000);
        assert_eq!(a_frames[1], (cycle as f64 / f64::from(a)).round() as u64);
        let (mut s, mut out) = started(48_000, make(a, b, PolySpan::Beat));
        run(&mut s, &mut out, 0, 24_000, 4096);
        assert_eq!(out.em.len(), usize::try_from(a + b).unwrap());
    }
}

#[test]
fn poly_accent_audible_at_full_volume() {
    let config = cfg(|p| {
        p.mode = domain::PlaybackMode::Poly;
        p.poly.a.volume = domain::Volume::new(100);
    });
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 48_000, 4096);
    let gains: Vec<f32> = out
        .em
        .iter()
        .filter(|e| e.event.layer == Layer::A)
        .map(|e| e.voice.unwrap().gain)
        .collect();
    assert!(gains[0] > gains[1] * 1.2);
}

#[test]
fn resume_matches_continuous_run() {
    let config = trainer_cfg(FinishAction::Hold, RampMode::Steps);
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 48_000 * 8, 4096);
    let snap = out
        .em
        .iter()
        .filter_map(|e| e.event.snapshot)
        .find(|sn| sn.bar == 1)
        .unwrap();
    let continuous: Vec<(u32, f32)> = out
        .beats()
        .iter()
        .filter(|e| e.index == 0 && e.bar >= 2)
        .map(|e| (e.bar, e.bpm))
        .collect();
    let mut r = Scheduler::new(48_000);
    let mut out2 = Collect::default();
    r.start(1, config, 9, Some(snap), 1_000_000, &mut out2);
    run(&mut r, &mut out2, 1_000_000, 1_000_000 + 48_000 * 6, 4096);
    let resumed: Vec<(u32, f32)> = out2
        .beats()
        .iter()
        .filter(|e| e.index == 0)
        .map(|e| (e.bar, e.bpm))
        .collect();
    assert_eq!(&resumed[..2], &continuous[..2]);
    assert!(!out2.beats()[0].count_in);
}

#[test]
fn restart_emits_stopped_then_started() {
    let (mut s, mut out) = started(48_000, cfg(|_| {}));
    assert!(out.stopped.is_empty());
    s.start(2, cfg(|_| {}), 1, None, 500, &mut out);
    assert_eq!(
        out.ctl,
        vec![
            ControlEvent::Started { generation: 1 },
            ControlEvent::Stopped { generation: 1 },
            ControlEvent::Started { generation: 2 }
        ]
    );
    assert_eq!(
        out.stopped,
        vec![0],
        "fade desde o início do próximo buffer"
    );
    run(&mut s, &mut out, 500, 600, 100);
    assert_eq!(out.em[0].event.generation, 2);
    assert_eq!(out.em[0].event.frame, 500);
    // Stop do usuário: também um fade a partir do próximo buffer; parado, nada.
    out.stopped.clear();
    s.stop(&mut out);
    assert_eq!(out.stopped, vec![0]);
    s.stop(&mut out);
    assert_eq!(out.stopped, vec![0]);
}

#[test]
fn numerator_decrease_before_new_last_beat_ends_at_new_numerator() {
    let six = cfg(|p| p.choose_signature(TimeSignature::new(6, 4)));
    let four = cfg(|p| p.choose_signature(TimeSignature::new(4, 4)));
    let (mut s, mut out) = started(48_000, six);
    run(&mut s, &mut out, 0, 30_000, 1000);
    s.update(four, 30_000);
    run(&mut s, &mut out, 30_000, 24_000 * 6, 1000);
    let seq: Vec<(u32, u8)> = out
        .beats()
        .iter()
        .map(|e| (e.bar, e.index))
        .take(6)
        .collect();
    assert_eq!(seq, vec![(0, 0), (0, 1), (0, 2), (0, 3), (1, 0), (1, 1)]);
}

#[test]
fn display_beats_are_frozen_within_a_segment() {
    let four = cfg(|p| p.set_subdivision(Subdivision::Sixteenth));
    let two = cfg(|p| {
        p.set_subdivision(Subdivision::Sixteenth);
        p.choose_signature(TimeSignature::new(2, 4));
    });
    let (mut s, mut out) = started(48_000, four);
    run(&mut s, &mut out, 0, 75_000, 1000);
    s.update(two, 75_000);
    run(&mut s, &mut out, 75_000, 150_000, 1000);
    for e in out.em.iter().map(|e| &e.event) {
        if e.frame < 96_000 {
            assert_eq!(
                e.beats_in_bar, 4,
                "tempo corrente mantém a forma ({})",
                e.frame
            );
        } else {
            assert_eq!(e.beats_in_bar, 2, "{}", e.frame);
        }
    }
    let first_new = out.em.iter().find(|e| e.event.frame >= 96_000).unwrap();
    assert_eq!((first_new.event.bar, first_new.event.index), (1, 0));
}

#[test]
fn poly_cycle_changes_wait_for_next_cycle() {
    let make = |a: i32, b: i32| {
        cfg(|p| {
            p.mode = domain::PlaybackMode::Poly;
            p.poly.a.pulses = domain::poly::Pulses::new(a);
            p.poly.b.pulses = domain::poly::Pulses::new(b);
            p.poly.reference = PolyReference::B;
            p.poly.span = PolySpan::Bar;
        })
    };
    let (mut s, mut out) = started(48_000, make(3, 2));
    run(&mut s, &mut out, 0, 10_000, 1000);
    s.update(make(4, 3), 10_000);
    run(&mut s, &mut out, 10_000, 48_000 + 72_000, 1000);
    let cycle0: Vec<&TickEvent> = out
        .em
        .iter()
        .map(|e| &e.event)
        .filter(|e| e.bar == 0)
        .collect();
    assert_eq!(cycle0.len(), 5, "3 + 2 pulsos do ciclo antigo");
    assert!(cycle0.iter().all(|e| e.beats_in_bar == 2));
    // A forma que soa vai no tick e troca só na virada do ciclo (U7-3).
    let shape = |a, b| domain::PolyShape::new(a, b, PolyReference::B, PolySpan::Bar);
    assert!(cycle0.iter().all(|e| e.poly == shape(3, 2)));
    let cycle1: Vec<&TickEvent> = out
        .em
        .iter()
        .map(|e| &e.event)
        .filter(|e| e.bar == 1)
        .collect();
    assert_eq!(
        cycle1[0].frame, 48_000,
        "o ciclo antigo termina no comprimento antigo"
    );
    assert_eq!(cycle1.len(), 7);
    assert!(cycle1.iter().all(|e| e.beats_in_bar == 3));
    assert!(cycle1.iter().all(|e| e.poly == shape(4, 3)));
}

#[test]
fn per_bar_classes_wait_for_the_next_bar() {
    // Aleatório ligado no meio do compasso 0: o resto do compasso segue audível.
    let (mut s, mut out) = started(48_000, cfg(|_| {}));
    run(&mut s, &mut out, 0, 30_000, 1000);
    s.update(cfg(|p| p.random_mute = RandomMute::new(90)), 30_000);
    run(&mut s, &mut out, 30_000, 24_000 * 40, 4096);
    let beats = out.beats();
    assert!(beats.iter().filter(|e| e.bar == 0).all(|e| !e.muted));
    assert!(beats.iter().filter(|e| e.bar >= 1).any(|e| e.muted));

    // Gap desligado durante um compasso mudo: o compasso termina mudo.
    let gap = |on: bool| {
        cfg(|p| {
            p.gap.enabled = on;
            p.gap.play = GapBars::new(1);
            p.gap.mute = GapBars::new(1);
            p.gap.kind = GapKind::AllMuted;
        })
    };
    let (mut s, mut out) = started(48_000, gap(true));
    let bar = 24_000 * 4;
    run(&mut s, &mut out, 0, bar + 30_000, 1000);
    s.update(gap(false), bar + 30_000);
    run(&mut s, &mut out, bar + 30_000, bar * 4, 1000);
    let beats = out.beats();
    assert!(beats.iter().filter(|e| e.bar == 1).all(|e| e.muted));
    assert!(beats.iter().filter(|e| e.bar == 3).all(|e| !e.muted));
}

#[test]
fn level_change_spares_the_current_segment() {
    let eighths = cfg(|p| p.set_subdivision(Subdivision::Eighth));
    let muted_one = cfg(|p| {
        p.set_subdivision(Subdivision::Eighth);
        p.set_accent(0, domain::AccentLevel::Mute);
    });
    let (mut s, mut out) = started(48_000, eighths);
    run(&mut s, &mut out, 0, 1000, 1000);
    s.update(muted_one, 1000);
    run(&mut s, &mut out, 1000, 24_000 * 5, 1000);
    let bar0: Vec<bool> = out
        .em
        .iter()
        .filter(|e| e.event.bar == 0 && e.event.index == 0)
        .map(|e| e.event.muted)
        .collect();
    assert_eq!(
        bar0,
        vec![false, false],
        "tempo 1 e sua colcheia já planejados"
    );
    let bar1: Vec<bool> = out
        .em
        .iter()
        .filter(|e| e.event.bar == 1 && e.event.index == 0)
        .map(|e| e.event.muted)
        .collect();
    assert_eq!(bar1, vec![true, true]);
}

#[test]
fn finished_stops_at_the_bar_boundary() {
    let (mut s, mut out) = started(48_000, trainer_cfg(FinishAction::Stop, RampMode::Steps));
    // Uma só janela a partir de 0: o deslocamento é o quadro absoluto.
    run(&mut s, &mut out, 0, 48_000 * 12, 1 << 20);
    let last_beat = out.beats().last().unwrap().frame;
    let stop = u64::from(*out.stopped.last().expect("stopped_at"));
    assert!(
        stop.abs_diff(last_beat + 32_000) <= 1,
        "{stop} × {last_beat}"
    );
}

#[test]
fn tick_on_buffer_end_belongs_to_next_buffer() {
    let (mut s, mut out) = started(48_000, cfg(|_| {}));
    s.run(0, 24_000, &mut out);
    assert_eq!(
        out.beats().iter().map(|e| e.frame).collect::<Vec<_>>(),
        vec![0]
    );
    s.run(24_000, 1, &mut out);
    assert_eq!(out.beats().last().unwrap().frame, 24_000);
    assert_eq!(out.em.last().unwrap().offset, 0);
}

#[test]
fn trainer_with_zero_delta_holds_the_start_bpm_and_finishes() {
    for ramp in [RampMode::Steps, RampMode::Ramp, RampMode::UpDown] {
        let config = cfg(|p| {
            p.bpm = Bpm::new(90.0);
            p.choose_signature(TimeSignature::new(2, 4));
            p.trainer.enabled = true;
            p.trainer.target = Bpm::new(90.0);
            p.trainer.every_bars = EveryBars::new(2);
            p.trainer.ramp = ramp;
            p.trainer.on_finish = FinishAction::Stop;
        });
        let (mut s, mut out) = started(48_000, config);
        run(&mut s, &mut out, 0, 48_000 * 10, 4096);
        let bpms = bar_bpms(&out);
        assert!(
            bpms.iter().all(|b| (*b - 90.0).abs() < 1e-3),
            "{ramp:?}: {bpms:?}"
        );
        assert_eq!(bpms.len(), 2, "{ramp:?}: Δ = 0 toca N compassos e termina");
        assert_eq!(
            out.ctl.last(),
            Some(&ControlEvent::Finished { generation: 1 })
        );
    }
}

#[test]
fn resume_keeps_gap_phase_and_poly_cycles() {
    for mode in [domain::PlaybackMode::Meter, domain::PlaybackMode::Poly] {
        let config = gap_cfg(GapKind::AllMuted, mode);
        let (mut s, mut out) = started(48_000, config);
        run(&mut s, &mut out, 0, 48_000 * 12, 4096);
        let snap = out
            .em
            .iter()
            .filter_map(|e| e.event.snapshot)
            .find(|sn| sn.bar == 2)
            .unwrap();
        let muted_by_bar = |out: &Collect, from: u32| -> Vec<(u32, bool)> {
            let mut bars: Vec<(u32, bool)> = out
                .em
                .iter()
                .filter(|e| e.event.bar >= from && e.event.index == 0 && e.event.sub == 0)
                .map(|e| (e.event.bar, e.event.muted))
                .collect();
            bars.dedup();
            bars.into_iter().take(3).collect()
        };
        let continuous = muted_by_bar(&out, 3);
        let mut r = Scheduler::new(48_000);
        let mut out2 = Collect::default();
        r.start(1, config, 9, Some(snap), 5_000_000, &mut out2);
        run(&mut r, &mut out2, 5_000_000, 5_000_000 + 48_000 * 8, 4096);
        assert_eq!(muted_by_bar(&out2, 3), continuous, "{mode:?}");
    }
}

#[test]
fn resume_with_a_different_trainer_program_restarts_it() {
    let config = trainer_cfg(FinishAction::Stop, RampMode::Steps);
    let (mut s, mut out) = started(
        48_000,
        cfg(|p| {
            p.bpm = Bpm::new(80.0);
            p.choose_signature(TimeSignature::new(2, 4));
        }),
    );
    run(&mut s, &mut out, 0, 48_000 * 12, 4096);
    // Snapshot tirado sem treinador; a retomada já traz o treinador ligado.
    let snap = out.em.iter().rev().find_map(|e| e.event.snapshot).unwrap();
    assert!(snap.trainer.is_none());
    let mut r = Scheduler::new(48_000);
    let mut out2 = Collect::default();
    r.start(1, config, 9, Some(snap), 1_000_000, &mut out2);
    run(&mut r, &mut out2, 1_000_000, 1_000_000 + 48_000 * 6, 4096);
    assert_eq!(out2.beats()[0].trainer_bar, 0, "programa novo começa no 0");
    assert_eq!(&bar_bpms(&out2)[..2], &[80.0, 84.0]);
}

/// Snapshot do último compasso do programa (80 → 84 → 88 → 90: compasso do treinador 3),
/// tirado de uma execução contínua com a ação final dada.
fn last_bar_snapshot(finish: FinishAction) -> EngineSnapshot {
    let (mut s, mut out) = started(48_000, trainer_cfg(finish, RampMode::Steps));
    run(&mut s, &mut out, 0, 72_000 * 4, 4096);
    out.em
        .iter()
        .filter_map(|e| e.event.snapshot)
        .find(|sn| sn.trainer_bar == 3)
        .unwrap()
}

#[test]
fn resume_at_the_end_of_a_program_with_stop_finishes_at_once() {
    let config = trainer_cfg(FinishAction::Stop, RampMode::Steps);
    let snap = last_bar_snapshot(FinishAction::Stop);
    let mut r = Scheduler::new(48_000);
    let mut out = Collect::default();
    r.start(1, config, 9, Some(snap), 1_000_000, &mut out);
    run(&mut r, &mut out, 1_000_000, 1_000_000 + 48_000 * 4, 4096);
    assert_eq!(
        out.ctl,
        vec![
            ControlEvent::Started { generation: 1 },
            ControlEvent::Finished { generation: 1 }
        ]
    );
    assert!(out.em.is_empty(), "nada planejado");
    assert_eq!(out.stopped, vec![0]);
    assert!(!r.is_playing());
}

#[test]
fn resume_at_the_end_of_a_program_with_restart_starts_it_over() {
    let config = trainer_cfg(FinishAction::Restart, RampMode::Steps);
    let snap = last_bar_snapshot(FinishAction::Restart);
    let mut r = Scheduler::new(48_000);
    let mut out = Collect::default();
    r.start(1, config, 9, Some(snap), 1_000_000, &mut out);
    run(&mut r, &mut out, 1_000_000, 1_000_000 + 72_000 * 2, 4096);
    assert_eq!(out.ctl, vec![ControlEvent::Started { generation: 1 }]);
    let first = out.beats()[0];
    assert_eq!((first.bar, first.trainer_bar), (snap.bar + 1, 0));
    assert_eq!(&bar_bpms(&out)[..2], &[80.0, 84.0]);
    assert!(r.is_playing());
}

#[test]
fn update_during_count_in_retimes_and_pending_applies_on_bar_zero() {
    let mut p = preset(|p| p.choose_signature(TimeSignature::new(4, 4)));
    p.count_in = true;
    let config = EngineConfig::from_preset(&p, 1);
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 30_000, 1000);
    let mut faster = config;
    faster.bpm = 240.0;
    faster.random_mute = 0.9;
    s.update(faster, 30_000);
    run(&mut s, &mut out, 30_000, 48_000 * 8, 4096);
    let beats = out.beats();
    let count_in: Vec<&&TickEvent> = beats.iter().filter(|e| e.count_in).collect();
    assert_eq!(count_in.len(), 4);
    assert!(
        (count_in[2].bpm - 240.0).abs() < 1e-3,
        "BPM novo já na contagem"
    );
    assert!(
        count_in.iter().all(|e| !e.muted),
        "regras ignoradas na contagem"
    );
    assert!(
        beats.iter().any(|e| !e.count_in && e.muted),
        "aleatório vale no compasso 0"
    );
}

#[test]
fn numerator_change_during_count_in_applies_live() {
    let mut p = preset(|p| p.choose_signature(TimeSignature::new(4, 4)));
    p.count_in = true;
    let config = EngineConfig::from_preset(&p, 1);
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 30_000, 1000);
    s.update(
        EngineConfig::from_preset(
            &{
                let mut q = p.clone();
                q.choose_signature(TimeSignature::new(2, 4));
                q
            },
            1,
        ),
        30_000,
    );
    run(&mut s, &mut out, 30_000, 48_000 * 4, 1000);
    let seq: Vec<(bool, u8)> = out
        .beats()
        .iter()
        .map(|e| (e.count_in, e.index))
        .take(4)
        .collect();
    assert_eq!(seq, vec![(true, 0), (true, 1), (false, 0), (false, 1)]);
}

#[test]
fn denominator_change_keeps_the_current_bar_accents() {
    let seven_eight = cfg(|p| p.choose_signature(TimeSignature::new(7, 8)));
    let seven_four = cfg(|p| p.choose_signature(TimeSignature::new(7, 4)));
    assert_ne!(
        seven_eight.levels[2], seven_four.levels[2],
        "agrupamentos diferentes"
    );
    let (mut s, mut out) = started(48_000, seven_eight);
    run(&mut s, &mut out, 0, 10_000, 1000);
    s.update(seven_four, 10_000);
    run(&mut s, &mut out, 10_000, 24_000 * 15, 4096);
    let level = |bar: u32, index: u8| {
        out.beats()
            .iter()
            .find(|e| e.bar == bar && e.index == index)
            .map(|e| e.level)
            .unwrap()
    };
    assert_eq!(level(0, 2), seven_eight.levels[2]);
    assert_eq!(level(1, 2), seven_four.levels[2]);
}

#[test]
fn ramp_does_not_go_back_when_the_numerator_grows_mid_bar() {
    let config = cfg(|p| {
        p.bpm = Bpm::new(80.0);
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(120.0);
        p.trainer.step = StepBpm::new(10);
        p.trainer.every_bars = EveryBars::new(1);
        p.trainer.ramp = RampMode::Ramp;
    });
    let (mut s, mut out) = started(48_000, config);
    // Até o tempo 2 do compasso 0 (80 → 82,5 → 85).
    run(&mut s, &mut out, 0, 70_000, 1000);
    let before = out.beats().last().unwrap().bpm;
    let mut eight = config;
    eight.meter = domain::Meter::new(TimeSignature::new(8, 4), domain::Pulse::Figure);
    s.update(eight, 70_000);
    run(&mut s, &mut out, 70_000, 110_000, 1000);
    let after = out.beats().last().unwrap().bpm;
    assert!(after >= before, "{before} → {after}");
}

/// Numerador 4 → 5 no meio do compasso com a rampa: o tick leva os tempos em que ela
/// avaliou (os 4 da virada, não os 5 ao vivo), e a regra única `TrainerPos::at` sobre o
/// tick dá o BPM que soou: o tempo 3 em 3/4 e o acrescentado também; no compasso seguinte,
/// os 5 (U9-8).
#[test]
fn ticks_carry_the_beats_the_ramp_used_after_a_mid_bar_numerator_change() {
    let config = cfg(|p| {
        p.bpm = Bpm::new(80.0);
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(120.0);
        p.trainer.step = StepBpm::new(10);
        p.trainer.every_bars = EveryBars::new(1);
        p.trainer.ramp = RampMode::Ramp;
    });
    let plan = config.trainer.unwrap();
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 50_000, 1000);
    let mut five = config;
    five.meter = domain::Meter::new(TimeSignature::new(5, 4), domain::Pulse::Figure);
    s.update(five, 50_000);
    run(&mut s, &mut out, 50_000, 48_000 * 6, 1000);
    let beats = out.beats();
    let bar0: Vec<(u8, u8, u8)> = beats
        .iter()
        .filter(|e| e.bar == 0)
        .map(|e| (e.index, e.beats_in_bar, e.trainer_beats))
        .collect();
    assert_eq!(
        bar0,
        vec![(0, 4, 4), (1, 4, 4), (2, 5, 4), (3, 5, 4), (4, 5, 4)]
    );
    for e in beats.iter().filter(|e| e.bar <= 1) {
        let pos = TrainerPos::at(PlaybackMode::Meter, e.trainer_bar, e.index, e.trainer_beats);
        #[allow(clippy::cast_possible_truncation)]
        let expected = plan.decide(pos).bpm as f32;
        assert!((e.bpm - expected).abs() < 1e-4, "{e:?}");
    }
    let third = beats.iter().find(|e| e.bar == 0 && e.index == 3).unwrap();
    let pos = TrainerPos::at(
        PlaybackMode::Meter,
        third.trainer_bar,
        third.index,
        third.trainer_beats,
    );
    assert!((pos.bar_fraction - 0.75).abs() < 1e-12, "3/4, não 3/5");
    assert!(
        beats
            .iter()
            .filter(|e| e.bar == 1)
            .all(|e| e.trainer_beats == 5)
    );
}

/// Poli 3:2 (referência B, ciclo de compasso: 2 tempos do BPM) com o treinador de 80 a 90,
/// +`step` a cada 1 compasso: o ciclo é o compasso do programa.
fn poly_trainer_cfg(ramp: RampMode, step: i32, finish: FinishAction) -> EngineConfig {
    cfg(|p| {
        p.mode = PlaybackMode::Poly;
        p.poly.a.pulses = domain::poly::Pulses::new(3);
        p.poly.b.pulses = domain::poly::Pulses::new(2);
        p.poly.reference = PolyReference::B;
        p.poly.span = PolySpan::Bar;
        p.bpm = Bpm::new(80.0);
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(90.0);
        p.trainer.step = StepBpm::new(step);
        p.trainer.every_bars = EveryBars::new(1);
        p.trainer.ramp = ramp;
        p.trainer.on_finish = finish;
    })
}

/// BPM de cada ciclo da poli (o do 1º pulso da camada A) e o quadro em que ele começa.
fn poly_cycles_of(out: &Collect) -> Vec<(u32, f32, u64)> {
    out.em
        .iter()
        .map(|e| &e.event)
        .filter(|e| e.layer == Layer::A && e.index == 0)
        .map(|e| (e.trainer_bar, e.bpm, e.frame))
        .collect()
}

/// Rampa 80 → 90 (+3: 4 degraus, 4 ciclos de rampa) na poli 3:2: todos os pulsos de um
/// ciclo, das duas camadas, no mesmo BPM; os ciclos em 80, 82,5, 85, 87,5 e 90 (fração 0,
/// sem interpolar dentro do ciclo), cada um com a duração de 2 tempos do BPM dele; e a
/// regra única `TrainerPos::at(Poly, …)` sobre o tick dá o BPM que soou (E10-2).
#[test]
fn the_trainer_in_poly_changes_the_tempo_per_whole_cycle() {
    let config = poly_trainer_cfg(RampMode::Ramp, 3, FinishAction::Hold);
    let plan = config.trainer.unwrap();
    let (mut s, mut out) = started(48_000, config);
    run(&mut s, &mut out, 0, 48_000 * 10, 4096);
    let pulses: Vec<&TickEvent> = out
        .em
        .iter()
        .map(|e| &e.event)
        .filter(|e| e.kind == TickKind::Pulse)
        .collect();
    assert!(pulses.iter().any(|e| e.layer == Layer::B));
    for e in &pulses {
        let pos = TrainerPos::at(PlaybackMode::Poly, e.trainer_bar, e.index, e.trainer_beats);
        assert_eq!(pos.bar_fraction, 0.0, "{e:?}");
        #[allow(clippy::cast_possible_truncation)]
        let expected = plan.decide(pos).bpm as f32;
        assert!((e.bpm - expected).abs() < 1e-4, "{e:?}");
        let first = pulses
            .iter()
            .find(|f| f.trainer_bar == e.trainer_bar)
            .unwrap();
        assert_eq!(e.bpm, first.bpm, "o ciclo inteiro num BPM: {e:?}");
    }
    let cycles = poly_cycles_of(&out);
    let bpms: Vec<f32> = cycles.iter().map(|c| c.1).take(6).collect();
    assert_eq!(bpms, vec![80.0, 82.5, 85.0, 87.5, 90.0, 90.0]);
    for pair in cycles.windows(2).take(5) {
        let (_, bpm, start) = pair[0];
        let length = 2.0 * 60.0 / f64::from(bpm) * 48_000.0;
        #[allow(clippy::cast_precision_loss)]
        let measured = (pair[1].2 - start) as f64;
        assert!((measured - length).abs() <= 1.0, "{pair:?}");
    }
}

/// Degraus 80 → 90 (+4) com Parar na poli 3:2: um ciclo em cada degrau (80, 84, 88, 90) e
/// o fim na virada do 4º ciclo (o fade começa nela, 2 tempos a 90 BPM depois do início
/// dele), sem pulso do ciclo seguinte (E10-2).
#[test]
fn the_trainer_in_poly_stops_at_the_cycle_boundary() {
    let config = poly_trainer_cfg(RampMode::Steps, 4, FinishAction::Stop);
    let (mut s, mut out) = started(48_000, config);
    // Uma só janela a partir de 0: o deslocamento é o quadro absoluto.
    run(&mut s, &mut out, 0, 48_000 * 12, 1 << 20);
    let cycles = poly_cycles_of(&out);
    let got: Vec<(u32, f32)> = cycles.iter().map(|c| (c.0, c.1)).collect();
    assert_eq!(got, vec![(0, 80.0), (1, 84.0), (2, 88.0), (3, 90.0)]);
    assert!(out.em.iter().all(|e| e.event.trainer_bar <= 3));
    assert_eq!(
        out.ctl.last(),
        Some(&ControlEvent::Finished { generation: 1 })
    );
    assert!(!s.is_playing());
    let last_cycle = cycles.last().unwrap().2;
    let stop = u64::from(*out.stopped.last().expect("stopped_at"));
    assert!(
        stop.abs_diff(last_cycle + 64_000) <= 1,
        "{stop} × {last_cycle}"
    );
}

/// Duração que o agendador toca de um programa com Parar: o quadro do fim (uma só janela
/// a partir de 0, então o deslocamento é o quadro absoluto) em segundos.
fn played_program_seconds(p: &Preset) -> f64 {
    const SR: u32 = 48_000;
    let (mut s, mut out) = started(SR, EngineConfig::from_preset(p, 0));
    let window = SR * 60;
    run(&mut s, &mut out, 0, u64::from(window), window);
    assert_eq!(
        out.ctl.last(),
        Some(&ControlEvent::Finished { generation: 1 })
    );
    f64::from(*out.stopped.last().expect("stopped_at")) / f64::from(SR)
}

/// A duração estimada da Rampa (`Preset::trainer_estimated_seconds_in(mode)`, no modo do
/// preset) é a que o agendador toca, no 4/4 (o BPM de cada tempo em `min(k, n − 1)/n` do
/// compasso) e na poli 3:2 com a referência B (o ciclo inteiro no BPM do início dele):
/// 60 → 120, +10 a cada 1 (E11-1).
#[test]
fn the_ramp_estimate_matches_what_the_scheduler_plays() {
    let ramp = |p: &mut Preset| {
        p.bpm = Bpm::new(60.0);
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(120.0);
        p.trainer.step = StepBpm::new(10);
        p.trainer.every_bars = EveryBars::new(1);
        p.trainer.ramp = RampMode::Ramp;
        p.trainer.on_finish = FinishAction::Stop;
    };
    let meter = preset(|p| {
        on_figure(p, 4, 4);
        ramp(p);
    });
    let poly = preset(|p| {
        p.mode = PlaybackMode::Poly;
        p.poly.a.pulses = domain::poly::Pulses::new(3);
        p.poly.b.pulses = domain::poly::Pulses::new(2);
        p.poly.reference = PolyReference::B;
        p.poly.span = PolySpan::Bar;
        ramp(p);
    });
    for p in [meter, poly] {
        let (played, estimated) = (
            played_program_seconds(&p),
            p.trainer_estimated_seconds_in(p.mode),
        );
        assert!(
            (played - estimated).abs() < 1e-4,
            "{:?}: tocou {played} s, estimou {estimated} s",
            p.mode
        );
    }
}

/// 6/8 → 7/8 no 3º tempo: o numerador vale já, mas o compasso corrente mantém os acentos
/// do 6/8 (o 7º tempo continua o padrão) e o 2 + 2 + 3 vale no seguinte.
#[test]
fn numerator_change_keeps_the_bar_accents_and_regroups_on_the_next_bar() {
    use domain::AccentLevel::{Accent as A, Normal as N, Soft as S};
    let six = cfg(|p| on_figure(p, 6, 8));
    let seven = cfg(|p| on_figure(p, 7, 8));
    let (mut s, mut out) = started(48_000, six);
    run(&mut s, &mut out, 0, 24_000 * 2 + 5_000, 1000);
    s.update(seven, 24_000 * 2 + 5_000);
    run(&mut s, &mut out, 24_000 * 2 + 5_000, 24_000 * 15, 1000);
    let levels = |bar: u32| -> Vec<domain::AccentLevel> {
        out.beats()
            .iter()
            .filter(|e| e.bar == bar)
            .map(|e| e.level)
            .collect()
    };
    assert_eq!(
        levels(0),
        vec![A, S, S, N, S, S, N],
        "3 + 3 e o tempo acrescentado"
    );
    assert_eq!(levels(1), vec![A, S, N, S, N, S, S], "2 + 2 + 3");
}

/// 6/8 com ♩. = 60: 2 tempos por compasso, 1 s entre os tempos e 6 posições por compasso
/// (colcheias a 180), com o acento só no 1º tempo (R1-4).
#[test]
fn dotted_six_eight_plays_two_beats_of_three_eighths() {
    use domain::AccentLevel::{Accent as A, Normal as N};
    let dotted = cfg(|p| {
        p.choose_signature(TimeSignature::new(6, 8));
        p.bpm = Bpm::new(60.0);
    });
    let (mut s, mut out) = started(48_000, dotted);
    run(&mut s, &mut out, 0, 48_000 * 4, 1000);
    let beats: Vec<(u32, u8, u64, domain::AccentLevel, u8)> = out
        .beats()
        .iter()
        .map(|e| (e.bar, e.index, e.frame, e.level, e.beats_in_bar))
        .collect();
    assert_eq!(
        beats,
        vec![
            (0, 0, 0, A, 2),
            (0, 1, 48_000, N, 2),
            (1, 0, 96_000, A, 2),
            (1, 1, 144_000, N, 2),
        ]
    );
    let bar0: Vec<u64> = out
        .em
        .iter()
        .filter(|e| e.event.bar == 0)
        .map(|e| e.event.frame)
        .collect();
    assert_eq!(bar0, (0..6).map(|i| i * 16_000).collect::<Vec<u64>>());
}

/// ♪ = 180 → ♩. = 60 no meio do compasso: o compasso corrente toca os 6 tempos de
/// colcheia e o seguinte começa no tempo pontuado, sem mudar o andamento.
#[test]
fn pulse_change_applies_on_the_next_bar() {
    let figure = cfg(|p| {
        on_figure(p, 6, 8);
        p.bpm = Bpm::new(180.0);
    });
    let dotted = cfg(|p| {
        on_figure(p, 6, 8);
        p.bpm = Bpm::new(180.0);
        p.set_pulse(domain::Pulse::Dotted);
    });
    let (mut s, mut out) = started(48_000, figure);
    run(&mut s, &mut out, 0, 40_000, 1000);
    s.update(dotted, 40_000);
    run(&mut s, &mut out, 40_000, 96_000 * 2, 1000);
    let in_bar = |bar: u32| -> Vec<(u8, u64, u8, domain::Pulse)> {
        out.beats()
            .iter()
            .filter(|e| e.bar == bar)
            .map(|e| (e.index, e.frame, e.beats_in_bar, e.meter.pulse()))
            .collect()
    };
    let (eighth, dotted_beat) = (domain::Pulse::Figure, domain::Pulse::Dotted);
    assert_eq!(
        in_bar(0),
        (0..6u8)
            .map(|i| (i, u64::from(i) * 16_000, 6, eighth))
            .collect::<Vec<_>>(),
        "o compasso 0 soa na figura até o fim (E6-9)"
    );
    assert_eq!(
        in_bar(1),
        vec![(0, 96_000, 2, dotted_beat), (1, 144_000, 2, dotted_beat)]
    );
    let all: Vec<u64> = out.em.iter().map(|e| e.event.frame).collect();
    assert_eq!(
        all,
        (0..12).map(|i| i * 16_000).collect::<Vec<u64>>(),
        "as colcheias seguem a 180 na virada"
    );
}

/// Poli: os pulsos da referência trocados no meio de um compasso de contagem só mudam a
/// forma no compasso de contagem seguinte (nenhum índice passa do tamanho mostrado).
#[test]
fn poly_count_in_bar_keeps_its_shape_until_it_ends() {
    let make = |b: i32| {
        let mut p = preset(|p| {
            p.mode = domain::PlaybackMode::Poly;
            p.poly.a.pulses = domain::poly::Pulses::new(3);
            p.poly.b.pulses = domain::poly::Pulses::new(b);
            p.poly.reference = PolyReference::B;
            p.poly.span = PolySpan::Bar;
        });
        p.count_in = true;
        EngineConfig::from_preset(&p, 2)
    };
    let (mut s, mut out) = started(48_000, make(3));
    run(&mut s, &mut out, 0, 30_000, 1000);
    s.update(make(2), 30_000);
    run(&mut s, &mut out, 30_000, 24_000 * 6, 1000);
    let count_in: Vec<(u8, u8)> = out
        .beats()
        .iter()
        .filter(|e| e.count_in)
        .map(|e| (e.index, e.beats_in_bar))
        .collect();
    assert_eq!(count_in, vec![(0, 3), (1, 3), (2, 3), (0, 2), (1, 2)]);
    let first_cycle = out.em.iter().find(|e| !e.event.count_in).unwrap();
    assert_eq!(
        (first_cycle.event.frame, first_cycle.event.beats_in_bar),
        (24_000 * 5, 2)
    );
}

/// Poli: a forma trocada no meio de um compasso de contagem não chega aos ticks dele: a
/// `poly` de cada tick é a congelada no início do compasso de contagem, coerente com
/// `beats_in_bar` (os pulsos da referência dela, ou 4 com `PolySpan::Beat`); o compasso de
/// contagem seguinte e o 1º ciclo trazem a nova (E8-3).
#[test]
fn poly_count_in_ticks_carry_the_shape_of_their_count_in_bar() {
    let make = |b: i32, span: PolySpan| {
        let mut p = preset(|p| {
            p.mode = domain::PlaybackMode::Poly;
            p.poly.a.pulses = domain::poly::Pulses::new(3);
            p.poly.b.pulses = domain::poly::Pulses::new(b);
            p.poly.reference = PolyReference::B;
            p.poly.span = span;
        });
        p.count_in = true;
        EngineConfig::from_preset(&p, 2)
    };
    let shape = |b: u8, span| PolyShape::new(3, b, PolyReference::B, span);
    for (span, beats) in [(PolySpan::Bar, [3_u8, 2]), (PolySpan::Beat, [4, 4])] {
        let (mut s, mut out) = started(48_000, make(3, span));
        run(&mut s, &mut out, 0, 30_000, 1000);
        s.update(make(2, span), 30_000);
        run(&mut s, &mut out, 30_000, 24_000 * 12, 1000);
        let count_in = |bar: u32| -> Vec<(PolyShape, u8)> {
            out.beats()
                .iter()
                .filter(|e| e.count_in && e.bar == bar)
                .map(|e| (e.poly, e.beats_in_bar))
                .collect()
        };
        let first = count_in(0);
        assert_eq!(first.len(), usize::from(beats[0]), "{span:?}");
        assert!(
            first.iter().all(|&t| t == (shape(3, span), beats[0])),
            "{span:?}: {first:?}"
        );
        let second = count_in(1);
        assert_eq!(second.len(), usize::from(beats[1]), "{span:?}");
        assert!(
            second.iter().all(|&t| t == (shape(2, span), beats[1])),
            "{span:?}: {second:?}"
        );
        for (poly, shown) in first.into_iter().chain(second) {
            assert_eq!(EngineConfig::poly_count_in_beats(poly), shown);
            if span == PolySpan::Bar {
                assert_eq!(poly.reference_pulses(), shown);
            }
        }
        let cycle = out.em.iter().find(|e| !e.event.count_in).unwrap();
        assert_eq!(cycle.event.poly, shape(2, span), "{span:?}");
    }
}

// ---- pulso pontuado (rodada 5) ------------------------------------------------------

/// 6/8 com ♪ = 180 e, se `dotted`, passado ao pontuado pela regra do domain (♩. = 60,
/// 3 colcheias por tempo); `f` ajusta o resto antes da troca de pulso.
fn six_eight(dotted: bool, f: impl FnOnce(&mut Preset)) -> Preset {
    preset(|p| {
        on_figure(p, 6, 8);
        p.bpm = Bpm::new(180.0);
        f(p);
        if dotted {
            p.set_pulse(domain::Pulse::Dotted);
        }
    })
}

/// Pulso trocado na contagem: o compasso de contagem corrente termina com 6 tempos e o
/// seguinte já conta 2 tempos de ♩. = 60, no mesmo andamento das colcheias (E5-3).
#[test]
fn pulse_change_during_the_count_in_applies_on_the_next_count_in_bar() {
    let make = |dotted| {
        let mut p = six_eight(dotted, |_| {});
        p.count_in = true;
        EngineConfig::from_preset(&p, 2)
    };
    let (mut s, mut out) = started(48_000, make(false));
    run(&mut s, &mut out, 0, 40_000, 1000);
    s.update(make(true), 40_000);
    run(&mut s, &mut out, 40_000, 48_000 * 6, 1000);
    let count_in = |bar: u32| -> Vec<(u8, u64, domain::Pulse)> {
        out.beats()
            .iter()
            .filter(|e| e.count_in && e.bar == bar)
            .map(|e| (e.beats_in_bar, e.frame, e.meter.pulse()))
            .collect()
    };
    let figure = domain::Pulse::Figure;
    assert_eq!(
        count_in(0),
        (0..6).map(|i| (6, i * 16_000, figure)).collect::<Vec<_>>()
    );
    let dotted = domain::Pulse::Dotted;
    assert_eq!(count_in(1), vec![(2, 96_000, dotted), (2, 144_000, dotted)]);
    let real = out.beats().into_iter().find(|e| !e.count_in).unwrap();
    assert_eq!((real.beats_in_bar, real.frame), (2, 192_000));
}

/// Com o treinador, a contagem toca no início do programa (o BPM do compasso 0, já
/// arredondado pelo plano), não no BPM fracionário do preset (E5-4).
#[test]
fn count_in_with_the_trainer_plays_the_program_start() {
    let mut p = preset(|p| {
        p.bpm = Bpm::new(100.4);
        p.trainer.enabled = true;
        p.trainer.target = Bpm::new(120.0);
    });
    p.count_in = true;
    let (mut s, mut out) = started(48_000, EngineConfig::from_preset(&p, 1));
    run(&mut s, &mut out, 0, 48_000 * 4, 1000);
    let beats = out.beats();
    let count_in: Vec<f32> = beats.iter().filter(|e| e.count_in).map(|e| e.bpm).collect();
    assert_eq!(count_in, vec![100.0; 4]);
    assert_eq!(beats[1].frame, 28_800, "100 BPM");
    assert_eq!(beats.iter().find(|e| !e.count_in).unwrap().bpm, 100.0);
}

/// Pulso trocado com o treinador: o programa convertido é outro, então no compasso
/// seguinte o pontuado vale e o programa recomeça no início novo (♩. = 60). Na aplicação
/// isso só chega parado ou fora do treinador: tocando com ele, a troca é recusada (X5-1).
#[test]
fn pulse_change_with_the_trainer_restarts_the_program_in_the_new_unit() {
    let make = |dotted| {
        EngineConfig::from_preset(
            &six_eight(dotted, |p| {
                p.trainer.enabled = true;
                p.trainer.target = Bpm::new(240.0);
                p.trainer.step = StepBpm::new(30);
                p.trainer.every_bars = EveryBars::new(1);
            }),
            0,
        )
    };
    let (mut s, mut out) = started(48_000, make(false));
    run(&mut s, &mut out, 0, 96_000 + 20_000, 1000);
    s.update(make(true), 96_000 + 20_000);
    run(
        &mut s,
        &mut out,
        96_000 + 20_000,
        96_000 + 82_286 + 48_000 * 6,
        1000,
    );
    let starts: Vec<(u32, u32, f32, u8)> = out
        .beats()
        .iter()
        .filter(|e| e.index == 0)
        .map(|e| (e.bar, e.trainer_bar, e.bpm, e.beats_in_bar))
        .take(4)
        .collect();
    assert_eq!(
        starts,
        vec![
            (0, 0, 180.0, 6),
            (1, 1, 210.0, 6),
            (2, 0, 60.0, 2),
            (3, 1, 80.0, 2)
        ]
    );
}

/// Plano trocado tocando (outro BPM inicial): no compasso seguinte o programa recomeça no
/// 0, no início novo. Na aplicação isso só acontece com o treinador parado ou desligado.
#[test]
fn replaced_trainer_plan_restarts_from_its_start() {
    let make = |bpm: f64| {
        cfg(|p| {
            p.bpm = Bpm::new(bpm);
            p.choose_signature(TimeSignature::new(2, 4));
            p.trainer.enabled = true;
            p.trainer.target = Bpm::new(120.0);
            p.trainer.step = StepBpm::new(10);
            p.trainer.every_bars = EveryBars::new(1);
        })
    };
    let (mut s, mut out) = started(48_000, make(80.0));
    // Compassos 0 (80) e 1 (90); o Update chega no compasso 1.
    run(&mut s, &mut out, 0, 72_000 + 10_000, 1000);
    s.update(make(60.0), 72_000 + 10_000);
    run(&mut s, &mut out, 72_000 + 10_000, 48_000 * 8, 1000);
    let starts: Vec<(u32, u32, f32)> = out
        .beats()
        .iter()
        .filter(|e| e.index == 0)
        .map(|e| (e.bar, e.trainer_bar, e.bpm))
        .take(4)
        .collect();
    assert_eq!(
        starts,
        vec![(0, 0, 80.0), (1, 1, 90.0), (2, 0, 60.0), (3, 1, 70.0)]
    );
}

/// Retomada por snapshot no pontuado: continua no compasso seguinte com 2 tempos e o
/// programa no ponto do snapshot; retomada depois de trocar o pulso: a forma nova e o
/// programa convertido (outro) recomeçam no 0 (E5-15).
#[test]
fn resume_in_the_dotted_pulse_and_after_a_pulse_change() {
    let make = |dotted| {
        EngineConfig::from_preset(
            &six_eight(dotted, |p| {
                p.trainer.enabled = true;
                p.trainer.target = Bpm::new(270.0);
                p.trainer.step = StepBpm::new(10);
                p.trainer.every_bars = EveryBars::new(1);
            }),
            0,
        )
    };
    let dotted = make(true);
    let (mut s, mut out) = started(48_000, dotted);
    run(&mut s, &mut out, 0, 48_000 * 8, 4096);
    let snap = out
        .em
        .iter()
        .filter_map(|e| e.event.snapshot)
        .find(|sn| sn.bar == 1)
        .unwrap();
    let continuous: Vec<(u32, u32, f32, u8)> = out
        .beats()
        .iter()
        .filter(|e| e.index == 0 && e.bar == 2)
        .map(|e| (e.bar, e.trainer_bar, e.bpm, e.beats_in_bar))
        .collect();
    assert_eq!(continuous, vec![(2, 2, 80.0, 2)], "60 → 70 → 80");
    let resumed = |config: EngineConfig| {
        let mut r = Scheduler::new(48_000);
        let mut out = Collect::default();
        r.start(1, config, 9, Some(snap), 1_000_000, &mut out);
        run(&mut r, &mut out, 1_000_000, 1_000_000 + 48_000, 4096);
        let first = *out.beats()[0];
        (
            (first.bar, first.trainer_bar, first.bpm, first.beats_in_bar),
            first.count_in,
            first.meter.pulse(),
        )
    };
    assert_eq!(
        resumed(dotted),
        (continuous[0], false, domain::Pulse::Dotted)
    );
    assert_eq!(
        resumed(make(false)),
        ((2, 0, 180.0, 6), false, domain::Pulse::Figure),
        "pulso trocado antes da queda: programa convertido recomeça"
    );
}

/// 4/4 → 6/8 tocando, pela escolha do domain (pontuado com o mesmo número): o compasso
/// corrente termina em 4/4 e o seguinte toca 2 tempos de ♩. = 120 com 3 colcheias.
#[test]
fn choosing_six_eight_while_playing_enters_the_dotted_pulse_on_the_next_bar() {
    let four = preset(|_| {});
    let mut six = four.clone();
    six.choose_signature(TimeSignature::new(6, 8));
    let (mut s, mut out) = started(48_000, EngineConfig::from_preset(&four, 0));
    run(&mut s, &mut out, 0, 30_000, 1000);
    s.update(EngineConfig::from_preset(&six, 0), 30_000);
    run(&mut s, &mut out, 30_000, 96_000 + 48_000, 1000);
    let bar = |n: u32| -> Vec<(TickKind, u8, u64)> {
        out.em
            .iter()
            .filter(|e| e.event.bar == n)
            .map(|e| (e.event.kind, e.event.beats_in_bar, e.event.frame))
            .collect()
    };
    assert_eq!(
        bar(0),
        (0..4u64)
            .map(|i| (TickKind::Beat, 4, i * 24_000))
            .collect::<Vec<_>>()
    );
    let next = bar(1);
    assert_eq!(next.len(), 6, "2 tempos × 3 colcheias");
    assert_eq!(
        next.iter().map(|t| t.2).collect::<Vec<_>>(),
        (0..6u64).map(|i| 96_000 + i * 8_000).collect::<Vec<_>>()
    );
    assert!(next.iter().all(|t| t.1 == 2));
}

/// Rampa no 6/8 pontuado: a fração do compasso conta os 2 tempos efetivos (60 → 65 no
/// tempo 2 e 70 no compasso seguinte).
#[test]
fn ramp_fraction_counts_the_dotted_beats() {
    let c = EngineConfig::from_preset(
        &six_eight(true, |p| {
            p.trainer.enabled = true;
            p.trainer.target = Bpm::new(210.0);
            p.trainer.step = StepBpm::new(30);
            p.trainer.every_bars = EveryBars::new(1);
            p.trainer.ramp = RampMode::Ramp;
        }),
        0,
    );
    let (mut s, mut out) = started(48_000, c);
    run(&mut s, &mut out, 0, 48_000 * 4, 1000);
    let bpms: Vec<f32> = out.beats().iter().map(|e| e.bpm).take(4).collect();
    assert_eq!(bpms, vec![60.0, 65.0, 70.0, 70.0]);
}

/// Gap “Só o tempo 1” no pontuado: no compasso mudo só soa o 1º tempo pontuado (as
/// colcheias dele e o 2º tempo calam); o silêncio aleatório sorteia por tempo pontuado
/// (o tempo e as 3 colcheias juntos).
#[test]
fn gap_and_random_mute_work_per_dotted_beat() {
    let gap = EngineConfig::from_preset(
        &six_eight(true, |p| {
            p.gap.enabled = true;
            p.gap.play = GapBars::new(1);
            p.gap.mute = GapBars::new(1);
            p.gap.kind = GapKind::OnlyFirst;
        }),
        0,
    );
    let (mut s, mut out) = started(48_000, gap);
    run(&mut s, &mut out, 0, 96_000 * 2, 1000);
    let muted_bar: Vec<(u8, u8, bool)> = out
        .em
        .iter()
        .filter(|e| e.event.bar == 1)
        .map(|e| (e.event.index, e.event.sub, e.event.muted))
        .collect();
    assert_eq!(
        muted_bar,
        vec![
            (0, 0, false),
            (0, 1, true),
            (0, 2, true),
            (1, 0, true),
            (1, 1, true),
            (1, 2, true)
        ]
    );
    let random = EngineConfig::from_preset(
        &six_eight(true, |p| {
            p.random_mute = RandomMute::new(50);
        }),
        0,
    );
    let (mut s, mut out) = started(48_000, random);
    run(&mut s, &mut out, 0, 96_000 * 20, 4096);
    let mut by_beat: std::collections::BTreeMap<(u32, u8), Vec<bool>> = Default::default();
    for e in &out.em {
        by_beat
            .entry((e.event.bar, e.event.index))
            .or_default()
            .push(e.event.muted);
    }
    assert_eq!(by_beat.len(), 40);
    assert!(
        by_beat
            .values()
            .all(|m| m.len() == 3 && m.iter().all(|x| *x == m[0]))
    );
    let muted = by_beat.values().filter(|m| m[0]).count();
    assert!(muted > 0 && muted < 40, "{muted}");
}

// ---- rodada 6 -----------------------------------------------------------------------

/// Contagem de 2 compassos em 6/8 ♪ = 180: ♩. escolhido no 1º compasso de contagem (vale
/// no 2º) e ♪ de volta no 2º. O 1º compasso real toca 6 tempos de colcheia a 16 000
/// quadros, não ♩. = 60 com 2 tempos (E6-1).
#[test]
fn pulse_reverted_during_the_count_in_plays_the_first_bar_in_the_new_pulse() {
    let make = |dotted| {
        let mut p = six_eight(dotted, |_| {});
        p.count_in = true;
        EngineConfig::from_preset(&p, 2)
    };
    let (mut s, mut out) = started(48_000, make(false));
    run(&mut s, &mut out, 0, 40_000, 1000);
    s.update(make(true), 40_000);
    // 2º compasso de contagem (♩. = 60, 2 tempos de 48 000 a partir de 96 000).
    run(&mut s, &mut out, 40_000, 100_000, 1000);
    s.update(make(false), 100_000);
    run(&mut s, &mut out, 100_000, 192_000 + 96_000, 1000);
    let count_in: Vec<(u8, u64)> = out
        .beats()
        .iter()
        .filter(|e| e.count_in && e.bar == 1)
        .map(|e| (e.beats_in_bar, e.frame))
        .collect();
    assert_eq!(count_in, vec![(2, 96_000), (2, 144_000)]);
    let first: Vec<(u8, u64, domain::Pulse)> = out
        .beats()
        .iter()
        .filter(|e| !e.count_in && e.bar == 0)
        .map(|e| (e.beats_in_bar, e.frame, e.meter.pulse()))
        .collect();
    assert_eq!(
        first,
        (0..6u64)
            .map(|i| (6, 192_000 + i * 16_000, domain::Pulse::Figure))
            .collect::<Vec<_>>()
    );
}

/// Troca de denominador tocando (4/4 → 4/8): os ticks antes da virada levam a fórmula de
/// antes (♩), e os do compasso seguinte a nova (♪) (E6-9).
#[test]
fn ticks_before_a_denominator_change_keep_the_old_meter() {
    let four = cfg(|_| {});
    let eight = cfg(|p| p.choose_signature(TimeSignature::new(4, 8)));
    let (mut s, mut out) = started(48_000, four);
    run(&mut s, &mut out, 0, 30_000, 1000);
    s.update(eight, 30_000);
    run(&mut s, &mut out, 30_000, 96_000 * 2, 1000);
    let dens = |bar: u32| -> Vec<u8> {
        out.em
            .iter()
            .filter(|e| e.event.bar == bar)
            .map(|e| e.event.meter.signature().den())
            .collect()
    };
    assert_eq!(dens(0), vec![4; 4]);
    assert_eq!(dens(1), vec![8; 4]);
}

/// Em todo tick do Compasso a fórmula é a do segmento: `meter.beats() == beats_in_bar`,
/// também com o numerador mudando no meio de um tempo (entre o tempo e a subdivisão), na
/// contagem e na troca de pulso e de denominador; dentro de um segmento os ticks não
/// misturam fórmulas (E6-5).
#[test]
fn every_meter_tick_carries_the_frozen_segment_meter() {
    let make = |num: u8, den: u8, dotted: bool, count_in: u8| {
        let mut p = preset(|p| {
            on_figure(p, num, den);
            p.bpm = Bpm::new(180.0);
            p.set_subdivision(Subdivision::Eighth);
            if dotted {
                p.set_pulse(domain::Pulse::Dotted);
            }
        });
        p.count_in = count_in > 0;
        EngineConfig::from_preset(&p, count_in)
    };
    // Contagem: o numerador muda nela e o compasso real começa com a fórmula nova.
    let (mut s, mut out) = started(48_000, make(6, 8, false, 1));
    run(&mut s, &mut out, 0, 40_000, 700);
    s.update(make(7, 8, false, 1), 40_000);
    run(&mut s, &mut out, 40_000, 48_000 * 5, 700);
    assert!(
        out.em
            .iter()
            .all(|e| e.event.meter.beats() == e.event.beats_in_bar)
    );
    // Sem contagem: cada `Update` cai entre um tempo (k × 16 000) e a sua colcheia.
    let (mut s, mut out) = started(48_000, make(6, 8, false, 0));
    let mut at = 0;
    for (i, next) in [
        make(7, 8, false, 0),
        make(9, 8, false, 0),
        make(9, 8, true, 0),
        make(12, 8, true, 0),
        make(5, 4, false, 0),
        make(3, 4, false, 0),
    ]
    .into_iter()
    .enumerate()
    {
        // 20 000 depois de um tempo de colcheia: antes da subdivisão dele (24 000).
        let until = 20_000 + 96_000 * u64::try_from(i).unwrap();
        run(&mut s, &mut out, at, until, 700);
        s.update(next, until);
        at = until;
    }
    run(&mut s, &mut out, at, at + 48_000 * 6, 700);
    assert!(out.em.len() > 30, "{} ticks", out.em.len());
    for e in &out.em {
        assert_eq!(e.event.meter.beats(), e.event.beats_in_bar, "{:?}", e.event);
    }
    for pair in out.em.windows(2) {
        let (a, b) = (&pair[0].event, &pair[1].event);
        if b.kind == TickKind::Sub && (a.bar, a.index, a.count_in) == (b.bar, b.index, b.count_in) {
            assert_eq!(a.meter, b.meter, "um segmento, uma fórmula");
        }
    }
}
