//! Adaptadores do metrônomo: implementam as portas de `application` com cpal/WASAPI,
//! arquivos JSON, WinRT, diálogos nativos e APIs do Windows.

mod atomic_write;
mod audio_control;
mod com_apartment;
mod cpal_audio;
mod cpal_backend;
mod crash;
mod csv_export;
mod default_route;
mod dialogs;
mod file_io;
mod file_jobs;
mod fonts;
mod json_repository;
mod logging;
mod paths;
mod rotating_file;
mod shell;
mod single_instance;
mod stream_callback;
mod stream_watch;
#[cfg(test)]
mod test_support;
mod user_jobs;
mod voice_worker;
mod wav;
mod winrt_voice;

pub use cpal_audio::CpalAudioPort;
pub use crash::install_panic_hook;
pub use csv_export::CsvExporter;
pub use dialogs::{RfdDialogs, show_message};
pub use file_io::{FileIoHandle, FileIoThread};
pub use file_jobs::FileJobsPort;
pub use fonts::SystemFonts;
pub use json_repository::JsonFileRepository;
pub use logging::FileLogger;
pub use paths::AppPaths;
pub use shell::{ExplorerShell, SystemClock};
pub use single_instance::{
    ClosingNotice, Handoff, HandoffWait, Instance, InstanceLock, SingleInstance,
};
pub use voice_worker::VoiceWorker;
pub use winrt_voice::WinRtVoiceSynthesizer;
