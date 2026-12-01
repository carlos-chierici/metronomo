//! Operações de arquivo pedidas pelo usuário: diálogos nativos e trabalhos na thread de E/S
//! (importar, exportar JSON/CSV, backup).

use std::path::{Path, PathBuf};

use domain::PracticeLog;

use crate::persistence::BackupPlan;
use crate::ports::{
    DialogPurpose, DialogRequest, DialogStart, FileDialogs, FileJob, FileJobResult, FileJobs,
    HistoryExporter, JobTag,
};

pub(crate) struct FileOperations {
    dialogs: Box<dyn FileDialogs>,
    jobs: Box<dyn FileJobs>,
    exporter: Box<dyn HistoryExporter>,
}

impl FileOperations {
    pub fn new(
        dialogs: Box<dyn FileDialogs>,
        jobs: Box<dyn FileJobs>,
        exporter: Box<dyn HistoryExporter>,
    ) -> Self {
        Self {
            dialogs,
            jobs,
            exporter,
        }
    }

    /// Abre o diálogo (ou diz por que não abriu).
    pub fn open(&mut self, purpose: DialogPurpose, request: DialogRequest) -> DialogStart {
        self.dialogs.request(purpose, request)
    }

    pub fn is_busy(&self) -> bool {
        self.dialogs.is_busy()
    }

    /// Próximo diálogo respondido com um caminho (os cancelados são descartados).
    pub fn poll_dialog(&mut self) -> Option<(DialogPurpose, PathBuf)> {
        while let Some((purpose, path)) = self.dialogs.poll() {
            if let Some(path) = path {
                return Some((purpose, path));
            }
        }
        None
    }

    pub fn import(&mut self, path: PathBuf) {
        self.jobs.submit(FileJob::ReadImport { path });
    }

    pub fn write(&mut self, tag: JobTag, path: PathBuf, bytes: Vec<u8>) {
        self.jobs.submit(FileJob::WriteBytes { tag, path, bytes });
    }

    pub fn export_csv(&mut self, path: PathBuf, log: &PracticeLog) {
        let bytes = self.exporter.export(log);
        self.write(JobTag::Csv, path, bytes);
    }

    pub fn backup(&mut self, tag: JobTag, dir: PathBuf, plan: BackupPlan) {
        self.jobs.submit(FileJob::Backup {
            tag,
            dir,
            copies: plan.copies,
            files: plan.files,
        });
    }

    pub fn poll_job(&mut self) -> Option<FileJobResult> {
        self.jobs.poll()
    }
}

/// Nome de arquivo seguro no Windows a partir de um nome livre (sem a extensão).
///
/// Regra: letras, dígitos, espaço, `-` e `_` ficam; qualquer outro caractere (pontos
/// inclusive) vira `-`. Sem espaço nas pontas (o Windows não aceita espaço no fim), até 80
/// caracteres. Sem nenhuma letra ou dígito, `fallback`; um nome reservado do Windows (`CON`,
/// `COM0`…`COM9`, `LPT¹`…) ganha o sufixo `-{fallback}`.
pub(crate) fn safe_file_stem(name: &str, fallback: &str) -> String {
    /// Inclui `COM0`/`LPT0` e os dígitos sobrescritos (¹²³), também reservados no Windows.
    const RESERVED: [&str; 30] = [
        "CON", "PRN", "AUX", "NUL", "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
        "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5",
        "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
    ];
    const MAX_CHARS: usize = 80;
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .take(MAX_CHARS)
        .collect();
    // O corte pode deixar um espaço no fim.
    let stem = cleaned.trim_end();
    if !stem.chars().any(char::is_alphanumeric) {
        return fallback.to_owned();
    }
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        return format!("{stem}-{fallback}");
    }
    stem.to_owned()
}

/// Pasta nova dentro de `parent` com o carimbo de data e hora.
pub(crate) fn stamped_dir(parent: &Path, prefix: &str, stamp: &str) -> PathBuf {
    parent.join(format!("{prefix}-{stamp}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe_on_windows() {
        assert_eq!(
            safe_file_stem("Rotina: dia 1/2", "setlist"),
            "Rotina- dia 1-2"
        );
        assert_eq!(safe_file_stem("con", "setlist"), "con-setlist");
        assert_eq!(
            safe_file_stem(" Lpt9 ", "backup"),
            "Lpt9-backup",
            "usa o fallback"
        );
        for reserved in ["COM0", "lpt0", "COM¹", "com²", "LPT³", "lpt¹"] {
            assert_eq!(
                safe_file_stem(reserved, "setlist"),
                format!("{reserved}-setlist"),
                "{reserved}"
            );
        }
        assert_eq!(safe_file_stem("COM10", "setlist"), "COM10", "não reservado");
        assert_eq!(safe_file_stem("  ...  ", "setlist"), "setlist");
        assert_eq!(
            safe_file_stem("Fim. ", "setlist"),
            "Fim-",
            "o ponto vira hífen"
        );
        assert_eq!(safe_file_stem(&"x".repeat(300), "s").len(), 80);
        let cut = format!("{} y", "x".repeat(79));
        assert_eq!(
            safe_file_stem(&cut, "s"),
            "x".repeat(79),
            "sem espaço no fim do corte"
        );
    }
}
