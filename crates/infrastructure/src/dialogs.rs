//! Diálogos nativos: os de arquivo (rfd), um por vez, numa thread auxiliar, e a mensagem
//! bloqueante (`show_message`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use application::ports::{DialogPurpose, DialogRequest, DialogStart, FileDialogs, Waker};

type Answer = (DialogPurpose, Option<PathBuf>);

/// Mostra o diálogo e devolve o caminho escolhido (bloqueia a thread auxiliar).
type DialogRunner = fn(DialogRequest) -> Option<PathBuf>;

pub struct RfdDialogs {
    busy: Option<DialogPurpose>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
    waker: Arc<dyn Waker>,
    runner: DialogRunner,
}

impl RfdDialogs {
    pub fn new(waker: Arc<dyn Waker>) -> Self {
        Self::with_runner(waker, run)
    }

    /// Com o executor dos diálogos injetado (os testes não abrem janelas).
    fn with_runner(waker: Arc<dyn Waker>, runner: DialogRunner) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            busy: None,
            tx,
            rx,
            waker,
            runner,
        }
    }
}

/// Mensagem nativa bloqueante (antes da janela existir ou depois de ela falhar).
pub fn show_message(title: &str, text: &str, error: bool) {
    let level = if error {
        rfd::MessageLevel::Error
    } else {
        rfd::MessageLevel::Info
    };
    let _ = rfd::MessageDialog::new()
        .set_title(title)
        .set_description(text)
        .set_level(level)
        .show();
}

fn run(request: DialogRequest) -> Option<PathBuf> {
    match request {
        DialogRequest::OpenJson => rfd::FileDialog::new()
            .set_title("Importar setlist")
            .add_filter("Setlist (JSON)", &["json"])
            .pick_file(),
        DialogRequest::SaveJson { suggested } => rfd::FileDialog::new()
            .set_title("Exportar setlist")
            .add_filter("Setlist (JSON)", &["json"])
            .set_file_name(suggested)
            .save_file(),
        DialogRequest::SaveCsv { suggested } => rfd::FileDialog::new()
            .set_title("Exportar histórico")
            .add_filter("Planilha CSV", &["csv"])
            .set_file_name(suggested)
            .save_file(),
        DialogRequest::PickFolder => rfd::FileDialog::new()
            .set_title("Escolha a pasta do backup")
            .pick_folder(),
    }
}

/// Garante uma resposta se a thread do diálogo entrar em pânico (vira “cancelado”). Só
/// fica armada quando a thread começa: se ela nem iniciar, soltar a guarda não responde
/// nada (o pedido já voltou como falha).
struct Reply {
    purpose: DialogPurpose,
    tx: Option<Sender<Answer>>,
    waker: Arc<dyn Waker>,
    armed: bool,
}

impl Reply {
    fn new(purpose: DialogPurpose, tx: Sender<Answer>, waker: Arc<dyn Waker>) -> Self {
        Self {
            purpose,
            tx: Some(tx),
            waker,
            armed: false,
        }
    }

    /// A thread começou: a partir daqui sempre há resposta.
    fn arm(&mut self) {
        self.armed = true;
    }

    fn send(&mut self, path: Option<PathBuf>) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send((self.purpose, path));
            self.waker.wake();
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if self.armed {
            self.send(None);
        }
    }
}

impl FileDialogs for RfdDialogs {
    fn request(&mut self, purpose: DialogPurpose, request: DialogRequest) -> DialogStart {
        if self.busy.is_some() {
            return DialogStart::Busy;
        }
        let mut reply = Reply::new(purpose, self.tx.clone(), Arc::clone(&self.waker));
        let runner = self.runner;
        let spawned = thread::Builder::new()
            .name("metronomo-dialogo".into())
            .spawn(move || {
                reply.arm();
                let path = runner(request);
                reply.send(path);
            });
        match spawned {
            Ok(_) => {
                self.busy = Some(purpose);
                DialogStart::Started
            }
            Err(e) => {
                log::error!("não foi possível abrir o diálogo: {e}");
                DialogStart::Failed(e.to_string())
            }
        }
    }

    fn poll(&mut self) -> Option<Answer> {
        let answer = self.rx.try_recv().ok()?;
        self.busy = None;
        Some(answer)
    }

    fn is_busy(&self) -> bool {
        self.busy.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::CountingWaker;
    use std::time::{Duration, Instant};

    fn wait_answer(d: &mut RfdDialogs) -> Answer {
        let started = Instant::now();
        loop {
            if let Some(answer) = d.poll() {
                return answer;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "sem resposta");
            thread::yield_now();
        }
    }

    #[test]
    fn one_dialog_at_a_time_and_the_answer_frees_it() {
        let waker = Arc::new(CountingWaker::default());
        let mut d = RfdDialogs::with_runner(waker.clone(), |_| Some(PathBuf::from("C:/x.json")));
        assert_eq!(
            d.request(DialogPurpose::Import, DialogRequest::OpenJson),
            DialogStart::Started
        );
        assert_eq!(
            d.request(DialogPurpose::Csv, DialogRequest::OpenJson),
            DialogStart::Busy
        );
        assert_eq!(
            wait_answer(&mut d),
            (DialogPurpose::Import, Some(PathBuf::from("C:/x.json")))
        );
        assert!(!d.is_busy());
        // A resposta chega antes do `wake` (que vem logo depois, na mesma thread).
        let started = Instant::now();
        while waker.count() == 0 {
            assert!(started.elapsed() < Duration::from_secs(5), "sem wake");
            thread::yield_now();
        }
        assert_eq!(waker.count(), 1);
    }

    #[test]
    fn a_panicking_dialog_answers_cancelled() {
        let mut d = RfdDialogs::with_runner(Arc::new(CountingWaker::default()), |_| {
            panic!("diálogo quebrou")
        });
        d.request(DialogPurpose::Backup, DialogRequest::PickFolder);
        assert_eq!(wait_answer(&mut d), (DialogPurpose::Backup, None));
        assert!(!d.is_busy());
    }

    #[test]
    fn an_unarmed_guard_answers_nothing() {
        let (tx, rx) = mpsc::channel();
        let waker = Arc::new(CountingWaker::default());
        drop(Reply::new(DialogPurpose::Csv, tx.clone(), waker.clone()));
        assert!(
            rx.try_recv().is_err(),
            "a thread nem começou: sem “cancelado” fantasma"
        );
        let mut armed = Reply::new(DialogPurpose::Csv, tx, waker.clone());
        armed.arm();
        drop(armed);
        assert_eq!(rx.try_recv().unwrap(), (DialogPurpose::Csv, None));
        assert_eq!(waker.count(), 1);
    }
}
