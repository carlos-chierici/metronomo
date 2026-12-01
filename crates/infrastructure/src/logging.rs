//! Log em arquivo (`metronomo.log`, com rotação a 1 MB pelo `RotatingFile`): em release não
//! há console.

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::Local;
use log::{LevelFilter, Log, Metadata, Record};

use crate::rotating_file::{ROTATE_BYTES, RotatingFile};

/// Teto de nível por origem: bibliotecas falantes não enchem o log. O
/// `audio_thread_priority` escreve na thread de áudio (`info!` ao promover a thread): só
/// avisos e erros passam, e o resto é descartado em `enabled`, sem formatar nada ali.
const TARGET_CAPS: [(&str, LevelFilter); 8] = [
    ("audio_thread_priority", LevelFilter::Warn),
    ("wgpu", LevelFilter::Warn),
    ("naga", LevelFilter::Warn),
    ("egui_glow", LevelFilter::Warn),
    ("egui_wgpu", LevelFilter::Warn),
    ("glutin", LevelFilter::Warn),
    ("winit", LevelFilter::Warn),
    ("eframe", LevelFilter::Info),
];

/// A origem `target` pertence à biblioteca `name` (`wgpu` cobre `wgpu_core`, `wgpu_hal`…).
fn belongs_to(target: &str, name: &str) -> bool {
    target
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '_']))
}

pub struct FileLogger {
    file: Mutex<RotatingFile>,
    level: LevelFilter,
}

impl FileLogger {
    /// Instala o logger global: informações, avisos e erros em release; também depuração
    /// em builds de depuração (que copiam para o stderr).
    pub fn install(path: PathBuf) {
        let level = if cfg!(debug_assertions) {
            LevelFilter::Debug
        } else {
            LevelFilter::Info
        };
        // O logger vive até o fim do processo.
        let logger: &'static Self = Box::leak(Box::new(Self::new(path, level, ROTATE_BYTES)));
        if log::set_logger(logger).is_ok() {
            log::set_max_level(level);
        }
    }

    fn new(path: PathBuf, level: LevelFilter, max_bytes: u64) -> Self {
        Self {
            file: Mutex::new(RotatingFile::new(path, max_bytes)),
            level,
        }
    }

    /// Nível máximo para a origem (o teto da biblioteca, se houver).
    fn level_for(&self, target: &str) -> LevelFilter {
        TARGET_CAPS
            .iter()
            .find(|(name, _)| belongs_to(target, name))
            .map_or(self.level, |(_, cap)| self.level.min(*cap))
    }

    #[cfg(test)]
    fn path(&self) -> PathBuf {
        self.file
            .lock()
            .map(|f| f.path().to_path_buf())
            .unwrap_or_default()
    }
}

impl Log for FileLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= self.level_for(metadata.target())
    }

    fn log(&self, record: &Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "[{}] {:<5} {}: {}\n",
            Local::now().format("%Y-%m-%d %H:%M:%S"),
            record.level(),
            record.target(),
            record.args()
        );
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        if let Ok(mut file) = self.file.lock() {
            file.write(&line);
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.file.lock() {
            file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rotating_file::rotated_path as rotated;
    use crate::test_support::TempDir;
    use log::Level;
    use std::fs;

    fn log_line(logger: &FileLogger, target: &str, level: Level, text: &str) {
        logger.log(
            &Record::builder()
                .args(format_args!("{text}"))
                .level(level)
                .target(target)
                .build(),
        );
    }

    fn dir(tag: &str) -> TempDir {
        TempDir::new(&format!("log-{tag}"))
    }

    #[test]
    fn rotates_while_writing_when_the_file_grows_past_the_limit() {
        let dir = dir("rot");
        let logger = FileLogger::new(dir.join("metronomo.log"), LevelFilter::Info, 300);
        let path = logger.path();
        for i in 0..20 {
            log_line(&logger, "metronomo", Level::Info, &format!("linha {i:02}"));
        }
        assert!(rotated(&path).exists(), "girou durante a execução");
        let current = fs::metadata(&path).unwrap().len();
        assert!(current <= 300, "{current}");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("linha 19"), "a última linha fica no atual");
    }

    #[test]
    fn a_big_file_from_a_previous_run_rotates_on_the_first_line() {
        let dir = dir("old");
        let path = dir.join("metronomo.log");
        fs::write(&path, "x".repeat(400)).unwrap();
        let logger = FileLogger::new(path.clone(), LevelFilter::Info, 300);
        log_line(&logger, "metronomo", Level::Warn, "nova execução");
        assert_eq!(fs::metadata(rotated(&path)).unwrap().len(), 400);
        assert!(fs::read_to_string(&path).unwrap().contains("nova execução"));
    }

    /// Com o `.1` preso por outro programa, o `rename` falha: o log segue no atual e só tenta
    /// girar de novo depois de mais `max_bytes`.
    #[cfg(windows)]
    #[test]
    fn a_failed_rotation_waits_another_limit_before_retrying() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = dir("locked");
        let path = dir.join("metronomo.log");
        fs::write(rotated(&path), "antigo").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(rotated(&path))
            .unwrap();
        let logger = FileLogger::new(path.clone(), LevelFilter::Info, 300);
        // ~50 bytes por linha: a rotação falha na 7ª e a próxima espera mais 300 bytes.
        for i in 0..8 {
            log_line(&logger, "metronomo", Level::Info, &format!("linha {i:02}"));
        }
        let grown = fs::metadata(&path).unwrap().len();
        assert!(grown > 300, "a rotação falhou e o atual seguiu: {grown}");
        drop(held);
        // Solto o `.1`, a linha seguinte ainda não gira (espera mais 300 bytes).
        log_line(&logger, "metronomo", Level::Info, "depois de soltar");
        assert_eq!(fs::read_to_string(rotated(&path)).unwrap(), "antigo");
        for i in 0..12 {
            log_line(&logger, "metronomo", Level::Info, &format!("mais {i:02}"));
        }
        assert_ne!(
            fs::read_to_string(rotated(&path)).unwrap(),
            "antigo",
            "girou depois de mais um limite"
        );
    }

    #[test]
    fn noisy_libraries_are_capped() {
        let logger = FileLogger::new(PathBuf::from("nao-usado.log"), LevelFilter::Debug, 300);
        let enabled = |target: &str, level: Level| {
            logger.enabled(&Metadata::builder().target(target).level(level).build())
        };
        assert!(!enabled("audio_thread_priority::rt_win", Level::Info));
        assert!(enabled("audio_thread_priority::rt_win", Level::Warn));
        assert!(!enabled("wgpu_core::device", Level::Info));
        assert!(!enabled("wgpu_hal::dx12", Level::Debug));
        assert!(!enabled("naga::front", Level::Info));
        assert!(!enabled("egui_glow::painter", Level::Debug));
        assert!(enabled("eframe::native::run", Level::Info));
        assert!(!enabled("eframe::native::run", Level::Debug));
        assert!(enabled(
            "metronomo_infrastructure::cpal_audio",
            Level::Debug
        ));
        assert!(!belongs_to("wgpuzinho", "wgpu"));
    }
}
