//! Pastas: a de dados do aplicativo (`%APPDATA%\Metronomo`) e a do Windows.

use std::path::{Path, PathBuf};

/// Pasta do Windows (`GetWindowsDirectoryW`, com `%WINDIR%` como reserva).
#[allow(unsafe_code)]
pub(crate) fn windows_dir() -> PathBuf {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
        let mut buffer = [0u16; 260];
        // SAFETY: o buffer é um slice válido e a API recebe o tamanho dele.
        let len = unsafe { GetWindowsDirectoryW(Some(&mut buffer)) } as usize;
        if len > 0 && len < buffer.len() {
            return PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
        }
    }
    std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
}

#[derive(Clone, Debug)]
pub struct AppPaths {
    dir: PathBuf,
}

/// Pasta de dados reserva, sem o perfil: `Metronomo` dentro da pasta atual, como caminho
/// absoluto (a mensagem final aponta o `crash.log` por ele); relativo só se nem a pasta
/// atual puder ser lida.
fn fallback_dir() -> PathBuf {
    std::env::current_dir().map_or_else(|_| PathBuf::from("Metronomo"), |d| d.join("Metronomo"))
}

impl AppPaths {
    /// Resolve e cria a pasta de dados; usa a reserva ([`fallback_dir`]) se o perfil não
    /// estiver disponível. Um problema ao criar volta junto: isto roda antes do logger
    /// existir, e quem chama o registra depois de instalá-lo.
    pub fn resolve() -> (Self, Option<String>) {
        let dir = directories::BaseDirs::new()
            .map_or_else(fallback_dir, |b| b.config_dir().join("Metronomo"));
        let problem = std::fs::create_dir_all(&dir)
            .err()
            .map(|e| format!("não foi possível criar {}: {e}", dir.display()));
        (Self { dir }, problem)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn crash_log(&self) -> PathBuf {
        self.dir.join("crash.log")
    }

    pub fn log_file(&self) -> PathBuf {
        self.dir.join("metronomo.log")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reserva é absoluta: a mensagem do `crash.log` mostra onde ele está (I10-6).
    #[test]
    fn the_fallback_dir_is_absolute_inside_the_current_dir() {
        let dir = fallback_dir();
        assert!(dir.is_absolute(), "{}", dir.display());
        assert_eq!(dir, std::env::current_dir().unwrap().join("Metronomo"));
    }
}
