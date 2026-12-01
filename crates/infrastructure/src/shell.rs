//! Integração com o Windows: abrir pasta no Explorer e relógio local.

use std::path::Path;

use application::ports::{Clock, SystemShell};
use chrono::{DateTime, Local};

use crate::paths::windows_dir;

/// “Abrir pasta” no Explorer (pelo caminho completo: nunca um `explorer.exe` ao lado do app).
pub struct ExplorerShell;

impl SystemShell for ExplorerShell {
    fn open_folder(&self, path: &Path) -> Result<(), String> {
        std::process::Command::new(windows_dir().join("explorer.exe"))
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Relógio local do sistema.
pub struct SystemClock;

impl Clock for SystemClock {
    fn local_now(&self) -> DateTime<Local> {
        Local::now()
    }
}
