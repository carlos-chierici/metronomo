//! A porta `FileJobs`: entrega os trabalhos de arquivo do usuário (importar, exportar,
//! backup) à thread de arquivos e devolve as respostas. A execução deles mora em
//! `user_jobs` (dependências: `file_jobs` → `file_io` → `user_jobs`).

use std::sync::mpsc::{self, Receiver, Sender};

use application::ports::{FileJob, FileJobResult, FileJobs};

use crate::file_io::{FileIoHandle, UserJob};
use crate::user_jobs::JobKind;

/// Implementação da porta `FileJobs` sobre a thread de I/O.
pub struct FileJobsPort {
    io: FileIoHandle,
    tx: Sender<FileJobResult>,
    rx: Receiver<FileJobResult>,
}

impl FileJobsPort {
    pub fn new(io: FileIoHandle) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { io, tx, rx }
    }
}

impl FileJobs for FileJobsPort {
    fn submit(&mut self, job: FileJob) {
        let kind = JobKind::of(&job);
        let reply = self.tx.clone();
        if let Err(why) = self.io.send_user(UserJob::File { job, reply }) {
            // Thread de arquivos parada: responde já com erro (ninguém fica esperando).
            let _ = self.tx.send(kind.failed(why.message().to_owned()));
        }
    }

    fn poll(&mut self) -> Option<FileJobResult> {
        self.rx.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_io::FileIoThread;
    use crate::test_support::{CountingWaker, TempDir};
    use application::ports::JobTag;
    use std::fs;
    use std::sync::Arc;

    #[test]
    fn app_jobs_round_trip() {
        let dir = TempDir::new("jobs");
        let io = FileIoThread::spawn(Arc::new(CountingWaker::default()));
        let mut jobs = FileJobsPort::new(io.clone());
        let import = dir.join("import.json");
        fs::write(&import, "\u{feff}[{\"id\":1,\"name\":\"A\",\"items\":[]}]").unwrap();
        fs::write(dir.join("state.json"), b"{}").unwrap();
        jobs.submit(FileJob::ReadImport { path: import });
        jobs.submit(FileJob::Backup {
            tag: JobTag::Backup,
            dir: dir.join("bk"),
            copies: vec![
                ("state.json".into(), dir.join("state.json")),
                ("history.json".into(), dir.join("nao-existe.json")),
            ],
            files: vec![("setlists.json".into(), b"{}".to_vec())],
        });
        io.wait_idle();
        let results: Vec<FileJobResult> = std::iter::from_fn(|| jobs.poll()).collect();
        assert_eq!(results.len(), 2);
        let FileJobResult::Imported(Ok(parse)) = &results[0] else {
            panic!("{:?}", results[0])
        };
        assert_eq!(parse.setlists.len(), 1);
        assert_eq!(
            results[1],
            FileJobResult::Done {
                tag: JobTag::Backup,
                result: Ok(())
            }
        );
        assert!(dir.join("bk").join("state.json").exists());
        assert!(dir.join("bk").join("setlists.json").exists());
    }
}
