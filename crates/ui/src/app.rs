//! `MetronomeApp`: adaptador `eframe::App` → [`Shell`](crate::shell::Shell).

use std::panic::{AssertUnwindSafe, catch_unwind};

use application::AppController;

use crate::fonts::{FontBytes, FontLoader};
use crate::present_settle::PresentSettle;
use crate::shell::Shell;

/// Avisado no começo do encerramento, antes de gravar os dados (com a janela ainda
/// visível): a instância única deixa de apontar para esta janela, que vai sumir, e uma 2ª
/// instância aberta nesse meio-tempo espera em vez de ativá-la. Injetado pela crate `app`.
pub trait ClosingSignal {
    fn closing(&self);
}

pub struct MetronomeApp {
    shell: ClosingShell,
}

impl MetronomeApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        controller: AppController,
        fonts: FontBytes,
        closing: Box<dyn ClosingSignal>,
    ) -> Self {
        // O controlador entra no `ClosingShell` antes de qualquer outro trabalho: um pânico
        // daqui em diante (fontes, tela inicial, tema) ainda avisa "fechando" e grava, no
        // `Drop` dele (I9-3).
        let mut shell = ClosingShell::new(
            Shell::unprimed(controller, PresentSettle::default()),
            closing,
        );
        FontLoader::install(&cc.egui_ctx, fonts);
        shell.get().prime(&cc.egui_ctx);
        Self { shell }
    }
}

impl eframe::App for MetronomeApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.shell.get().raw_input_hook(ctx, raw_input);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.shell.get().logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.shell.get().ui(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shell.exit();
    }
}

/// A moldura com o encerramento garantido (aviso de "fechando", buffers + gravação), uma vez
/// só: no `on_exit` do eframe ou, num pânico da janela (o eframe não chama `on_exit`), no
/// `Drop`.
struct ClosingShell {
    shell: Shell,
    closing: Box<dyn ClosingSignal>,
    /// O encerramento já rodou.
    exited: bool,
}

impl ClosingShell {
    fn new(shell: Shell, closing: Box<dyn ClosingSignal>) -> Self {
        Self {
            shell,
            closing,
            exited: false,
        }
    }

    fn get(&mut self) -> &mut Shell {
        &mut self.shell
    }

    fn exit(&mut self) {
        if !self.exited {
            self.exited = true;
            // Antes de gravar: o eframe chama `on_exit` com a janela ainda na tela, e a
            // gravação pode esperar até 10 s.
            self.closing.closing();
            self.shell.on_exit();
        }
    }
}

impl Drop for ClosingShell {
    /// Durante o desenrolar de um pânico, um segundo pânico saindo do `Drop` abortaria o
    /// processo (sem relatório nem as outras limpezas): o encerramento roda contido e a
    /// falha vai para o log.
    fn drop(&mut self) {
        if std::thread::panicking() {
            if catch_unwind(AssertUnwindSafe(|| self.exit())).is_err() {
                log::error!(
                    "pânico ao gravar os dados no encerramento, durante outro pânico; os dados podem não ter sido gravados"
                );
            }
        } else {
            self.exit();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::testkit::TestController;

    /// Aviso de "fechando" de mentira: marca `announced` e guarda se a gravação (`saved`)
    /// já tinha rodado nesse momento.
    struct RecordingSignal {
        announced: Arc<AtomicBool>,
        saved: Arc<AtomicBool>,
        saved_before: Arc<AtomicBool>,
    }

    impl ClosingSignal for RecordingSignal {
        fn closing(&self) {
            self.announced.store(true, Ordering::SeqCst);
            self.saved_before
                .store(self.saved.load(Ordering::SeqCst), Ordering::SeqCst);
        }
    }

    /// Um aviso que ninguém consulta.
    fn silent() -> Box<dyn ClosingSignal> {
        Box::new(RecordingSignal {
            announced: Arc::default(),
            saved: Arc::default(),
            saved_before: Arc::default(),
        })
    }

    /// Num pânico da janela, o encerramento que também entra em pânico é contido: o
    /// processo não aborta e o pânico original segue até o `join` (U3-14).
    #[test]
    fn a_panicking_shutdown_during_unwinding_does_not_abort() {
        let reached = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&reached);
        let result = std::thread::spawn(move || {
            let ctx = egui::Context::default();
            let controller = TestController::new().panic_on_shutdown(flag).build();
            let _closing = ClosingShell::new(Shell::new(controller, &ctx), silent());
            panic!("pânico simulado da janela");
        })
        .join();
        assert!(result.is_err(), "o pânico da janela segue");
        assert!(
            reached.load(Ordering::SeqCst),
            "o encerramento rodou no Drop"
        );
    }

    /// O encerramento roda uma vez só: depois do `on_exit`, o `Drop` não grava de novo.
    #[test]
    fn exit_runs_once() {
        let reached = Arc::new(AtomicBool::new(false));
        let ctx = egui::Context::default();
        let controller = TestController::new()
            .panic_on_shutdown(Arc::clone(&reached))
            .build();
        let mut closing = ClosingShell::new(Shell::new(controller, &ctx), silent());
        let first = catch_unwind(AssertUnwindSafe(|| closing.exit()));
        assert!(
            first.is_err() && reached.load(Ordering::SeqCst),
            "o 1º encerramento rodou"
        );
        reached.store(false, Ordering::SeqCst);
        drop(closing);
        assert!(
            !reached.load(Ordering::SeqCst),
            "o Drop não encerra de novo"
        );
    }
    /// O aviso de "fechando" vem antes da gravação (I6-2): uma 2ª instância aberta durante
    /// a gravação não ativa a janela que vai sumir.
    #[test]
    fn closing_is_announced_before_saving() {
        let saved = Arc::new(AtomicBool::new(false));
        let announced = Arc::new(AtomicBool::new(false));
        let saved_before = Arc::new(AtomicBool::new(true));
        let ctx = egui::Context::default();
        let controller = TestController::new()
            .panic_on_shutdown(Arc::clone(&saved))
            .build();
        let signal = RecordingSignal {
            announced: Arc::clone(&announced),
            saved: Arc::clone(&saved),
            saved_before: Arc::clone(&saved_before),
        };
        let mut closing = ClosingShell::new(Shell::new(controller, &ctx), Box::new(signal));
        let _ = catch_unwind(AssertUnwindSafe(|| closing.exit()));
        assert!(announced.load(Ordering::SeqCst), "avisou");
        assert!(saved.load(Ordering::SeqCst), "gravou");
        assert!(
            !saved_before.load(Ordering::SeqCst),
            "o aviso veio antes da gravação"
        );
    }
}
