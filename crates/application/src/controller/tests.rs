use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone};

use super::*;
use crate::metronome::AudioPhase;
use crate::ports::{FileJob, LoadOutcome, LostReason, ReadOnlyReason};
use crate::testing::{
    FakeClock, FakeDialogs, FakeExporter, FakeFiles, FakeShell, FakeVoiceSource, MemoryRepository,
    SimState, SimulatedAudioPort, read_only_outcome,
};
use domain::{Bpm, PlaybackMode, PracticeLog, SessionMode, SetlistLibrary};

struct Harness {
    ctl: AppController,
    sim: Rc<RefCell<SimState>>,
    state_saves: Rc<RefCell<Vec<AppState>>>,
    history_saves: Rc<RefCell<Vec<PracticeLog>>>,
    setlist_saves: Rc<RefCell<Vec<SetlistLibrary>>>,
    settings_saves: Rc<RefCell<Vec<AppSettings>>>,
    history_fail: Rc<RefCell<Option<String>>>,
    dialog_answer: Rc<RefCell<Option<PathBuf>>>,
    dialog_requests: Rc<RefCell<Vec<DialogRequest>>>,
    texts: Rc<RefCell<Vec<(PathBuf, String)>>>,
    written: Rc<RefCell<Vec<FileJob>>>,
    files_fail: Rc<RefCell<Option<String>>>,
    next_import: Rc<RefCell<Option<Result<domain::ImportParse, String>>>>,
    dialog_fail: Rc<RefCell<Option<String>>>,
    clock: Rc<RefCell<DateTime<Local>>>,
    t0: Instant,
}

#[derive(Default)]
struct Options {
    history: Option<LoadOutcome<PracticeLog>>,
    voice_after: Option<u32>,
    /// Capacidade da fila de comandos do áudio simulado (64 se `None`).
    capacity: Option<usize>,
    /// `settings.json` lido (ausente se `None`).
    settings: Option<AppSettings>,
    /// `state.json` lido (um estado sem contagem se `None`).
    state: Option<LoadOutcome<AppState>>,
    /// `setlists.json` lido (ausente se `None`).
    setlists: Option<LoadOutcome<SetlistLibrary>>,
}

fn harness() -> Harness {
    harness_with(Options::default())
}

fn harness_with(options: Options) -> Harness {
    let (port, sim) = SimulatedAudioPort::new(options.capacity.unwrap_or(64));
    let settings = MemoryRepository::<AppSettings>::new("settings.json", options.settings);
    let state_repo = match options.state {
        Some(outcome) => MemoryRepository::with_outcome("state.json", outcome),
        None => {
            let mut state = AppState::default();
            state.current.count_in = false;
            MemoryRepository::new("state.json", Some(state))
        }
    };
    let setlists = match options.setlists {
        Some(outcome) => MemoryRepository::with_outcome("setlists.json", outcome),
        None => MemoryRepository::<SetlistLibrary>::new("setlists.json", None),
    };
    let history = match options.history {
        Some(outcome) => MemoryRepository::with_outcome("history.json", outcome),
        None => MemoryRepository::<PracticeLog>::new("history.json", None),
    };
    let (state_saves, history_saves, setlist_saves, settings_saves, history_fail) = (
        Rc::clone(&state_repo.saved),
        Rc::clone(&history.saved),
        Rc::clone(&setlists.saved),
        Rc::clone(&settings.saved),
        Rc::clone(&history.fail),
    );
    let dialogs = FakeDialogs::default();
    let dialog_answer = Rc::clone(&dialogs.answer);
    let dialog_fail = Rc::clone(&dialogs.fail);
    let dialog_requests = Rc::clone(&dialogs.requests);
    let files = FakeFiles::default();
    let (texts, written, files_fail, next_import) = (
        Rc::clone(&files.texts),
        Rc::clone(&files.written),
        Rc::clone(&files.fail),
        Rc::clone(&files.next_import),
    );
    let (clock, clock_now) = FakeClock::at(2026, 11, 21, 20);
    let voice: Box<dyn VoiceSource> = match options.voice_after {
        Some(n) => Box::new(FakeVoiceSource::new(n)),
        None => Box::new(crate::voice::NoVoice::new("sem voz nos testes")),
    };
    let deps = AppDeps {
        audio: Box::new(port),
        repositories: Repositories {
            settings: Box::new(settings),
            state: Box::new(state_repo),
            setlists: Box::new(setlists),
            history: Box::new(history),
        },
        dialogs: Box::new(dialogs),
        files: Box::new(files),
        exporter: Box::new(FakeExporter),
        clock: Box::new(clock),
        shell: Box::new(FakeShell::default()),
        voice,
        data_dir: PathBuf::from("C:/dados"),
        seed: 77,
    };
    let t0 = Instant::now();
    let ctl = AppController::new(deps, t0);
    Harness {
        ctl,
        sim,
        state_saves,
        history_saves,
        setlist_saves,
        settings_saves,
        history_fail,
        dialog_answer,
        dialog_requests,
        texts,
        written,
        files_fail,
        next_import,
        dialog_fail,
        clock: clock_now,
        t0,
    }
}

impl Harness {
    fn tick(&mut self, at: Instant) -> Option<Instant> {
        self.ctl.update(at)
    }

    /// Avança o áudio simulado em `secs` segundos, chamando `update` a cada 0,5 s.
    fn play_for(&mut self, from: Instant, secs: u64) -> Instant {
        let mut now = from;
        for _ in 0..secs * 2 {
            self.sim.borrow_mut().render(24_000);
            now += Duration::from_millis(500);
            self.tick(now);
        }
        now
    }

    fn first_item(&self, index: usize) -> ItemRef {
        let lib = self.ctl.library.library();
        let s = &lib.setlists()[0];
        ItemRef {
            setlist: s.id,
            item: s.items[index].id,
        }
    }

    fn has_notice(&self, text: &str) -> bool {
        self.notice_count(text) > 0
    }

    fn notice_count(&self, text: &str) -> usize {
        self.ctl
            .notices
            .list()
            .iter()
            .filter(|n| n.text.contains(text))
            .count()
    }

    /// Toca por `secs` e para (a sessão fecha no Stop).
    fn practice_for(&mut self, from: Instant, secs: u64) -> Instant {
        self.ctl
            .dispatch(AppAction::Play(PlaybackMode::Meter), from);
        self.tick(from);
        let now = self.play_for(from, secs);
        self.ctl.dispatch(AppAction::Stop, now);
        now
    }

    /// Perde o stream seguidas vezes até o orçamento de reaberturas acabar (falha do
    /// áudio).
    fn fail_audio(&mut self, now: Instant) {
        for _ in 0..10 {
            self.sim.borrow_mut().lose(LostReason::DeviceGone);
            self.tick(now);
            if matches!(self.ctl.metronome.phase(), AudioPhase::Failed(_)) {
                return;
            }
            self.tick(now);
        }
        panic!("o áudio não falhou");
    }
}

#[test]
fn first_run_creates_sample_library_and_saves_it() {
    let mut h = harness();
    assert_eq!(h.ctl.library.library().setlists().len(), 1);
    h.tick(h.t0 + Duration::from_secs(2));
    assert_eq!(h.setlist_saves.borrow().len(), 1);
}

#[test]
fn draft_edit_marks_state_once_and_unchanged_draft_does_nothing() {
    let mut h = harness();
    let mut draft = h.ctl.metronome.preset().clone();
    h.ctl
        .dispatch(AppAction::EditPreset(Box::new(draft.clone())), h.t0);
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    assert!(h.state_saves.borrow().is_empty());
    draft.bpm = Bpm::new(133.0);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), h.t0);
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    assert_eq!(h.state_saves.borrow().len(), 1);
    assert_eq!(h.state_saves.borrow()[0].current.bpm.rounded(), 133);
}

#[test]
fn no_op_actions_do_not_save_state() {
    let mut h = harness();
    let numerator = h.ctl.metronome.preset().measure().num();
    h.ctl.dispatch(AppAction::SetNumerator(numerator), h.t0);
    h.ctl.dispatch(AppAction::Tap, h.t0);
    h.ctl.dispatch(
        AppAction::DeleteItem(ItemRef {
            setlist: 1,
            item: 2,
        }),
        h.t0,
    );
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    assert!(h.state_saves.borrow().is_empty());
    h.ctl.dispatch(AppAction::SetScreen("pratica".into()), h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    h.tick(h.t0 + Duration::from_secs(4));
    assert_eq!(h.state_saves.borrow().len(), 1);
}

#[test]
fn loading_another_item_while_playing_splits_the_session() {
    let mut h = harness();
    let a = h.first_item(0);
    let b = h.first_item(1);
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    h.tick(h.t0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let gen1 = h.ctl.metronome.generation();
    let now = h.play_for(h.t0, 40);
    h.ctl.dispatch(AppAction::LoadItem(b), now);
    assert_eq!(h.ctl.metronome.generation(), gen1 + 1);
    let now = h.play_for(now, 40);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let log = history.last().unwrap();
    assert_eq!(log.entries().len(), 2);
    assert_eq!(log.entries()[0].item_id, Some(a.item));
    assert_eq!(log.entries()[1].item_id, Some(b.item));
}

#[test]
fn short_sessions_are_not_recorded() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 20);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    assert!(h.history_saves.borrow().is_empty());
}

#[test]
fn mode_switch_while_playing_closes_session() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 35);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Poly), now);
    let now = h.play_for(now, 35);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let modes: Vec<SessionMode> = history
        .last()
        .unwrap()
        .entries()
        .iter()
        .map(|e| e.mode)
        .collect();
    assert_eq!(modes.len(), 2);
    assert_eq!(modes[0], SessionMode::Free);
    assert!(matches!(modes[1], SessionMode::Poly { .. }));
}

/// O modo da sessão não fica congelado no Play: com o treinador ligado no Play e desligado
/// tocando, o pedaço seguinte é `Free`, na mesma execução (uma sessão só) (A7-3).
#[test]
fn turning_the_trainer_off_while_playing_records_the_next_piece_as_free() {
    let mut h = harness();
    let mut p = h.ctl.metronome.preset().clone();
    p.trainer.enabled = true;
    h.ctl.dispatch(AppAction::EditPreset(Box::new(p)), h.t0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 20);
    let mut off = h.ctl.metronome.preset().clone();
    off.trainer.enabled = false;
    h.ctl.dispatch(AppAction::EditPreset(Box::new(off)), now);
    let now = h.play_for(now, 20);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let log = history.last().expect("gravou");
    let entries = log.entries();
    let modes: Vec<SessionMode> = entries.iter().map(|e| e.mode).collect();
    assert_eq!(modes.len(), 2, "{modes:?}");
    assert!(matches!(modes[0], SessionMode::SpeedTrainer { .. }));
    assert_eq!(modes[1], SessionMode::Free);
    assert!(entries[0].run.is_some() && entries[0].run == entries[1].run);
    let today = h.ctl.clock.local_now().date_naive();
    assert_eq!(log.totals(domain::Period::All, today).sessions, 1);
}

#[test]
fn timer_end_closes_the_session_and_notifies() {
    let mut h = harness();
    let mut p = h.ctl.metronome.preset().clone();
    p.timer.enabled = true;
    p.timer.minutes = domain::training::TimerMinutes::new(1);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(p)), h.t0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 62);
    assert!(!h.ctl.metronome.is_playing());
    assert!(h.has_notice("Tempo do exercício concluído"));
    h.tick(now + Duration::from_secs(2));
    assert_eq!(h.history_saves.borrow().last().unwrap().entries().len(), 1);
}

#[test]
fn stop_during_reopen_closes_session_at_stop_time() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 40);
    h.sim.borrow_mut().auto_open = false;
    let mut settings = h.ctl.settings.settings().clone();
    settings.audio.margin = domain::BufferMargin::Frames512;
    h.ctl
        .dispatch(AppAction::EditSettings(Box::new(settings)), now);
    h.tick(now);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.sim.borrow_mut().complete_open();
    h.tick(now + Duration::from_secs(30));
    h.tick(now + Duration::from_secs(32));
    let history = h.history_saves.borrow();
    let entries = history.last().unwrap().entries().to_vec();
    assert_eq!(entries.len(), 1);
    assert!(
        entries[0].secs <= 41,
        "fim no horário do Stop: {}",
        entries[0].secs
    );
}

#[test]
fn import_is_parsed_off_ui_and_reports_ignored_items() {
    let mut h = harness();
    let path = PathBuf::from("C:/x.json");
    let exported = serde_json::to_string(&h.ctl.library.library().setlists()[0]).unwrap();
    let with_junk = format!("[{exported}, \"lixo\"]");
    h.texts.borrow_mut().push((path.clone(), with_junk));
    *h.dialog_answer.borrow_mut() = Some(path);
    h.ctl.dispatch(AppAction::ImportSetlists, h.t0);
    h.tick(h.t0);
    h.tick(h.t0);
    assert_eq!(h.ctl.library.library().setlists().len(), 2);
    assert!(h.has_notice("importados; 1 ignorado"));
    assert!(matches!(h.written.borrow()[0], FileJob::ReadImport { .. }));
}

#[test]
fn backup_saves_pending_then_copies_files_from_disk() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::NudgeBpm(3), h.t0);
    h.tick(h.t0);
    *h.dialog_answer.borrow_mut() = Some(PathBuf::from("C:/backup"));
    h.ctl.dispatch(AppAction::Backup, h.t0);
    h.tick(h.t0);
    assert_eq!(
        h.state_saves.borrow().len(),
        1,
        "o estado pendente foi gravado antes"
    );
    let written = h.written.borrow();
    let FileJob::Backup { copies, files, .. } = &written[0] else {
        panic!("esperava backup")
    };
    assert_eq!(copies.len(), 4);
    assert!(files.is_empty());
    drop(written);
    h.tick(h.t0);
    assert!(h.has_notice("Backup concluído"));
}

#[test]
fn backup_takes_failed_files_from_memory() {
    let mut h = harness();
    *h.history_fail.borrow_mut() = Some("disco cheio".into());
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 35);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    assert!(h.has_notice("Não foi possível salvar history.json"));
    *h.dialog_answer.borrow_mut() = Some(PathBuf::from("C:/backup"));
    h.ctl.dispatch(AppAction::Backup, now);
    h.tick(now + Duration::from_secs(3));
    let written = h.written.borrow();
    let Some(FileJob::Backup { copies, files, .. }) = written.last() else {
        panic!("esperava backup")
    };
    assert_eq!(
        files.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        vec!["history.json"]
    );
    assert_eq!(copies.len(), 3);
}

#[test]
fn save_failures_retry_a_few_times_then_stop() {
    let mut h = harness();
    *h.history_fail.borrow_mut() = Some("negado".into());
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let mut now = h.play_for(h.t0, 35);
    h.ctl.dispatch(AppAction::Stop, now);
    for _ in 0..40 {
        now += Duration::from_secs(10);
        h.tick(now);
    }
    assert!(h.has_notice("ficam só na memória"));
    assert!(
        h.tick(now)
            .is_none_or(|d| d > now + Duration::from_secs(60)),
        "sem novas tentativas"
    );
}

#[test]
fn restore_defaults_reports_after_the_backup_job() {
    let mut h = harness();
    *h.files_fail.borrow_mut() = Some("sem espaço".into());
    let mut s = h.ctl.settings.settings().clone();
    s.visual_offset_ms = domain::settings::VisualOffsetMs::new(40);
    h.ctl.dispatch(AppAction::EditSettings(Box::new(s)), h.t0);
    h.ctl.dispatch(AppAction::RestoreDefaults, h.t0);
    assert!(!h.has_notice("restauradas"), "só depois do resultado");
    h.tick(h.t0);
    assert!(h.has_notice("a cópia das anteriores falhou"));
    assert_eq!(h.ctl.settings.settings(), &AppSettings::default());
    h.tick(h.t0 + Duration::from_secs(2));
    assert_eq!(
        h.settings_saves.borrow().last(),
        Some(&AppSettings::default())
    );
}

#[test]
fn read_only_file_is_never_saved_and_is_listed() {
    let mut h = harness_with(Options {
        history: Some(read_only_outcome(
            PracticeLog::default(),
            ReadOnlyReason::Unreadable,
        )),
        ..Options::default()
    });
    assert_eq!(
        h.ctl.view(h.t0).read_only_files,
        &[(FileKind::History, ReadOnlyReason::Unreadable)]
    );
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 35);
    h.ctl.shutdown(now);
    assert!(h.history_saves.borrow().is_empty());
}

#[test]
fn shutdown_closes_the_session_and_saves_everything() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 35);
    h.ctl
        .dispatch(AppAction::SetScreen("treinador".into()), now);
    h.ctl.shutdown(now);
    assert_eq!(h.history_saves.borrow().last().unwrap().entries().len(), 1);
    assert_eq!(h.state_saves.borrow().last().unwrap().screen, "treinador");
}

#[test]
fn notes_edit_updates_library_and_loaded_preset() {
    let mut h = harness();
    let a = h.first_item(0);
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    h.ctl
        .dispatch(AppAction::EditItemNotes(a, "foco no polegar".into()), h.t0);
    assert_eq!(
        h.ctl.library.item(a).unwrap().preset.notes,
        "foco no polegar"
    );
    assert_eq!(h.ctl.metronome.preset().notes, "foco no polegar");
}

/// Sair do setlist descarrega o item, mantém o preset corrente e grava o estado (Q3).
#[test]
fn leave_setlist_keeps_the_preset_and_saves_the_state() {
    let mut h = harness();
    let a = h.first_item(0);
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    h.ctl.dispatch(AppAction::NudgeBpm(3), h.t0);
    let preset = h.ctl.metronome.preset().clone();
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    let saves = h.state_saves.borrow().len();
    h.ctl.dispatch(AppAction::LeaveSetlist, h.t0);
    assert_eq!(h.ctl.library.loaded(), None);
    assert_eq!(
        *h.ctl.metronome.preset(),
        preset,
        "segue com os valores atuais"
    );
    let now = h.t0 + Duration::from_secs(2);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let saved = h.state_saves.borrow();
    assert_eq!(saved.len(), saves + 1, "grava o estado");
    assert_eq!(saved.last().unwrap().loaded, None);
    assert_eq!(saved.last().unwrap().current, preset);
    drop(saved);
    h.ctl.dispatch(AppAction::StepItem(1), now);
    assert_eq!(h.ctl.library.loaded(), None, "sem item, sem navegar");
}

#[test]
fn step_item_and_toggle_play() {
    let mut h = harness();
    let (a, b) = (h.first_item(0), h.first_item(1));
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    h.ctl.dispatch(AppAction::StepItem(1), h.t0);
    assert_eq!(h.ctl.library.loaded(), Some(b));
    h.ctl.dispatch(AppAction::StepItem(-1), h.t0);
    h.ctl.dispatch(AppAction::StepItem(-1), h.t0);
    assert_eq!(h.ctl.library.loaded(), Some(a), "sem dar a volta");
    h.ctl
        .dispatch(AppAction::TogglePlay(Some(PlaybackMode::Poly)), h.t0);
    assert!(h.ctl.metronome.is_playing());
    assert_eq!(h.ctl.metronome.preset().mode, PlaybackMode::Poly);
    h.ctl.dispatch(AppAction::TogglePlay(None), h.t0);
    assert!(!h.ctl.metronome.is_playing());
}

/// Harness com o preset em `num`/8 na figura (♪ = 180), com ou sem treinador, já gravado
/// (as contagens de gravação começam do zero).
fn eighths(num: u8, trainer: bool) -> Harness {
    let mut h = harness();
    let mut p = domain::Preset::named("Colcheias", 180.0, num, 8, domain::Subdivision::Quarter);
    p.count_in = false;
    p.trainer.enabled = trainer;
    p.trainer.target = Bpm::new(210.0);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(p)), h.t0);
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    h.state_saves.borrow_mut().clear();
    h
}

/// `Update`s enviados com o pulso dado.
fn updates_with(h: &Harness, pulse: domain::Pulse) -> Vec<engine::EngineConfig> {
    h.sim
        .borrow()
        .sent
        .iter()
        .filter_map(|c| match c {
            engine::EngineCommand::Update(cfg) if cfg.meter.pulse() == pulse => Some(*cfg),
            _ => None,
        })
        .collect()
}

/// Trocar o pulso tocando sem treinador: um `Update` com o pulso novo e o BPM convertido
/// (♪ = 180 → ♩. = 60), e o estado marcado uma vez (A5-3).
#[test]
fn pulse_change_while_playing_without_the_trainer_updates_once() {
    let mut h = eighths(6, false);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 1);
    let mut draft = h.ctl.metronome.preset().clone();
    draft.set_pulse(domain::Pulse::Dotted);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), now);
    let now = h.play_for(now, 3);
    let preset = h.ctl.metronome.preset();
    assert_eq!(
        (preset.measure().pulse(), preset.bpm.value()),
        (domain::Pulse::Dotted, 60.0)
    );
    let sent = updates_with(&h, domain::Pulse::Dotted);
    assert_eq!(sent.len(), 1, "um Update");
    assert_eq!((sent[0].beats(), sent[0].bpm), (2, 60.0));
    h.tick(now + Duration::from_secs(3));
    assert_eq!(h.state_saves.borrow().len(), 1);
    assert!(!h.has_notice("treinador"));
}

/// Com o treinador tocando, a troca de pulso é edição de BPM: recusada inteira (pulso, BPM
/// e alvo ficam), nenhum `Update`, um aviso só (X5-1).
#[test]
fn pulse_change_with_the_trainer_playing_is_refused_once() {
    let mut h = eighths(6, true);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 1);
    let version = h.ctl.view(now).preset_version;
    assert!(
        h.ctl.view(now).trainer_locked,
        "a tela desabilita a linha Pulso"
    );
    let mut draft = h.ctl.metronome.preset().clone();
    draft.set_pulse(domain::Pulse::Dotted);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), now);
    let now = h.play_for(now, 3);
    let preset = h.ctl.metronome.preset();
    assert_eq!(
        (
            preset.measure().pulse(),
            preset.bpm.value(),
            preset.trainer.target.value()
        ),
        (domain::Pulse::Figure, 180.0, 210.0)
    );
    assert_eq!(
        h.ctl.view(now).preset_version,
        version,
        "o rascunho recarrega o mesmo"
    );
    assert!(updates_with(&h, domain::Pulse::Dotted).is_empty());
    assert_eq!(h.notice_count("treinador controla"), 1);
    h.tick(now + Duration::from_secs(3));
    assert!(h.state_saves.borrow().is_empty());
}

/// Numerador com o treinador tocando: de 3/8 para 6/8 (mesma figura) o domain entraria no
/// pontuado convertendo o BPM, então é recusado como a troca de pulso; 7/8 → 5/8 (sem
/// conversão) vale (A5-3).
#[test]
fn numerator_that_converts_the_bpm_is_refused_while_the_trainer_plays() {
    let mut h = eighths(3, true);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    h.ctl.dispatch(AppAction::SetNumerator(6), h.t0);
    let preset = h.ctl.metronome.preset();
    assert_eq!(
        (preset.measure().signature().label(), preset.bpm.value()),
        ("3/8".to_owned(), 180.0)
    );
    assert_eq!(h.notice_count("treinador controla"), 1);
    h.ctl.dispatch(AppAction::SetNumerator(5), h.t0);
    assert_eq!(h.ctl.metronome.preset().measure().num(), 5);
    assert_eq!(h.notice_count("treinador controla"), 1, "sem aviso novo");
}

/// Parado, o mesmo numerador entra no pontuado convertendo o BPM (♪ = 180 → ♩. = 60); e
/// `SetNumerator(6)` num 6/8 na figura não muda nada.
#[test]
fn numerator_keys_follow_the_domain_rule() {
    let mut h = eighths(3, false);
    h.ctl.dispatch(AppAction::SetNumerator(6), h.t0);
    let preset = h.ctl.metronome.preset();
    assert_eq!(
        (preset.measure().pulse(), preset.bpm.value()),
        (domain::Pulse::Dotted, 60.0)
    );
    let mut h = eighths(6, false);
    let version = h.ctl.view(h.t0).preset_version;
    h.ctl.dispatch(AppAction::SetNumerator(6), h.t0);
    assert_eq!(h.ctl.view(h.t0).preset_version, version);
    assert_eq!(
        h.ctl.metronome.preset().measure().pulse(),
        domain::Pulse::Figure
    );
    h.tick(h.t0 + Duration::from_secs(4));
    assert!(h.state_saves.borrow().is_empty());
}

/// Com a troca de pulso pendente (o motor ainda soa ♪ = 180 até a virada), as telas
/// mostram o BPM do preset (♩. = 60) e o `VisualState` traz a fórmula que soa; depois da
/// virada, o que soa (X5-3).
#[test]
fn shown_bpm_uses_the_preset_while_the_pulse_change_is_pending() {
    let mut h = eighths(6, false);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    // Compasso de 2 s (6 colcheias a 180): a troca entra no meio do compasso 0.
    let now = h.play_for(h.t0, 1);
    let mut draft = h.ctl.metronome.preset().clone();
    draft.set_pulse(domain::Pulse::Dotted);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), now);
    // Até o fim do compasso 0 (2 s): o tick do compasso 1 ainda não soou.
    let now = h.play_for(now, 1);
    let view = h.ctl.view(now);
    assert_eq!(
        view.visual.meter.pulse(),
        domain::Pulse::Figure,
        "ainda soa ♪"
    );
    assert_eq!(view.sounding_bpm(), None);
    assert_eq!(view.shown_bpm(), Bpm::new(60.0));
    let now = h.play_for(now, 1);
    let view = h.ctl.view(now);
    assert_eq!(view.visual.meter.pulse(), domain::Pulse::Dotted);
    assert_eq!(view.sounding_bpm(), Some(Bpm::new(60.0)));
}

/// Uma troca que não converte o número (4/4 → 6/8 ♩., outra figura) segue mostrando o BPM
/// que soa até a virada, com a fórmula de antes no `VisualState` (A6-5).
#[test]
fn sounding_bpm_stays_with_a_pending_change_that_keeps_the_number() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    // 4/4 a 120: compasso de 2 s; a troca entra no meio do compasso 0.
    let now = h.play_for(h.t0, 1);
    let mut draft = h.ctl.metronome.preset().clone();
    draft.choose_signature(domain::TimeSignature::new(6, 8));
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), now);
    let preset = h.ctl.metronome.preset();
    assert_eq!(
        (preset.measure().pulse(), preset.bpm.value()),
        (domain::Pulse::Dotted, 120.0)
    );
    h.tick(now);
    let view = h.ctl.view(now);
    assert_eq!(view.visual.meter.signature().den(), 4, "ainda soa 4/4");
    assert_eq!(view.sounding_bpm(), Some(Bpm::new(120.0)));
}

/// De ponta a ponta: 6/8 ♩. tocando, o pulso trocado tocando e Stop → duas entradas da
/// mesma execução (♩. e ♪, com o denominador), gravadas juntas embora cada pedaço tenha
/// menos de 30 s; o contador “Sessão” não zera na troca; o alvo do treinador do preset vai
/// junto com o pulso (A6-5, A6-1).
#[test]
fn pulse_change_while_playing_records_both_pieces_of_the_run() {
    let mut h = eighths(6, false);
    let mut draft = h.ctl.metronome.preset().clone();
    draft.set_pulse(domain::Pulse::Dotted);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), h.t0);
    assert_eq!(h.ctl.metronome.preset().trainer.target.value(), 70.0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 25);
    let since = h.ctl.view(now).session_since;
    assert!(since.is_some());
    let mut draft = h.ctl.metronome.preset().clone();
    draft.set_pulse(domain::Pulse::Figure);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(draft)), now);
    let preset = h.ctl.metronome.preset();
    assert_eq!(
        (preset.bpm.value(), preset.trainer.target.value()),
        (180.0, 210.0),
        "BPM e alvo convertidos"
    );
    let now = h.play_for(now, 25);
    assert_eq!(h.ctl.view(now).session_since, since, "o contador não zera");
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let entries = history.last().expect("gravou").entries();
    let summary: Vec<(domain::Pulse, u8, f64)> = entries
        .iter()
        .map(|e| (e.pulse, e.den, e.bpm_start.value()))
        .collect();
    assert_eq!(
        summary,
        vec![
            (domain::Pulse::Dotted, 8, 60.0),
            (domain::Pulse::Figure, 8, 180.0)
        ]
    );
    assert!(entries.iter().all(|e| e.secs < 30), "pedaços curtos");
    assert!(entries.iter().map(|e| e.secs).sum::<u32>() >= 49);
    assert!(entries.iter().all(|e| e.mode == SessionMode::Free));
}

#[test]
fn trainer_locked_bpm_edit_shows_notice() {
    let mut h = harness();
    let mut p = h.ctl.metronome.preset().clone();
    p.trainer.enabled = true;
    h.ctl.dispatch(AppAction::EditPreset(Box::new(p)), h.t0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.ctl.dispatch(AppAction::NudgeBpm(5), h.t0);
    assert!(h.has_notice("treinador"));
    let bpm = h.ctl.metronome.preset().bpm;
    h.ctl.dispatch(AppAction::Tap, h.t0);
    assert_eq!(h.ctl.metronome.preset().bpm, bpm);
}

#[test]
fn save_preset_without_loaded_item_creates_my_presets() {
    let mut h = harness();
    h.ctl.dispatch(
        AppAction::SavePreset {
            name: "Novo".into(),
            target: SaveTarget::NewIn(None),
        },
        h.t0,
    );
    let lib = h.ctl.library.library();
    assert!(
        lib.setlists()
            .iter()
            .any(|s| s.name == crate::library::MY_PRESETS)
    );
    assert!(h.ctl.library.loaded().is_some());
    assert_eq!(h.ctl.metronome.preset().name, "Novo");
}

#[test]
fn save_preset_to_a_missing_item_changes_nothing() {
    let mut h = harness();
    let before = h.ctl.metronome.preset().name.clone();
    h.ctl.dispatch(
        AppAction::SavePreset {
            name: "Outro".into(),
            target: SaveTarget::Update(ItemRef {
                setlist: 1,
                item: 2,
            }),
        },
        h.t0,
    );
    assert_eq!(h.ctl.metronome.preset().name, before);
    assert!(h.has_notice("nada foi salvo"));
}

#[test]
fn voice_is_installed_when_ready_and_reported_pending_before() {
    let mut h = harness_with(Options {
        voice_after: Some(2),
        ..Options::default()
    });
    assert!(h.ctl.view(h.t0).voice_pending);
    for _ in 0..4 {
        h.tick(h.t0);
    }
    let view = h.ctl.view(h.t0);
    assert!(!view.voice_pending);
    assert!(view.voice_available);
}

#[test]
fn update_returns_the_next_deadline() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::NudgeBpm(1), h.t0);
    let next = h.tick(h.t0).unwrap();
    assert!(
        next <= h.t0 + Duration::from_secs(2),
        "gravação do estado agendada"
    );
}

#[test]
fn resume_after_a_loss_keeps_the_session_and_the_timer() {
    let mut h = harness();
    let mut p = h.ctl.metronome.preset().clone();
    p.timer.enabled = true;
    p.timer.minutes = domain::training::TimerMinutes::new(1);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(p)), h.t0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 20);
    let (since, left) = {
        let view = h.ctl.view(now);
        (view.session_since, view.timer_remaining)
    };
    assert!(since.is_some());
    let generation = h.ctl.metronome.generation();
    h.sim.borrow_mut().lose(LostReason::DeviceGone);
    h.tick(now);
    h.tick(now);
    let view = h.ctl.view(now);
    assert_eq!(view.session_since, since, "a mesma sessão continua");
    assert_eq!(view.timer_remaining, left, "o timer não recomeça");
    let now = h.play_for(now, 45);
    assert!(
        !h.ctl.metronome.is_playing(),
        "o timer terminou no prazo original"
    );
    assert_eq!(h.ctl.metronome.generation(), generation);
    h.tick(now + Duration::from_secs(2));
    assert_eq!(h.history_saves.borrow().last().unwrap().entries().len(), 1);
}

#[test]
fn aborted_playback_closes_the_session() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 35);
    h.fail_audio(now);
    assert!(!h.ctl.metronome.is_playing());
    assert!(h.ctl.view(now).session_since.is_none(), "sessão fechada");
    assert!(
        h.ctl
            .notices
            .list()
            .iter()
            .any(|n| n.action == Some(NoticeAction::RetryAudio))
    );
    h.tick(now + Duration::from_secs(2));
    assert_eq!(h.history_saves.borrow().last().unwrap().entries().len(), 1);
}

#[test]
fn retry_replaces_the_failure_notice_with_reopening() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    h.fail_audio(h.t0);
    h.sim.borrow_mut().auto_open = false;
    h.ctl.dispatch(AppAction::RetryAudio, h.t0);
    h.tick(h.t0);
    assert!(h.has_notice("Reabrindo o áudio"));
    assert!(
        !h.ctl
            .notices
            .list()
            .iter()
            .any(|n| n.action == Some(NoticeAction::RetryAudio)),
        "o aviso de falha saiu"
    );
    h.sim.borrow_mut().complete_open();
    h.tick(h.t0);
    assert!(h.has_notice("Áudio reconectado"));
    assert!(!h.has_notice("Reabrindo"));
}

#[test]
fn midnight_is_a_deadline() {
    let mut h = harness();
    h.tick(h.t0 + Duration::from_secs(2));
    let now = h.t0 + Duration::from_secs(2);
    assert_eq!(
        h.tick(now),
        Some(now + Duration::from_secs(4 * 3600 + 1)),
        "parado e sem nada pendente, só a virada do dia (20:00 → 00:00)"
    );
    *h.clock.borrow_mut() = Local
        .with_ymd_and_hms(2026, 11, 21, 23, 59, 30)
        .single()
        .unwrap();
    assert_eq!(h.tick(now), Some(now + Duration::from_secs(31)));
}

#[test]
fn shutdown_saves_files_whose_retries_ran_out() {
    let mut h = harness();
    *h.history_fail.borrow_mut() = Some("negado".into());
    let mut now = h.practice_for(h.t0, 35);
    for _ in 0..40 {
        now += Duration::from_secs(10);
        h.tick(now);
    }
    assert!(h.has_notice("ficam só na memória"));
    assert!(h.history_saves.borrow().is_empty());
    *h.history_fail.borrow_mut() = None;
    h.ctl.shutdown(now);
    let saves = h.history_saves.borrow();
    assert_eq!(saves.len(), 1, "gravado no encerramento sem nova marca");
    assert_eq!(saves[0].entries().len(), 1);
}

#[test]
fn save_failures_keep_one_notice_per_file_and_clear_on_success() {
    let mut h = harness();
    *h.history_fail.borrow_mut() = Some("negado".into());
    let mut now = h.practice_for(h.t0, 35);
    for _ in 0..8 {
        now += Duration::from_secs(5);
        h.tick(now);
    }
    assert_eq!(h.notice_count("history.json"), 1, "um aviso, substituído");
    *h.history_fail.borrow_mut() = None;
    for _ in 0..30 {
        now += Duration::from_secs(5);
        h.tick(now);
    }
    assert_eq!(h.history_saves.borrow().len(), 1);
    assert_eq!(h.notice_count("history.json"), 0, "dispensado no sucesso");
}

#[test]
fn backup_takes_a_failed_file_from_memory_even_after_a_new_change() {
    let mut h = harness();
    *h.history_fail.borrow_mut() = Some("disco cheio".into());
    let now = h.practice_for(h.t0, 35);
    h.tick(now + Duration::from_secs(2));
    // Outra sessão marca o histórico de novo (zera as tentativas) antes do backup.
    let now = h.practice_for(now + Duration::from_secs(2), 35);
    h.tick(now);
    *h.dialog_answer.borrow_mut() = Some(PathBuf::from("C:/backup"));
    h.ctl.dispatch(AppAction::Backup, now);
    h.tick(now);
    let from_memory = |h: &Harness| {
        let written = h.written.borrow();
        let Some(FileJob::Backup { files, .. }) = written.last() else {
            panic!("esperava backup")
        };
        files.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()
    };
    assert_eq!(from_memory(&h), vec!["history.json".to_owned()]);
    // Gravado com sucesso, volta a ser copiado do disco.
    *h.history_fail.borrow_mut() = None;
    let later = now + Duration::from_secs(40);
    h.tick(later);
    h.ctl.dispatch(AppAction::Backup, later);
    h.tick(later);
    assert!(from_memory(&h).is_empty());
}

#[test]
fn empty_import_does_not_mark_the_setlists() {
    let mut h = harness();
    h.tick(h.t0 + Duration::from_secs(2));
    assert_eq!(h.setlist_saves.borrow().len(), 1, "exemplo da 1ª execução");
    *h.next_import.borrow_mut() = Some(Ok(domain::ImportParse::default()));
    *h.dialog_answer.borrow_mut() = Some(PathBuf::from("C:/vazio.json"));
    let now = h.t0 + Duration::from_secs(2);
    h.ctl.dispatch(AppAction::ImportSetlists, now);
    h.tick(now);
    h.tick(now);
    assert!(h.has_notice("Nenhum setlist importado."));
    h.tick(now + Duration::from_secs(5));
    assert_eq!(h.setlist_saves.borrow().len(), 1);
}

#[test]
fn dialog_that_fails_to_open_is_not_reported_as_busy() {
    let mut h = harness();
    *h.dialog_fail.borrow_mut() = Some("sem threads".into());
    h.ctl.dispatch(AppAction::Backup, h.t0);
    assert!(h.has_notice("Não foi possível abrir a janela de arquivo: sem threads"));
    assert!(!h.has_notice("Já há uma janela"));
    h.ctl.dispatch(AppAction::ImportSetlists, h.t0);
    h.ctl.dispatch(AppAction::ImportSetlists, h.t0);
    assert!(h.has_notice("Já há uma janela de arquivo aberta"));
}

#[test]
fn renaming_the_loaded_item_uses_the_name_the_library_kept() {
    let mut h = harness();
    let a = h.first_item(0);
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    h.ctl
        .dispatch(AppAction::RenameItem(a, "  Escalas  ".into()), h.t0);
    let kept = h.ctl.library.item(a).unwrap().preset.name.clone();
    assert_eq!(h.ctl.metronome.preset().name, kept);
    assert_eq!(kept, "Escalas");
}

#[test]
fn voice_ready_while_playing_is_pending_until_the_stop() {
    let mut h = harness_with(Options {
        voice_after: Some(0),
        ..Options::default()
    });
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 1);
    let view = h.ctl.view(now);
    assert!(
        view.voice_pending && !view.voice_available,
        "entra ao parar"
    );
    h.ctl.dispatch(AppAction::Stop, now);
    // Stop entregue → `Stopped` → reabertura com a voz → `Opened`.
    let now = h.play_for(now, 1);
    h.tick(now);
    let view = h.ctl.view(now);
    assert!(!view.voice_pending && view.voice_available);
}

/// Partida com a voz pronta em ~1 s: o dispositivo abre uma vez só, já com a voz (A13-1).
#[test]
fn startup_with_the_voice_ready_in_a_second_opens_once_with_it() {
    let mut h = harness_with(Options {
        voice_after: Some(2),
        ..Options::default()
    });
    for ms in [0, 500, 1000, 1500] {
        h.tick(h.t0 + Duration::from_millis(ms));
    }
    assert_eq!(h.sim.borrow().open_requests, 1);
    let view = h.ctl.view(h.t0 + Duration::from_secs(2));
    assert!(view.voice_available && !view.voice_pending);
    assert!(matches!(view.audio_phase, AudioPhase::Ready));
}

/// Tocando, o BPM que soa só vale depois de um tick da geração nova: depois de Stop +
/// Play, os ticks já agendados da geração anterior ainda aparecem, mas não contam como
/// “já soou” (U13-1).
#[test]
fn sounding_bpm_waits_for_a_tick_of_the_current_generation() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 1);
    // 1 s de áudio adiante: os ticks dele ficam agendados no relógio visual.
    h.sim.borrow_mut().render(48_000);
    h.tick(now);
    assert!(h.ctl.view(now).visual.has_sounded());
    h.ctl.dispatch(AppAction::Stop, now);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), now);
    let later = now + Duration::from_millis(600);
    h.tick(later);
    let view = h.ctl.view(later);
    assert!(view.visual.bpm > 0.0, "o tick antigo agendado soou");
    assert!(!view.visual.has_sounded());
    assert_eq!(view.sounding_bpm(), None, "a geração nova ainda não soou");
    let later = h.play_for(later, 2);
    let view = h.ctl.view(later);
    assert!(view.visual.has_sounded());
    assert_eq!(view.sounding_bpm(), Some(view.preset.bpm));
}

#[test]
fn restore_sample_recreates_the_deleted_example_once() {
    let mut h = harness();
    let sample = |h: &Harness| {
        h.ctl
            .view(h.t0)
            .library
            .setlists()
            .iter()
            .filter(|s| s.name == domain::SAMPLE_SETLIST)
            .map(|s| (s.id, s.items.len()))
            .collect::<Vec<_>>()
    };
    let [(id, 8)] = sample(&h)[..] else {
        panic!("exemplo da 1ª execução");
    };
    h.ctl.dispatch(AppAction::DeleteSetlist(id), h.t0);
    assert!(sample(&h).is_empty());
    h.ctl.dispatch(AppAction::RestoreSampleSetlist, h.t0);
    let restored = sample(&h);
    assert_eq!(restored.len(), 1);
    assert_ne!(restored[0].0, id, "setlist novo, com id novo");
    assert_eq!(restored[0].1, 8);
    assert!(h.has_notice("Setlist de exemplo restaurado"));
    h.tick(h.t0 + Duration::from_secs(2));
    assert!(
        h.setlist_saves.borrow().last().is_some_and(|l| l
            .setlists()
            .iter()
            .any(|s| s.name == domain::SAMPLE_SETLIST)),
        "a restauração é gravada"
    );
    h.ctl.dispatch(AppAction::RestoreSampleSetlist, h.t0);
    assert_eq!(sample(&h).len(), 1, "não duplica");
    assert!(h.has_notice("O setlist de exemplo já existe."));
}

#[test]
fn restored_sample_follows_count_in_for_new_presets() {
    let mut h = harness();
    let mut s = h.ctl.settings.settings().clone();
    s.behavior.count_in_default = false;
    h.ctl.dispatch(AppAction::EditSettings(Box::new(s)), h.t0);
    let id = h.ctl.view(h.t0).library.setlists()[0].id;
    h.ctl.dispatch(AppAction::DeleteSetlist(id), h.t0);
    h.ctl.dispatch(AppAction::RestoreSampleSetlist, h.t0);
    let view = h.ctl.view(h.t0);
    let restored = &view.library.setlists()[0];
    assert!(restored.items.iter().all(|i| !i.preset.count_in));
}

#[test]
fn view_versions_change_only_with_their_data() {
    let mut h = harness();
    let (preset, settings) = {
        let v = h.ctl.view(h.t0);
        (v.preset_version, v.settings_version)
    };
    let same = h.ctl.settings.settings().clone();
    h.ctl
        .dispatch(AppAction::EditSettings(Box::new(same)), h.t0);
    assert_eq!(h.ctl.view(h.t0).settings_version, settings, "sem mudança");
    let mut next = h.ctl.settings.settings().clone();
    next.visual_offset_ms = domain::settings::VisualOffsetMs::new(30);
    h.ctl
        .dispatch(AppAction::EditSettings(Box::new(next)), h.t0);
    let v = h.ctl.view(h.t0);
    assert_ne!(v.settings_version, settings);
    assert_eq!(v.preset_version, preset, "o preset não mudou");
    h.ctl.dispatch(AppAction::NudgeBpm(1), h.t0);
    assert_ne!(h.ctl.view(h.t0).preset_version, preset);
}

#[test]
fn shown_bpm_is_the_sounding_one_only_while_playing() {
    let mut h = harness();
    let view = h.ctl.view(h.t0);
    assert_eq!(view.sounding_bpm(), None);
    assert_eq!(view.shown_bpm(), view.preset.bpm);
    let draft = Bpm::new(77.0);
    assert_eq!(view.shown_bpm_or(draft), draft, "parado: o rascunho");
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 2);
    let view = h.ctl.view(now);
    let sounding = view.sounding_bpm().expect("tocando com ticks");
    assert_eq!(view.shown_bpm_or(draft), sounding, "tocando: o que soa");
}

#[test]
fn a_loss_then_an_invalidation_two_seconds_later_keeps_playing() {
    let mut h = harness();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 5);
    // Fone USB desconectado: reabre no padrão.
    h.sim.borrow_mut().lose(LostReason::DeviceGone);
    h.tick(now);
    let now = h.play_for(now, 2);
    // O Windows troca o padrão (ou o Bluetooth troca de perfil) logo em seguida.
    h.sim.borrow_mut().lose(LostReason::Invalidated);
    h.tick(now);
    let now = h.play_for(now, 2);
    assert!(h.ctl.metronome.is_playing());
    assert_eq!(h.ctl.metronome.phase(), &AudioPhase::Ready);
    assert!(
        !h.ctl
            .notices
            .list()
            .iter()
            .any(|n| n.action == Some(NoticeAction::RetryAudio)),
        "sem “Tentar novamente”"
    );
    assert!(h.sim.borrow().is_playing(), "{now:?}");
}

#[test]
fn selecting_an_output_after_a_failure_shows_reopening() {
    let mut h = harness();
    h.fail_audio(h.t0);
    assert!(
        h.ctl
            .notices
            .list()
            .iter()
            .any(|n| n.action == Some(NoticeAction::RetryAudio))
    );
    h.sim.borrow_mut().auto_open = false;
    let mut settings = h.ctl.settings.settings().clone();
    settings.audio.margin = domain::BufferMargin::Frames512;
    h.ctl
        .dispatch(AppAction::EditSettings(Box::new(settings)), h.t0);
    h.tick(h.t0);
    assert!(h.has_notice("Reabrindo o áudio"));
    assert!(
        !h.ctl
            .notices
            .list()
            .iter()
            .any(|n| n.action == Some(NoticeAction::RetryAudio)),
        "o aviso de falha saiu"
    );
}

#[test]
fn a_state_that_was_not_restored_is_saved_without_other_changes() {
    let mut settings = AppSettings::default();
    settings.behavior.restore_last = false;
    let saved = AppState {
        screen: "pratica".into(),
        ..AppState::default()
    };
    let mut h = harness_with(Options {
        settings: Some(settings),
        state: Some(LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(saved)
        }),
        ..Options::default()
    });
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    let saves = h.state_saves.borrow();
    assert_eq!(saves.len(), 1, "o disco passa a ter o estado da memória");
    assert_eq!(saves[0].screen, "");
}

#[test]
fn a_loaded_item_that_no_longer_exists_is_cleared_on_disk() {
    let saved = AppState {
        loaded: Some(ItemRef {
            setlist: 999,
            item: 999,
        }),
        ..AppState::default()
    };
    let mut h = harness_with(Options {
        state: Some(LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(saved)
        }),
        ..Options::default()
    });
    assert_eq!(h.ctl.library.loaded(), None);
    h.tick(h.t0 + Duration::from_secs(2));
    let saves = h.state_saves.borrow();
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0].loaded, None);
}

#[test]
fn a_file_recovered_from_the_backup_is_saved_once_without_other_changes() {
    let mut log = PracticeLog::default();
    let start = chrono::DateTime::parse_from_rfc3339("2026-11-20T21:15:00-03:00").unwrap();
    assert!(log.add(domain::HistoryEntry {
        start,
        secs: 600,
        item_id: None,
        exercise: "Livre".into(),
        mode: SessionMode::Free,
        bpm_start: Bpm::new(80.0),
        bpm_end: Bpm::new(80.0),
        bpm_max: Bpm::new(80.0),
        pulse: domain::Pulse::Figure,
        den: 4,
        run: None,
    }));
    let mut h = harness_with(Options {
        history: Some(LoadOutcome {
            // O principal não existia (A10-1: `missing` é o do principal).
            from_backup: true,
            ..LoadOutcome::fresh(log.clone())
        }),
        ..Options::default()
    });
    assert!(h.has_notice("history.json não foi encontrado e foi recuperado da cópia .bak"));
    h.tick(h.t0);
    h.tick(h.t0 + Duration::from_secs(2));
    h.tick(h.t0 + Duration::from_secs(60));
    let saves = h.history_saves.borrow();
    assert_eq!(saves.len(), 1, "o principal volta a existir, uma vez só");
    assert_eq!(saves[0], log);
}

#[test]
fn an_unreadable_setlists_without_backup_opens_the_same_way_twice() {
    // 1ª abertura: ilegível, guardado como `.corrompido`, sem `.bak`.
    let mut first = harness_with(Options {
        setlists: Some(LoadOutcome {
            missing: false,
            corrupted: true,
            preserved: true,
            ..LoadOutcome::fresh(SetlistLibrary::default())
        }),
        ..Options::default()
    });
    first.tick(first.t0 + Duration::from_secs(2));
    let library = first.ctl.library.library().clone();
    assert!(
        !library.setlists().is_empty(),
        "o exemplo, como na 1ª execução"
    );
    assert_eq!(
        first.setlist_saves.borrow().as_slice(),
        std::slice::from_ref(&library)
    );
    // 2ª abertura com o que foi gravado.
    let second = harness_with(Options {
        setlists: Some(LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(library.clone())
        }),
        ..Options::default()
    });
    assert_eq!(second.ctl.library.library(), &library);
    // 2ª abertura se a gravação tivesse falhado (só o `.corrompido` no disco).
    let unsaved = harness();
    assert_eq!(unsaved.ctl.library.library(), &library);
}

#[test]
fn a_start_replacing_a_stop_in_a_full_queue_closes_the_session_once() {
    let mut h = harness_with(Options {
        capacity: Some(1),
        ..Options::default()
    });
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 35);
    let first = h.ctl.metronome.generation();
    // Um Preview ocupa a fila do áudio (capacidade 1): o Stop fica na fila local.
    h.ctl.dispatch(
        AppAction::PreviewSound(SoundKind::Classic, domain::Pitch::Mid),
        now,
    );
    h.tick(now);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    assert!(
        !h.sim
            .borrow()
            .sent
            .iter()
            .any(|c| matches!(c, engine::EngineCommand::Stop)),
        "o Stop ainda não entrou na fila"
    );
    // Play logo depois: o Start substitui o Stop pendente.
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), now);
    assert_eq!(h.ctl.metronome.generation(), first + 1);
    let now = h.play_for(now, 5);
    h.ctl.dispatch(AppAction::Stop, now);
    let now = h.play_for(now, 1);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let entries = history.last().unwrap().entries();
    assert_eq!(entries.len(), 1, "a 1ª sessão fecha uma vez; a 2ª é curta");
    assert!(entries[0].secs >= 35, "{}", entries[0].secs);
}

/// A leitura dá os tempos da contagem pela regra do motor (compassos das configurações ×
/// tempos efetivos; 0 sem contagem no preset).
#[test]
fn view_lead_in_beats_follow_the_engine_rule() {
    let mut h = harness();
    let mut s = h.ctl.settings.settings().clone();
    s.behavior.count_in_bars = domain::settings::CountInBars::new(2);
    h.ctl.dispatch(AppAction::EditSettings(Box::new(s)), h.t0);
    let mut preset = h.ctl.view(h.t0).preset.clone();
    preset.choose_signature(domain::TimeSignature::new(6, 8));
    preset.count_in = true;
    h.ctl
        .dispatch(AppAction::EditPreset(Box::new(preset.clone())), h.t0);
    assert_eq!(h.ctl.view(h.t0).lead_in_beats(), 4, "6/8 pontuado: 2 × 2");
    preset.count_in = false;
    h.ctl
        .dispatch(AppAction::EditPreset(Box::new(preset)), h.t0);
    assert_eq!(h.ctl.view(h.t0).lead_in_beats(), 0);
}

/// Desligar “Registrar sessões” tocando zera o contador “Sessão” e descarta a execução;
/// religar na mesma reprodução não grava nada até o próximo Play (A8-2).
#[test]
fn turning_session_tracking_off_while_playing_discards_the_run() {
    let mut h = harness();
    assert!(h.ctl.settings.settings().behavior.track_sessions);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 20);
    assert!(h.ctl.view(now).session_since.is_some());
    let mut settings = h.ctl.settings.settings().clone();
    settings.behavior.track_sessions = false;
    h.ctl
        .dispatch(AppAction::EditSettings(Box::new(settings.clone())), now);
    assert!(h.ctl.view(now).session_since.is_none(), "o contador zera");
    let now = h.play_for(now, 20);
    settings.behavior.track_sessions = true;
    h.ctl
        .dispatch(AppAction::EditSettings(Box::new(settings)), now);
    let now = h.play_for(now, 20);
    assert!(
        h.ctl.view(now).session_since.is_none(),
        "ligar vale no próximo Play"
    );
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    assert!(
        h.history_saves
            .borrow()
            .iter()
            .all(|log| log.entries().is_empty()),
        "nada gravado"
    );
    let now = h.practice_for(now + Duration::from_secs(3), 35);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    assert_eq!(h.history_saves.borrow().last().unwrap().entries().len(), 1);
}

/// Histórico com uma execução dividida (2 pedaços, a mesma marca) e uma sessão inteira.
fn split_run_history() -> PracticeLog {
    serde_json::from_str(
        r#"{"entries":[
            {"start":"2026-11-20T10:00:00-03:00","secs":20,"run":1},
            {"start":"2026-11-20T10:00:20-03:00","secs":20,"run":1},
            {"start":"2026-11-21T10:00:00-03:00","secs":60}
        ]}"#,
    )
    .unwrap()
}

/// Exportar o CSV: o diálogo sugere `historico-AAAA-MM-DD.csv`, o arquivo vai ao caminho
/// escolhido com as sessões do histórico (a execução dividida conta uma) e o aviso confirma
/// (A8-6).
#[test]
fn export_csv_writes_the_chosen_path_and_reports() {
    let mut h = harness_with(Options {
        history: Some(LoadOutcome::fresh(split_run_history())),
        ..Options::default()
    });
    let path = PathBuf::from("C:/exportado.csv");
    *h.dialog_answer.borrow_mut() = Some(path.clone());
    h.ctl.dispatch(AppAction::ExportCsv, h.t0);
    assert_eq!(
        h.dialog_requests.borrow().as_slice(),
        &[DialogRequest::SaveCsv {
            suggested: "historico-2026-11-21.csv".into()
        }]
    );
    h.tick(h.t0);
    h.tick(h.t0);
    let written = h.written.borrow();
    assert!(
        matches!(
            written.as_slice(),
            [FileJob::WriteBytes { tag: JobTag::Csv, path: p, bytes }]
                if *p == path && bytes.as_slice() == "2 sessões".as_bytes()
        ),
        "{written:?}"
    );
    assert!(h.has_notice("Histórico exportado em CSV."));
}

/// O setlist apagado enquanto o diálogo de exportação estava aberto: nada é gravado e o
/// aviso diz que ele não existe mais (A8-6).
#[test]
fn export_of_a_setlist_deleted_before_the_answer_warns() {
    let mut h = harness();
    let id = h.ctl.library.library().setlists()[0].id;
    *h.dialog_answer.borrow_mut() = Some(PathBuf::from("C:/setlist.json"));
    h.ctl.dispatch(AppAction::ExportSetlist(id), h.t0);
    h.ctl.dispatch(AppAction::DeleteSetlist(id), h.t0);
    assert!(h.ctl.library.library().setlist(id).is_none());
    h.tick(h.t0);
    h.tick(h.t0);
    assert!(h.has_notice("Setlist não encontrado."));
    assert!(
        !h.written
            .borrow()
            .iter()
            .any(|job| matches!(job, FileJob::WriteBytes { .. }))
    );
}

/// A gravação do CSV falha: o aviso de erro traz o motivo (A8-6).
#[test]
fn export_write_failure_is_reported() {
    let mut h = harness();
    *h.files_fail.borrow_mut() = Some("disco cheio".into());
    *h.dialog_answer.borrow_mut() = Some(PathBuf::from("C:/exportado.csv"));
    h.ctl.dispatch(AppAction::ExportCsv, h.t0);
    h.tick(h.t0);
    h.tick(h.t0);
    assert!(h.has_notice("Falha ao gravar o arquivo: disco cheio"));
    assert!(!h.has_notice("Histórico exportado"));
}

/// Exportar um setlist: o diálogo sugere o nome do setlist como nome de arquivo seguro
/// (`safe_file_stem`: “Rotina: dia 1” → “Rotina- dia 1.json”), o JSON do setlist vai ao
/// caminho escolhido e o aviso confirma (A9-3).
#[test]
fn export_setlist_writes_its_json_to_the_chosen_path_and_reports() {
    let mut h = harness();
    let id = h.ctl.library.library().setlists()[0].id;
    h.ctl
        .dispatch(AppAction::RenameSetlist(id, "Rotina: dia 1".into()), h.t0);
    let path = PathBuf::from("C:/rotina.json");
    *h.dialog_answer.borrow_mut() = Some(path.clone());
    h.ctl.dispatch(AppAction::ExportSetlist(id), h.t0);
    assert_eq!(
        h.dialog_requests.borrow().as_slice(),
        &[DialogRequest::SaveJson {
            suggested: "Rotina- dia 1.json".into()
        }]
    );
    h.tick(h.t0);
    h.tick(h.t0);
    let expected = h.ctl.library.export_json(id).expect("o setlist existe");
    let written = h.written.borrow();
    assert!(
        matches!(
            written.as_slice(),
            [FileJob::WriteBytes { tag: JobTag::Export, path: p, bytes }]
                if *p == path && *bytes == expected
        ),
        "{written:?}"
    );
    assert!(h.has_notice("Setlist exportado."));
}

/// Tocando a poli 3:2 com o preset em 6/8 pontuado, trocar a proporção para 4:3 (uma
/// `EditPreset` aceita) divide a execução: os dois pedaços com a mesma marca, uma sessão
/// (A9-4).
#[test]
fn poly_ratio_change_while_playing_splits_the_run() {
    let mut h = harness();
    let mut p = h.ctl.metronome.preset().clone();
    p.choose_signature(domain::TimeSignature::new(6, 8));
    p.set_pulse(domain::Pulse::Dotted);
    h.ctl.dispatch(AppAction::EditPreset(Box::new(p)), h.t0);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Poly), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 20);
    let mut four_three = h.ctl.metronome.preset().clone();
    assert_eq!(
        SessionMode::of(&four_three),
        SessionMode::Poly { a: 3, b: 2 }
    );
    four_three.poly.a.pulses = domain::poly::Pulses::new(4);
    four_three.poly.b.pulses = domain::poly::Pulses::new(3);
    h.ctl
        .dispatch(AppAction::EditPreset(Box::new(four_three)), now);
    let now = h.play_for(now, 20);
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let log = history.last().expect("gravou");
    let entries = log.entries();
    let modes: Vec<SessionMode> = entries.iter().map(|e| e.mode).collect();
    assert_eq!(
        modes,
        vec![
            SessionMode::Poly { a: 3, b: 2 },
            SessionMode::Poly { a: 4, b: 3 }
        ]
    );
    assert!(entries[0].run.is_some() && entries[0].run == entries[1].run);
    let today = h.ctl.clock.local_now().date_naive();
    assert_eq!(log.totals(domain::Period::All, today).sessions, 1);
}

/// Avança o relógio de parede falso (fixo enquanto o `Instant` dos testes anda), para a
/// execução seguinte começar depois no histórico, que ordena pelo início.
fn advance_wall_clock(h: &Harness, secs: i64) {
    *h.clock.borrow_mut() += chrono::Duration::seconds(secs);
}

/// Exercício e item de cada entrada do último histórico gravado (depois do Stop em `now`).
fn recorded_exercises(h: &mut Harness, now: Instant) -> Vec<(String, Option<u64>)> {
    h.ctl.dispatch(AppAction::Stop, now);
    h.tick(now);
    h.tick(now + Duration::from_secs(2));
    let history = h.history_saves.borrow();
    let log = history.last().expect("gravou");
    log.entries()
        .iter()
        .map(|e| (e.exercise.clone(), e.item_id))
        .collect()
}

/// Salvar como novo tocando carrega o item novo: a prática até ali fica em “Livre” e a de
/// depois vai para o item (duas execuções), não toda para o item (A10-2).
#[test]
fn saving_as_new_while_playing_closes_the_free_run() {
    let mut h = harness();
    assert_eq!(h.ctl.library.loaded(), None);
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 40);
    h.ctl.dispatch(
        AppAction::SavePreset {
            name: "Escala".into(),
            target: SaveTarget::NewIn(None),
        },
        now,
    );
    let item = h.ctl.library.loaded().expect("o item novo carregado");
    assert!(h.ctl.metronome.is_playing(), "segue tocando");
    // A 1ª execução vai ao histórico agora; a 2ª começa 40 s depois no relógio de parede.
    h.tick(now);
    advance_wall_clock(&h, 40);
    let now = h.play_for(now, 40);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![
            ("Livre".to_owned(), None),
            ("Escala".to_owned(), Some(item.item))
        ]
    );
}

/// Sair do setlist tocando: a prática até ali fica no item e a de depois em “Livre”
/// (A10-2).
#[test]
fn leaving_the_setlist_while_playing_closes_the_item_run() {
    let mut h = harness();
    let a = h.first_item(0);
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    let name = h
        .ctl
        .library
        .item(a)
        .unwrap()
        .preset
        .display_name()
        .to_owned();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 40);
    h.ctl.dispatch(AppAction::LeaveSetlist, now);
    assert!(h.ctl.metronome.is_playing(), "segue tocando");
    // A 1ª execução vai ao histórico agora; a 2ª começa 40 s depois no relógio de parede.
    h.tick(now);
    advance_wall_clock(&h, 40);
    let now = h.play_for(now, 40);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![(name, Some(a.item)), ("Livre".to_owned(), None)]
    );
}

/// Carrega o 1º item do 1º setlist, toca 40 s e devolve o item, o nome dele e o agora.
fn playing_the_first_item(h: &mut Harness) -> (ItemRef, String, Instant) {
    let a = h.first_item(0);
    h.ctl.dispatch(AppAction::LoadItem(a), h.t0);
    let name = h
        .ctl
        .library
        .item(a)
        .unwrap()
        .preset
        .display_name()
        .to_owned();
    h.ctl.dispatch(AppAction::Play(PlaybackMode::Meter), h.t0);
    h.tick(h.t0);
    let now = h.play_for(h.t0, 40);
    (a, name, now)
}

/// Depois de uma ação tocando que troca o item carregado: a 1ª execução vai ao histórico
/// agora e a 2ª toca 40 s, começando 40 s depois no relógio de parede.
fn play_on_after_the_change(h: &mut Harness, now: Instant) -> Instant {
    assert!(h.ctl.metronome.is_playing(), "segue tocando");
    h.tick(now);
    advance_wall_clock(h, 40);
    h.play_for(now, 40)
}

/// Renomear o item carregado tocando: a execução segue uma só, toda com o nome novo
/// (A11-1).
#[test]
fn renaming_the_loaded_item_while_playing_records_the_new_name_in_one_run() {
    let mut h = harness();
    let (a, _, now) = playing_the_first_item(&mut h);
    h.ctl
        .dispatch(AppAction::RenameItem(a, "Escala nova".into()), now);
    let now = h.play_for(now, 40);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![("Escala nova".to_owned(), Some(a.item))]
    );
}

/// Salvar sobre outro item tocando carrega o outro: a prática até ali fica no item de
/// antes e a de depois no outro (A10-2, A11-3).
#[test]
fn saving_over_another_item_while_playing_closes_the_item_run() {
    let mut h = harness();
    let (a, name, now) = playing_the_first_item(&mut h);
    let b = h.first_item(1);
    h.ctl.dispatch(
        AppAction::SavePreset {
            name: "Outro".into(),
            target: SaveTarget::Update(b),
        },
        now,
    );
    assert_eq!(h.ctl.library.loaded(), Some(b));
    let now = play_on_after_the_change(&mut h, now);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![(name, Some(a.item)), ("Outro".to_owned(), Some(b.item))]
    );
}

/// Apagar o item carregado tocando: a prática até ali fica no item e a de depois em
/// “Livre” (A10-2, A11-3).
#[test]
fn deleting_the_loaded_item_while_playing_closes_the_item_run() {
    let mut h = harness();
    let (a, name, now) = playing_the_first_item(&mut h);
    h.ctl.dispatch(AppAction::DeleteItem(a), now);
    assert_eq!(h.ctl.library.loaded(), None);
    let now = play_on_after_the_change(&mut h, now);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![(name, Some(a.item)), ("Livre".to_owned(), None)]
    );
}

/// Apagar o setlist do item carregado tocando: como apagar o item (A10-2, A11-3).
#[test]
fn deleting_the_setlist_of_the_loaded_item_while_playing_closes_the_item_run() {
    let mut h = harness();
    let (a, name, now) = playing_the_first_item(&mut h);
    h.ctl.dispatch(AppAction::DeleteSetlist(a.setlist), now);
    assert_eq!(h.ctl.library.loaded(), None);
    let now = play_on_after_the_change(&mut h, now);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![(name, Some(a.item)), ("Livre".to_owned(), None)]
    );
}

/// Salvar sobre o próprio item carregado tocando (sem trocar o nome) não divide: uma
/// execução só, no item (A11-3).
#[test]
fn saving_over_the_loaded_item_while_playing_keeps_one_run() {
    let mut h = harness();
    let (a, name, now) = playing_the_first_item(&mut h);
    h.ctl.dispatch(
        AppAction::SavePreset {
            name: String::new(),
            target: SaveTarget::Update(a),
        },
        now,
    );
    assert_eq!(h.ctl.library.loaded(), Some(a));
    let now = h.play_for(now, 40);
    assert_eq!(recorded_exercises(&mut h, now), vec![(name, Some(a.item))]);
}

/// Salvar sobre o próprio item carregado tocando com outro nome: o mesmo item renomeado,
/// uma execução só, toda com o nome novo (A11-1, A12-2).
#[test]
fn saving_over_the_loaded_item_with_another_name_while_playing_renames_the_run() {
    let mut h = harness();
    let (a, _, now) = playing_the_first_item(&mut h);
    h.ctl.dispatch(
        AppAction::SavePreset {
            name: "Escala nova".into(),
            target: SaveTarget::Update(a),
        },
        now,
    );
    assert_eq!(h.ctl.library.loaded(), Some(a));
    let now = h.play_for(now, 40);
    assert_eq!(
        recorded_exercises(&mut h, now),
        vec![("Escala nova".to_owned(), Some(a.item))]
    );
}

/// `setlists.json` preso na abertura (biblioteca vazia e protegida): o item carregado do
/// `state.json` não resolve, mas continua no estado gravado; sair do item o tira (A11-2).
#[test]
fn a_loaded_item_behind_a_locked_setlists_stays_in_the_saved_state() {
    let kept = ItemRef {
        setlist: 41,
        item: 42,
    };
    let mut saved = AppState {
        loaded: Some(kept),
        ..AppState::default()
    };
    saved.current.count_in = false;
    let mut h = harness_with(Options {
        state: Some(LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(saved)
        }),
        setlists: Some(read_only_outcome(
            SetlistLibrary::default(),
            ReadOnlyReason::Unreadable,
        )),
        ..Options::default()
    });
    assert!(h.ctl.library.library().setlists().is_empty());
    assert_eq!(h.ctl.view(h.t0).loaded, None, "não carregado");
    h.tick(h.t0 + Duration::from_secs(2));
    assert!(h.state_saves.borrow().is_empty(), "nada a regravar");
    // Outra mudança do estado grava a referência como estava.
    let saved_after = |h: &mut Harness, action: AppAction, at: Instant| {
        h.ctl.dispatch(action, at);
        h.tick(at);
        h.tick(at + Duration::from_secs(2));
        h.state_saves.borrow().last().map(|s| s.loaded)
    };
    let now = h.t0 + Duration::from_secs(3);
    assert_eq!(
        saved_after(&mut h, AppAction::NudgeBpm(1), now),
        Some(Some(kept))
    );
    let now = now + Duration::from_secs(3);
    assert_eq!(
        saved_after(&mut h, AppAction::LeaveSetlist, now),
        Some(None)
    );
}
