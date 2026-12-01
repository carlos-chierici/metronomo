use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::*;
use crate::ports::LostReason;
use crate::testing::{SimState, SimulatedAudioPort};
use domain::{Bpm, FinishAction, PlaybackMode, Preset, SoundKind};
use engine::{ControlEvent, EngineCommand, TickKind};

fn setup(preset: Preset) -> MetronomeSetup {
    MetronomeSetup {
        preset,
        count_in_bars: 1,
        device: None,
        margin: domain::BufferMargin::Auto,
        voice_pending: false,
        seed: 42,
    }
}

/// Serviço criado com a voz ainda em síntese (a 1ª abertura espera por ela).
fn service_awaiting_voice() -> (MetronomeService, Rc<RefCell<SimState>>, Instant) {
    let (port, sim) = SimulatedAudioPort::new(16);
    let t0 = Instant::now();
    let svc = MetronomeService::new(
        Box::new(port),
        MetronomeSetup {
            voice_pending: true,
            ..setup(quiet())
        },
        t0,
    );
    (svc, sim, t0)
}

fn opens(sim: &Rc<RefCell<SimState>>) -> u32 {
    sim.borrow().open_requests
}

fn quiet() -> Preset {
    let mut p = Preset::default();
    p.count_in = false;
    p
}

fn service_with(
    capacity: usize,
    auto_open: bool,
) -> (MetronomeService, Rc<RefCell<SimState>>, Instant) {
    let (port, sim) = SimulatedAudioPort::new(capacity);
    sim.borrow_mut().auto_open = auto_open;
    let t0 = Instant::now();
    let svc = MetronomeService::new(Box::new(port), setup(quiet()), t0);
    (svc, sim, t0)
}

fn service(capacity: usize) -> (MetronomeService, Rc<RefCell<SimState>>, Instant) {
    service_with(capacity, true)
}

fn step(svc: &mut MetronomeService, now: Instant) -> Option<Instant> {
    let mut d = Deadlines::default();
    svc.update(now, &mut d);
    d.earliest()
}

fn sent(sim: &Rc<RefCell<SimState>>, f: impl Fn(&EngineCommand) -> bool) -> Vec<EngineCommand> {
    sim.borrow().sent.iter().copied().filter(|c| f(c)).collect()
}

fn starts(sim: &Rc<RefCell<SimState>>) -> Vec<EngineCommand> {
    sent(sim, |c| matches!(c, EngineCommand::Start { .. }))
}

fn observed(svc: &mut MetronomeService) -> (Vec<TimedTick>, Vec<TimedTick>, Vec<ControlEvent>) {
    let (mut fresh, mut stale, mut controls) = (Vec::new(), Vec::new(), Vec::new());
    svc.take_observed(&mut fresh, &mut stale, &mut controls);
    (fresh, stale, controls)
}

fn voice() -> VoiceSamples {
    VoiceSamples {
        sample_rate: 24_000,
        words: vec![vec![0.4; 100]; 16],
        language: "pt-BR".into(),
    }
}

fn seeds(sim: &Rc<RefCell<SimState>>) -> Vec<u64> {
    starts(sim)
        .iter()
        .filter_map(|c| match c {
            EngineCommand::Start { seed, .. } => Some(*seed),
            _ => None,
        })
        .collect()
}

fn play_until_bar(svc: &mut MetronomeService, sim: &Rc<RefCell<SimState>>, t: Instant, bars: u32) {
    for _ in 0..(bars * 4 + 1) {
        sim.borrow_mut().render(24_000);
        step(svc, t);
    }
}

/// As teclas do numerador escolhem o compasso pela regra do domain: de 3/8 para 6/8 (mesma
/// figura) o pulso passa a pontuado (2 tempos) mantendo o andamento das colcheias, e 7/8
/// volta à figura (R1-1, E5-11).
#[test]
fn numerator_keys_enter_the_dotted_pulse_of_compound_meters() {
    let (mut svc, _sim, _t0) = service(64);
    svc.edit(|p| p.choose_signature(domain::TimeSignature::new(3, 8)));
    svc.edit(|p| p.bpm = Bpm::new(180.0));
    assert_eq!(svc.set_numerator(6), BpmEdit::Changed);
    let preset = svc.preset();
    assert_eq!(preset.measure().pulse(), domain::Pulse::Dotted);
    assert_eq!((preset.measure().beats(), preset.bpm.value()), (2, 60.0));
    assert_eq!(svc.set_numerator(7), BpmEdit::Changed);
    let preset = svc.preset();
    assert_eq!(
        (preset.measure().pulse(), preset.bpm.value()),
        (domain::Pulse::Figure, 180.0)
    );
    assert_eq!(svc.set_numerator(7), BpmEdit::Unchanged);
}

/// 6/8 na figura (♪ = 180, alvo 210), com ou sem treinador, sem contagem.
fn six_eight_figure(trainer: bool) -> Preset {
    let mut p = Preset::named("6/8", 180.0, 6, 8, domain::Subdivision::Quarter);
    p.count_in = false;
    p.trainer.enabled = trainer;
    p.trainer.target = Bpm::new(210.0);
    p
}

/// Com o treinador tocando, `replace_preset` recusa a troca de pulso inteira (pulso, BPM e
/// alvo ficam; nada muda na versão nem no motor) e devolve `Locked`; sem treinador, a troca
/// vale com o BPM convertido (X5-1).
#[test]
fn pulse_change_is_refused_while_the_trainer_plays() {
    let (mut svc, sim, t0) = service(64);
    assert_eq!(svc.replace_preset(six_eight_figure(true)), BpmEdit::Changed);
    svc.play(PlaybackMode::Meter);
    play_until_bar(&mut svc, &sim, t0, 1);
    let version = svc.version();
    let updates = sent(&sim, |c| matches!(c, EngineCommand::Update(_))).len();
    let mut draft = svc.preset().clone();
    draft.set_pulse(domain::Pulse::Dotted);
    assert_eq!(svc.replace_preset(draft), BpmEdit::Locked);
    let preset = svc.preset();
    assert_eq!(
        (
            preset.measure().pulse(),
            preset.bpm.value(),
            preset.trainer.target.value()
        ),
        (domain::Pulse::Figure, 180.0, 210.0)
    );
    assert_eq!(svc.version(), version);
    play_until_bar(&mut svc, &sim, t0, 1);
    assert_eq!(
        sent(&sim, |c| matches!(c, EngineCommand::Update(_))).len(),
        updates,
        "nenhum Update"
    );
    // Parado, a mesma troca vale.
    svc.stop();
    let mut draft = svc.preset().clone();
    draft.set_pulse(domain::Pulse::Dotted);
    assert_eq!(svc.replace_preset(draft), BpmEdit::Changed);
    let preset = svc.preset();
    assert_eq!(
        (preset.measure().pulse(), preset.bpm.value()),
        (domain::Pulse::Dotted, 60.0)
    );
}

/// Com o treinador tocando, uma edição que não converte o BPM vale; a que tenta mudar o
/// BPM mantém o BPM e avisa (`Locked`), sem perder o resto da edição.
#[test]
fn locked_edit_keeps_the_bpm_and_applies_the_rest() {
    let (mut svc, sim, t0) = service(64);
    svc.replace_preset(six_eight_figure(true));
    svc.play(PlaybackMode::Meter);
    play_until_bar(&mut svc, &sim, t0, 1);
    let mut draft = svc.preset().clone();
    draft.bpm = Bpm::new(100.0);
    draft.swing = domain::Swing::new(70);
    assert_eq!(svc.replace_preset(draft), BpmEdit::Locked);
    assert_eq!(svc.preset().bpm.value(), 180.0);
    assert_eq!(svc.preset().swing.get(), 70);
    let mut draft = svc.preset().clone();
    draft.count_in = true;
    assert_eq!(svc.replace_preset(draft), BpmEdit::Changed);
}

#[test]
fn start_after_idle_and_many_edits_plays_on_first_callback() {
    let (mut svc, sim, t0) = service(4);
    svc.preview(SoundKind::Beep, domain::Pitch::Mid, t0);
    step(&mut svc, t0);
    assert!(sim.borrow().active);
    let later = t0 + Duration::from_secs(31);
    step(&mut svc, t0 + Duration::from_secs(1));
    step(&mut svc, later);
    assert!(
        !sim.borrow().active,
        "pausa ociosa 30 s depois do último uso"
    );
    for i in 0..200 {
        svc.edit(|p| p.bpm = Bpm::new(60.0 + f64::from(i % 100)));
        step(&mut svc, later);
    }
    svc.play(PlaybackMode::Meter);
    step(&mut svc, later);
    sim.borrow_mut().render(512);
    assert!(sim.borrow().is_playing());
    assert!(!sim.borrow().ticks.is_empty());
    assert_eq!(starts(&sim).len(), 1);
}

#[test]
fn stop_reaches_engine_even_with_full_queue() {
    let (mut svc, sim, t0) = service(1);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    svc.preview(SoundKind::Clave, domain::Pitch::Mid, t0);
    svc.stop();
    let deadline = step(&mut svc, t0);
    assert!(
        deadline.is_some_and(|d| d <= t0 + Duration::from_millis(20)),
        "reenvio agendado"
    );
    for _ in 0..3 {
        sim.borrow_mut().render(256);
        step(&mut svc, t0);
    }
    sim.borrow_mut().render(256);
    assert!(!sim.borrow().is_playing());
}

#[test]
fn updates_are_sent_only_when_engine_config_changes() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    for i in 0..5 {
        svc.edit(|p| p.bpm = Bpm::new(100.0 + f64::from(i)));
    }
    step(&mut svc, t0);
    svc.edit(|p| p.name = "só o nome".into());
    svc.edit(|p| p.notes = "e as anotações".into());
    step(&mut svc, t0);
    step(&mut svc, t0);
    let updates = sent(&sim, |c| matches!(c, EngineCommand::Update(_)));
    assert_eq!(
        updates.len(),
        1,
        "um Update coalescido e nenhum por nome/anotações"
    );
}

#[test]
fn start_then_stop_while_opening_plays_nothing() {
    let (mut svc, sim, t0) = service_with(16, false);
    svc.play(PlaybackMode::Meter);
    svc.stop();
    step(&mut svc, t0);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    sim.borrow_mut().render(4800);
    assert!(!sim.borrow().is_playing());
    assert!(starts(&sim).is_empty());
}

#[test]
fn preview_expires_while_opening() {
    let (mut svc, sim, t0) = service_with(8, false);
    svc.preview(SoundKind::Beep, domain::Pitch::High, t0);
    step(&mut svc, t0 + Duration::from_millis(400));
    sim.borrow_mut().complete_open();
    step(&mut svc, t0 + Duration::from_millis(400));
    assert!(sim.borrow().sent.is_empty());
}

#[test]
fn trainer_locks_manual_bpm_while_playing() {
    let (mut svc, _sim, t0) = service(8);
    svc.edit(|p| p.trainer.enabled = true);
    assert_eq!(svc.nudge_bpm(1), BpmEdit::Changed);
    svc.play(PlaybackMode::Meter);
    assert_eq!(svc.nudge_bpm(1), BpmEdit::Locked);
    assert_eq!(svc.tap(t0), BpmEdit::Locked);
    let bpm = svc.preset().bpm;
    svc.edit(|p| p.bpm = Bpm::new(200.0));
    assert_eq!(svc.preset().bpm, bpm);
}

#[test]
fn turning_trainer_off_keeps_the_bpm_that_sounds_with_two_decimals() {
    let (mut svc, sim, t0) = service(16);
    svc.edit(|p| {
        p.trainer.enabled = true;
        p.trainer.ramp = domain::RampMode::Ramp;
        // Rampa que soa com mais de 2 casas (122,16964…): o preset guarda 122,17.
        p.trainer.target = Bpm::new(201.0);
    });
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 2);
    let sounding = svc.mirror.last_tempo().unwrap().bpm;
    assert!(
        sounding.fract() != 0.0,
        "rampa em BPM fracionário: {sounding}"
    );
    svc.edit(|p| p.trainer.enabled = false);
    // O BPM que soa com as 2 casas do arquivo, sem o ruído do f32 (A8-3).
    let kept = svc.preset().bpm.value();
    assert!(
        (f64::from(sounding) * 100.0).fract() != 0.0,
        "soa com mais de 2 casas: {sounding}"
    );
    assert_eq!(
        svc.preset().bpm,
        Bpm::with_file_precision(f64::from(sounding))
    );
    assert_eq!(kept, (kept * 100.0).round() / 100.0, "2 casas: {kept}");
    assert!((kept - f64::from(sounding)).abs() <= 0.005);
}

/// Desligar o treinador com uma troca de pulso pendente: o motor ainda soa ♪ = 180 e o
/// preset já conta ♩.; o BPM gravado é o que soa convertido pela regra do domain (♩. =
/// 60), não 180 na unidade errada (A6-2).
#[test]
fn turning_the_trainer_off_with_a_pending_pulse_change_converts_the_sounding_bpm() {
    let (mut svc, sim, t0) = service(64);
    svc.replace_preset(six_eight_figure(false));
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    // Compasso 0 de 6 colcheias a 180 = 96 000 quadros: tudo abaixo acontece nele.
    sim.borrow_mut().render(24_000);
    step(&mut svc, t0);
    assert_eq!(
        svc.edit(|p| p.set_pulse(domain::Pulse::Dotted)),
        BpmEdit::Changed
    );
    assert_eq!(svc.preset().bpm.value(), 60.0);
    svc.edit(|p| p.trainer.enabled = true);
    step(&mut svc, t0);
    sim.borrow_mut().render(24_000);
    step(&mut svc, t0);
    let sounding = svc.mirror.last_tempo().unwrap();
    assert_eq!(
        (sounding.bpm, sounding.meter.pulse()),
        (180.0, domain::Pulse::Figure),
        "ainda soa ♪"
    );
    svc.edit(|p| p.trainer.enabled = false);
    assert_eq!(
        (svc.preset().measure().pulse(), svc.preset().bpm.value()),
        (domain::Pulse::Dotted, 60.0)
    );
}

#[test]
fn tap_resets_after_3_5_s_with_a_deadline() {
    let (mut svc, _sim, t0) = service(8);
    assert_eq!(
        svc.tap(t0),
        BpmEdit::Unchanged,
        "1º toque só começa a contagem"
    );
    assert_eq!(
        svc.tap(t0 + Duration::from_millis(400)),
        BpmEdit::Changed,
        "150 BPM"
    );
    let deadline = step(&mut svc, t0 + Duration::from_millis(600)).unwrap();
    assert!(deadline <= t0 + Duration::from_millis(4000));
    step(&mut svc, t0 + Duration::from_secs(5));
    assert_eq!(svc.tap_count(), 0);
}

#[test]
fn lost_stream_resumes_same_generation_from_snapshot() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 2);
    let snapshot_bar = svc.mirror.resume_point(svc.generation()).unwrap().bar;
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    step(&mut svc, t0);
    let EngineCommand::Start {
        generation, resume, ..
    } = *starts(&sim).last().unwrap()
    else {
        panic!()
    };
    assert_eq!(generation, svc.generation());
    assert_eq!(resume.unwrap().bar, snapshot_bar);
    assert!(
        svc.take_events()
            .contains(&ServiceEvent::Stream(StreamEvent::Ready { announce: true }))
    );
    assert_eq!(
        sim.borrow().device_requests,
        1,
        "a perda pede a lista de dispositivos"
    );
}

#[test]
fn ticks_from_the_old_stream_are_marked_stale() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    observed(&mut svc);
    sim.borrow_mut().auto_open = false;
    sim.borrow_mut().render(24_000);
    sim.borrow_mut().lose(LostReason::DeviceGone);
    // A perda é vista antes do dreno: o que for drenado a partir dela pode não ter soado.
    step(&mut svc, t0);
    let (fresh, stale, _) = observed(&mut svc);
    assert!(fresh.is_empty(), "nada do stream perdido acende");
    assert!(!stale.is_empty(), "mas vale para as sessões");
    assert!(
        svc.take_events()
            .contains(&ServiceEvent::Stream(StreamEvent::Interrupted)),
        "o visual descarta o que estava agendado"
    );
    // Sobras entregues com a reabertura não chegam ao visual.
    sim.borrow_mut().ticks.push(stale[0]);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    let (fresh, stale, _) = observed(&mut svc);
    assert!(fresh.is_empty());
    assert_eq!(stale.len(), 1);
}

#[test]
fn finished_drained_on_reopen_prevents_resume() {
    let (mut svc, sim, t0) = service(16);
    svc.edit(|p| {
        p.trainer.enabled = true;
        p.trainer.on_finish = FinishAction::Stop;
        p.trainer.target = p.bpm;
        p.trainer.every_bars = domain::training::EveryBars::new(1);
    });
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    // 4/4 a 120: o programa (1 compasso) termina em 2 s; os eventos ficam na fila antiga
    // e só chegam no `Opened` (fechar → drenar → instalar).
    sim.borrow_mut().auto_open = false;
    for _ in 0..6 {
        sim.borrow_mut().render(24_000);
    }
    let pending = std::mem::take(&mut sim.borrow_mut().controls);
    let ticks = std::mem::take(&mut sim.borrow_mut().ticks);
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    sim.borrow_mut().controls.extend(pending);
    sim.borrow_mut().ticks.extend(ticks);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert!(!svc.is_playing());
    assert_eq!(starts(&sim).len(), 1);
    assert!(svc.take_events().contains(&ServiceEvent::TrainerFinished));
}

#[test]
fn lost_during_count_in_after_item_switch_restarts_with_count_in() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 1);
    let mut next = Preset::default();
    next.count_in = true;
    assert!(svc.load(next));
    step(&mut svc, t0);
    sim.borrow_mut().render(1000);
    step(&mut svc, t0);
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    step(&mut svc, t0);
    let EngineCommand::Start {
        generation, resume, ..
    } = *starts(&sim).last().unwrap()
    else {
        panic!()
    };
    assert_eq!(generation, svc.generation());
    assert!(resume.is_none());
}

#[test]
fn lost_with_pending_start_sends_a_single_start() {
    let (mut svc, sim, t0) = service_with(16, false);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert_eq!(starts(&sim).len(), 1);
}

#[test]
fn stop_during_reopen_does_not_resume() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 1);
    sim.borrow_mut().auto_open = false;
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    svc.stop();
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert_eq!(starts(&sim).len(), 1);
    assert!(!svc.is_playing());
}

#[test]
fn busy_device_retries_with_backoff() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    sim.borrow_mut().lose(LostReason::Busy);
    step(&mut svc, t0);
    assert!(matches!(svc.phase(), AudioPhase::Retrying { .. }));
    let opens = sim.borrow().open_requests;
    step(&mut svc, t0 + Duration::from_millis(600));
    assert_eq!(sim.borrow().open_requests, opens + 1);
    step(&mut svc, t0 + Duration::from_millis(600));
    assert_eq!(svc.phase(), &AudioPhase::Ready);
}

#[test]
fn play_after_failure_retries_instead_of_pretending() {
    let (mut svc, sim, t0) = service_with(16, false);
    sim.borrow_mut().fail_next_open = Some(LostReason::DeviceGone);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert!(matches!(svc.phase(), AudioPhase::Failed(_)));
    assert!(svc.stream().is_none(), "sem stream velho na tela");
    let opens = sim.borrow().open_requests;
    svc.play(PlaybackMode::Meter);
    assert_eq!(sim.borrow().open_requests, opens + 1, "Play reabre o áudio");
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert_eq!(starts(&sim).len(), 1);
    sim.borrow_mut().render(1000);
    assert!(sim.borrow().is_playing());
}

#[test]
fn failure_aborts_playback() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    sim.borrow_mut().auto_open = false;
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    sim.borrow_mut().fail_next_open = Some(LostReason::DeviceGone);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert!(!svc.is_playing());
    assert!(svc.take_events().contains(&ServiceEvent::PlaybackAborted));
    assert!(sim.borrow().requests.ends_with(&["close"]));
}

#[test]
fn voice_becomes_available_after_install() {
    let (mut svc, _sim, t0) = service(16);
    step(&mut svc, t0);
    assert!(!svc.voice_available());
    svc.install_voice(voice(), t0);
    step(&mut svc, t0);
    assert!(svc.voice_available());
}

#[test]
fn voice_reopen_waits_for_the_engine_to_confirm_stop() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    svc.install_voice(voice(), t0);
    assert!(svc.voice_pending(), "pronta, esperando o motor parar");
    svc.stop();
    let opens = sim.borrow().open_requests;
    step(&mut svc, t0);
    assert_eq!(
        sim.borrow().open_requests,
        opens,
        "Stop ainda não confirmado"
    );
    sim.borrow_mut().render(256);
    step(&mut svc, t0);
    step(&mut svc, t0);
    assert_eq!(sim.borrow().open_requests, opens + 1);
    assert!(svc.voice_available());
}

#[test]
fn timer_expiry_stops_and_notifies() {
    let (mut svc, sim, t0) = service(16);
    svc.edit(|p| {
        p.timer.enabled = true;
        p.timer.minutes = domain::training::TimerMinutes::new(1);
    });
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    sim.borrow_mut().render(4800);
    step(&mut svc, t0);
    let start = sim.borrow().origin;
    step(&mut svc, start + Duration::from_secs(61));
    assert!(!svc.is_playing());
    assert!(svc.take_events().contains(&ServiceEvent::TimerExpired));
    assert_eq!(sent(&sim, |c| matches!(c, EngineCommand::Notify)).len(), 1);
}

#[test]
fn timer_turned_on_while_playing_counts_from_then() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    for _ in 0..20 {
        sim.borrow_mut().render(48_000);
        step(&mut svc, t0);
    }
    let origin = sim.borrow().origin;
    svc.edit(|p| {
        p.timer.enabled = true;
        p.timer.minutes = domain::training::TimerMinutes::new(1);
    });
    sim.borrow_mut().render(48_000);
    step(&mut svc, origin + Duration::from_secs(21));
    assert!(svc.is_playing(), "não para logo ao ligar");
    let left = svc
        .timer_remaining(origin + Duration::from_secs(21))
        .unwrap();
    assert!(left > Duration::from_secs(55), "{left:?}");
}

#[test]
fn only_current_generation_updates_internal_state() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    sim.borrow_mut().render(30_000);
    // Geração nova antes de drenar: os ticks da 1ª não mexem no snapshot nem no BPM.
    svc.edit(|p| p.bpm = Bpm::new(90.0));
    svc.load(quiet());
    step(&mut svc, t0);
    assert!(svc.mirror.resume_point(1).is_none());
    assert!(svc.mirror.last_tempo().is_none());
    let (fresh, _, _) = observed(&mut svc);
    assert!(
        fresh
            .iter()
            .any(|t| t.tick.kind == TickKind::Beat && t.tick.generation == 1)
    );
}

#[test]
fn stop_during_the_first_open_lets_the_stream_pause_and_take_the_voice() {
    let (mut svc, sim, t0) = service_with(16, false);
    svc.play(PlaybackMode::Meter);
    svc.stop();
    step(&mut svc, t0);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert!(
        sent(&sim, |c| matches!(c, EngineCommand::Stop)).is_empty(),
        "o motor novo já está parado: o Stop pendente é descartado"
    );
    let opens = sim.borrow().open_requests;
    svc.install_voice(voice(), t0);
    assert_eq!(sim.borrow().open_requests, opens + 1, "a voz entra já");
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert!(svc.voice_available());
    step(
        &mut svc,
        t0 + policies::IdlePolicy::PAUSE_AFTER + Duration::from_secs(1),
    );
    assert!(!sim.borrow().active, "pausa ociosa");
}

#[test]
fn stop_during_a_reopen_lets_the_stream_pause_and_take_the_voice() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 1);
    sim.borrow_mut().auto_open = false;
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    svc.stop();
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    assert!(svc.engine_idle(t0), "nada por confirmar");
    let opens = sim.borrow().open_requests;
    svc.install_voice(voice(), t0);
    assert_eq!(sim.borrow().open_requests, opens + 1);
    sim.borrow_mut().complete_open();
    step(&mut svc, t0);
    step(
        &mut svc,
        t0 + policies::IdlePolicy::PAUSE_AFTER + Duration::from_secs(1),
    );
    assert!(!sim.borrow().active);
}

#[test]
fn stop_in_flight_polls_quickly_and_is_given_up_after_500_ms() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    sim.borrow_mut().render(4800);
    step(&mut svc, t0);
    svc.stop();
    let deadline = step(&mut svc, t0).unwrap();
    assert!(deadline <= t0 + Duration::from_millis(20), "consulta curta");
    assert!(!svc.engine_idle(t0 + Duration::from_millis(100)));
    // O motor não processou o Stop (sem callback): dado como confirmado no prazo.
    step(&mut svc, t0 + EngineMirror::STOP_CONFIRM);
    assert!(svc.engine_idle(t0 + EngineMirror::STOP_CONFIRM));
}

#[test]
fn engine_stopping_by_itself_aborts_playback() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    sim.borrow_mut().render(4800);
    step(&mut svc, t0);
    let generation = svc.generation();
    sim.borrow_mut()
        .controls
        .push(ControlEvent::Stopped { generation });
    step(&mut svc, t0);
    assert!(!svc.is_playing(), "não fica “tocando” com o motor parado");
    assert!(svc.take_events().contains(&ServiceEvent::PlaybackAborted));
}

#[test]
fn giving_up_after_a_loss_closes_the_lost_stream() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    // Três reaberturas em 30 s; a 4ª perda logo depois desiste e o stream perdido não pode
    // seguir tocando.
    for _ in 0..3 {
        sim.borrow_mut().lose(LostReason::DeviceGone);
        step(&mut svc, t0);
        step(&mut svc, t0);
        assert_eq!(svc.phase(), &AudioPhase::Ready);
    }
    sim.borrow_mut().render(4800);
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    assert!(matches!(svc.phase(), AudioPhase::Failed(_)));
    assert!(svc.take_events().contains(&ServiceEvent::PlaybackAborted));
    let s = sim.borrow();
    assert!(!s.active && s.engine.is_none(), "stream fechado e pausado");
    assert!(s.requests.ends_with(&["close"]));
}

#[test]
fn notify_is_not_cut_by_the_voice_reopen() {
    let (mut svc, sim, t0) = service(16);
    svc.edit(|p| {
        p.timer.enabled = true;
        p.timer.minutes = domain::training::TimerMinutes::new(1);
    });
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    sim.borrow_mut().render(4800);
    step(&mut svc, t0);
    svc.install_voice(voice(), t0);
    let opens = sim.borrow().open_requests;
    let at = sim.borrow().origin + Duration::from_secs(61);
    step(&mut svc, at);
    assert_eq!(sent(&sim, |c| matches!(c, EngineCommand::Notify)).len(), 1);
    sim.borrow_mut().render(256);
    let deadline = step(&mut svc, at).unwrap();
    assert_eq!(sim.borrow().open_requests, opens, "o aviso ainda soa");
    assert!(deadline <= at + EngineMirror::EFFECT_TAIL, "prazo agendado");
    step(&mut svc, at + Duration::from_millis(499));
    assert_eq!(sim.borrow().open_requests, opens);
    step(&mut svc, at + EngineMirror::EFFECT_TAIL);
    assert_eq!(sim.borrow().open_requests, opens + 1);
}

#[test]
fn every_start_gets_a_new_seed_even_when_resuming() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 2);
    sim.borrow_mut().lose(LostReason::DeviceGone);
    step(&mut svc, t0);
    step(&mut svc, t0);
    let seeds = seeds(&sim);
    assert_eq!(seeds.len(), 2);
    assert_ne!(seeds[0], seeds[1], "retomada com semente nova");
}

#[test]
fn no_quick_resend_while_the_stream_opens() {
    let (mut svc, _sim, t0) = service_with(16, false);
    svc.preview(SoundKind::Beep, domain::Pitch::Mid, t0);
    assert_eq!(
        step(&mut svc, t0),
        Some(t0 + CommandQueue::PREVIEW_EXPIRY),
        "só a expiração do Preview, sem reenvio a cada 20 ms"
    );
}

/// Partida com a voz pronta em 1 s: o dispositivo é ativado uma vez só, já com a voz; até
/// ela chegar, a espera (2 s) é um prazo, e trocar a saída não abre (A13-1).
#[test]
fn the_first_open_waits_for_the_voice_and_takes_it() {
    let (mut svc, sim, t0) = service_awaiting_voice();
    assert_eq!(
        step(&mut svc, t0),
        Some(t0 + StreamSupervisor::VOICE_WAIT),
        "a espera da voz entra nos prazos"
    );
    svc.select_output(Some("outro".into()), domain::BufferMargin::Auto);
    let t1 = t0 + Duration::from_secs(1);
    step(&mut svc, t1);
    assert_eq!(opens(&sim), 0, "ainda espera a voz");
    assert_eq!(*svc.phase(), AudioPhase::Opening);
    svc.install_voice(voice(), t1);
    assert!(svc.voice_pending(), "na abertura que a leva");
    step(&mut svc, t1);
    assert_eq!(opens(&sim), 1, "uma única abertura");
    assert!(svc.voice_available() && !svc.voice_pending());
    step(&mut svc, t0 + Duration::from_secs(5));
    assert_eq!(opens(&sim), 1);
}

/// Play antes da voz abre na hora e toca; a voz pronta tocando entra ao parar (A13-1).
#[test]
fn play_before_the_voice_opens_at_once_and_the_voice_enters_at_the_stop() {
    let (mut svc, sim, t0) = service_awaiting_voice();
    step(&mut svc, t0);
    svc.play(PlaybackMode::Meter);
    assert_eq!(opens(&sim), 1, "o Play não espera a voz");
    step(&mut svc, t0);
    play_until_bar(&mut svc, &sim, t0, 1);
    let (fresh, stale, _) = observed(&mut svc);
    assert!(
        fresh.iter().any(|t| t.tick.generation == 1) && stale.is_empty(),
        "os ticks do stream que toca vão ao visual"
    );
    svc.install_voice(voice(), t0);
    assert_eq!(opens(&sim), 1, "tocando, a voz espera o motor parar");
    assert!(svc.voice_pending() && !svc.voice_available());
    svc.stop();
    step(&mut svc, t0);
    sim.borrow_mut().render(256);
    step(&mut svc, t0);
    step(&mut svc, t0);
    assert_eq!(opens(&sim), 2);
    assert!(svc.voice_available());
}

/// A síntese que falha não deixa a 1ª abertura esperando o prazo (A13-1).
#[test]
fn a_failed_voice_opens_at_once() {
    let (mut svc, sim, t0) = service_awaiting_voice();
    step(&mut svc, t0);
    svc.voice_unavailable();
    assert_eq!(opens(&sim), 1);
    step(&mut svc, t0);
    assert!(svc.stream().is_some() && !svc.voice_available());
    svc.voice_unavailable();
    assert_eq!(opens(&sim), 1, "a abertura já saiu");
}

/// A voz que demora mais que a espera: abre sem ela no prazo; a voz entra depois, com o
/// motor parado (A13-1).
#[test]
fn the_voice_wait_expires_and_opens_without_it() {
    let (mut svc, sim, t0) = service_awaiting_voice();
    step(
        &mut svc,
        t0 + StreamSupervisor::VOICE_WAIT - Duration::from_millis(1),
    );
    assert_eq!(opens(&sim), 0);
    let due = t0 + StreamSupervisor::VOICE_WAIT;
    step(&mut svc, due);
    assert_eq!(opens(&sim), 1, "prazo vencido");
    assert!(svc.stream().is_some() && !svc.voice_available());
    svc.install_voice(voice(), due);
    step(&mut svc, due);
    assert_eq!(opens(&sim), 2, "parado, a voz entra já");
    assert!(svc.voice_available());
}

#[test]
fn the_port_deadline_is_scheduled() {
    let (mut svc, sim, t0) = service(16);
    step(&mut svc, t0);
    let at = t0 + Duration::from_secs(4);
    sim.borrow_mut().deadline = Some(at);
    assert_eq!(
        step(&mut svc, t0),
        Some(at),
        "parado, só o prazo da porta (thread de controle sem resposta)"
    );
}
