//! Persistência: agenda as gravações, conhece os quatro arquivos, acompanha o resultado
//! de cada gravação (com novas tentativas limitadas) e monta o backup.
//!
//! Cada arquivo é um `StoredFile`: o repositório tipado e onde o valor dele fica na
//! fotografia (`Snapshot`). O coordenador fala com os quatro pela mesma interface
//! (`PersistedFile`), sem `match` por tipo.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use domain::{AppSettings, PracticeLog, SetlistLibrary};

use crate::ports::{LoadOutcome, ReadOnlyReason, Repository, SaveResult};
use crate::state::AppState;

/// Arquivos persistidos.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Settings,
    State,
    Setlists,
    History,
}

impl FileKind {
    /// Na ordem de `index` (é a ordem dos arquivos no coordenador).
    pub const ALL: [Self; 4] = [Self::Settings, Self::State, Self::Setlists, Self::History];

    /// Nome do arquivo em `%APPDATA%\Metronomo` (fonte única; a infra usa o mesmo).
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Settings => "settings.json",
            Self::State => "state.json",
            Self::Setlists => "setlists.json",
            Self::History => "history.json",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Settings => 0,
            Self::State => 1,
            Self::Setlists => 2,
            Self::History => 3,
        }
    }
}

/// Atraso das gravações (debounce).
#[derive(Clone, Debug, Default)]
struct SaveScheduler {
    due: [Option<Instant>; 4],
}

impl SaveScheduler {
    pub const DELAY: Duration = Duration::from_millis(1500);

    /// Marca o arquivo como alterado; grava 1,5 s depois da última mudança.
    pub fn mark(&mut self, file: FileKind, now: Instant) {
        self.due[file.index()] = Some(now + Self::DELAY);
    }

    /// Agenda para um instante exato (novas tentativas), sem adiar um prazo mais cedo.
    pub fn mark_at(&mut self, file: FileKind, at: Instant) {
        let slot = &mut self.due[file.index()];
        *slot = Some(slot.map_or(at, |d| d.min(at)));
    }

    /// Algum prazo venceu?
    pub fn has_due(&self, now: Instant) -> bool {
        self.due.iter().flatten().any(|d| *d <= now)
    }

    /// Arquivos cujo prazo venceu (e os desmarca).
    pub fn take_due(&mut self, now: Instant) -> Vec<FileKind> {
        FileKind::ALL
            .into_iter()
            .filter(|f| {
                let slot = &mut self.due[f.index()];
                if slot.is_some_and(|d| d <= now) {
                    *slot = None;
                    true
                } else {
                    false
                }
            })
            .collect()
    }

    /// Desmarca e devolve todos os pendentes.
    pub fn take_all(&mut self) -> Vec<FileKind> {
        FileKind::ALL
            .into_iter()
            .filter(|f| self.due[f.index()].take().is_some())
            .collect()
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.due.iter().flatten().min().copied()
    }
}

/// Dados correntes dos quatro arquivos (emprestados pelos serviços).
pub(crate) struct Snapshot<'a> {
    pub settings: &'a AppSettings,
    pub state: &'a AppState,
    pub library: &'a SetlistLibrary,
    pub log: &'a PracticeLog,
}

/// Os quatro repositórios injetados.
pub struct Repositories {
    pub settings: Box<dyn Repository<AppSettings>>,
    pub state: Box<dyn Repository<AppState>>,
    pub setlists: Box<dyn Repository<SetlistLibrary>>,
    pub history: Box<dyn Repository<PracticeLog>>,
}

/// O que foi lido na inicialização.
pub(crate) struct Loaded {
    pub settings: LoadOutcome<AppSettings>,
    pub state: LoadOutcome<AppState>,
    pub setlists: LoadOutcome<SetlistLibrary>,
    pub history: LoadOutcome<PracticeLog>,
}

/// Falha de gravação a avisar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SaveProblem {
    pub file: FileKind,
    pub message: String,
    /// Ainda haverá nova tentativa automática?
    pub retrying: bool,
}

/// Mudança no que está gravado (para os avisos por arquivo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SaveReport {
    /// Um arquivo que tinha falhado foi gravado.
    Recovered(FileKind),
    Failed(SaveProblem),
}

/// Conteúdo do backup: cópias do disco e conteúdos que não chegaram ao disco.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BackupPlan {
    pub copies: Vec<(String, PathBuf)>,
    pub files: Vec<(String, Vec<u8>)>,
}

/// Um arquivo persistido, visto pelo coordenador.
trait PersistedFile {
    fn save(&mut self, data: &Snapshot<'_>);
    fn serialize(&self, data: &Snapshot<'_>) -> Result<Vec<u8>, String>;
    fn take_results(&mut self) -> Vec<SaveResult>;
    fn flush_blocking(&mut self, deadline: Instant) -> bool;
    fn path(&self) -> &Path;
    fn backup_path(&self) -> PathBuf;
}

/// Adaptador: o repositório de `T` e onde o valor fica na fotografia.
struct StoredFile<T: 'static> {
    repo: Box<dyn Repository<T>>,
    pick: for<'s> fn(&'s Snapshot<'s>) -> &'s T,
}

impl<T: 'static> PersistedFile for StoredFile<T> {
    fn save(&mut self, data: &Snapshot<'_>) {
        self.repo.save((self.pick)(data));
    }

    fn serialize(&self, data: &Snapshot<'_>) -> Result<Vec<u8>, String> {
        self.repo.serialize((self.pick)(data))
    }

    fn take_results(&mut self) -> Vec<SaveResult> {
        self.repo.take_results()
    }

    fn flush_blocking(&mut self, deadline: Instant) -> bool {
        self.repo.flush_blocking(deadline)
    }

    fn path(&self) -> &Path {
        self.repo.path()
    }

    fn backup_path(&self) -> PathBuf {
        self.repo.backup_path()
    }
}

fn stored<T: 'static>(
    repo: Box<dyn Repository<T>>,
    pick: for<'s> fn(&'s Snapshot<'s>) -> &'s T,
) -> Box<dyn PersistedFile> {
    Box::new(StoredFile { repo, pick })
}

/// Prazo total das gravações no encerramento (`AppController::shutdown`, o mesmo prazo para
/// os quatro arquivos): quem espera o app fechar (a 2ª instância) espera pelo menos isso.
pub const SHUTDOWN_SAVE_LIMIT: Duration = Duration::from_secs(10);

/// Coordena o que, quando e como gravar.
pub(crate) struct PersistenceCoordinator {
    /// Na ordem de `FileKind::ALL`.
    files: [Box<dyn PersistedFile>; 4],
    saver: SaveScheduler,
    attempts: [u8; 4],
    /// A última gravação falhou: o disco não tem a versão da memória. Liga na falha e só
    /// desliga com uma gravação confirmada.
    unsaved: [bool; 4],
    read_only: Vec<(FileKind, ReadOnlyReason)>,
    /// O conteúdo lido veio da cópia `.bak` (`LoadOutcome::from_backup`), por arquivo: o
    /// backup de um protegido leva também essa cópia (A12-1).
    from_backup: [bool; 4],
}

impl PersistenceCoordinator {
    /// Esperas das novas tentativas depois de uma falha (depois desiste até a próxima edição).
    const RETRY_DELAYS: [Duration; 3] = [
        Duration::from_secs(5),
        Duration::from_secs(30),
        Duration::from_secs(120),
    ];

    /// Espera total pelas gravações no encerramento.
    const FLUSH_LIMIT: Duration = SHUTDOWN_SAVE_LIMIT;

    /// Lê os quatro arquivos e fica com os repositórios (guarda quais ficaram protegidos).
    pub fn load(repos: Repositories) -> (Self, Loaded) {
        let Repositories {
            mut settings,
            mut state,
            mut setlists,
            mut history,
        } = repos;
        let loaded = Loaded {
            settings: settings.load(),
            state: state.load(),
            setlists: setlists.load(),
            history: history.load(),
        };
        let flags = [
            loaded.settings.read_only,
            loaded.state.read_only,
            loaded.setlists.read_only,
            loaded.history.read_only,
        ];
        let read_only = FileKind::ALL
            .into_iter()
            .zip(flags)
            .filter_map(|(kind, reason)| reason.map(|r| (kind, r)))
            .collect();
        let from_backup = [
            loaded.settings.from_backup,
            loaded.state.from_backup,
            loaded.setlists.from_backup,
            loaded.history.from_backup,
        ];
        let coordinator = Self {
            files: [
                stored(settings, |d| d.settings),
                stored(state, |d| d.state),
                stored(setlists, |d| d.library),
                stored(history, |d| d.log),
            ],
            saver: SaveScheduler::default(),
            attempts: [0; 4],
            unsaved: [false; 4],
            read_only,
            from_backup,
        };
        (coordinator, loaded)
    }

    fn file(&mut self, kind: FileKind) -> &mut dyn PersistedFile {
        self.files[kind.index()].as_mut()
    }

    /// Arquivos que não serão gravados nesta sessão.
    pub fn read_only(&self) -> &[(FileKind, ReadOnlyReason)] {
        &self.read_only
    }

    fn is_read_only(&self, kind: FileKind) -> bool {
        self.read_only_reason(kind).is_some()
    }

    fn read_only_reason(&self, kind: FileKind) -> Option<ReadOnlyReason> {
        self.read_only
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, reason)| *reason)
    }

    /// Mudança feita pelo usuário: grava depois do atraso (e zera as tentativas).
    pub fn mark(&mut self, kind: FileKind, now: Instant) {
        if self.is_read_only(kind) {
            return;
        }
        self.attempts[kind.index()] = 0;
        self.saver.mark(kind, now);
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.saver.next_deadline()
    }

    /// Há gravação vencida (a fotografia só é montada quando há)?
    pub fn has_due(&self, now: Instant) -> bool {
        self.saver.has_due(now)
    }

    /// Grava os arquivos cujo prazo venceu.
    pub fn save_due(&mut self, now: Instant, data: &Snapshot<'_>) {
        for kind in self.saver.take_due(now) {
            self.file(kind).save(data);
        }
    }

    /// Grava já tudo o que está pendente (antes de um backup).
    fn save_pending(&mut self, data: &Snapshot<'_>) {
        for kind in self.saver.take_all() {
            self.file(kind).save(data);
        }
    }

    /// Resultados das gravações: agenda novas tentativas com espera crescente depois de
    /// uma falha e avisa quando um arquivo que falhou volta a ser gravado.
    pub fn poll_results(&mut self, now: Instant) -> Vec<SaveReport> {
        let mut reports = Vec::new();
        for kind in FileKind::ALL {
            // A última gravação terminada é a que vale para o disco.
            let Some(last) = self.file(kind).take_results().into_iter().last() else {
                continue;
            };
            let i = kind.index();
            match last {
                Ok(()) => {
                    self.attempts[i] = 0;
                    if std::mem::replace(&mut self.unsaved[i], false) {
                        reports.push(SaveReport::Recovered(kind));
                    }
                }
                Err(failure) => {
                    self.unsaved[i] = true;
                    let delay = Self::RETRY_DELAYS
                        .get(usize::from(self.attempts[i]))
                        .copied();
                    if let Some(delay) = delay {
                        self.attempts[i] += 1;
                        self.saver.mark_at(kind, now + delay);
                    }
                    reports.push(SaveReport::Failed(SaveProblem {
                        file: kind,
                        message: failure.message,
                        retrying: delay.is_some(),
                    }));
                }
            }
        }
        reports
    }

    /// A versão da memória ainda não está no disco (a última gravação falhou)?
    fn is_unsaved(&self, kind: FileKind) -> bool {
        self.unsaved[kind.index()] && !self.is_read_only(kind)
    }

    /// O backup leva também a cópia `.bak` deste arquivo? Só a de um protegido (os outros
    /// foram regravados): o que não pôde ser lido (principal ou `.bak` preso, ilegível sem
    /// cópia; A11-4) ou cujo conteúdo veio da cópia (o de versão mais nova lido do `.bak`;
    /// A12-1). O de versão mais nova lido do próprio principal leva só o principal.
    fn backs_up_the_bak(&self, kind: FileKind) -> bool {
        self.read_only_reason(kind).is_some_and(|reason| {
            reason == ReadOnlyReason::Unreadable || self.from_backup[kind.index()]
        })
    }

    /// O que o backup leva: tudo do disco, depois de gravar o pendente, exceto os arquivos
    /// cuja última gravação falhou (esses vão da memória). Os protegidos sempre do disco, o
    /// principal e, pela regra de [`Self::backs_up_the_bak`], a cópia `.bak`, que pode ser
    /// a boa (o conteúdo da memória, quando veio dela, ou a única cópia), com o nome que a
    /// infra dá a ela ([`Repository::backup_path`]; A12-3).
    pub fn backup_plan(&mut self, data: &Snapshot<'_>) -> BackupPlan {
        self.save_pending(data);
        let mut plan = BackupPlan::default();
        for kind in FileKind::ALL {
            let name = kind.file_name().to_owned();
            let from_memory = self.is_unsaved(kind);
            let file = self.files[kind.index()].as_ref();
            if from_memory && let Ok(bytes) = file.serialize(data) {
                plan.files.push((name, bytes));
                continue;
            }
            plan.copies.push((name, file.path().to_path_buf()));
            if self.backs_up_the_bak(kind) {
                let bak = file.backup_path();
                if let Some(bak_name) = bak.file_name() {
                    let bak_name = bak_name.to_string_lossy().into_owned();
                    plan.copies.push((bak_name, bak));
                }
            }
        }
        plan
    }

    /// Só as configurações (cópia antes de “Restaurar padrões”).
    pub fn settings_backup(&self, data: &Snapshot<'_>) -> BackupPlan {
        let mut plan = BackupPlan::default();
        let settings = self.files[FileKind::Settings.index()].as_ref();
        if let Ok(bytes) = settings.serialize(data) {
            plan.files
                .push((FileKind::Settings.file_name().to_owned(), bytes));
        }
        plan
    }

    /// Encerramento: grava o que mudou e o que não chegou ao disco (mesmo com as novas
    /// tentativas esgotadas) e espera as gravações por até `FLUSH_LIMIT` no total.
    pub fn shutdown(&mut self, now: Instant, data: &Snapshot<'_>) {
        // Mesma apuração do `poll_results`: uma falha ainda no canal também é regravada. Sem
        // interface para avisar, as falhas vão para o log.
        for report in self.poll_results(now) {
            if let SaveReport::Failed(problem) = report {
                log::warn!(
                    "{} não foi gravado antes do encerramento: {}",
                    problem.file.file_name(),
                    problem.message
                );
            }
        }
        let mut kinds = self.saver.take_all();
        for kind in FileKind::ALL {
            if self.is_unsaved(kind) && !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        for kind in kinds {
            self.file(kind).save(data);
        }
        let deadline = now + Self::FLUSH_LIMIT;
        for file in &mut self.files {
            // Prazo esgotado: os demais também não terminariam a tempo.
            if !file.flush_blocking(deadline) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;
    use crate::testing::MemoryRepository;

    /// O que o teste observa nos quatro dublês (prazos e respostas na ordem de
    /// `FileKind::ALL`).
    #[derive(Default)]
    struct Probes {
        flushes: Vec<Rc<RefCell<Vec<Instant>>>>,
        flush_ok: Vec<Rc<Cell<bool>>>,
        history_fail: Rc<RefCell<Option<String>>>,
        history_saved: Rc<RefCell<Vec<PracticeLog>>>,
    }

    impl Probes {
        fn watch<T>(&mut self, repo: MemoryRepository<T>) -> Box<MemoryRepository<T>> {
            self.flushes.push(Rc::clone(&repo.flushes));
            self.flush_ok.push(Rc::clone(&repo.flush_ok));
            Box::new(repo)
        }
    }

    /// Coordenador sobre repositórios em memória.
    fn probed() -> (PersistenceCoordinator, Probes) {
        let mut p = Probes::default();
        let history = MemoryRepository::<PracticeLog>::new("history.json", None);
        p.history_fail = Rc::clone(&history.fail);
        p.history_saved = Rc::clone(&history.saved);
        let repos = Repositories {
            settings: p.watch(MemoryRepository::<AppSettings>::new("settings.json", None)),
            state: p.watch(MemoryRepository::<AppState>::new("state.json", None)),
            setlists: p.watch(MemoryRepository::<SetlistLibrary>::new(
                "setlists.json",
                None,
            )),
            history: p.watch(history),
        };
        (PersistenceCoordinator::load(repos).0, p)
    }

    /// Coordenador; devolve a chave de falha do histórico.
    fn coordinator() -> (PersistenceCoordinator, Rc<RefCell<Option<String>>>) {
        let (c, p) = probed();
        (c, p.history_fail)
    }

    #[test]
    fn shutdown_collects_results_still_in_the_channel_before_deciding() {
        let (mut c, p) = probed();
        let data = Data::new();
        let t0 = Instant::now();
        // A falha fica no canal, sem `poll_results` antes do encerramento.
        save_history(&mut c, &p.history_fail, true, t0, &data);
        *p.history_fail.borrow_mut() = None;
        c.shutdown(t0 + SaveScheduler::DELAY, &data.snapshot());
        assert_eq!(
            p.history_saved.borrow().len(),
            1,
            "regravado no encerramento"
        );
    }

    #[test]
    fn shutdown_waits_with_one_total_deadline_and_stops_at_the_first_timeout() {
        let data = Data::new();
        let t0 = Instant::now();
        let limit = t0 + PersistenceCoordinator::FLUSH_LIMIT;
        let (mut c, p) = probed();
        c.shutdown(t0, &data.snapshot());
        for (kind, flushes) in FileKind::ALL.iter().zip(&p.flushes) {
            assert_eq!(
                *flushes.borrow(),
                vec![limit],
                "{kind:?}: o mesmo prazo total"
            );
        }
        let (mut c, p) = probed();
        p.flush_ok[FileKind::State.index()].set(false);
        c.shutdown(t0, &data.snapshot());
        let waited: Vec<usize> = p.flushes.iter().map(|f| f.borrow().len()).collect();
        assert_eq!(
            waited,
            vec![1, 1, 0, 0],
            "depois do 1º `false`, ninguém mais espera"
        );
    }

    struct Data {
        settings: AppSettings,
        state: AppState,
        library: SetlistLibrary,
        log: PracticeLog,
    }

    impl Data {
        fn new() -> Self {
            Self {
                settings: AppSettings::default(),
                state: AppState::default(),
                library: SetlistLibrary::default(),
                log: PracticeLog::default(),
            }
        }

        fn snapshot(&self) -> Snapshot<'_> {
            Snapshot {
                settings: &self.settings,
                state: &self.state,
                library: &self.library,
                log: &self.log,
            }
        }
    }

    /// Grava o histórico já (com ou sem falha), sem colher o resultado.
    fn save_history(
        c: &mut PersistenceCoordinator,
        fail: &Rc<RefCell<Option<String>>>,
        failing: bool,
        now: Instant,
        data: &Data,
    ) {
        *fail.borrow_mut() = failing.then(|| "negado".to_owned());
        c.mark(FileKind::History, now);
        c.save_due(now + SaveScheduler::DELAY, &data.snapshot());
    }

    #[test]
    fn a_batch_ending_in_success_recovers_the_file() {
        let (mut c, fail) = coordinator();
        let data = Data::new();
        let t0 = Instant::now();
        save_history(&mut c, &fail, true, t0, &data);
        assert!(matches!(
            c.poll_results(t0).as_slice(),
            [SaveReport::Failed(SaveProblem { retrying: true, .. })]
        ));
        // Lote misto [Err, Ok]: vale o último, o disco tem a versão da memória.
        save_history(&mut c, &fail, true, t0, &data);
        save_history(&mut c, &fail, false, t0, &data);
        assert_eq!(
            c.poll_results(t0),
            vec![SaveReport::Recovered(FileKind::History)]
        );
        assert!(!c.is_unsaved(FileKind::History));
        assert_eq!(c.next_deadline(), None, "sem nova tentativa");
    }

    #[test]
    fn a_batch_ending_in_failure_stays_unsaved_and_retries() {
        let (mut c, fail) = coordinator();
        let data = Data::new();
        let t0 = Instant::now();
        // Lote misto [Ok, Err].
        save_history(&mut c, &fail, false, t0, &data);
        save_history(&mut c, &fail, true, t0, &data);
        let reports = c.poll_results(t0);
        assert!(
            matches!(
                reports.as_slice(),
                [SaveReport::Failed(SaveProblem {
                    file: FileKind::History,
                    retrying: true,
                    ..
                })]
            ),
            "{reports:?}"
        );
        assert!(c.is_unsaved(FileKind::History));
        assert_eq!(
            c.next_deadline(),
            Some(t0 + PersistenceCoordinator::RETRY_DELAYS[0])
        );
    }

    /// Backup com arquivos protegidos (A11-4, A12-1): o que não pôde ser lido e o de versão
    /// mais nova lido do `.bak` levam também a cópia `.bak` (o conteúdo da memória pode ter
    /// vindo dela, ou ela é a única cópia boa); o de versão mais nova lido do principal e os
    /// gravados, só o principal do disco.
    #[test]
    fn the_backup_of_an_unreadable_file_also_copies_its_bak() {
        use crate::testing::read_only_outcome;
        let repos = Repositories {
            settings: Box::new(MemoryRepository::with_outcome(
                "settings.json",
                read_only_outcome(AppSettings::default(), ReadOnlyReason::NewerVersion),
            )),
            state: Box::new(MemoryRepository::with_outcome(
                "state.json",
                LoadOutcome {
                    from_backup: true,
                    ..read_only_outcome(AppState::default(), ReadOnlyReason::NewerVersion)
                },
            )),
            setlists: Box::new(MemoryRepository::with_outcome(
                "setlists.json",
                LoadOutcome {
                    from_backup: true,
                    ..read_only_outcome(SetlistLibrary::default(), ReadOnlyReason::Unreadable)
                },
            )),
            history: Box::new(MemoryRepository::<PracticeLog>::new("history.json", None)),
        };
        let (mut c, _) = PersistenceCoordinator::load(repos);
        let data = Data::new();
        let plan = c.backup_plan(&data.snapshot());
        let dir = PathBuf::from("C:/dados");
        let copy = |name: &str| (name.to_owned(), dir.join(name));
        assert_eq!(
            plan.copies,
            vec![
                copy("settings.json"),
                copy("state.json"),
                copy("state.json.bak"),
                copy("setlists.json"),
                copy("setlists.json.bak"),
                copy("history.json"),
            ]
        );
        assert!(plan.files.is_empty());
    }

    /// Um repositório em memória cuja cópia tem outro nome que `….json.bak`.
    struct RenamedBackup(MemoryRepository<SetlistLibrary>);

    impl Repository<SetlistLibrary> for RenamedBackup {
        fn load(&mut self) -> LoadOutcome<SetlistLibrary> {
            self.0.load()
        }

        fn save(&mut self, value: &SetlistLibrary) {
            self.0.save(value);
        }

        fn take_results(&mut self) -> Vec<SaveResult> {
            self.0.take_results()
        }

        fn flush_blocking(&mut self, deadline: Instant) -> bool {
            self.0.flush_blocking(deadline)
        }

        fn path(&self) -> &Path {
            self.0.path()
        }

        fn backup_path(&self) -> PathBuf {
            self.0.path().with_file_name("setlists.copia")
        }

        fn serialize(&self, value: &SetlistLibrary) -> Result<Vec<u8>, String> {
            self.0.serialize(value)
        }
    }

    /// O nome da cópia `.bak` no backup é o do caminho que o repositório dá a ela (a regra
    /// do nome é da infra), não montado de novo aqui (A12-3); o dublê em memória dá o
    /// mesmo nome que a infra (`….json.bak`).
    #[test]
    fn the_bak_copy_takes_its_name_from_the_repository() {
        use crate::testing::read_only_outcome;
        let memory = MemoryRepository::<SetlistLibrary>::new("setlists.json", None);
        assert_eq!(
            memory.backup_path(),
            PathBuf::from("C:/dados/setlists.json.bak")
        );
        let unreadable = read_only_outcome(SetlistLibrary::default(), ReadOnlyReason::Unreadable);
        let repos = Repositories {
            settings: Box::new(MemoryRepository::<AppSettings>::new("settings.json", None)),
            state: Box::new(MemoryRepository::<AppState>::new("state.json", None)),
            setlists: Box::new(RenamedBackup(MemoryRepository::with_outcome(
                "setlists.json",
                unreadable,
            ))),
            history: Box::new(MemoryRepository::<PracticeLog>::new("history.json", None)),
        };
        let (mut c, _) = PersistenceCoordinator::load(repos);
        let data = Data::new();
        let plan = c.backup_plan(&data.snapshot());
        let bak = PathBuf::from("C:/dados/setlists.copia");
        assert!(
            plan.copies.contains(&("setlists.copia".to_owned(), bak)),
            "{:?}",
            plan.copies
        );
        assert!(
            !plan
                .copies
                .iter()
                .any(|(name, _)| name == "setlists.json.bak"),
            "{:?}",
            plan.copies
        );
    }

    #[test]
    fn debounces() {
        let t0 = Instant::now();
        let mut s = SaveScheduler::default();
        s.mark(FileKind::State, t0);
        s.mark(FileKind::State, t0 + Duration::from_secs(1));
        assert!(!s.has_due(t0 + Duration::from_millis(2000)));
        assert!(s.take_due(t0 + Duration::from_millis(2000)).is_empty());
        assert!(s.has_due(t0 + Duration::from_millis(2600)));
        assert_eq!(
            s.take_due(t0 + Duration::from_millis(2600)),
            vec![FileKind::State]
        );
        assert!(s.next_deadline().is_none());
    }

    #[test]
    fn mark_at_keeps_the_earlier_deadline() {
        let t0 = Instant::now();
        let mut s = SaveScheduler::default();
        s.mark(FileKind::History, t0);
        s.mark_at(FileKind::History, t0 + Duration::from_secs(60));
        assert_eq!(s.next_deadline(), Some(t0 + SaveScheduler::DELAY));
    }

    #[test]
    fn all_is_in_index_order() {
        for (i, kind) in FileKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), i);
        }
    }
}
