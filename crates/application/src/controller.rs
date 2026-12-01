//! `AppController`: recebe as ações das telas e orquestra os serviços na ordem certa.
//!
//! Compõe: `MetronomeService` (reprodução), `LibraryService`, `SettingsService`,
//! `PracticeService`, `VisualClock`, `PersistenceCoordinator` (gravação), `FileOperations`
//! (diálogos e E/S) e `VoiceInstaller`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use domain::{AppSettings, IdGenerator, ItemRef, PlaybackMode, SoundKind};
use engine::ControlEvent;

use crate::actions::{AppAction, SaveTarget};
use crate::deadlines::Deadlines;
use crate::file_ops::{FileOperations, safe_file_stem, stamped_dir};
use crate::library::LibraryService;
use crate::metronome::{BpmEdit, MetronomeService, MetronomeSetup, ServiceEvent, StreamEvent};
use crate::notices::{NoticeAction, NoticeKind, NoticeTopic, Notices};
use crate::persistence::{
    FileKind, PersistenceCoordinator, Repositories, SaveProblem, SaveReport, Snapshot,
};
use crate::ports::{
    AudioPort, Clock, DialogPurpose, DialogRequest, DialogStart, FileDialogs, FileJobResult,
    FileJobs, HistoryExporter, JobTag, SystemShell, TimedTick, TransportObserver, VoiceSource,
};
use crate::practice::{PlannedMode, PracticeService, SessionPlan};
use crate::settings::SettingsService;
use crate::startup::Startup;
use crate::state::AppState;
use crate::view::AppView;
use crate::visual_clock::VisualClock;
use crate::voice::{VoiceInstaller, VoiceOutcome};

/// Dependências injetadas pela raiz de composição.
pub struct AppDeps {
    pub audio: Box<dyn AudioPort>,
    pub repositories: Repositories,
    pub dialogs: Box<dyn FileDialogs>,
    pub files: Box<dyn FileJobs>,
    pub exporter: Box<dyn HistoryExporter>,
    pub clock: Box<dyn Clock>,
    pub shell: Box<dyn SystemShell>,
    pub voice: Box<dyn VoiceSource>,
    pub data_dir: PathBuf,
    /// Semente dos ids e do silêncio aleatório (relógio + processo; fixa nos testes).
    pub seed: u64,
}

/// O que identifica uma mudança no `state.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct StateSignature {
    preset_version: u64,
    loaded: Option<ItemRef>,
    screen: String,
}

impl StateSignature {
    /// Compara sem montar (nem clonar) uma assinatura nova.
    fn matches(&self, preset_version: u64, loaded: Option<ItemRef>, screen: &str) -> bool {
        self.preset_version == preset_version && self.loaded == loaded && self.screen == screen
    }
}

/// O que a sessão de prática tocando registra: a geração, o item carregado e o plano (o
/// exercício, com o nome dele, e o modo); comparado antes e depois de cada ação
/// (`AppController::follow_session`).
#[derive(Clone, Debug, PartialEq)]
struct PlayingSession {
    generation: u32,
    item: Option<ItemRef>,
    plan: SessionPlan,
}

pub struct AppController {
    metronome: MetronomeService,
    library: LibraryService,
    settings: SettingsService,
    practice: PracticeService,
    visual: VisualClock,
    persistence: PersistenceCoordinator,
    files: FileOperations,
    voice: VoiceInstaller,
    notices: Notices,
    clock: Box<dyn Clock>,
    shell: Box<dyn SystemShell>,
    data_dir: PathBuf,
    screen: String,
    saved_state: StateSignature,
    fresh: Vec<TimedTick>,
    stale: Vec<TimedTick>,
    controls: Vec<ControlEvent>,
}

impl AppController {
    pub fn new(deps: AppDeps, now: Instant) -> Self {
        let (mut persistence, loaded) = PersistenceCoordinator::load(deps.repositories);
        let mut notices = Notices::default();
        let mut ids = IdGenerator::new(deps.seed);
        let start = Startup::from_loaded(loaded, &mut ids, &mut notices, now);
        // A memória difere do disco: grava uma vez, mesmo sem outra mudança.
        for file in &start.rewrite {
            persistence.mark(*file, now);
        }
        let settings = start.settings;
        let voice = VoiceInstaller::new(deps.voice);
        let metronome = MetronomeService::new(
            deps.audio,
            MetronomeSetup {
                preset: start.state.current.clone(),
                count_in_bars: settings.behavior.count_in_bars.as_u8(),
                device: settings.audio.device_id.clone(),
                margin: settings.audio.margin,
                voice_pending: voice.is_pending(),
                seed: deps.seed.rotate_left(29) ^ 0xA5A5_5A5A_C3C3_3C3C,
            },
            now,
        );
        let library = LibraryService::new(start.library, ids, start.state.loaded);
        let practice = PracticeService::new(start.log, settings.behavior.track_sessions);
        let mut visual = VisualClock::default();
        visual.set_offset_ms(settings.visual_offset_ms.get());
        let saved_state = StateSignature {
            preset_version: metronome.version(),
            loaded: library.saved_loaded(),
            screen: start.state.screen.clone(),
        };
        Self {
            metronome,
            library,
            settings: SettingsService::new(settings),
            practice,
            visual,
            persistence,
            files: FileOperations::new(deps.dialogs, deps.files, deps.exporter),
            voice,
            notices,
            clock: deps.clock,
            shell: deps.shell,
            data_dir: deps.data_dir,
            screen: start.state.screen,
            saved_state,
            fresh: Vec::new(),
            stale: Vec::new(),
            controls: Vec::new(),
        }
    }

    // ---- leitura ---------------------------------------------------------------------

    pub fn view(&self, now: Instant) -> AppView<'_> {
        AppView {
            preset: self.metronome.preset(),
            preset_version: self.metronome.version(),
            playing: self.metronome.is_playing(),
            trainer_locked: self.metronome.trainer_locked(),
            tap_count: self.metronome.tap_count(),
            timer_remaining: self.metronome.timer_remaining(now),
            audio_phase: self.metronome.phase(),
            stream: self.metronome.stream(),
            latency: self.metronome.latency(),
            voice_available: self.metronome.voice_available(),
            // Sintetizando, ou pronta esperando o motor parar para entrar no stream.
            voice_pending: self.voice.is_pending() || self.metronome.voice_pending(),
            voice_message: self.voice.message(),
            library: self.library.library(),
            loaded: self.library.loaded(),
            settings: self.settings.settings(),
            settings_version: self.settings.version(),
            devices: self.settings.devices(),
            log: self.practice.log(),
            session_since: self.practice.session_since(),
            visual: self.visual.state(),
            offset_limited: self.visual.offset_is_limited(),
            notices: self.notices.list(),
            dialog_busy: self.files.is_busy(),
            read_only_files: self.persistence.read_only(),
            screen: &self.screen,
            today: self.clock.local_now().date_naive(),
        }
    }

    // ---- ações -----------------------------------------------------------------------

    pub fn dispatch(&mut self, action: AppAction, now: Instant) {
        let before = self.playing_session();
        self.apply(action, now);
        self.follow_session(before, now);
    }

    /// O que a sessão tocando registra (`None` parado).
    fn playing_session(&self) -> Option<PlayingSession> {
        self.metronome.is_playing().then(|| PlayingSession {
            generation: self.metronome.generation(),
            item: self.library.loaded(),
            plan: self.session_plan(),
        })
    }

    /// Uma ação aceita tocando, na mesma geração, mudou o que a sessão registra (§4.10).
    /// Outro item carregado (salvar como novo, salvar sobre outro item, sair do setlist,
    /// apagar o carregado, apagar o setlist do carregado; A10-2): a execução fecha agora e
    /// a próxima, com o item novo (ou “Livre”), abre no tick seguinte, como numa geração
    /// nova. O mesmo item com outro nome (renomear o carregado, salvar sobre ele com outro
    /// nome; A11-1): a execução em curso passa a ter o nome novo, sem fechar. Outro modo
    /// (ligar ou desligar o treinador ou o gap, outro alvo, outro gap, outra proporção da
    /// poli): a sessão segue a mudança na mesma execução. Uma geração nova (Play, troca de
    /// item) já começou com o plano dela.
    fn follow_session(&mut self, before: Option<PlayingSession>, now: Instant) {
        let (Some(before), Some(after)) = (before, self.playing_session()) else {
            return;
        };
        if before.generation != after.generation {
            return;
        }
        if before.item != after.item {
            self.practice
                .begin_generation(after.generation, Some(after.plan), now);
            return;
        }
        if before.plan.exercise != after.plan.exercise
            && let Some(item_id) = after.plan.item_id
        {
            self.practice.rename_exercise(item_id, &after.plan.exercise);
        }
        if before.plan.mode != after.plan.mode {
            self.practice.mode_changed(after.plan.mode, now);
        }
    }

    fn apply(&mut self, action: AppAction, now: Instant) {
        match action {
            AppAction::Play(mode) => self.play(mode, now),
            AppAction::Stop => self.stop(now),
            AppAction::TogglePlay(hint) => {
                if self.metronome.is_playing() {
                    self.stop(now);
                } else {
                    let mode = hint.unwrap_or(self.metronome.preset().mode);
                    self.play(mode, now);
                }
            }
            AppAction::Tap => {
                let edit = self.metronome.tap(now);
                self.after_bpm_edit(edit, now);
            }
            AppAction::NudgeBpm(delta) => {
                let edit = self.metronome.nudge_bpm(delta);
                self.after_bpm_edit(edit, now);
            }
            AppAction::SetNumerator(n) => {
                let edit = self.metronome.set_numerator(n);
                self.after_bpm_edit(edit, now);
            }
            AppAction::EditPreset(preset) => {
                let edit = self.metronome.replace_preset(*preset);
                self.after_bpm_edit(edit, now);
            }
            AppAction::PreviewSound(sound, pitch) => self.metronome.preview(sound, pitch, now),
            AppAction::TestSound => {
                self.metronome
                    .preview(SoundKind::Classic, domain::Pitch::High, now);
            }
            AppAction::LoadItem(r) => self.load_item(r, now),
            AppAction::StepItem(delta) => {
                if let Some(next) = self
                    .library
                    .loaded()
                    .and_then(|r| self.library.neighbor(r, delta))
                {
                    self.load_item(next, now);
                }
            }
            // O estado é gravado pela assinatura (o item carregado mudou); tocando, a sessão
            // fecha em `follow_session` (A10-2).
            AppAction::LeaveSetlist => self.library.set_loaded(None),
            AppAction::SavePreset { name, target } => self.save_preset(&name, &target, now),
            AppAction::CreateSetlist(name) => {
                self.library.create_setlist(&name);
                self.library_changed(true, now);
            }
            AppAction::RenameSetlist(id, name) => {
                let changed = self.library.rename_setlist(id, &name);
                self.library_changed(changed, now);
            }
            AppAction::DeleteSetlist(id) => {
                let changed = self.library.delete_setlist(id);
                self.library_changed(changed, now);
            }
            AppAction::RestoreSampleSetlist => self.restore_sample(now),
            AppAction::DuplicateItem(r) => {
                let changed = self.library.duplicate_item(r).is_some();
                self.library_changed(changed, now);
            }
            AppAction::DeleteItem(r) => {
                let changed = self.library.delete_item(r);
                self.library_changed(changed, now);
            }
            AppAction::RenameItem(r, name) => {
                let changed = self.library.rename_item(r, &name);
                if changed && self.library.loaded() == Some(r) {
                    self.sync_loaded_preset(r, |from, to| to.name.clone_from(&from.name));
                }
                self.library_changed(changed, now);
            }
            AppAction::MoveItem(r, to) => {
                let changed = self.library.move_item(r, to);
                self.library_changed(changed, now);
            }
            AppAction::EditItemNotes(r, text) => {
                let changed = self.library.set_item_notes(r, &text);
                if changed && self.library.loaded() == Some(r) {
                    self.sync_loaded_preset(r, |from, to| to.notes.clone_from(&from.notes));
                }
                self.library_changed(changed, now);
            }
            AppAction::ImportSetlists => {
                self.open_dialog(DialogPurpose::Import, DialogRequest::OpenJson, now);
            }
            AppAction::ExportSetlist(id) => {
                let suggested = self.library.library().setlist(id).map_or_else(
                    || "setlist.json".to_owned(),
                    |s| format!("{}.json", safe_file_stem(&s.name, "setlist")),
                );
                self.open_dialog(
                    DialogPurpose::Export(id),
                    DialogRequest::SaveJson { suggested },
                    now,
                );
            }
            AppAction::ExportCsv => {
                let day = self.clock.local_now().format("%Y-%m-%d");
                let suggested = format!("historico-{day}.csv");
                self.open_dialog(
                    DialogPurpose::Csv,
                    DialogRequest::SaveCsv { suggested },
                    now,
                );
            }
            AppAction::SetDailyGoal(minutes) => {
                let mut next = self.settings.settings().clone();
                next.daily_goal_min = domain::settings::DailyGoalMinutes::new(minutes);
                self.apply_settings(next, now);
            }
            AppAction::EditSettings(next) => self.apply_settings(*next, now),
            AppAction::RefreshDevices => self.metronome.request_devices(),
            // O aviso de falha é trocado por “Reabrindo o áudio…” (evento do stream).
            AppAction::RetryAudio => self.metronome.retry(),
            AppAction::OpenDataFolder => {
                if let Err(e) = self.shell.open_folder(&self.data_dir) {
                    self.notices.push(
                        NoticeKind::Error,
                        format!("Não foi possível abrir a pasta: {e}"),
                        now,
                    );
                }
            }
            AppAction::Backup => {
                self.open_dialog(DialogPurpose::Backup, DialogRequest::PickFolder, now);
            }
            AppAction::RestoreDefaults => self.restore_defaults(now),
            AppAction::DismissNotice(id) => self.notices.dismiss(id),
            AppAction::SetScreen(screen) => self.screen = screen,
        }
    }

    /// Recria o setlist de exemplo com a contagem de “presets novos”, ou avisa que ele já
    /// existe (sem duplicar).
    fn restore_sample(&mut self, now: Instant) {
        let count_in = self.settings.settings().behavior.count_in_default;
        let restored = self.library.restore_sample(count_in).is_some();
        let text = if restored {
            "Setlist de exemplo restaurado."
        } else {
            "O setlist de exemplo já existe."
        };
        self.notices.push(NoticeKind::Info, text, now);
        self.library_changed(restored, now);
    }

    fn library_changed(&mut self, changed: bool, now: Instant) {
        if changed {
            self.persistence.mark(FileKind::Setlists, now);
        }
    }

    /// Copia para o preset corrente um campo do item carregado, como a biblioteca o
    /// guardou (já normalizado).
    fn sync_loaded_preset(
        &mut self,
        r: ItemRef,
        copy: impl FnOnce(&domain::Preset, &mut domain::Preset),
    ) {
        if let Some(item) = self.library.item(r) {
            let from = &item.preset;
            self.metronome.edit(|p| copy(from, p));
        }
    }

    fn after_bpm_edit(&mut self, edit: BpmEdit, now: Instant) {
        if edit == BpmEdit::Locked {
            self.locked_notice(now);
        }
    }

    fn locked_notice(&mut self, now: Instant) {
        self.notices.push(
            NoticeKind::Info,
            "O treinador controla o BPM enquanto toca.",
            now,
        );
    }

    fn session_plan(&self) -> SessionPlan {
        let loaded = self.library.loaded_item();
        SessionPlan {
            item_id: loaded.map(|i| i.id),
            exercise: loaded.map_or_else(
                || "Livre".to_owned(),
                |i| i.preset.display_name().to_owned(),
            ),
            mode: PlannedMode::of(self.metronome.preset()),
        }
    }

    fn begin_generation(&mut self, now: Instant) {
        let plan = self.session_plan();
        self.practice
            .begin_generation(self.metronome.generation(), Some(plan), now);
        self.visual.begin_generation(self.metronome.generation());
    }

    fn play(&mut self, mode: PlaybackMode, now: Instant) {
        if self.metronome.play(mode) {
            self.begin_generation(now);
        }
    }

    fn stop(&mut self, now: Instant) {
        self.metronome.stop();
        self.practice.stop_requested(now);
    }

    fn load_item(&mut self, r: ItemRef, now: Instant) {
        let Some(item) = self.library.item(r) else {
            return;
        };
        let preset = item.preset.clone();
        self.library.set_loaded(Some(r));
        if self.metronome.load(preset) {
            self.begin_generation(now);
        }
    }

    fn save_preset(&mut self, name: &str, target: &SaveTarget, now: Instant) {
        let name = name.trim();
        let mut preset = self.metronome.preset().clone();
        if !name.is_empty() {
            preset.name = name.to_owned();
        }
        // O destino é validado antes de mexer no preset corrente.
        let saved = match target {
            SaveTarget::Update(r) => {
                let ok = self.library.update_item(*r, preset.clone());
                if ok {
                    self.library.set_loaded(Some(*r));
                }
                ok
            }
            SaveTarget::NewIn(setlist) => self.library.save_new(*setlist, preset.clone()).is_some(),
        };
        if !saved {
            self.notices.push(
                NoticeKind::Warning,
                "O item a atualizar não existe mais; nada foi salvo.",
                now,
            );
            return;
        }
        self.metronome.edit(|p| p.name.clone_from(&preset.name));
        self.notices.push(
            NoticeKind::Info,
            format!("Preset “{}” salvo.", preset.display_name()),
            now,
        );
        self.persistence.mark(FileKind::Setlists, now);
    }

    fn apply_settings(&mut self, next: AppSettings, now: Instant) {
        let Some(previous) = self.settings.replace(next) else {
            return;
        };
        let s = self.settings.settings();
        if s.audio != previous.audio {
            self.metronome
                .select_output(s.audio.device_id.clone(), s.audio.margin);
        }
        self.metronome
            .set_count_in_bars(s.behavior.count_in_bars.as_u8());
        self.visual.set_offset_ms(s.visual_offset_ms.get());
        self.practice.set_enabled(s.behavior.track_sessions);
        self.persistence.mark(FileKind::Settings, now);
    }

    fn stamp(&self) -> String {
        self.clock.local_now().format("%Y%m%d-%H%M%S").to_string()
    }

    fn restore_defaults(&mut self, now: Instant) {
        let dir = stamped_dir(
            &self.data_dir.join("backups"),
            "antes-de-restaurar",
            &self.stamp(),
        );
        let plan = self.with_snapshot(|persistence, data| persistence.settings_backup(data));
        self.files.backup(JobTag::SettingsBackup, dir, plan);
        self.apply_settings(AppSettings::default(), now);
    }

    fn open_dialog(&mut self, purpose: DialogPurpose, request: DialogRequest, now: Instant) {
        match self.files.open(purpose, request) {
            DialogStart::Started => {}
            DialogStart::Busy => {
                self.notices
                    .push(NoticeKind::Info, "Já há uma janela de arquivo aberta.", now);
            }
            DialogStart::Failed(e) => {
                self.notices.push(
                    NoticeKind::Error,
                    format!("Não foi possível abrir a janela de arquivo: {e}"),
                    now,
                );
            }
        }
    }

    fn app_state(&self) -> AppState {
        AppState {
            current: self.metronome.preset().clone(),
            loaded: self.library.saved_loaded(),
            screen: self.screen.clone(),
        }
    }

    /// Monta a fotografia dos quatro arquivos (o estado é montado na hora; o resto é
    /// emprestado dos serviços) e a entrega à persistência.
    fn with_snapshot<R>(
        &mut self,
        f: impl FnOnce(&mut PersistenceCoordinator, &Snapshot<'_>) -> R,
    ) -> R {
        let state = self.app_state();
        let data = Snapshot {
            settings: self.settings.settings(),
            state: &state,
            library: self.library.library(),
            log: self.practice.log(),
        };
        f(&mut self.persistence, &data)
    }

    // ---- ciclo -----------------------------------------------------------------------

    /// Chamado a cada `App::logic`; devolve o próximo prazo para agendar a repintura.
    pub fn update(&mut self, now: Instant) -> Option<Instant> {
        let mut deadlines = Deadlines::default();
        // Antes do serviço: a 1ª abertura, se esperava a voz, sai já neste ciclo.
        self.poll_voice(now);
        self.metronome.update(now, &mut deadlines);
        self.handle_service_events(now);
        self.deliver_observed(now);
        deadlines.add(self.visual.next_deadline());
        self.collect_sessions(now);
        // Antes dos diálogos: o backup grava o pendente, inclusive o estado.
        self.mark_state_if_changed(now);
        self.poll_dialogs(now);
        self.poll_jobs(now);
        self.save_due(now);
        self.notices.expire(now);
        deadlines.add(self.notices.next_expiry());
        deadlines.add(self.persistence.next_deadline());
        deadlines.add(Some(self.next_midnight(now)));
        deadlines.earliest()
    }

    /// O desfecho da síntese da voz vai para o serviço (instala, ou a 1ª abertura deixa de
    /// esperar por ela).
    fn poll_voice(&mut self, now: Instant) {
        match self.voice.poll() {
            Some(VoiceOutcome::Ready(samples)) => self.metronome.install_voice(samples, now),
            Some(VoiceOutcome::Unavailable) => self.metronome.voice_unavailable(),
            None => {}
        }
    }

    /// Sessões fechadas viram histórico (e o histórico é marcado para gravar).
    fn collect_sessions(&mut self, now: Instant) {
        if self.practice.collect(self.clock.as_ref(), now) {
            self.persistence.mark(FileKind::History, now);
        }
    }

    /// Repassa os eventos da reprodução aos observadores. Ticks do stream antigo só valem
    /// para as sessões (podem não ter soado).
    fn deliver_observed(&mut self, now: Instant) {
        self.metronome
            .take_observed(&mut self.fresh, &mut self.stale, &mut self.controls);
        for tick in &self.stale {
            self.practice.on_tick(tick);
        }
        for tick in &self.fresh {
            self.visual.on_tick(tick);
            self.practice.on_tick(tick);
        }
        for control in &self.controls {
            self.visual.on_control(control, now);
            self.practice.on_control(control, now);
        }
        self.fresh.clear();
        self.stale.clear();
        self.controls.clear();
        self.visual
            .set_latency_ms(self.metronome.latency().latency_ms.unwrap_or(0.0));
        self.visual.deliver(now);
    }

    fn handle_service_events(&mut self, now: Instant) {
        for event in self.metronome.take_events() {
            match event {
                ServiceEvent::TrainerFinished => {
                    self.notices
                        .push(NoticeKind::Info, "Treinador concluído.", now);
                }
                ServiceEvent::TimerExpired => {
                    self.practice.stop_requested(now);
                    self.notices
                        .push(NoticeKind::Info, "Tempo do exercício concluído.", now);
                }
                ServiceEvent::PlaybackAborted => self.practice.stop_requested(now),
                ServiceEvent::Devices(list) => self.settings.set_devices(list),
                ServiceEvent::Stream(stream) => self.on_stream_event(stream, now),
            }
        }
    }

    fn on_stream_event(&mut self, event: StreamEvent, now: Instant) {
        let audio = NoticeTopic::Audio;
        match event {
            StreamEvent::Interrupted => self.visual.discard_pending(),
            StreamEvent::Ready { announce: true } => {
                self.notices.push_topic(
                    audio,
                    NoticeKind::Info,
                    "Áudio reconectado.",
                    Some(now),
                    None,
                );
            }
            StreamEvent::Ready { announce: false } => self.notices.dismiss_topic(audio),
            StreamEvent::Reopening => {
                self.notices
                    .push_topic(audio, NoticeKind::Info, "Reabrindo o áudio…", None, None);
            }
            StreamEvent::Retrying(msg) => {
                self.notices.push_topic(
                    audio,
                    NoticeKind::Warning,
                    format!("{msg} Tentando de novo…"),
                    None,
                    None,
                );
            }
            StreamEvent::Failed(msg) => {
                self.notices.push_topic(
                    audio,
                    NoticeKind::Error,
                    msg,
                    None,
                    Some(NoticeAction::RetryAudio),
                );
            }
        }
    }

    fn poll_dialogs(&mut self, now: Instant) {
        while let Some((purpose, path)) = self.files.poll_dialog() {
            match purpose {
                DialogPurpose::Import => self.files.import(path),
                DialogPurpose::Export(id) => match self.library.export_json(id) {
                    Some(bytes) => self.files.write(JobTag::Export, path, bytes),
                    None => {
                        self.notices
                            .push(NoticeKind::Warning, "Setlist não encontrado.", now);
                    }
                },
                DialogPurpose::Csv => self.files.export_csv(path, self.practice.log()),
                DialogPurpose::Backup => {
                    let dir = stamped_dir(&path, "Metronomo-backup", &self.stamp());
                    let plan =
                        self.with_snapshot(|persistence, data| persistence.backup_plan(data));
                    self.files.backup(JobTag::Backup, dir, plan);
                }
            }
        }
    }

    fn poll_jobs(&mut self, now: Instant) {
        while let Some(result) = self.files.poll_job() {
            match result {
                FileJobResult::Imported(Ok(parse)) => {
                    let report = self.library.import(parse);
                    self.notices.push(NoticeKind::Info, report.summary(), now);
                    // Nada acrescentado: nada a gravar.
                    self.library_changed(report.setlists > 0, now);
                }
                FileJobResult::Imported(Err(e)) => {
                    self.notices
                        .push(NoticeKind::Error, format!("Importação falhou: {e}"), now);
                }
                FileJobResult::Done { tag, result } => {
                    let (kind, text) = job_message(tag, result);
                    self.notices.push(kind, text, now);
                }
            }
        }
    }

    fn mark_state_if_changed(&mut self, now: Instant) {
        let (version, loaded) = (self.metronome.version(), self.library.saved_loaded());
        if !self.saved_state.matches(version, loaded, &self.screen) {
            self.saved_state = StateSignature {
                preset_version: version,
                loaded,
                screen: self.screen.clone(),
            };
            self.persistence.mark(FileKind::State, now);
        }
    }

    fn save_due(&mut self, now: Instant) {
        if self.persistence.has_due(now) {
            self.with_snapshot(|persistence, data| persistence.save_due(now, data));
        }
        for report in self.persistence.poll_results(now) {
            match report {
                SaveReport::Recovered(file) => self.notices.dismiss_topic(NoticeTopic::Save(file)),
                SaveReport::Failed(problem) => self.save_failed_notice(&problem),
            }
        }
    }

    /// Um aviso fixo por arquivo, substituído a cada nova falha.
    fn save_failed_notice(&mut self, problem: &SaveProblem) {
        let next = if problem.retrying {
            "nova tentativa em instantes"
        } else {
            "as alterações ficam só na memória até a próxima mudança"
        };
        self.notices.push_topic(
            NoticeTopic::Save(problem.file),
            NoticeKind::Error,
            format!(
                "Não foi possível salvar {}: {} ({next}).",
                problem.file.file_name(),
                problem.message
            ),
            None,
            None,
        );
    }

    /// Meia-noite local seguinte: a tela Prática muda de dia.
    fn next_midnight(&self, now: Instant) -> Instant {
        let local = self.clock.local_now();
        let tomorrow = local
            .date_naive()
            .succ_opt()
            .and_then(|d| d.and_hms_opt(0, 0, 0));
        let wait = tomorrow
            .map(|t| t - local.naive_local())
            .and_then(|d| d.to_std().ok())
            .unwrap_or(Duration::from_secs(3600));
        now + wait + Duration::from_secs(1)
    }

    /// Encerramento: fecha a sessão, grava tudo e espera as gravações.
    pub fn shutdown(&mut self, now: Instant) {
        if self.metronome.is_playing() {
            self.stop(now);
        }
        self.collect_sessions(now);
        self.mark_state_if_changed(now);
        self.with_snapshot(|persistence, data| persistence.shutdown(now, data));
    }
}

/// Aviso do resultado de um trabalho de arquivo.
fn job_message(tag: JobTag, result: Result<(), String>) -> (NoticeKind, String) {
    match (tag, result) {
        (JobTag::Export, Ok(())) => (NoticeKind::Info, "Setlist exportado.".to_owned()),
        (JobTag::Csv, Ok(())) => (NoticeKind::Info, "Histórico exportado em CSV.".to_owned()),
        (JobTag::Backup, Ok(())) => (NoticeKind::Info, "Backup concluído.".to_owned()),
        (JobTag::SettingsBackup, Ok(())) => (
            NoticeKind::Info,
            "Configurações restauradas (cópia das anteriores em backups).".to_owned(),
        ),
        (JobTag::SettingsBackup, Err(e)) => (
            NoticeKind::Warning,
            format!("Configurações restauradas, mas a cópia das anteriores falhou: {e}"),
        ),
        (JobTag::Backup, Err(e)) => (NoticeKind::Error, format!("Backup falhou: {e}")),
        (JobTag::Export | JobTag::Csv, Err(e)) => {
            (NoticeKind::Error, format!("Falha ao gravar o arquivo: {e}"))
        }
    }
}

#[cfg(test)]
mod tests;
