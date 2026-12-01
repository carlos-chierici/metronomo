//! Arquivo de texto que só cresce até um teto e então gira para `arquivo.1` (substituindo o
//! anterior): a regra única do `metronomo.log` (`FileLogger`) e do `crash.log`
//! (`CrashRecorder`).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Tamanho a partir do qual o arquivo vira `.1` (verificado a cada escrita).
pub(crate) const ROTATE_BYTES: u64 = 1024 * 1024;

/// A cópia girada: `arquivo.1`.
pub(crate) fn rotated_path(path: &Path) -> PathBuf {
    let mut old = path.as_os_str().to_owned();
    old.push(".1");
    PathBuf::from(old)
}

/// O arquivo aberto (para acrescentar) e quanto já foi escrito nele.
pub(crate) struct RotatingFile {
    path: PathBuf,
    file: Option<File>,
    written: u64,
    max_bytes: u64,
    /// Tamanho a partir do qual gira: `max_bytes`, ou mais `max_bytes` depois de uma
    /// rotação que falhou (o `.1` preso não faz cada escrita tentar de novo).
    rotate_at: u64,
}

impl RotatingFile {
    pub fn new(path: PathBuf, max_bytes: u64) -> Self {
        Self {
            path,
            file: None,
            written: 0,
            max_bytes,
            rotate_at: max_bytes,
        }
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn open(&mut self) {
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.written = fs::metadata(&self.path).map_or(0, |m| m.len());
    }

    /// O atual vira `.1` (substituindo o anterior) e um novo começa. Se o `rename` falha, o
    /// atual continua e a próxima tentativa só vem depois de mais `max_bytes`.
    fn rotate(&mut self) {
        self.file = None;
        let renamed = fs::rename(&self.path, rotated_path(&self.path)).is_ok();
        self.open();
        self.rotate_at = if renamed {
            self.max_bytes
        } else {
            self.written.saturating_add(self.max_bytes)
        };
    }

    /// Acrescenta `text` de uma vez, girando antes se ele passaria do teto (um arquivo
    /// vazio recebe o texto mesmo maior que o teto).
    pub fn write(&mut self, text: &str) {
        if self.file.is_none() {
            self.open();
        }
        let len = text.len() as u64;
        if self.written > 0 && self.written + len > self.rotate_at {
            self.rotate();
        }
        if let Some(f) = self.file.as_mut()
            && f.write_all(text.as_bytes()).is_ok()
        {
            self.written += len;
        }
    }

    pub fn flush(&mut self) {
        if let Some(f) = self.file.as_mut() {
            let _ = f.flush();
        }
    }
}
