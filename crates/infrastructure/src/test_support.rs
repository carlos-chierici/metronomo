//! Apoio aos testes da infraestrutura.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use application::ports::Waker;

/// `Waker` que não faz nada.
pub(crate) struct NoWake;

impl Waker for NoWake {
    fn wake(&self) {}
}

/// `Waker` que conta as chamadas.
#[derive(Default)]
pub(crate) struct CountingWaker(AtomicUsize);

impl CountingWaker {
    pub fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Waker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// Logger global dos testes: guarda as linhas para conferir o que foi registrado (o `log`
/// aceita um logger por processo; instalado uma vez, vale para todos os testes da crate).
pub(crate) struct CapturedLog;

static CAPTURED_LINES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl CapturedLog {
    pub fn install() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            if log::set_logger(&Self).is_ok() {
                log::set_max_level(log::LevelFilter::Info);
            }
        });
    }

    /// Alguma linha registrada contém `needle`.
    pub fn contains(needle: &str) -> bool {
        CAPTURED_LINES
            .lock()
            .is_ok_and(|lines| lines.iter().any(|l| l.contains(needle)))
    }
}

impl log::Log for CapturedLog {
    fn enabled(&self, _metadata: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        if let Ok(mut lines) = CAPTURED_LINES.lock() {
            lines.push(format!("{} {}", record.level(), record.args()));
        }
    }

    fn flush(&self) {}
}

/// Pasta temporária `metronomo-test-<tag>-<pid>`, apagada ao fim do teste (mesmo se ele
/// falhar).
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("metronomo-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

/// Prazo folgado para as gravações dos testes.
pub(crate) fn soon() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

/// Quantos arquivos de `dir` têm `needle` no nome.
pub(crate) fn count_with(dir: &Path, needle: &str) -> usize {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(needle))
        .count()
}

/// Outro programa segura o arquivo sem compartilhar (antivírus, backup).
#[cfg(windows)]
pub(crate) fn lock(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}

/// Solta o arquivo depois de `after` (numa thread).
#[cfg(windows)]
pub(crate) fn release_later(file: fs::File, after: Duration) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        std::thread::sleep(after);
        drop(file);
    })
}
