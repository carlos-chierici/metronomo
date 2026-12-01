//! Casos de uso do metrônomo: serviços, portas e orquestração.
//!
//! Depende só de `domain`, `engine` e das portas (traits) declaradas aqui; a
//! infraestrutura implementa as portas e a interface fala apenas com o `AppController`.
//!
//! Módulos internos são privados e cada tipo público tem um único caminho: a raiz traz o
//! que comanda o aplicativo (controlador, ações, dependências, avisos, repositórios e o
//! prazo das gravações do encerramento, `SHUTDOWN_SAVE_LIMIT`); `ports` traz os
//! contratos que a infraestrutura implementa e os dados que passam por eles; `view` traz a
//! leitura própria das telas (`AppView`, `FileKind`, fase do áudio, estado visual).

mod actions;
mod controller;
mod deadlines;
mod file_ops;
mod library;
mod metronome;
mod notices;
mod persistence;
pub mod ports;
mod practice;
mod settings;
mod startup;
mod state;
pub mod view;
mod visual_clock;
mod voice;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use actions::{AppAction, SaveTarget};
pub use controller::{AppController, AppDeps};
pub use library::MY_PRESETS;
pub use notices::{Notice, NoticeAction, NoticeKind};
pub use persistence::{Repositories, SHUTDOWN_SAVE_LIMIT};
pub use state::AppState;
pub use voice::NoVoice;
