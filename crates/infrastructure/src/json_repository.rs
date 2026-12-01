//! Repositório de um agregado num arquivo JSON: leitura tolerante e gravação pela thread
//! de arquivos.
//!
//! Regras (§4.9): nunca sobrescrever um principal que não foi lido nem preservado; o `.bak`
//! só é renovado a partir de um principal válido (`BakPolicy`, na thread de arquivos); um
//! arquivo de versão mais nova ou que não pôde ser lido (o principal ou o `.bak`) fica
//! protegido (sem gravação) durante a sessão.

use std::fs;
use std::io::ErrorKind;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

use application::ports::{
    BackupIssue, LoadOutcome, ReadOnlyReason, Repository, SaveFailure, SaveResult,
};
use domain::Versioned;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::atomic_write::{backup_of, copy_atomic, not_found, retrying, sibling};
use crate::file_io::{FileIoHandle, RepoJob};

/// Repositório de um agregado num arquivo JSON.
pub struct JsonFileRepository<T> {
    path: PathBuf,
    io: FileIoHandle,
    preserver: Box<dyn Preserve>,
    read_only: Option<ReadOnlyReason>,
    results_tx: Sender<SaveResult>,
    results_rx: Receiver<SaveResult>,
    _marker: PhantomData<fn() -> T>,
}

impl<T> JsonFileRepository<T> {
    pub fn new(dir: &Path, name: &str, io: FileIoHandle) -> Self {
        Self::with_preserver(dir, name, io, Box::new(RenameOrCopy))
    }

    /// Com o guardião dos arquivos ilegíveis injetado (os testes simulam o que não pode ser
    /// guardado).
    fn with_preserver(
        dir: &Path,
        name: &str,
        io: FileIoHandle,
        preserver: Box<dyn Preserve>,
    ) -> Self {
        let (results_tx, results_rx) = mpsc::channel();
        Self {
            path: dir.join(name),
            io,
            preserver,
            read_only: None,
            results_tx,
            results_rx,
            _marker: PhantomData,
        }
    }

    fn fail(&self, message: String) {
        let _ = self.results_tx.send(Err(SaveFailure { message }));
    }
}

struct Parsed<T> {
    value: T,
    issues: usize,
    newer: bool,
}

impl<T> Parsed<T> {
    /// Aceita o arquivo lido (o principal ou o `.bak`) como o resultado: valor, correções e,
    /// de versão mais nova, o arquivo protegido. `true` se ele é confiável (não é de versão
    /// mais nova).
    fn adopt(self, outcome: &mut LoadOutcome<T>) -> bool {
        outcome.value = self.value;
        outcome.issues = self.issues;
        if self.newer {
            outcome.read_only = Some(ReadOnlyReason::NewerVersion);
        }
        !self.newer
    }
}

fn parse<T: DeserializeOwned + Versioned>(bytes: &[u8]) -> Result<Parsed<T>, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if !value.is_object() {
        return Err("o conteúdo não é um objeto JSON".to_owned());
    }
    let version = value.get("version").and_then(Value::as_u64).unwrap_or(0);
    let newer = version > u64::from(T::CURRENT_VERSION);
    let (parsed, issues) = domain::lenient::count_issues(|| serde_json::from_value::<T>(value));
    Ok(Parsed {
        value: parsed.map_err(|e| e.to_string())?,
        issues,
        newer,
    })
}

/// Lê o arquivo, tentando de novo se outro programa o segura por um instante.
fn read_with_retries(path: &Path) -> std::io::Result<Vec<u8>> {
    retrying(|| fs::read(path), not_found)
}

/// Nome livre `arquivo.corrompido-AAAAMMDD-HHMMSS[-n]`.
fn corrupted_name(path: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = sibling(path, &format!(".corrompido-{stamp}"));
    if !base.exists() {
        return base;
    }
    (1..1000)
        .map(|n| sibling(path, &format!(".corrompido-{stamp}-{n}")))
        .find(|p| !p.exists())
        .unwrap_or(base)
}

/// Guarda um arquivo ilegível como `.corrompido-…` antes de qualquer gravação (o principal
/// ou o `.bak`).
trait Preserve {
    /// `false` se não foi possível guardá-lo (o arquivo fica protegido na sessão).
    fn preserve(&self, path: &Path) -> bool;
}

/// Renomeia o arquivo ilegível ou, se ele estiver preso, o copia ([`copy_atomic`]).
struct RenameOrCopy;

impl Preserve for RenameOrCopy {
    fn preserve(&self, path: &Path) -> bool {
        let target = corrupted_name(path);
        if fs::rename(path, &target).is_ok() {
            return true;
        }
        match copy_atomic(path, &target) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("não foi possível preservar {}: {e}", path.display());
                false
            }
        }
    }
}

/// `path` existe mas não abre (bloqueado, sem permissão) mesmo depois das novas tentativas:
/// o arquivo fica protegido nesta sessão (a próxima abertura tenta de novo).
fn mark_unreadable<T>(outcome: &mut LoadOutcome<T>, path: &Path, error: &std::io::Error) {
    log::warn!("não foi possível ler {}: {error}", path.display());
    outcome.read_only = Some(ReadOnlyReason::Unreadable);
}

impl<T: Serialize + DeserializeOwned + Default + Versioned> JsonFileRepository<T> {
    /// Consulta o `.bak` (o principal ausente, ilegível ou preso). Lido, o conteúdo dele vai
    /// para `outcome` (`from_backup`); ausente, nada muda. Sem poder usá-lo, o valor fica o
    /// que já está em `outcome` e `backup` diz o motivo: um `.bak` que existe mas não abre
    /// protege o arquivo (a gravação seguinte o renovaria a partir do padrão, e ele pode ser
    /// a única cópia boa); um `.bak` ilegível é guardado como `.corrompido-…` antes de
    /// qualquer gravação (a 2ª o renovaria) e, sem cópia, o arquivo fica protegido.
    fn load_backup(&self, outcome: &mut LoadOutcome<T>) {
        let bak = self.backup_path();
        let bytes = match read_with_retries(&bak) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return,
            Err(e) => {
                mark_unreadable(outcome, &bak, &e);
                outcome.backup = Some(BackupIssue::Unreadable);
                return;
            }
        };
        match parse::<T>(&bytes) {
            Ok(p) => {
                p.adopt(outcome);
                outcome.from_backup = true;
            }
            Err(e) => {
                log::warn!("{} ilegível: {e}", bak.display());
                let preserved = self.preserver.preserve(&bak);
                if !preserved {
                    outcome.read_only = Some(ReadOnlyReason::Unreadable);
                }
                outcome.backup = Some(BackupIssue::Illegible { preserved });
            }
        }
    }
}

impl<T: Serialize + DeserializeOwned + Default + Versioned> Repository<T>
    for JsonFileRepository<T>
{
    /// Lê o principal e, sem ele utilizável, o `.bak`. O `LoadOutcome` diz o que houve com
    /// cada um (A10-1): `missing`, `corrupted` e `preserved` são do principal; `from_backup` e
    /// `backup`, da cópia; `read_only` vale para qualquer dos dois (o principal preso se
    /// deriva por `primary_unreadable`).
    fn load(&mut self) -> LoadOutcome<T> {
        let mut outcome = LoadOutcome::fresh(T::default());
        match read_with_retries(&self.path) {
            Ok(bytes) => {
                outcome.missing = false;
                match parse::<T>(&bytes) {
                    Ok(p) => {
                        if p.adopt(&mut outcome) {
                            // Recusado, o motivo já vai para o log e nada mais grava.
                            let _ = self.io.send_repo(RepoJob::Trust(self.path.clone()));
                        }
                    }
                    Err(e) => {
                        log::warn!("{} ilegível: {e}", self.path.display());
                        outcome.corrupted = true;
                        outcome.preserved = self.preserver.preserve(&self.path);
                        self.load_backup(&mut outcome);
                        // Sem cópia do arquivo ruim, ele não pode ser sobrescrito.
                        if !outcome.preserved {
                            outcome.read_only = Some(ReadOnlyReason::Unreadable);
                        }
                    }
                }
            }
            // Sem o principal, mas com `.bak` (gravação interrompida): recupera. Um `.bak`
            // ilegível era a única cópia: `backup` o diz (aviso, não primeira execução).
            Err(e) if e.kind() == ErrorKind::NotFound => self.load_backup(&mut outcome),
            Err(e) => {
                outcome.missing = false;
                self.load_backup(&mut outcome);
                mark_unreadable(&mut outcome, &self.path, &e);
            }
        }
        self.read_only = outcome.read_only;
        outcome
    }

    fn save(&mut self, value: &T) {
        if self.read_only.is_some() {
            return;
        }
        let bytes = match self.serialize(value) {
            Ok(bytes) => bytes,
            Err(message) => return self.fail(message),
        };
        let sent = self.io.send_repo(RepoJob::Write {
            path: self.path.clone(),
            bytes,
            reply: self.results_tx.clone(),
        });
        if let Err(why) = sent {
            self.fail(why.message().to_owned());
        }
    }

    fn take_results(&mut self) -> Vec<SaveResult> {
        self.results_rx.try_iter().collect()
    }

    fn flush_blocking(&mut self, deadline: Instant) -> bool {
        self.io.flush_writes(deadline)
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn backup_path(&self) -> PathBuf {
        backup_of(&self.path)
    }

    /// JSON com `"version"` (o domínio não guarda a versão do formato).
    fn serialize(&self, value: &T) -> Result<Vec<u8>, String> {
        let mut json = serde_json::to_value(value).map_err(|e| e.to_string())?;
        let Value::Object(map) = &mut json else {
            return Err("o conteúdo não é um objeto JSON".to_owned());
        };
        map.insert("version".to_owned(), Value::from(T::CURRENT_VERSION));
        serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atomic_write::{ATTEMPT_WAIT, ATTEMPTS};
    use crate::file_io::FileIoThread;
    use crate::test_support::{CountingWaker, TempDir, count_with, soon};
    use application::AppState;
    use domain::{AppSettings, IdGenerator, ItemRef, PracticeLog, SetlistLibrary};
    use std::sync::Arc;
    use std::time::Duration;

    fn repo<T>(dir: &Path, name: &str) -> JsonFileRepository<T> {
        JsonFileRepository::new(
            dir,
            name,
            FileIoThread::spawn(Arc::new(CountingWaker::default())),
        )
    }

    /// Os arquivos de `dir` cujo nome começa com `prefix`.
    fn starting_with(dir: &Path, prefix: &str) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix))
            })
            .collect()
    }

    #[test]
    fn round_trip_writes_version_and_rotates_bak() {
        let dir = TempDir::new("rt");
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        assert!(r.load().missing);
        let s = AppSettings {
            daily_goal_min: domain::settings::DailyGoalMinutes::new(90),
            ..AppSettings::default()
        };
        r.save(&s);
        r.save(&s);
        r.flush_blocking(soon());
        assert_eq!(
            r.take_results(),
            vec![Ok(()), Ok(())],
            "sucessos informados"
        );
        assert!(
            dir.join("settings.json.bak").exists(),
            "2ª gravação da execução gera .bak"
        );
        let text = fs::read_to_string(dir.join("settings.json")).unwrap();
        assert!(text.contains("\"version\": 1"));
        let mut r2: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        assert_eq!(r2.load().value, s);
        assert_eq!(count_with(&dir, ".tmp"), 0);
    }

    fn round_trip<T>(dir: &Path, name: &str, value: &T)
    where
        T: Serialize + DeserializeOwned + Default + Versioned + PartialEq + std::fmt::Debug,
    {
        let mut r: JsonFileRepository<T> = repo(dir, name);
        r.load();
        r.save(value);
        r.flush_blocking(soon());
        assert_eq!(r.take_results(), vec![Ok(())], "{name}");
        let mut again: JsonFileRepository<T> = repo(dir, name);
        let out = again.load();
        assert_eq!(&out.value, value, "{name}");
        assert_eq!(out.issues, 0, "{name}");
        assert!(!out.missing && !out.corrupted && out.read_only.is_none());
    }

    #[test]
    fn all_four_files_round_trip() {
        let dir = TempDir::new("four");
        let mut settings = AppSettings::default();
        settings.behavior.count_in_default = false;
        settings.audio.device_id = Some("{0.0.0.00000000}.{abc}".into());
        round_trip(&dir, "settings.json", &settings);

        let mut ids = IdGenerator::new(9);
        let library = SetlistLibrary::sample(&mut ids);
        round_trip(&dir, "setlists.json", &library);

        let first = &library.setlists()[0];
        // O preset corrente em 6/8 pontuado: o pulso também faz a ida e volta (R1-6).
        let mut current = first.items[2].preset.clone();
        current.choose_signature(domain::TimeSignature::new(6, 8));
        current.cycle_accent(1);
        assert_eq!(current.measure().pulse(), domain::Pulse::Dotted);
        let state = AppState {
            current,
            loaded: Some(ItemRef {
                setlist: first.id,
                item: first.items[2].id,
            }),
            screen: "treinador".into(),
        };
        round_trip(&dir, "state.json", &state);

        let mut log = PracticeLog::default();
        let start = chrono::DateTime::parse_from_rfc3339("2026-11-20T21:15:00-03:00").unwrap();
        assert!(log.add(domain::HistoryEntry {
            start,
            secs: 1260,
            item_id: Some(first.items[0].id),
            exercise: "Aquecimento".into(),
            mode: domain::SessionMode::Free,
            bpm_start: domain::Bpm::new(80.0),
            bpm_end: domain::Bpm::new(96.0),
            bpm_max: domain::Bpm::new(100.0),
            pulse: domain::Pulse::Dotted,
            den: 8,
            run: None,
        }));
        round_trip(&dir, "history.json", &log);
    }

    #[test]
    fn corrupted_file_is_preserved_and_bak_is_used() {
        let dir = TempDir::new("bak");
        let good = serde_json::to_vec(&AppSettings::default()).unwrap();
        fs::write(dir.join("settings.json.bak"), &good).unwrap();
        fs::write(dir.join("settings.json"), b"{ quebrado").unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert!(out.corrupted && out.preserved && out.from_backup && out.read_only.is_none());
        assert_eq!(out.backup, None, "o ilegível era o principal");
        assert_eq!(count_with(&dir, ".corrompido-"), 1);
        // O ruim foi renomeado: a 1ª gravação cria o principal sem renovar o `.bak` (não há
        // principal para copiar), e o `.bak` bom fica. O `BakPolicy` diante de um principal
        // ruim que continua no lugar é testado em
        // `an_illegible_primary_held_for_reading_is_preserved_by_copy`.
        r.save(&AppSettings::default());
        r.flush_blocking(soon());
        assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), good);
    }

    #[test]
    fn a_newer_bak_behind_a_corrupted_primary_disables_saving() {
        let dir = TempDir::new("newerbak");
        fs::write(
            dir.join("settings.json.bak"),
            br#"{"version": 99, "daily_goal_min": 45}"#,
        )
        .unwrap();
        fs::write(dir.join("settings.json"), b"{ quebrado").unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert!(out.corrupted && out.from_backup);
        assert_eq!(out.value.daily_goal_min.get(), 45);
        assert_eq!(out.read_only, Some(ReadOnlyReason::NewerVersion));
        r.save(&AppSettings::default());
        r.flush_blocking(soon());
        assert!(r.take_results().is_empty(), "nada enviado à gravação");
        assert!(
            !dir.join("settings.json").exists(),
            "o principal não é recriado sobre a versão mais nova"
        );
    }

    #[test]
    fn missing_primary_is_recovered_from_bak() {
        let dir = TempDir::new("nobak");
        let s = AppSettings {
            daily_goal_min: domain::settings::DailyGoalMinutes::new(30),
            ..AppSettings::default()
        };
        fs::write(
            dir.join("settings.json.bak"),
            serde_json::to_vec(&s).unwrap(),
        )
        .unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert!(out.from_backup && out.missing && !out.corrupted);
        assert_eq!(out.backup, None);
        assert_eq!(out.value, s);
    }

    /// Sem o principal, um `.bak` ilegível era a única cópia (I9-2): ele é guardado antes da
    /// 1ª gravação (a 2ª o renovaria) e o resultado diz o problema da cópia, não a primeira
    /// execução; o principal só está ausente (A10-1).
    #[test]
    fn an_illegible_bak_without_the_primary_is_preserved_and_reported() {
        let dir = TempDir::new("bakruim");
        fs::write(dir.join("settings.json.bak"), b"{ quebrado").unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert!(out.missing && !out.corrupted && !out.from_backup);
        assert_eq!(
            out.backup,
            Some(BackupIssue::Illegible { preserved: true }),
            "o ilegível era a cópia .bak (A9-6, A10-1)"
        );
        assert!(out.used_default() && out.differs_from_disk());
        assert_eq!(out.read_only, None, "guardado: pode gravar");
        assert_eq!(out.value, AppSettings::default());
        assert_eq!(count_with(&dir, ".bak.corrompido-"), 1);
        save_twice(&mut r);
        assert_eq!(r.take_results(), vec![Ok(()), Ok(())]);
        let copies = starting_with(&dir, "settings.json.bak.corrompido-");
        assert_eq!(copies.len(), 1, "a cópia continua depois das gravações");
        assert_eq!(fs::read(&copies[0]).unwrap(), b"{ quebrado");
    }

    /// Principal e `.bak` ilegíveis (I10-7): ilegível, valor padrão, nenhum dado do `.bak`,
    /// as duas cópias guardadas e intactas depois de duas gravações.
    #[test]
    fn an_illegible_primary_and_bak_are_both_preserved() {
        let dir = TempDir::new("doisruins");
        fs::write(dir.join("settings.json"), b"{ quebrado").unwrap();
        fs::write(dir.join("settings.json.bak"), b"{ quebrado .bak").unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert!(out.corrupted && out.preserved && !out.from_backup && !out.missing);
        assert_eq!(
            out.backup,
            Some(BackupIssue::Illegible { preserved: true }),
            "o .bak também era ilegível"
        );
        assert_eq!(out.read_only, None, "guardados: pode gravar");
        assert_eq!(out.value, AppSettings::default());
        let copies = |prefix: &str| starting_with(&dir, prefix);
        assert_eq!(copies("settings.json.corrompido-").len(), 1);
        assert_eq!(copies("settings.json.bak.corrompido-").len(), 1);
        save_twice(&mut r);
        assert_eq!(r.take_results(), vec![Ok(()), Ok(())]);
        let primary = copies("settings.json.corrompido-");
        let bak = copies("settings.json.bak.corrompido-");
        assert_eq!(
            (primary.len(), bak.len()),
            (1, 1),
            "nenhuma cópia nova nem perdida"
        );
        assert_eq!(fs::read(&primary[0]).unwrap(), b"{ quebrado");
        assert_eq!(fs::read(&bak[0]).unwrap(), b"{ quebrado .bak");
    }

    /// A cópia `.bak` tem um nome só (A11-4): `backup_path` é onde a 2ª gravação a renova e
    /// de onde a leitura a recupera.
    #[test]
    fn backup_path_is_where_the_bak_is_renewed_and_read() {
        let dir = TempDir::new("bakpath");
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        assert_eq!(r.backup_path(), dir.join("settings.json.bak"));
        assert!(r.load().missing);
        save_twice(&mut r);
        assert_eq!(r.take_results(), vec![Ok(()), Ok(())]);
        assert!(r.backup_path().exists(), "a 2ª gravação renovou o .bak");
        fs::remove_file(r.path()).unwrap();
        let mut again: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = again.load();
        assert!(out.missing && out.from_backup, "a leitura achou o .bak");
    }

    /// Um principal ilegível que outro programa abre só para leitura (I11-5): o `rename`
    /// falha (sem compartilhar a exclusão) e a cópia o guarda; o arquivo pode ser gravado e o
    /// `.corrompido-…` continua intacto depois das gravações. O principal ruim continua no
    /// lugar e não é confiável (I12-3): a 1ª gravação não renova o `.bak` bom a partir dele
    /// (`BakPolicy`); a 2ª o renova a partir da 1ª.
    #[cfg(windows)]
    #[test]
    fn an_illegible_primary_held_for_reading_is_preserved_by_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 1;
        let dir = TempDir::new("copiaruim");
        let path = dir.join("settings.json");
        let good = good_bak(&dir);
        fs::write(&path, b"{ quebrado").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert!(out.corrupted && out.preserved && out.from_backup && !out.missing);
        assert_eq!(out.value.daily_goal_min.get(), 30, "dados do .bak");
        assert_eq!(out.read_only, None, "guardado pela cópia: pode gravar");
        let copies = starting_with(&dir, "settings.json.corrompido-");
        assert_eq!(copies.len(), 1);
        assert_eq!(fs::read(&copies[0]).unwrap(), b"{ quebrado");
        assert!(
            path.exists(),
            "copiado, não renomeado: o principal continua"
        );
        drop(held);
        r.save(&AppSettings::default());
        r.flush_blocking(soon());
        assert_eq!(
            fs::read(r.backup_path()).unwrap(),
            good,
            "o .bak não é renovado a partir do principal ilegível"
        );
        r.save(&AppSettings::default());
        r.flush_blocking(soon());
        assert_eq!(r.take_results(), vec![Ok(()), Ok(())]);
        assert_eq!(
            fs::read(r.backup_path()).unwrap(),
            fs::read(&path).unwrap(),
            "a 2ª gravação o renova a partir da 1ª"
        );
        assert_eq!(
            starting_with(&dir, "settings.json.corrompido-"),
            copies,
            "nenhuma cópia nova nem perdida"
        );
        assert_eq!(fs::read(&copies[0]).unwrap(), b"{ quebrado");
    }

    /// Não consegue guardar nada (o `rename` e a cópia falhariam).
    struct CannotPreserve;

    impl Preserve for CannotPreserve {
        fn preserve(&self, _path: &Path) -> bool {
            false
        }
    }

    fn unpreservable(dir: &Path) -> JsonFileRepository<AppSettings> {
        JsonFileRepository::with_preserver(
            dir,
            "settings.json",
            FileIoThread::spawn(Arc::new(CountingWaker::default())),
            Box::new(CannotPreserve),
        )
    }

    /// Um principal ilegível que não pôde ser guardado (nem `rename` nem cópia; I12-4):
    /// protegido por `Unreadable`, nada enviado à gravação e o arquivo intacto.
    #[test]
    fn an_illegible_primary_that_cannot_be_preserved_protects_the_file() {
        let dir = TempDir::new("semguardar");
        let path = dir.join("settings.json");
        fs::write(&path, b"{ quebrado").unwrap();
        let mut r = unpreservable(&dir);
        let out = r.load();
        assert!(out.corrupted && !out.preserved && !out.from_backup && !out.missing);
        assert_eq!(out.backup, None, "sem .bak");
        assert_eq!(out.read_only, Some(ReadOnlyReason::Unreadable));
        save_twice(&mut r);
        assert!(r.take_results().is_empty(), "nada enviado à gravação");
        assert_eq!(fs::read(&path).unwrap(), b"{ quebrado");
        assert!(!r.backup_path().exists(), "nem .bak criado");
    }

    /// Um `.bak` ilegível que não pôde ser guardado, sem o principal (I12-4): `Illegible {
    /// preserved: false }`, protegido por `Unreadable`, o principal não é criado e o `.bak`
    /// fica intacto.
    #[test]
    fn an_illegible_bak_that_cannot_be_preserved_protects_the_file() {
        let dir = TempDir::new("baksemguardar");
        fs::write(dir.join("settings.json.bak"), b"{ quebrado").unwrap();
        let mut r = unpreservable(&dir);
        let out = r.load();
        assert!(out.missing && !out.corrupted && !out.from_backup);
        assert_eq!(
            out.backup,
            Some(BackupIssue::Illegible { preserved: false })
        );
        assert_eq!(out.read_only, Some(ReadOnlyReason::Unreadable));
        save_twice(&mut r);
        assert!(r.take_results().is_empty(), "nada enviado à gravação");
        assert!(!r.path().exists(), "o principal não é criado");
        assert_eq!(fs::read(r.backup_path()).unwrap(), b"{ quebrado");
    }

    #[test]
    fn two_corruptions_keep_two_copies() {
        let dir = TempDir::new("two");
        for _ in 0..2 {
            fs::write(dir.join("settings.json"), b"xx").unwrap();
            let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
            assert!(r.load().corrupted);
        }
        assert_eq!(count_with(&dir, ".corrompido-"), 2);
    }

    #[test]
    fn newer_version_disables_saving() {
        let dir = TempDir::new("newer");
        let original = br#"{"version": 99, "setlists": []}"#;
        fs::write(dir.join("setlists.json"), original).unwrap();
        let mut r: JsonFileRepository<SetlistLibrary> = repo(&dir, "setlists.json");
        assert_eq!(r.load().read_only, Some(ReadOnlyReason::NewerVersion));
        r.save(&SetlistLibrary::default());
        r.flush_blocking(soon());
        assert_eq!(fs::read(dir.join("setlists.json")).unwrap(), original);
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_is_protected_and_never_overwritten() {
        use crate::test_support::lock;
        let dir = TempDir::new("locked");
        let path = dir.join("history.json");
        let original = br#"{"version":1,"entries":[]}"#;
        fs::write(&path, original).unwrap();
        let held = lock(&path);
        let mut r: JsonFileRepository<PracticeLog> = repo(&dir, "history.json");
        let out = r.load();
        assert_eq!(out.read_only, Some(ReadOnlyReason::Unreadable));
        assert!(!out.corrupted && out.primary_unreadable());
        assert_eq!(out.backup, None, "sem .bak");
        drop(held);
        r.save(&PracticeLog::default());
        r.flush_blocking(soon());
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[cfg(windows)]
    #[test]
    fn read_retries_until_a_short_lock_is_released() {
        use crate::test_support::{lock, release_later};
        let dir = TempDir::new("readlock");
        let path = dir.join("settings.json");
        fs::write(&path, b"{\"version\":1}").unwrap();
        let released = release_later(lock(&path), Duration::from_millis(150));
        let started = std::time::Instant::now();
        assert_eq!(read_with_retries(&path).unwrap(), b"{\"version\":1}");
        assert!(started.elapsed() >= ATTEMPT_WAIT, "tentou de novo");
        released.join().unwrap();
    }

    /// Duas gravações (a 2ª renovaria o `.bak` a partir da 1ª) depois de `load`.
    fn save_twice(r: &mut JsonFileRepository<AppSettings>) {
        r.save(&AppSettings::default());
        r.save(&AppSettings::default());
        r.flush_blocking(soon());
    }

    fn good_bak(dir: &Path) -> Vec<u8> {
        let s = AppSettings {
            daily_goal_min: domain::settings::DailyGoalMinutes::new(30),
            ..AppSettings::default()
        };
        let bytes = serde_json::to_vec(&s).unwrap();
        fs::write(dir.join("settings.json.bak"), &bytes).unwrap();
        bytes
    }

    /// Um `.bak` que existe mas não abre não é "sem `.bak`" (I7-1): o arquivo fica protegido
    /// e o `.bak` continua o mesmo depois de duas gravações.
    #[cfg(windows)]
    #[test]
    fn a_locked_bak_behind_a_corrupted_primary_protects_the_file() {
        use crate::test_support::lock;
        let dir = TempDir::new("bakpreso");
        let good = good_bak(&dir);
        fs::write(dir.join("settings.json"), b"{ quebrado").unwrap();
        let held = lock(&dir.join("settings.json.bak"));
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        drop(held);
        assert!(out.corrupted && out.preserved && !out.from_backup && !out.missing);
        assert_eq!(out.backup, Some(BackupIssue::Unreadable));
        assert_eq!(out.read_only, Some(ReadOnlyReason::Unreadable));
        save_twice(&mut r);
        assert!(r.take_results().is_empty(), "nada enviado à gravação");
        assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), good);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_bak_without_the_primary_protects_the_file() {
        use crate::test_support::lock;
        let dir = TempDir::new("bakpresosem");
        let good = good_bak(&dir);
        let held = lock(&dir.join("settings.json.bak"));
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        drop(held);
        assert!(out.missing && !out.from_backup && !out.corrupted);
        assert_eq!(out.backup, Some(BackupIssue::Unreadable));
        assert!(!out.primary_unreadable(), "o preso é o .bak");
        assert_eq!(out.read_only, Some(ReadOnlyReason::Unreadable));
        save_twice(&mut r);
        assert!(
            !dir.join("settings.json").exists(),
            "o principal não é criado"
        );
        assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), good);
    }

    /// O principal válido mas preso, com um `.bak` bom (I8-7): os dados vêm do `.bak`, e o
    /// arquivo fica protegido (a gravação trocaria o principal, que pode ser mais novo que o
    /// `.bak`, por ele).
    #[cfg(windows)]
    #[test]
    fn a_locked_primary_with_a_good_bak_uses_it_and_protects_the_file() {
        use crate::test_support::lock;
        let dir = TempDir::new("principalpreso");
        let good = good_bak(&dir);
        let primary = br#"{"version":1,"daily_goal_min":60}"#;
        fs::write(dir.join("settings.json"), primary).unwrap();
        let held = lock(&dir.join("settings.json"));
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        drop(held);
        assert_eq!(out.value.daily_goal_min.get(), 30, "dados do .bak");
        assert!(out.from_backup && !out.missing && !out.corrupted);
        assert!(out.primary_unreadable() && out.backup.is_none());
        assert_eq!(out.read_only, Some(ReadOnlyReason::Unreadable));
        save_twice(&mut r);
        assert!(r.take_results().is_empty(), "nada enviado à gravação");
        assert_eq!(fs::read(dir.join("settings.json")).unwrap(), primary);
        assert_eq!(fs::read(dir.join("settings.json.bak")).unwrap(), good);
    }

    /// O `.bak` preso por um instante é lido nas novas tentativas.
    #[cfg(windows)]
    #[test]
    fn a_bak_locked_for_a_moment_is_recovered() {
        use crate::test_support::{lock, release_later};
        let dir = TempDir::new("bakinstante");
        good_bak(&dir);
        let released = release_later(
            lock(&dir.join("settings.json.bak")),
            Duration::from_millis(150),
        );
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        released.join().unwrap();
        assert!(out.from_backup && out.missing && out.read_only.is_none());
        assert_eq!(out.backup, None);
        assert_eq!(out.value.daily_goal_min.get(), 30, "dados do .bak");
    }

    #[test]
    fn invalid_values_are_corrected_and_counted() {
        let dir = TempDir::new("lenient");
        fs::write(
            dir.join("settings.json"),
            br#"{"version":1,"theme":"Neon","daily_goal_min":-3,"behavior":{"count_in_bars":7}}"#,
        )
        .unwrap();
        let mut r: JsonFileRepository<AppSettings> = repo(&dir, "settings.json");
        let out = r.load();
        assert_eq!(out.value.daily_goal_min.get(), 5);
        assert_eq!(out.value.behavior.count_in_bars.get(), 2);
        assert!(out.issues >= 3);
        assert!(!out.corrupted);
    }

    #[test]
    fn failed_save_is_reported_with_wake_after_retries() {
        let dir = TempDir::new("lock");
        let waker = Arc::new(CountingWaker::default());
        let mut r: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "x.json", FileIoThread::spawn(waker.clone()));
        // Um diretório no lugar do arquivo: o rename falha em todas as tentativas.
        fs::create_dir_all(dir.join("x.json")).unwrap();
        let started = std::time::Instant::now();
        r.save(&AppSettings::default());
        r.flush_blocking(soon());
        assert!(started.elapsed() >= ATTEMPT_WAIT * (ATTEMPTS - 1));
        let results = r.take_results();
        assert_eq!(results.len(), 1);
        assert!(results[0].is_err());
        assert_eq!(waker.count(), 1);
        assert_eq!(count_with(&dir, ".tmp"), 0, "o .tmp não fica para trás");
    }
}
