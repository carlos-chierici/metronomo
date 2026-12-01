//! Registro de falhas: `crash.log` com data e backtrace, e o local de um pânico no
//! callback de áudio.

use std::cell::Cell;
use std::fmt::Display;
use std::panic::Location;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use chrono::Local;

use crate::rotating_file::{ROTATE_BYTES, RotatingFile};

/// Bytes guardados do caminho do arquivo do pânico no callback de áudio.
const SPOT_BYTES: usize = 192;

thread_local! {
    /// A thread está dentro do `CallbackRunner::render` (sob o `catch_unwind` dele).
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
}

/// Marca “dentro do callback de áudio” enquanto vive (ligada pelo `CallbackRunner::render`):
/// ali o hook de pânico não faz E/S nem aloca. Só um `Cell` por thread: sem alocar.
pub(crate) struct CallbackMark {
    previous: bool,
}

impl CallbackMark {
    pub fn enter() -> Self {
        Self {
            previous: IN_CALLBACK.replace(true),
        }
    }
}

impl Drop for CallbackMark {
    fn drop(&mut self) {
        IN_CALLBACK.set(self.previous);
    }
}

fn in_callback() -> bool {
    IN_CALLBACK.try_with(Cell::get).unwrap_or(false)
}

/// Onde foi o pânico no callback de áudio: o hook copia arquivo e linha para esta memória
/// estática (só atômicos: sem alocar e sem trava) e a thread da UI a consome (`take`) quando
/// o port vê o stream em pânico ou travado. Guarda o 1º pânico até ser consumido.
pub(crate) struct PanicSpot {
    claimed: AtomicBool,
    ready: AtomicBool,
    line: AtomicU32,
    len: AtomicUsize,
    file: [AtomicU8; SPOT_BYTES],
}

impl PanicSpot {
    pub const fn new() -> Self {
        Self {
            claimed: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            line: AtomicU32::new(0),
            len: AtomicUsize::new(0),
            file: [const { AtomicU8::new(0) }; SPOT_BYTES],
        }
    }

    /// Guarda o local (se já há um não consumido, este é ignorado).
    pub fn record(&self, file: &str, line: u32) {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return;
        }
        let bytes = file.as_bytes();
        let n = bytes.len().min(SPOT_BYTES);
        for (slot, byte) in self.file.iter().zip(&bytes[..n]) {
            slot.store(*byte, Ordering::Relaxed);
        }
        self.len.store(n, Ordering::Relaxed);
        self.line.store(line, Ordering::Relaxed);
        self.ready.store(true, Ordering::Release);
    }

    /// `arquivo:linha` do pânico guardado, e libera o espaço para o próximo.
    pub fn take(&self) -> Option<String> {
        if !self.ready.swap(false, Ordering::AcqRel) {
            return None;
        }
        let n = self.len.load(Ordering::Relaxed);
        let bytes: Vec<u8> = self.file[..n]
            .iter()
            .map(|b| b.load(Ordering::Relaxed))
            .collect();
        let place = format!(
            "{}:{}",
            String::from_utf8_lossy(&bytes),
            self.line.load(Ordering::Relaxed)
        );
        self.claimed.store(false, Ordering::Release);
        Some(place)
    }

    /// No callback de áudio (marca ligada): guarda o local e devolve `true` (o hook pára
    /// aí). Fora dele, `false` (o hook segue o caminho normal).
    fn record_if_in_callback(&self, place: Option<&Location<'_>>) -> bool {
        if !in_callback() {
            return false;
        }
        if let Some(place) = place {
            self.record(place.file(), place.line());
        }
        true
    }
}

/// O local do pânico no callback de áudio (lido pela thread da UI).
pub(crate) static AUDIO_PANIC: PanicSpot = PanicSpot::new();

/// Grava cada pânico em `crash.log` (que gira para `crash.log.1` acima de 1 MB, a mesma
/// regra do `metronomo.log`) e mantém o hook padrão. Dentro do callback de áudio só
/// guarda arquivo e linha (o `catch_unwind` do callback cuida do resto e o port registra no
/// log); um pânico de fora dele, mesmo na thread de áudio do cpal, segue o caminho normal.
pub fn install_panic_hook(log_path: PathBuf) {
    install_hook_with(log_path, &AUDIO_PANIC);
}

fn install_hook_with(log_path: PathBuf, spot: &'static PanicSpot) {
    let recorder = CrashRecorder::new(log_path, ROTATE_BYTES, spot);
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if recorder.on_panic(info, info.location()) {
            default(info);
        }
    }));
}

/// O corpo do hook de pânico, sem a instalação global (testável).
struct CrashRecorder<'a> {
    /// O `crash.log`, com a rotação do `RotatingFile` (a trava serializa pânicos de threads
    /// diferentes: duas rotações juntas perderiam um registro).
    log: Mutex<RotatingFile>,
    spot: &'a PanicSpot,
}

impl<'a> CrashRecorder<'a> {
    fn new(log_path: PathBuf, max_bytes: u64, spot: &'a PanicSpot) -> Self {
        Self {
            log: Mutex::new(RotatingFile::new(log_path, max_bytes)),
            spot,
        }
    }

    /// No callback de áudio só guarda o local e devolve `false` (o hook pára aí). Fora dele,
    /// acrescenta a mensagem e o backtrace ao `crash.log` (girando-o acima do teto) e
    /// devolve `true` (segue o hook padrão).
    fn on_panic(&self, message: &dyn Display, place: Option<&Location<'_>>) -> bool {
        if self.spot.record_if_in_callback(place) {
            return false;
        }
        let backtrace = std::backtrace::Backtrace::force_capture();
        let entry = format!(
            "[{}] {message}\n{backtrace}\n\n",
            Local::now().format("%Y-%m-%d %H:%M:%S")
        );
        let mut log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        log.write(&entry);
        log.flush();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_spot_keeps_the_first_location_until_taken() {
        let spot = PanicSpot::new();
        assert_eq!(spot.take(), None);
        spot.record("crates\\engine\\src\\voices.rs", 42);
        spot.record("outro.rs", 7);
        assert_eq!(
            spot.take().as_deref(),
            Some("crates\\engine\\src\\voices.rs:42")
        );
        assert_eq!(spot.take(), None, "consumido");
        // O stream seguinte guarda o pânico dele.
        spot.record("novo.rs", 9);
        assert_eq!(spot.take().as_deref(), Some("novo.rs:9"));
    }

    #[test]
    fn long_paths_are_cut_without_allocating() {
        let spot = PanicSpot::new();
        let long = "x".repeat(SPOT_BYTES + 50);
        spot.record(&long, 1);
        assert_eq!(spot.take().unwrap().len(), SPOT_BYTES + 2);
    }

    #[test]
    fn the_mark_is_per_thread_and_nests() {
        assert!(!in_callback());
        {
            let _outer = CallbackMark::enter();
            assert!(in_callback());
            {
                let _inner = CallbackMark::enter();
            }
            assert!(in_callback(), "a marca de fora continua");
            std::thread::spawn(|| assert!(!in_callback()))
                .join()
                .unwrap();
        }
        assert!(!in_callback());
    }

    #[test]
    fn the_hook_keeps_callback_panics_out_of_the_crash_log() {
        let dir = crate::test_support::TempDir::new("crash");
        let log = dir.join("crash.log");
        let spot = PanicSpot::new();
        let recorder = CrashRecorder::new(log.clone(), ROTATE_BYTES, &spot);
        // Dentro do callback (marca ligada, como no `render`): só o local, sem E/S.
        {
            let _mark = CallbackMark::enter();
            assert!(!recorder.on_panic(&"pânico-no-callback-7f3", Some(Location::caller())));
        }
        let place = spot.take().expect("local guardado");
        assert!(place.contains("crash.rs"), "{place}");
        assert!(!log.exists(), "sem E/S no callback");
        // Fora do callback (mesmo numa thread de áudio): o caminho normal, com crash.log.
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .name("cpal_wasapi_out".into())
                .spawn_scoped(s, || {
                    assert!(recorder.on_panic(&"pânico-fora-do-callback-7f3", None));
                })
                .unwrap()
                .join()
                .unwrap();
        });
        assert_eq!(spot.take(), None);
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("pânico-fora-do-callback-7f3"));
        assert!(!text.contains("pânico-no-callback-7f3"));
    }

    /// Acima do teto, o `crash.log` gira para `crash.log.1`, como o `metronomo.log` (I10-5).
    #[test]
    fn the_crash_log_rotates_past_the_limit() {
        use crate::rotating_file::rotated_path;
        let dir = crate::test_support::TempDir::new("crashrot");
        let log = dir.join("crash.log");
        std::fs::write(&log, "x".repeat(400)).unwrap();
        let spot = PanicSpot::new();
        let recorder = CrashRecorder::new(log.clone(), 300, &spot);
        assert!(recorder.on_panic(&"pânico-novo-9c1", None));
        assert_eq!(
            std::fs::read_to_string(rotated_path(&log)).unwrap(),
            "x".repeat(400),
            "o antigo virou crash.log.1"
        );
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(
            text.contains("pânico-novo-9c1"),
            "o novo começa o crash.log"
        );
        assert!(!text.contains("xxx"));
    }
}
