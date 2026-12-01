//! Raiz de composição: cria a infraestrutura, injeta nos serviços e abre a janela.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use application::ports::Waker;
use application::view::FileKind;
use application::{AppController, AppDeps, AppState, Repositories, SHUTDOWN_SAVE_LIMIT};
use domain::{AppSettings, PracticeLog, SetlistLibrary, TimeSignature};
use infrastructure::{
    AppPaths, ClosingNotice, CpalAudioPort, CsvExporter, ExplorerShell, FileIoHandle, FileIoThread,
    FileJobsPort, FileLogger, Handoff, HandoffWait, Instance, InstanceLock, JsonFileRepository,
    RfdDialogs, SingleInstance, SystemClock, SystemFonts, VoiceWorker, WinRtVoiceSynthesizer,
    install_panic_hook, show_message,
};
use ui::{ClosingSignal, FontBytes, LateWaker, MetronomeApp};

/// Título da janela: também é por ele que uma 2ª instância acha a janela da 1ª.
const TITLE: &str = "Metrônomo";
/// Quanto uma 2ª instância espera a 1ª: 4 s pela janela (ela pode estar abrindo) e, se ela
/// avisou que está fechando, o prazo das gravações do encerramento mais uma folga para
/// destruir a janela e sair.
const HANDOFF_WAIT: HandoffWait = HandoffWait {
    window: Duration::from_secs(4),
    closing: SHUTDOWN_SAVE_LIMIT.saturating_add(Duration::from_secs(2)),
};

fn repository<T>(
    paths: &AppPaths,
    kind: FileKind,
    io: &FileIoHandle,
) -> Box<JsonFileRepository<T>> {
    Box::new(JsonFileRepository::new(
        paths.dir(),
        kind.file_name(),
        io.clone(),
    ))
}

/// Semente do processo: relógio + id do processo (ids e silêncio aleatório).
fn process_seed() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| {
            u64::try_from(d.as_nanos() & u128::from(u64::MAX)).unwrap_or(1)
        });
    nanos ^ (u64::from(std::process::id()) << 32)
}

fn build_controller(paths: &AppPaths, waker: &LateWaker) -> AppController {
    let waker: Arc<dyn Waker> = Arc::new(waker.clone());
    let io = FileIoThread::spawn(Arc::clone(&waker));
    let repositories = Repositories {
        settings: repository::<AppSettings>(paths, FileKind::Settings, &io),
        state: repository::<AppState>(paths, FileKind::State, &io),
        setlists: repository::<SetlistLibrary>(paths, FileKind::Setlists, &io),
        history: repository::<PracticeLog>(paths, FileKind::History, &io),
    };
    // Contagem falada numa thread própria (WinRT); a UI é acordada ao terminar.
    let voice = VoiceWorker::spawn(
        Box::new(WinRtVoiceSynthesizer),
        TimeSignature::MAX_BEATS,
        Arc::clone(&waker),
    );
    let deps = AppDeps {
        audio: Box::new(CpalAudioPort::new(Arc::clone(&waker))),
        repositories,
        dialogs: Box::new(RfdDialogs::new(Arc::clone(&waker))),
        files: Box::new(FileJobsPort::new(io)),
        exporter: Box::new(CsvExporter),
        clock: Box::new(SystemClock),
        shell: Box::new(ExplorerShell),
        voice: Box::new(voice),
        data_dir: paths.dir().to_path_buf(),
        seed: process_seed(),
    };
    AppController::new(deps, Instant::now())
}

fn native_options(renderer: eframe::Renderer) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(ui::WINDOW_SIZE)
            .with_min_inner_size(ui::MIN_WINDOW_SIZE)
            .with_icon(ui::window_icon()),
        renderer,
        run_and_return: true,
        ..Default::default()
    }
}

/// Erros de criação do contexto OpenGL que justificam tentar o wgpu.
fn is_gl_setup_error(e: &eframe::Error) -> bool {
    matches!(
        e,
        eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..) | eframe::Error::OpenGL(_)
    )
}

/// O aviso de "fechando" da instância única, dado à janela (a `ui` não conhece a
/// infraestrutura).
struct InstanceClosing(ClosingNotice);

impl ClosingSignal for InstanceClosing {
    fn closing(&self) {
        self.0.announce();
    }
}

/// Como a janela terminou.
enum Ending {
    Closed,
    /// Um pânico ao criar o controlador, na janela ou no encerramento feito fora dela: o hook
    /// já gravou o `crash.log`. Na janela, o app gravou os dados ao ser solto (o eframe não
    /// chama `on_exit` nesse caso) ou, se ela ainda não tinha o controlador,
    /// [`WindowParts::abandon`] gravou (um pânico ali é contido e também dá `Crashed`); ao
    /// criar o controlador, não havia o que gravar. `earlier`: o fim que um pânico nesse
    /// encerramento substituiu (a janela que não abriu, por exemplo), registrado também.
    Crashed {
        earlier: Option<Box<Ending>>,
    },
    /// A janela não pôde ser aberta.
    NoWindow(String),
}

impl Ending {
    /// Registra no log como a janela terminou. Chamado antes de soltar a trava da instância
    /// única: solta, uma 2ª instância vira a primária e pode girar o log no meio da escrita.
    fn log(&self) {
        for line in self.log_lines() {
            log::error!("{line}");
        }
    }

    /// O que [`Ending::log`] registra, do fim original ao último.
    fn log_lines(&self) -> Vec<String> {
        match self {
            Self::Closed => Vec::new(),
            Self::Crashed { earlier } => {
                let mut lines = earlier.as_deref().map_or_else(Vec::new, Self::log_lines);
                lines.push(
                    "pânico ao abrir, na interface ou no encerramento; o aplicativo foi encerrado"
                        .to_owned(),
                );
                lines
            }
            Self::NoWindow(problem) => vec![format!("não foi possível abrir a janela: {problem}")],
        }
    }

    /// Mostra a mensagem final e devolve o código de saída. Chamado depois de soltar a trava
    /// da instância única: com ela viva, uma 2ª instância acharia esta caixa sem dono, com o
    /// título do app, e a traria para a frente em vez de abrir.
    fn show(self, crash_log: &Path) -> ExitCode {
        let message = match self {
            Self::Closed => return ExitCode::SUCCESS,
            Self::Crashed { .. } => format!(
                "O Metrônomo encontrou um erro e precisou fechar. Os detalhes foram gravados em {}.",
                crash_log.display()
            ),
            Self::NoWindow(problem) => format!("Não foi possível abrir a janela: {problem}"),
        };
        show_message(TITLE, &message, true);
        ExitCode::FAILURE
    }
}

/// O que a instância única decidiu.
enum Claim {
    /// Esta instância segue; sem trava se a instância única falhou (o motivo vai ao log).
    Run {
        lock: Option<InstanceLock>,
        problem: Option<String>,
    },
    /// Outra já está aberta (trazida para a frente, ou avisada pela mensagem): esta sai.
    Exit,
}

/// A instância única (antes do log: uma 2ª instância não pode rotacionar o log da 1ª).
fn claim_instance() -> Claim {
    let primary = |lock| Claim::Run {
        lock: Some(lock),
        problem: None,
    };
    match SingleInstance::acquire() {
        Ok(Instance::Primary(lock)) => primary(lock),
        Ok(Instance::Secondary(running)) => match running.bring_to_front(TITLE, HANDOFF_WAIT) {
            Handoff::Shown => Claim::Exit,
            // A 1ª fechou enquanto esta esperava: esta segue no lugar dela.
            Handoff::Primary(lock) => primary(lock),
            Handoff::NotShown => {
                show_message(TITLE, "O Metrônomo já está aberto.", false);
                Claim::Exit
            }
        },
        Err(problem) => Claim::Run {
            lock: None,
            problem: Some(problem),
        },
    }
}

fn main() -> ExitCode {
    let Claim::Run {
        lock,
        problem: instance_problem,
    } = claim_instance()
    else {
        return ExitCode::SUCCESS;
    };
    let (paths, dir_problem) = AppPaths::resolve();
    FileLogger::install(paths.log_file());
    install_panic_hook(paths.crash_log());
    if let Some(problem) = dir_problem {
        log::warn!("{problem}");
    }
    if let Some(problem) = instance_problem {
        log::warn!("instância única indisponível: {problem}");
    }
    if let Some(problem) = lock.as_ref().and_then(InstanceLock::publish_problem) {
        log::warn!("instância única: {problem}");
    }
    let closing = lock
        .as_ref()
        .map_or_else(ClosingNotice::default, InstanceLock::closing_notice);
    let ending = run_window(
        |waker| build_controller(&paths, waker),
        system_fonts(),
        Box::new(InstanceClosing(closing)),
        &mut NativeWindow,
    );
    ending.log();
    // Depois do log e antes da mensagem final: uma 2ª instância aberta agora segue como a
    // primária em vez de trazer a caixa para a frente.
    drop(lock);
    ending.show(&paths.crash_log())
}

/// O encerramento do controlador (a trait permite testar [`WindowParts`] com um dublê).
trait Shutdown {
    fn shutdown(&mut self, now: Instant);
}

impl Shutdown for AppController {
    fn shutdown(&mut self, now: Instant) {
        AppController::shutdown(self, now);
    }
}

/// O controlador que vira o app da janela (o real: [`MetronomeApp`]; um dublê nos testes).
trait WindowApp: Shutdown {
    fn into_app(
        self,
        cc: &eframe::CreationContext<'_>,
        fonts: FontBytes,
        closing: Box<dyn ClosingSignal>,
    ) -> Box<dyn eframe::App>;
}

impl WindowApp for AppController {
    fn into_app(
        self,
        cc: &eframe::CreationContext<'_>,
        fonts: FontBytes,
        closing: Box<dyn ClosingSignal>,
    ) -> Box<dyn eframe::App> {
        Box::new(MetronomeApp::new(cc, self, fonts, closing))
    }
}

/// Roda uma janela com o renderizador dado até ela fechar; `create` monta o app quando a
/// janela existe (injetado: os testes da política de renderizador não abrem janelas).
trait WindowRunner {
    fn run(&mut self, renderer: eframe::Renderer, create: eframe::AppCreator<'_>)
    -> eframe::Result;
}

/// A janela nativa do eframe.
struct NativeWindow;

impl WindowRunner for NativeWindow {
    fn run(
        &mut self,
        renderer: eframe::Renderer,
        create: eframe::AppCreator<'_>,
    ) -> eframe::Result {
        eframe::run_native(TITLE, native_options(renderer), create)
    }
}

/// O que a janela recebe ao ser criada: o controlador, as fontes e o aviso de "fechando".
struct WindowParts<C> {
    parts: Option<(C, FontBytes, Box<dyn ClosingSignal>)>,
}

impl<C: Shutdown> WindowParts<C> {
    fn new(controller: C, fonts: FontBytes, closing: Box<dyn ClosingSignal>) -> Self {
        Self {
            parts: Some((controller, fonts, closing)),
        }
    }

    /// Entrega as partes à janela (uma vez só).
    fn take(&mut self) -> Option<(C, FontBytes, Box<dyn ClosingSignal>)> {
        self.parts.take()
    }

    /// Se a janela não chegou a receber o controlador (pânico antes, ou nenhum renderizador
    /// subiu), faz aqui o encerramento que o `ClosingShell` da janela faria: o aviso de
    /// "fechando" e depois a gravação. Com as partes já entregues, não faz nada.
    fn abandon(&mut self) {
        if let Some((mut controller, _, closing)) = self.parts.take() {
            closing.closing();
            controller.shutdown(Instant::now());
        }
    }
}

/// As fontes do sistema para a janela.
fn system_fonts() -> FontBytes {
    let fonts = SystemFonts::load();
    FontBytes {
        regular: fonts.regular,
        bold: fonts.bold,
        symbol: fonts.symbol,
    }
}

/// Cria o controlador (`build`), abre a janela (OpenGL e, se ele não sobe, wgpu) e a roda
/// até fechar.
fn run_window<C: WindowApp>(
    build: impl FnOnce(&LateWaker) -> C,
    fonts: FontBytes,
    closing: Box<dyn ClosingSignal>,
    runner: &mut impl WindowRunner,
) -> Ending {
    let waker = LateWaker::new();
    // Um pânico ao criar o controlador (leitura dos arquivos, inicialização) também acaba
    // em `Crashed`, com a mensagem; sem controlador, não há o que gravar.
    let Ok(controller) = std::panic::catch_unwind(AssertUnwindSafe(|| build(&waker))) else {
        return Ending::Crashed { earlier: None };
    };
    let mut parts = WindowParts::new(controller, fonts, closing);
    let ending = open_window(runner, &waker, &mut parts);
    // Um caminho só para todo fim em que a janela não ficou com o controlador: pânico antes
    // do criador do app, nenhum renderizador subiu ou o laço terminou sem criá-lo. Entregue,
    // o encerramento é do `ClosingShell` da janela (também num pânico dentro dela). Um
    // pânico nesse encerramento também acaba em `Crashed`, com a mensagem (o hook já gravou
    // o `crash.log`), e leva o fim original para o log (I11-2).
    if std::panic::catch_unwind(AssertUnwindSafe(|| parts.abandon())).is_err() {
        return Ending::Crashed {
            earlier: Some(Box::new(ending)),
        };
    }
    ending
}

/// Tenta cada renderizador até a janela abrir e fechar. Só um erro de criação do OpenGL
/// antes de o app ser criado leva ao wgpu; criado, o controlador já é da janela.
fn open_window<C: WindowApp>(
    runner: &mut impl WindowRunner,
    waker: &LateWaker,
    parts: &mut WindowParts<C>,
) -> Ending {
    for renderer in [eframe::Renderer::Glow, eframe::Renderer::Wgpu] {
        let created = Cell::new(false);
        let run = std::panic::catch_unwind(AssertUnwindSafe(|| {
            runner.run(
                renderer,
                Box::new(|cc| {
                    created.set(true);
                    waker.set(cc.egui_ctx.clone());
                    let (controller, fonts, closing) =
                        parts.take().ok_or("aplicativo já criado")?;
                    Ok(controller.into_app(cc, fonts, closing))
                }),
            )
        }));
        let Ok(result) = run else {
            return Ending::Crashed { earlier: None };
        };
        match result {
            Ok(()) => return Ending::Closed,
            Err(e)
                if renderer == eframe::Renderer::Glow
                    && !created.get()
                    && is_gl_setup_error(&e) =>
            {
                log::warn!("OpenGL indisponível ({e}); tentando Direct3D/WARP via wgpu");
            }
            Err(e) => return Ending::NoWindow(e.to_string()),
        }
    }
    Ending::NoWindow("nenhum renderizador disponível".to_owned())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    type Events = Rc<RefCell<Vec<&'static str>>>;

    /// Controlador de mentira: anota o encerramento (ou entra em pânico nele).
    struct FakeController {
        events: Events,
        panics_on_shutdown: bool,
    }

    impl FakeController {
        fn new(events: &Events) -> Self {
            Self {
                events: Rc::clone(events),
                panics_on_shutdown: false,
            }
        }

        fn panicking(events: &Events) -> Self {
            Self {
                panics_on_shutdown: true,
                ..Self::new(events)
            }
        }
    }

    impl Shutdown for FakeController {
        fn shutdown(&mut self, _now: Instant) {
            assert!(!self.panics_on_shutdown, "pânico simulado no encerramento");
            self.events.borrow_mut().push("gravou");
        }
    }

    /// Aviso de "fechando" de mentira: anota o aviso.
    struct FakeClosing(Events);

    impl ClosingSignal for FakeClosing {
        fn closing(&self) {
            self.0.borrow_mut().push("avisou");
        }
    }

    /// Vira um app que não faz nada e anota a entrega.
    impl WindowApp for FakeController {
        fn into_app(
            self,
            _cc: &eframe::CreationContext<'_>,
            _fonts: FontBytes,
            _closing: Box<dyn ClosingSignal>,
        ) -> Box<dyn eframe::App> {
            self.events.borrow_mut().push("entregue");
            Box::new(FakeApp)
        }
    }

    struct FakeApp;

    impl eframe::App for FakeApp {
        fn ui(&mut self, _ui: &mut egui::Ui, _frame: &mut eframe::Frame) {}
    }

    /// O que a janela de mentira faz com cada renderizador, em ordem.
    enum Step {
        /// Falha sem chamar o criador do app.
        Refuse(eframe::Error),
        /// Pânico antes de chamar o criador do app.
        Panic,
        /// Cria o app e termina com este resultado.
        Create(eframe::Result),
        /// Cria o app e depois entra em pânico (o app é solto no desenrolar).
        CreateThenPanic,
    }

    /// Janela de mentira: segue o roteiro e anota os renderizadores tentados.
    struct ScriptedWindow {
        steps: std::collections::VecDeque<Step>,
        tried: Vec<eframe::Renderer>,
    }

    impl WindowRunner for ScriptedWindow {
        fn run(
            &mut self,
            renderer: eframe::Renderer,
            create: eframe::AppCreator<'_>,
        ) -> eframe::Result {
            self.tried.push(renderer);
            match self.steps.pop_front().expect("passo roteirizado") {
                Step::Refuse(e) => Err(e),
                Step::Panic => panic!("pânico simulado antes do criador do app"),
                Step::Create(result) => {
                    drop(create_app(create));
                    result
                }
                Step::CreateThenPanic => {
                    let _app = create_app(create);
                    panic!("pânico simulado na janela, com o app criado")
                }
            }
        }
    }

    /// Chama o criador do app como o eframe faria.
    fn create_app(create: eframe::AppCreator<'_>) -> Box<dyn eframe::App + '_> {
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        create(&cc).expect("app criado")
    }

    fn no_fonts() -> FontBytes {
        FontBytes {
            regular: None,
            bold: None,
            symbol: None,
        }
    }

    fn parts(events: &Events) -> WindowParts<FakeController> {
        WindowParts::new(
            FakeController::new(events),
            no_fonts(),
            Box::new(FakeClosing(Rc::clone(events))),
        )
    }

    /// Roda [`run_window`] com a janela de mentira; devolve o fim e os renderizadores.
    fn run_scripted(events: &Events, steps: Vec<Step>) -> (Ending, Vec<eframe::Renderer>) {
        run_scripted_with(FakeController::new(events), events, steps)
    }

    /// [`run_scripted`] com o controlador dado.
    fn run_scripted_with(
        controller: FakeController,
        events: &Events,
        steps: Vec<Step>,
    ) -> (Ending, Vec<eframe::Renderer>) {
        let mut window = ScriptedWindow {
            steps: steps.into(),
            tried: Vec::new(),
        };
        let ending = run_window(
            move |_| controller,
            no_fonts(),
            Box::new(FakeClosing(Rc::clone(events))),
            &mut window,
        );
        (ending, window.tried)
    }

    fn no_gl_configs() -> eframe::Error {
        eframe::Error::NoGlutinConfigs(
            glutin::config::ConfigTemplateBuilder::new().build(),
            Box::from("nenhuma configuração"),
        )
    }

    fn gl_painter_error() -> eframe::Error {
        eframe::Error::OpenGL(eframe::egui_glow::PainterError::from(
            "OpenGL 2.0+".to_owned(),
        ))
    }

    /// OpenGL sem configuração antes do app: o wgpu recebe as partes, uma vez só (I9-4).
    #[test]
    fn without_gl_configs_the_wgpu_window_gets_the_parts_once() {
        let events = Events::default();
        let (ending, tried) = run_scripted(
            &events,
            vec![Step::Refuse(no_gl_configs()), Step::Create(Ok(()))],
        );
        assert!(matches!(ending, Ending::Closed));
        assert_eq!(tried, [eframe::Renderer::Glow, eframe::Renderer::Wgpu]);
        assert_eq!(
            *events.borrow(),
            ["entregue"],
            "sem encerramento fora da janela"
        );
    }

    /// Pânico antes do criador do app: `Crashed`, e o encerramento roda aqui (I9-4).
    #[test]
    fn a_panic_before_the_app_is_created_crashes_and_saves() {
        let events = Events::default();
        let (ending, tried) = run_scripted(&events, vec![Step::Panic]);
        assert!(matches!(ending, Ending::Crashed { earlier: None }));
        assert_eq!(tried, [eframe::Renderer::Glow], "sem 2ª tentativa");
        assert_eq!(*events.borrow(), ["avisou", "gravou"]);
    }

    /// Pânico na janela depois de criado o app: `Crashed`, só o OpenGL tentado e nenhum
    /// encerramento fora da janela (o app é dela; `abandon` não faz nada) (I10-8).
    #[test]
    fn a_panic_after_the_app_was_created_crashes_without_shutting_down_here() {
        let events = Events::default();
        let (ending, tried) = run_scripted(&events, vec![Step::CreateThenPanic]);
        assert!(matches!(ending, Ending::Crashed { earlier: None }));
        assert_eq!(tried, [eframe::Renderer::Glow], "sem 2ª tentativa");
        assert_eq!(*events.borrow(), ["entregue"]);
    }

    /// Um pânico no encerramento feito fora da janela é contido: `Crashed`, com a mensagem,
    /// em vez de sair sem aviso (I10-1), e o motivo de a janela não ter aberto vai ao log
    /// antes do pânico (I11-2).
    #[test]
    fn a_panic_while_abandoning_the_parts_crashes_with_the_message() {
        let events = Events::default();
        let (ending, tried) = run_scripted_with(
            FakeController::panicking(&events),
            &events,
            vec![Step::Refuse(eframe::Error::AppCreation(Box::from(
                "sem janela",
            )))],
        );
        assert!(matches!(
            &ending,
            Ending::Crashed { earlier: Some(e) } if matches!(**e, Ending::NoWindow(_))
        ));
        let lines = ending.log_lines();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].starts_with("não foi possível abrir a janela")
                && lines[0].contains("sem janela"),
            "{lines:?}"
        );
        assert!(lines[1].starts_with("pânico"), "{lines:?}");
        assert_eq!(tried, [eframe::Renderer::Glow]);
        assert_eq!(*events.borrow(), ["avisou"], "o aviso saiu antes do pânico");
    }

    /// Erro de GL depois de criado o app: o controlador já é da janela; sem 2ª tentativa.
    #[test]
    fn a_gl_error_after_the_app_was_created_is_not_retried() {
        let events = Events::default();
        let (ending, tried) = run_scripted(&events, vec![Step::Create(Err(gl_painter_error()))]);
        assert!(matches!(ending, Ending::NoWindow(_)));
        assert_eq!(tried, [eframe::Renderer::Glow]);
        assert_eq!(*events.borrow(), ["entregue"]);
    }

    /// Um erro que não é de GL não leva ao wgpu: `NoWindow`, e o encerramento roda aqui.
    #[test]
    fn a_non_gl_error_ends_without_a_window() {
        let events = Events::default();
        let (ending, tried) = run_scripted(
            &events,
            vec![Step::Refuse(eframe::Error::AppCreation(Box::from(
                "sem janela",
            )))],
        );
        assert!(matches!(ending, Ending::NoWindow(ref p) if p.contains("sem janela")));
        assert_eq!(tried, [eframe::Renderer::Glow]);
        assert_eq!(*events.borrow(), ["avisou", "gravou"]);
    }

    /// Os dois renderizadores sem GL: `NoWindow` depois do wgpu, encerramento aqui.
    #[test]
    fn a_wgpu_failure_after_gl_ends_without_a_window() {
        let events = Events::default();
        let (ending, tried) = run_scripted(
            &events,
            vec![
                Step::Refuse(gl_painter_error()),
                Step::Refuse(no_gl_configs()),
            ],
        );
        assert!(matches!(ending, Ending::NoWindow(_)));
        assert_eq!(tried, [eframe::Renderer::Glow, eframe::Renderer::Wgpu]);
        assert_eq!(*events.borrow(), ["avisou", "gravou"]);
    }

    /// Pânico ao criar o controlador: `Crashed` (com a mensagem), sem abrir a janela (I9-3).
    #[test]
    fn a_panic_while_building_the_controller_crashes_without_a_window() {
        let events = Events::default();
        let mut window = ScriptedWindow {
            steps: std::collections::VecDeque::new(),
            tried: Vec::new(),
        };
        let ending = run_window(
            |_| -> FakeController { panic!("pânico simulado no Startup") },
            no_fonts(),
            Box::new(FakeClosing(Rc::clone(&events))),
            &mut window,
        );
        assert!(matches!(ending, Ending::Crashed { earlier: None }));
        assert!(window.tried.is_empty(), "a janela não abre");
        assert!(events.borrow().is_empty(), "sem controlador, nada a gravar");
    }

    #[test]
    fn only_gl_setup_errors_retry_with_wgpu() {
        assert!(is_gl_setup_error(&no_gl_configs()));
        assert!(is_gl_setup_error(&gl_painter_error()));
        assert!(!is_gl_setup_error(&eframe::Error::AppCreation(Box::from(
            "x"
        ))));
    }

    /// Sem a janela (pânico antes dela, nenhum renderizador): avisa "fechando" antes de
    /// gravar, como o `ClosingShell` faria, e uma vez só (I8-1).
    #[test]
    fn abandoned_parts_announce_closing_then_save_once() {
        let events = Events::default();
        let mut parts = parts(&events);
        parts.abandon();
        parts.abandon();
        assert_eq!(*events.borrow(), ["avisou", "gravou"]);
    }

    /// Entregues à janela, o encerramento é dela: `abandon` não faz nada.
    #[test]
    fn parts_given_to_the_window_are_not_shut_down_again() {
        let events = Events::default();
        let mut parts = parts(&events);
        let given = parts.take();
        assert!(given.is_some(), "entregues");
        assert!(parts.take().is_none(), "uma vez só");
        parts.abandon();
        assert!(events.borrow().is_empty(), "nada além da janela");
    }
}
