//! A thread única de arquivos: fila de duas faixas (`JobQueue`), o corpo da thread
//! (`FileIoWorker`) e o lado de envio (`FileIoHandle`).
//!
//! As gravações dos repositórios têm prioridade sobre os trabalhos do usuário, e o
//! encerramento espera só por elas, com prazo total; estourado o prazo, a faixa dos
//! repositórios fecha (o que estava nela é respondido com erro e não grava: a trava da
//! instância única vai ser solta). Cada gravação responde com o resultado (sucesso ou falha);
//! um pânico num trabalho é contido e vira erro. Se a thread sai (ou nem inicia), o que ainda
//! está na fila é respondido com erro e os pedidos seguintes falham na hora.

use std::collections::VecDeque;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

use application::ports::{FileJob, FileJobResult, SaveFailure, SaveResult, Waker};

use crate::atomic_write::{BakPolicy, write_atomic};
use crate::user_jobs::{JobKind, run_app_job};

const IO_STOPPED: &str = "a gravação de arquivos parou; reinicie o aplicativo";
const SHUTDOWN_EXPIRED: &str =
    "o prazo do encerramento acabou antes desta gravação; ela não foi feita";

/// Por que a fila recusou (ou descartou) um trabalho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// A thread de arquivos não está rodando.
    Stopped,
    /// O prazo do encerramento acabou: a faixa dos repositórios fechou.
    Expired,
}

impl Refused {
    /// A mensagem da falha (a mesma na recusa na hora e no descarte do que estava na fila).
    pub fn message(self) -> &'static str {
        match self {
            Self::Stopped => IO_STOPPED,
            Self::Expired => SHUTDOWN_EXPIRED,
        }
    }
}

/// Trabalho de um repositório (faixa com prioridade).
pub(crate) enum RepoJob {
    /// O repositório leu o principal com sucesso (o `.bak` pode ser renovado a partir dele).
    Trust(PathBuf),
    Write {
        path: PathBuf,
        bytes: Vec<u8>,
        reply: Sender<SaveResult>,
    },
    /// Gravação lenta de mentira (testes do prazo do encerramento).
    #[cfg(test)]
    Stall(Duration),
}

impl RepoJob {
    /// Responde com erro uma gravação que não vai ser feita; `true` se havia a quem responder.
    fn refuse(self, why: Refused) -> bool {
        match self {
            Self::Write { path, reply, .. } => {
                log::error!("{} não foi gravado: {}", path.display(), why.message());
                let _ = reply.send(Err(SaveFailure {
                    message: why.message().to_owned(),
                }));
                true
            }
            Self::Trust(_) => false,
            #[cfg(test)]
            Self::Stall(_) => false,
        }
    }
}

/// Trabalho pedido pelo usuário (importar, exportar, backup).
pub(crate) enum UserJob {
    File {
        job: FileJob,
        reply: Sender<FileJobResult>,
    },
    /// Trabalho lento de mentira (testes da prioridade e do prazo do encerramento).
    #[cfg(test)]
    Stall(Duration),
}

/// O que a thread pega da fila.
enum Next {
    Repo(RepoJob),
    User(UserJob),
}

/// As duas faixas da fila e o que está em execução.
#[derive(Default)]
struct Lanes {
    repo: VecDeque<RepoJob>,
    user: VecDeque<UserJob>,
    /// Um trabalho de repositório está em execução.
    repo_running: bool,
    user_running: bool,
    /// Ainda há quem envie trabalhos (algum `FileIoHandle` vivo).
    open: bool,
    /// A thread está rodando (`false` se nem iniciou ou já saiu).
    alive: bool,
    /// O prazo do encerramento acabou: a faixa dos repositórios não aceita mais nada.
    repo_closed: bool,
    /// O trabalho do usuário ainda pendente no encerramento já foi para o log.
    user_noted: bool,
}

impl Lanes {
    /// Por que um pedido para a faixa dos repositórios (`repo`) ou do usuário seria recusado.
    fn refusal(&self, repo: bool) -> Option<Refused> {
        if !self.alive {
            Some(Refused::Stopped)
        } else if repo && self.repo_closed {
            Some(Refused::Expired)
        } else {
            None
        }
    }

    /// Há gravação de repositório na fila ou em execução.
    fn repo_pending(&self) -> bool {
        self.repo_running || !self.repo.is_empty()
    }

    #[cfg(test)]
    fn idle(&self) -> bool {
        !self.repo_pending() && !self.user_running && self.user.is_empty()
    }
}

/// Fila de duas faixas da thread de arquivos. As gravações dos repositórios passam na frente
/// dos trabalhos do usuário (a ordem dentro de cada faixa é mantida): uma gravação nunca
/// fica atrás de um trabalho lento e as pendentes continuam antes de um backup pedido depois
/// delas.
#[derive(Default)]
struct JobQueue {
    lanes: Mutex<Lanes>,
    changed: Condvar,
}

impl JobQueue {
    fn lock(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Altera o estado e acorda quem espera.
    fn update(&self, f: impl FnOnce(&mut Lanes)) {
        f(&mut self.lock());
        self.changed.notify_all();
    }

    fn push_repo(&self, job: RepoJob) -> Result<(), Refused> {
        self.push(true, |lanes| lanes.repo.push_back(job))
    }

    fn push_user(&self, job: UserJob) -> Result<(), Refused> {
        self.push(false, |lanes| lanes.user.push_back(job))
    }

    /// Enfileira na faixa dos repositórios (`repo`) ou na do usuário, se ela aceita.
    fn push(&self, repo: bool, add: impl FnOnce(&mut Lanes)) -> Result<(), Refused> {
        let mut lanes = self.lock();
        if let Some(why) = lanes.refusal(repo) {
            return Err(why);
        }
        add(&mut lanes);
        drop(lanes);
        self.changed.notify_all();
        Ok(())
    }

    /// Espera a faixa dos repositórios esvaziar até `deadline`; `false` se o prazo acabou
    /// antes, a thread parou ou a faixa já fechou (o que estava nela não foi gravado).
    fn wait_writes(&self, deadline: Instant) -> bool {
        let mut closed = false;
        let ready = self.wait_until(deadline, |lanes| {
            closed = lanes.repo_closed;
            closed || !lanes.repo_pending()
        });
        ready && !closed
    }

    /// O prazo do encerramento acabou: a faixa dos repositórios fecha (os pedidos seguintes
    /// são recusados) e devolve o que estava nela, para ser respondido com erro. A gravação em
    /// execução termina (atômica: o arquivo fica inteiro, o antigo ou o novo).
    fn close_repo_lane(&self) -> VecDeque<RepoJob> {
        let mut lanes = self.lock();
        lanes.repo_closed = true;
        let abandoned = std::mem::take(&mut lanes.repo);
        drop(lanes);
        self.changed.notify_all();
        abandoned
    }

    /// `true` uma vez só, quando há trabalho do usuário em execução ou na fila (para o log do
    /// encerramento).
    fn note_user_work(&self) -> bool {
        let mut lanes = self.lock();
        let busy = lanes.user_running || !lanes.user.is_empty();
        let first = busy && !lanes.user_noted;
        lanes.user_noted |= busy;
        first
    }

    /// Próximo trabalho (repositórios primeiro); `None` = sem remetentes e fila vazia.
    fn next(&self) -> Option<Next> {
        let mut lanes = self.lock();
        loop {
            let next = if let Some(job) = lanes.repo.pop_front() {
                lanes.repo_running = true;
                Some(Next::Repo(job))
            } else if let Some(job) = lanes.user.pop_front() {
                lanes.user_running = true;
                Some(Next::User(job))
            } else {
                None
            };
            if next.is_some() {
                self.changed.notify_all();
                return next;
            }
            if !lanes.open {
                return None;
            }
            lanes = self
                .changed
                .wait(lanes)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// A thread parou: ninguém mais atende. Devolve o que ainda estava nas faixas.
    fn stop(&self) -> (VecDeque<RepoJob>, VecDeque<UserJob>) {
        let mut lanes = self.lock();
        lanes.alive = false;
        lanes.repo_running = false;
        lanes.user_running = false;
        let orphans = (
            std::mem::take(&mut lanes.repo),
            std::mem::take(&mut lanes.user),
        );
        drop(lanes);
        self.changed.notify_all();
        orphans
    }

    /// O trabalho em execução terminou.
    fn done(&self) {
        self.update(|lanes| {
            lanes.repo_running = false;
            lanes.user_running = false;
        });
    }

    /// Espera `ready` ou o prazo; `false` se o prazo acabou antes ou a thread parou (o que
    /// estava na fila foi respondido com erro, não feito).
    fn wait_until(&self, deadline: Instant, mut ready: impl FnMut(&Lanes) -> bool) -> bool {
        let mut lanes = self.lock();
        loop {
            if !lanes.alive {
                return false;
            }
            if ready(&lanes) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            lanes = self
                .changed
                .wait_timeout(lanes, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Fecha a fila quando o último `FileIoHandle` some (a thread termina o que falta e sai).
struct Senders(Arc<JobQueue>);

impl Drop for Senders {
    fn drop(&mut self) {
        self.0.update(|lanes| lanes.open = false);
    }
}

/// Vai junto com o corpo da thread: quando ela sai (ou nem chega a rodar), marca a fila como
/// parada (os pedidos seguintes respondem com erro na hora), responde com erro o que ainda
/// estava nas faixas (ninguém fica esperando uma resposta) e acorda a UI.
struct Alive {
    queue: Arc<JobQueue>,
    waker: Arc<dyn Waker>,
}

impl Drop for Alive {
    fn drop(&mut self) {
        let (repo, user) = self.queue.stop();
        let mut answered = false;
        for job in repo {
            answered |= job.refuse(Refused::Stopped);
        }
        for job in user {
            match job {
                UserJob::File { job, reply } => {
                    let _ =
                        reply.send(JobKind::of(&job).failed(Refused::Stopped.message().to_owned()));
                    answered = true;
                }
                #[cfg(test)]
                UserJob::Stall(_) => {}
            }
        }
        if answered {
            self.waker.wake();
        }
    }
}

/// Lado de envio da thread de I/O (clonável, um por repositório).
#[derive(Clone)]
pub struct FileIoHandle {
    queue: Arc<JobQueue>,
    _senders: Arc<Senders>,
}

impl FileIoHandle {
    fn sent(sent: Result<(), Refused>) -> Result<(), Refused> {
        if let Err(why) = sent {
            log::error!("pedido de arquivo recusado: {}", why.message());
        }
        sent
    }

    /// Recusado se a thread não está mais rodando ou se o prazo do encerramento acabou.
    pub(crate) fn send_repo(&self, job: RepoJob) -> Result<(), Refused> {
        Self::sent(self.queue.push_repo(job))
    }

    /// Recusado se a thread não está mais rodando.
    pub(crate) fn send_user(&self, job: UserJob) -> Result<(), Refused> {
        Self::sent(self.queue.push_user(job))
    }

    /// Espera as gravações dos repositórios (não os trabalhos do usuário na fila) até
    /// `deadline` (só no encerramento); `false`, com erro no log, se o prazo acabou antes, a
    /// thread parou ou a faixa já fechou num estouro anterior. Estourado o prazo, a faixa dos repositórios fecha: o que ainda estava
    /// nela é respondido com erro e não grava, e as gravações pedidas depois são recusadas
    /// (a trava da instância única vai ser solta e uma 2ª instância pode virar a primária).
    /// Um trabalho do usuário ainda em execução ou na fila vai para o log (uma vez).
    pub(crate) fn flush_writes(&self, deadline: Instant) -> bool {
        let done = self.queue.wait_writes(deadline);
        if !done {
            log::error!(
                "as gravações pendentes não terminaram (prazo do encerramento esgotado ou thread \
                 de arquivos parada)"
            );
            for job in self.queue.close_repo_lane() {
                job.refuse(Refused::Expired);
            }
        }
        if self.queue.note_user_work() {
            log::warn!(
                "um trabalho de arquivo pedido pelo usuário (backup, exportação ou importação) \
                 ainda não terminou no encerramento"
            );
        }
        done
    }

    /// Espera a fila inteira esvaziar (testes).
    #[cfg(test)]
    pub(crate) fn wait_idle(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        assert!(self.queue.wait_until(deadline, Lanes::idle), "fila parada");
    }

    #[cfg(test)]
    fn stall(&self, wait: Duration) {
        assert!(self.send_user(UserJob::Stall(wait)).is_ok());
    }

    #[cfg(test)]
    fn stall_repo(&self, wait: Duration) {
        assert!(self.send_repo(RepoJob::Stall(wait)).is_ok());
    }
}

/// Executor único de I/O de arquivos (gravações, backup, exportação, importação).
pub struct FileIoThread;

/// Inicia o corpo da thread de arquivos.
fn spawn_file_thread(body: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    thread::Builder::new()
        .name("metronomo-arquivos".into())
        .spawn(body)
        .map(|_| ())
}

impl FileIoThread {
    pub fn spawn(waker: Arc<dyn Waker>) -> FileIoHandle {
        Self::spawn_with(waker, spawn_file_thread)
    }

    /// Com o lançador da thread injetado (os testes simulam a thread que não inicia ou sai).
    fn spawn_with(
        waker: Arc<dyn Waker>,
        spawner: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    ) -> FileIoHandle {
        let queue = Arc::new(JobQueue::default());
        queue.update(|lanes| {
            lanes.open = true;
            lanes.alive = true;
        });
        // Criado fora do corpo: se ele nunca rodar (falha ao iniciar), a fila para igual.
        let alive = Alive {
            queue: Arc::clone(&queue),
            waker: Arc::clone(&waker),
        };
        let worker = FileIoWorker {
            bak: BakPolicy::default(),
            waker,
        };
        let body = move || {
            let alive = alive;
            worker.run(&alive.queue);
        };
        if let Err(e) = spawner(Box::new(body)) {
            log::error!("não foi possível iniciar a thread de arquivos: {e}");
        }
        FileIoHandle {
            _senders: Arc::new(Senders(Arc::clone(&queue))),
            queue,
        }
    }
}

/// Roda `f` contendo um pânico: ele vira erro e a thread segue atendendo.
fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(AssertUnwindSafe(f)).map_err(|_| {
        log::error!("pânico na thread de arquivos ao {what}");
        format!("falha interna ao {what}")
    })
}

/// Atende os trabalhos (repositórios primeiro), cada um com o pânico contido.
struct FileIoWorker {
    bak: BakPolicy,
    waker: Arc<dyn Waker>,
}

impl FileIoWorker {
    fn run(mut self, queue: &JobQueue) {
        while let Some(next) = queue.next() {
            match next {
                Next::Repo(job) => self.repo(job),
                Next::User(job) => self.user(job),
            }
            queue.done();
        }
    }

    fn repo(&mut self, job: RepoJob) {
        match job {
            RepoJob::Trust(path) => self.bak.trust(path),
            #[cfg(test)]
            RepoJob::Stall(wait) => thread::sleep(wait),
            RepoJob::Write { path, bytes, reply } => {
                let rotate = self.bak.may_rotate(&path);
                let result = guarded("gravar o arquivo", || write_atomic(&path, &bytes, rotate))
                    .and_then(|written| written);
                if result.is_ok() {
                    self.bak.trust(path);
                }
                let _ = reply.send(result.map_err(|message| SaveFailure { message }));
                self.waker.wake();
            }
        }
    }

    fn user(&mut self, job: UserJob) {
        match job {
            UserJob::File { job, reply } => {
                let kind = JobKind::of(&job);
                let result = guarded("executar o trabalho de arquivo", || run_app_job(job))
                    .unwrap_or_else(|message| kind.failed(message));
                let _ = reply.send(result);
                self.waker.wake();
            }
            #[cfg(test)]
            UserJob::Stall(wait) => thread::sleep(wait),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_jobs::FileJobsPort;
    use crate::json_repository::JsonFileRepository;
    use crate::test_support::{CountingWaker, TempDir, soon};
    use application::ports::{FileJobs, JobTag, Repository};
    use domain::AppSettings;

    #[test]
    fn repository_writes_go_ahead_of_slow_user_jobs() {
        let dir = TempDir::new("prio");
        let io = FileIoThread::spawn(Arc::new(CountingWaker::default()));
        let mut r: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "settings.json", io.clone());
        r.load();
        // Dois trabalhos lentos do usuário na frente: um em execução, outro na fila.
        io.stall(Duration::from_millis(600));
        io.stall(Duration::from_millis(600));
        let started = std::time::Instant::now();
        r.save(&AppSettings::default());
        assert!(r.flush_blocking(soon()));
        assert!(
            started.elapsed() < Duration::from_millis(1100),
            "esperou só o trabalho em execução: {:?}",
            started.elapsed()
        );
        assert_eq!(r.take_results(), vec![Ok(())]);
        io.wait_idle();
    }

    #[test]
    fn the_shutdown_flush_has_a_total_deadline() {
        let dir = TempDir::new("deadline");
        let io = FileIoThread::spawn(Arc::new(CountingWaker::default()));
        let mut a: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "settings.json", io.clone());
        let mut b: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "state.json", io.clone());
        io.stall(Duration::from_millis(800));
        // Espera o trabalho lento começar (em execução, a gravação não passa na frente dele).
        assert!(io.queue.wait_until(soon(), |lanes| lanes.user_running));
        a.save(&AppSettings::default());
        b.save(&AppSettings::default());
        let started = std::time::Instant::now();
        let deadline = Instant::now() + Duration::from_millis(150);
        assert!(!a.flush_blocking(deadline), "o prazo acabou antes");
        assert!(!b.flush_blocking(deadline), "o mesmo prazo, já vencido");
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "um prazo só, não um por arquivo: {:?}",
            started.elapsed()
        );
        let expired = || vec![stopped(SHUTDOWN_EXPIRED)];
        assert_eq!(a.take_results(), expired(), "respondida já no estouro");
        assert_eq!(b.take_results(), expired());
        io.wait_idle();
        assert!(
            !dir.join("settings.json").exists() && !dir.join("state.json").exists(),
            "nada gravado depois do prazo"
        );
    }

    /// Com uma gravação lenta em execução e outra atrás dela, o estouro do prazo responde a de
    /// trás com erro, e ela não grava depois (a trava da instância única vai ser solta); a
    /// faixa dos repositórios fica fechada, a do usuário segue (I12-1).
    #[test]
    fn writes_behind_an_expired_shutdown_deadline_are_refused_and_never_run() {
        let dir = TempDir::new("expired");
        let io = FileIoThread::spawn(Arc::new(CountingWaker::default()));
        let mut r: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "settings.json", io.clone());
        r.load();
        io.stall_repo(Duration::from_millis(600));
        assert!(io.queue.wait_until(soon(), |lanes| lanes.repo_running));
        r.save(&AppSettings::default());
        let deadline = Instant::now() + Duration::from_millis(100);
        assert!(!r.flush_blocking(deadline), "o prazo acabou antes");
        assert_eq!(r.take_results(), vec![stopped(SHUTDOWN_EXPIRED)]);
        r.save(&AppSettings::default());
        assert_eq!(
            r.take_results(),
            vec![stopped(SHUTDOWN_EXPIRED)],
            "depois, recusada na hora"
        );
        let mut jobs = FileJobsPort::new(io.clone());
        jobs.submit(FileJob::WriteBytes {
            tag: JobTag::Csv,
            path: dir.join("h.csv"),
            bytes: b"a".to_vec(),
        });
        io.wait_idle();
        assert!(
            !dir.join("settings.json").exists(),
            "a gravação de trás não rodou"
        );
        assert!(r.take_results().is_empty());
        assert_eq!(
            jobs.poll(),
            Some(FileJobResult::Done {
                tag: JobTag::Csv,
                result: Ok(())
            }),
            "os trabalhos do usuário seguem"
        );
    }

    /// O corpo da thread fica guardado aqui em vez de rodar (largá-lo = a thread saiu).
    type HeldBody = std::rc::Rc<std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>>>;

    fn held_thread(waker: Arc<dyn Waker>) -> (FileIoHandle, HeldBody) {
        let held: HeldBody = std::rc::Rc::default();
        let slot = std::rc::Rc::clone(&held);
        let io = FileIoThread::spawn_with(waker, move |body| {
            *slot.borrow_mut() = Some(body);
            Ok(())
        });
        (io, held)
    }

    fn stopped(message: &str) -> SaveResult {
        Err(SaveFailure {
            message: message.to_owned(),
        })
    }

    #[test]
    fn a_thread_that_did_not_start_answers_everything_at_once() {
        let dir = TempDir::new("nostart");
        let io = FileIoThread::spawn_with(Arc::new(CountingWaker::default()), |_| {
            Err(std::io::Error::other("sem threads"))
        });
        let mut r: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "settings.json", io.clone());
        r.save(&AppSettings::default());
        assert_eq!(r.take_results(), vec![stopped(IO_STOPPED)], "na hora");
        let mut jobs = FileJobsPort::new(io);
        jobs.submit(FileJob::WriteBytes {
            tag: JobTag::Csv,
            path: dir.join("h.csv"),
            bytes: Vec::new(),
        });
        assert_eq!(
            jobs.poll(),
            Some(FileJobResult::Done {
                tag: JobTag::Csv,
                result: Err(IO_STOPPED.to_owned())
            })
        );
        let started = std::time::Instant::now();
        assert!(
            !r.flush_blocking(soon()),
            "nada a esperar de uma thread parada"
        );
        assert!(started.elapsed() < Duration::from_secs(1), "logo");
    }

    #[test]
    fn jobs_still_queued_when_the_thread_stops_are_answered() {
        let dir = TempDir::new("orphans");
        let waker = Arc::new(CountingWaker::default());
        let (io, held) = held_thread(waker.clone());
        let mut r: JsonFileRepository<AppSettings> =
            JsonFileRepository::new(&dir, "settings.json", io.clone());
        let mut jobs = FileJobsPort::new(io);
        r.save(&AppSettings::default());
        jobs.submit(FileJob::ReadImport {
            path: dir.join("x.json"),
        });
        assert!(
            r.take_results().is_empty() && jobs.poll().is_none(),
            "na fila"
        );
        // A thread sai sem atender.
        drop(held.borrow_mut().take());
        assert_eq!(r.take_results(), vec![stopped(IO_STOPPED)]);
        assert_eq!(
            jobs.poll(),
            Some(FileJobResult::Imported(Err(IO_STOPPED.to_owned())))
        );
        assert_eq!(waker.count(), 1, "a UI é acordada");
        assert!(!r.flush_blocking(soon()));
        r.save(&AppSettings::default());
        assert_eq!(
            r.take_results(),
            vec![stopped(IO_STOPPED)],
            "depois, na hora"
        );
    }

    #[test]
    fn a_panic_in_a_job_becomes_an_error_and_the_thread_goes_on() {
        let result: Result<(), String> = guarded("testar", || panic!("falha simulada"));
        assert_eq!(result, Err("falha interna ao testar".to_owned()));
    }
}
