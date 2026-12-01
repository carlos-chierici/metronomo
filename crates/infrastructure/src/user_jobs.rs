//! A execução dos trabalhos de arquivo pedidos pelo usuário (importar, exportar, backup),
//! na thread de arquivos, e a resposta de erro que cada um espera. Módulo neutro: a thread
//! (`file_io`) o executa e a porta (`file_jobs`) só o enfileira, sem dependência entre
//! as duas no sentido contrário.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use application::ports::{FileJob, FileJobResult, JobTag};
use domain::SetlistLibrary;

use crate::atomic_write::{copy_atomic, not_found, write_atomic};

/// Maior arquivo de importação aceito.
const MAX_IMPORT_BYTES: u64 = 5 * 1024 * 1024;

/// Que resposta um trabalho de arquivo espera (para responder com erro sem executá-lo).
#[derive(Clone, Copy)]
pub(crate) enum JobKind {
    Import,
    Done(JobTag),
}

impl JobKind {
    pub fn of(job: &FileJob) -> Self {
        match job {
            FileJob::ReadImport { .. } => Self::Import,
            FileJob::WriteBytes { tag, .. } | FileJob::Backup { tag, .. } => Self::Done(*tag),
        }
    }

    pub fn failed(self, message: String) -> FileJobResult {
        match self {
            Self::Import => FileJobResult::Imported(Err(message)),
            Self::Done(tag) => FileJobResult::Done {
                tag,
                result: Err(message),
            },
        }
    }
}

/// Executa um trabalho do usuário (na thread de arquivos).
pub(crate) fn run_app_job(job: FileJob) -> FileJobResult {
    match job {
        FileJob::ReadImport { path } => FileJobResult::Imported(
            read_limited(&path).and_then(|text| SetlistLibrary::parse_import(&text)),
        ),
        FileJob::WriteBytes { tag, path, bytes } => FileJobResult::Done {
            tag,
            result: write_atomic(&path, &bytes, false),
        },
        FileJob::Backup {
            tag,
            dir,
            copies,
            files,
        } => FileJobResult::Done {
            tag,
            result: write_backup(&dir, &copies, &files),
        },
    }
}

/// Tamanho em MB com uma casa (arredondado para cima: nunca mostra o limite como excedido
/// por “5,0 MB”).
fn megabytes(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let tenths = (bytes as f64 / (1024.0 * 1024.0) * 10.0).ceil() / 10.0;
    format!("{tenths:.1}").replace('.', ",")
}

fn read_limited(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size > MAX_IMPORT_BYTES {
        return Err(format!(
            "arquivo grande demais ({} MB; o limite é {} MB)",
            megabytes(size),
            MAX_IMPORT_BYTES / (1024 * 1024)
        ));
    }
    let mut text = String::new();
    file.take(MAX_IMPORT_BYTES)
        .read_to_string(&mut text)
        .map_err(|e| {
            if e.kind() == ErrorKind::InvalidData {
                "não é um texto UTF-8 legível".to_owned()
            } else {
                e.to_string()
            }
        })?;
    Ok(text)
}

/// Cria `dir` com as cópias do disco e os conteúdos da memória. Cada cópia é atômica, com
/// novas tentativas (`copy_atomic`: uma cópia que falha não deixa arquivo truncado com o nome
/// final); uma falha não impede as demais e o erro diz o que ficou de fora.
fn write_backup(
    dir: &Path,
    copies: &[(String, PathBuf)],
    files: &[(String, Vec<u8>)],
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("não foi possível criar a pasta ({e})"))?;
    let mut written = 0usize;
    let mut failed = Vec::new();
    for (name, source) in copies {
        match copy_atomic(source, &dir.join(name)) {
            Ok(_) => written += 1,
            // Arquivo ainda não criado: nada a copiar.
            Err(e) if not_found(&e) => {}
            Err(e) => failed.push(format!("{name} ({e})")),
        }
    }
    for (name, bytes) in files {
        match write_atomic(&dir.join(name), bytes, false) {
            Ok(()) => written += 1,
            Err(e) => failed.push(format!("{name} ({e})")),
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{}; falharam: {}",
            domain::Noun::new("arquivo copiado", "arquivos copiados").count(written),
            failed.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn backup_goes_on_after_a_failed_copy_and_reports_what_is_missing() {
        let dir = TempDir::new("partial");
        fs::write(dir.join("state.json"), b"{}").unwrap();
        // Um diretório como origem: a cópia falha em todas as tentativas.
        fs::create_dir_all(dir.join("ruim.json")).unwrap();
        let target = dir.join("bk");
        let result = write_backup(
            &target,
            &[
                ("settings.json".into(), dir.join("ruim.json")),
                ("state.json".into(), dir.join("state.json")),
            ],
            &[("history.json".into(), b"{}".to_vec())],
        );
        let error = result.unwrap_err();
        assert!(error.starts_with("2 arquivos copiados; "), "{error}");
        assert!(error.contains("settings.json"), "{error}");
        let one = write_backup(
            &target,
            &[
                ("settings.json".into(), dir.join("ruim.json")),
                ("state.json".into(), dir.join("state.json")),
            ],
            &[],
        )
        .unwrap_err();
        assert!(one.starts_with("1 arquivo copiado; "), "{one}");
        assert!(target.join("state.json").exists());
        assert!(target.join("history.json").exists());
    }

    /// Backup de um arquivo protegido por ilegível (A11-4), com as cópias que o
    /// `backup_plan` pede: o principal e a `.bak` do repositório (`backup_path`), que vai
    /// junto; sem `.bak` no disco, ela é pulada e o backup segue.
    #[cfg(windows)]
    #[test]
    fn the_backup_of_an_unreadable_file_copies_its_bak_and_skips_a_missing_one() {
        use crate::JsonFileRepository;
        use crate::file_io::FileIoThread;
        use crate::test_support::{NoWake, lock};
        use application::ports::{ReadOnlyReason, Repository};
        use domain::AppSettings;
        use std::sync::Arc;

        let dir = TempDir::new("bakbackup");
        let primary = br#"{"version":1,"daily_goal_min":60}"#;
        let good = br#"{"version":1,"daily_goal_min":30}"#;
        fs::write(dir.join("settings.json"), primary).unwrap();
        fs::write(dir.join("settings.json.bak"), good).unwrap();
        let mut repo: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "settings.json", FileIoThread::spawn(Arc::new(NoWake)));
        let held = lock(repo.path());
        assert_eq!(repo.load().read_only, Some(ReadOnlyReason::Unreadable));
        drop(held);
        let copies = [
            ("settings.json".to_owned(), repo.path().to_path_buf()),
            ("settings.json.bak".to_owned(), repo.backup_path()),
        ];
        let target = dir.join("bk");
        write_backup(&target, &copies, &[]).unwrap();
        assert_eq!(fs::read(target.join("settings.json")).unwrap(), primary);
        assert_eq!(fs::read(target.join("settings.json.bak")).unwrap(), good);
        fs::remove_file(repo.backup_path()).unwrap();
        let again = dir.join("bk2");
        write_backup(&again, &copies, &[]).unwrap();
        assert_eq!(fs::read(again.join("settings.json")).unwrap(), primary);
        assert!(
            !again.join("settings.json.bak").exists(),
            "sem .bak: pulada"
        );
    }

    /// Uma cópia do backup interrompida (a origem travada no meio da leitura) não deixa
    /// arquivo truncado com o nome final: o que já estava na pasta fica inteiro, o erro diz o
    /// que faltou e o `.tmp` não fica para trás (I12-2).
    #[cfg(windows)]
    #[test]
    fn an_interrupted_backup_copy_leaves_no_truncated_file() {
        use crate::test_support::count_with;
        let dir = TempDir::new("backupinterrompido");
        let source = dir.join("history.json");
        fs::write(&source, vec![b'a'; 200_000]).unwrap();
        let target = dir.join("bk");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("history.json"), b"anterior").unwrap();
        let held = File::options()
            .read(true)
            .write(true)
            .open(&source)
            .unwrap();
        held.lock().unwrap();
        let error =
            write_backup(&target, &[("history.json".into(), source.clone())], &[]).unwrap_err();
        drop(held);
        assert!(error.contains("history.json"), "{error}");
        assert_eq!(fs::read(target.join("history.json")).unwrap(), b"anterior");
        assert_eq!(count_with(&target, ".tmp"), 0);
    }

    #[test]
    fn oversized_import_is_refused_with_one_decimal() {
        let dir = TempDir::new("big");
        let path = dir.join("big.json");
        File::create(&path)
            .unwrap()
            .set_len(MAX_IMPORT_BYTES + 1)
            .unwrap();
        assert_eq!(
            read_limited(&path).unwrap_err(),
            "arquivo grande demais (5,1 MB; o limite é 5 MB)"
        );
        assert_eq!(megabytes(1024 * 1024 * 7 / 2), "3,5");
    }

    #[test]
    fn only_invalid_bytes_are_reported_as_not_utf8() {
        let dir = TempDir::new("utf8");
        let path = dir.join("latin1.json");
        fs::write(&path, [0x7B, 0xE9, 0x7D]).unwrap();
        assert_eq!(
            read_limited(&path).unwrap_err(),
            "não é um texto UTF-8 legível"
        );
        let missing = read_limited(&dir.join("nao-existe.json")).unwrap_err();
        assert!(!missing.contains("UTF-8"), "{missing}");
    }

    #[test]
    fn a_job_that_cannot_run_gets_the_answer_it_expects() {
        assert_eq!(
            JobKind::Done(JobTag::Csv).failed("x".into()),
            FileJobResult::Done {
                tag: JobTag::Csv,
                result: Err("x".into())
            }
        );
        assert_eq!(
            JobKind::Import.failed("y".into()),
            FileJobResult::Imported(Err("y".into()))
        );
    }
}
