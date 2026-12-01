//! O que roda no callback de áudio: o motor, as filas de tempo real e os atômicos que a
//! UI lê (latência, progresso, perdas). Nada aqui aloca, trava ou faz E/S no caminho do
//! callback de dados.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use application::ports::{LostReason, TimedTick, Waker};
use engine::{ControlEvent, Engine, EngineCommand, EventSink, TickEvent};

use crate::crash::CallbackMark;

const COMMAND_CAPACITY: usize = 64;
const TICK_CAPACITY: usize = 4096;
const CONTROL_CAPACITY: usize = 256;

/// Motivo de perda gravado pelo callback de erro (um byte atômico).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum LostCode {
    None = 0,
    DeviceGone = 1,
    Busy = 2,
    Host = 3,
    /// O stream precisa ser refeito (ex.: troca do dispositivo padrão).
    Invalidated = 4,
    Other = 5,
}

impl LostCode {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::DeviceGone,
            2 => Self::Busy,
            3 => Self::Host,
            4 => Self::Invalidated,
            5 => Self::Other,
            _ => Self::None,
        }
    }

    /// Motivo para a aplicação (`None` = o stream segue vivo).
    pub fn reason(self, detail: impl FnOnce() -> String) -> Option<LostReason> {
        match self {
            Self::None => None,
            Self::DeviceGone => Some(LostReason::DeviceGone),
            Self::Busy => Some(LostReason::Busy),
            Self::Host => Some(LostReason::HostUnavailable),
            Self::Invalidated => Some(LostReason::Invalidated),
            Self::Other => Some(LostReason::Other(detail())),
        }
    }
}

/// Classe de um erro do cpal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ErrorClass {
    /// Perda do stream (ou falha ao abrir).
    Lost(LostCode),
    Xrun,
    RealtimeDenied,
    /// Informativo: o stream foi redirecionado e segue vivo.
    Rerouted,
}

/// `ERROR_TIMEOUT` (HRESULT 0x800705B4) como aparece no texto do erro: o cpal 0.18 refaz a
/// mensagem pelo HRESULT (`io::Error::from(e).to_string()` no `From<windows::core::Error>`
/// do WASAPI), localizada (“… (os error -2147023436)”); o texto em inglês do cpal (“timeout
/// waiting…”) se perde na conversão. Só o código decide: outros tempos-limite do Windows
/// (`ERROR_SEM_TIMEOUT`, …) não são o da ativação.
const ACTIVATION_TIMEOUT_CODES: [&str; 2] = ["(os error -2147023436)", "0x800705b4"];

/// O erro é o tempo-limite da ativação do cliente de áudio?
fn is_activation_timeout(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    ACTIVATION_TIMEOUT_CODES
        .iter()
        .any(|code| lower.contains(code))
}

/// Classe que o tipo do erro já decide; `None` só para `BackendError`, que depende do
/// texto (tempo-limite da ativação). Não aloca: o callback de erro classifica por aqui antes
/// de montar qualquer mensagem.
fn class_of_kind(kind: cpal::ErrorKind) -> Option<ErrorClass> {
    use cpal::ErrorKind as K;
    Some(match kind {
        K::DeviceChanged => ErrorClass::Rerouted,
        K::RealtimeDenied => ErrorClass::RealtimeDenied,
        K::Xrun => ErrorClass::Xrun,
        K::DeviceBusy => ErrorClass::Lost(LostCode::Busy),
        K::HostUnavailable => ErrorClass::Lost(LostCode::Host),
        K::BackendError => return None,
        K::DeviceNotAvailable => ErrorClass::Lost(LostCode::DeviceGone),
        K::StreamInvalidated => ErrorClass::Lost(LostCode::Invalidated),
        _ => ErrorClass::Lost(LostCode::Other),
    })
}

/// Classe de um `BackendError` pelo texto dele.
fn class_of_backend_error(message: &str) -> ErrorClass {
    if is_activation_timeout(message) {
        // Tempo-limite da ativação do WASAPI: o serviço de áudio não respondeu.
        ErrorClass::Lost(LostCode::Host)
    } else {
        ErrorClass::Lost(LostCode::Other)
    }
}

/// Classifica um erro do cpal (§4.4): só ocupado/indisponível vão para novas tentativas.
fn classify(kind: cpal::ErrorKind, message: &str) -> ErrorClass {
    class_of_kind(kind).unwrap_or_else(|| class_of_backend_error(message))
}

/// Motivo de uma falha ao abrir.
pub(crate) fn open_error(error: &cpal::Error) -> LostReason {
    let message = error.to_string();
    let code = match classify(error.kind(), &message) {
        ErrorClass::Lost(code) => code,
        _ => LostCode::Other,
    };
    code.reason(|| message.clone())
        .unwrap_or(LostReason::Other(message))
}

/// Contadores de progresso do callback (para o watchdog).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Progress {
    pub frames: u64,
    pub callbacks: u64,
}

/// Estado compartilhado (atômicos) entre o callback e a UI. O callback de dados só grava
/// pelos métodos do lado dele (sem alocar); a UI só lê.
#[derive(Default)]
pub(crate) struct StreamShared {
    latency_us: AtomicU32,
    frames: AtomicU64,
    callbacks: AtomicU64,
    lost: AtomicU8,
    panicked: AtomicBool,
    xruns: AtomicU32,
    realtime_denied: AtomicU32,
    /// Texto da perda (gravado só no caminho de erro, nunca no de dados, e só pela 1ª perda).
    detail: Mutex<String>,
}

impl StreamShared {
    // ---- lado do callback de dados (sem alocar) --------------------------------------

    fn begin_callback(&self, latency: Duration) {
        self.latency_us.store(
            u32::try_from(latency.as_micros()).unwrap_or(u32::MAX),
            Ordering::Relaxed,
        );
    }

    fn end_callback(&self, frames: u64) {
        self.frames.store(frames, Ordering::Relaxed);
        self.callbacks.fetch_add(1, Ordering::Relaxed);
    }

    fn mark_panicked(&self) {
        self.panicked.store(true, Ordering::Relaxed);
    }

    // ---- lado da UI --------------------------------------------------------------------

    pub fn progress(&self) -> Progress {
        Progress {
            frames: self.frames.load(Ordering::Relaxed),
            callbacks: self.callbacks.load(Ordering::Relaxed),
        }
    }

    /// `playback − callback` do último callback, em µs (0 = ainda não informado).
    pub fn latency_us(&self) -> u32 {
        self.latency_us.load(Ordering::Relaxed)
    }

    pub fn xruns(&self) -> u32 {
        self.xruns.load(Ordering::Relaxed)
    }

    pub fn realtime_denied(&self) -> bool {
        self.realtime_denied.load(Ordering::Relaxed) > 0
    }

    /// O motor entrou em pânico no callback (o stream fica mudo).
    pub fn panicked(&self) -> bool {
        self.panicked.load(Ordering::Relaxed)
    }

    pub fn lost(&self) -> LostCode {
        LostCode::from_u8(self.lost.load(Ordering::Relaxed))
    }

    pub fn detail(&self) -> String {
        self.detail.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// Um erro do stream (do callback de erro do cpal ou da rota do padrão). Classifica pelo
    /// tipo primeiro: xrun, tempo real recusado e redirecionamento só mexem em contadores, sem
    /// alocar; a mensagem só é montada numa perda. `true` = a perda foi aceita (a 1ª do
    /// stream): quem chama acorda a UI.
    fn on_error(&self, error: &cpal::Error) -> bool {
        let mut message = None;
        let class = class_of_kind(error.kind())
            .unwrap_or_else(|| class_of_backend_error(message.insert(error.to_string())));
        match class {
            ErrorClass::Xrun => {
                self.xruns.fetch_add(1, Ordering::Relaxed);
                false
            }
            ErrorClass::RealtimeDenied => {
                self.realtime_denied.fetch_add(1, Ordering::Relaxed);
                false
            }
            ErrorClass::Rerouted => false,
            ErrorClass::Lost(code) => {
                self.record_loss(code, || message.unwrap_or_else(|| error.to_string()))
            }
        }
    }

    /// A 1ª perda vence: grava o código e o texto dela; as seguintes não mudam nada (uma
    /// troca do padrão depois de o dispositivo sumir não vira `Invalidated`). O texto fica
    /// preso enquanto o código é gravado: a UI que lê o código e depois o texto (`detail`) lê
    /// o texto da mesma perda. `true` = aceita.
    fn record_loss(&self, code: LostCode, detail: impl FnOnce() -> String) -> bool {
        let mut text = self.detail.lock().unwrap_or_else(PoisonError::into_inner);
        let won = self
            .lost
            .compare_exchange(
                LostCode::None as u8,
                code as u8,
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_ok();
        if won {
            *text = detail();
        }
        won
    }

    #[cfg(test)]
    pub fn set_lost(&self, code: LostCode) {
        self.lost.store(code as u8, Ordering::Relaxed);
    }
}

/// Quem informa os erros de um stream aberto (o callback de erro do cpal e a rota do padrão,
/// `DefaultRoute`): registra no estado compartilhado e acorda a UI só na perda aceita (xrun e
/// tempo real recusado não alocam nem tocam no lock do egui).
pub(crate) struct StreamErrors {
    shared: Arc<StreamShared>,
    waker: Arc<dyn Waker>,
}

impl StreamErrors {
    pub fn new(shared: Arc<StreamShared>, waker: Arc<dyn Waker>) -> Self {
        Self { shared, waker }
    }

    /// Registra o erro; `true` se ele foi aceito como a perda do stream (a 1ª).
    pub fn report(&self, error: &cpal::Error) -> bool {
        let accepted = self.shared.on_error(error);
        if accepted {
            self.waker.wake();
        }
        accepted
    }

    /// O stream já foi dado como perdido.
    pub fn already_lost(&self) -> bool {
        self.shared.lost() != LostCode::None
    }

    /// O callback de erro do cpal sobre este estado.
    pub fn callback(self) -> impl FnMut(cpal::Error) + Send + 'static {
        move |error| {
            self.report(&error);
        }
    }
}

/// Liga o motor às filas de tempo real e converte quadro → `Instant`.
struct RtrbSink {
    ticks: rtrb::Producer<TimedTick>,
    controls: rtrb::Producer<ControlEvent>,
    base: Instant,
    start_frame: u64,
    rate: f64,
}

impl EventSink for RtrbSink {
    fn tick(&mut self, tick: TickEvent) {
        #[allow(clippy::cast_precision_loss)]
        let offset = tick.frame.saturating_sub(self.start_frame) as f64 / self.rate;
        let at = self.base + Duration::from_secs_f64(offset.clamp(0.0, 60.0));
        // Fila cheia: o tick é descartado (nunca bloqueia).
        let _ = self.ticks.push(TimedTick { tick, at });
    }

    fn control(&mut self, event: ControlEvent) {
        let _ = self.controls.push(event);
    }
}

/// Lados de UI das filas do stream aberto.
pub(crate) struct StreamEnds {
    pub commands: rtrb::Producer<EngineCommand>,
    pub ticks: rtrb::Consumer<TimedTick>,
    pub controls: rtrb::Consumer<ControlEvent>,
    pub shared: Arc<StreamShared>,
}

/// Corpo do callback de dados: comandos → motor → buffer, com pânico contido.
pub(crate) struct CallbackRunner {
    engine: Engine,
    sink: RtrbSink,
    commands: rtrb::Consumer<EngineCommand>,
    shared: Arc<StreamShared>,
    channels: usize,
}

impl CallbackRunner {
    /// Cria o par (corpo do callback, lados da UI) com filas novas.
    pub fn new(engine: Engine, channels: u16) -> (Self, StreamEnds) {
        let (cmd_tx, cmd_rx) = rtrb::RingBuffer::<EngineCommand>::new(COMMAND_CAPACITY);
        let (tick_tx, tick_rx) = rtrb::RingBuffer::<TimedTick>::new(TICK_CAPACITY);
        let (ctl_tx, ctl_rx) = rtrb::RingBuffer::<ControlEvent>::new(CONTROL_CAPACITY);
        let shared = Arc::new(StreamShared::default());
        let rate = f64::from(engine.sample_rate().max(1));
        let runner = Self {
            engine,
            sink: RtrbSink {
                ticks: tick_tx,
                controls: ctl_tx,
                base: Instant::now(),
                start_frame: 0,
                rate,
            },
            commands: cmd_rx,
            shared: Arc::clone(&shared),
            channels: usize::from(channels.max(1)),
        };
        let ends = StreamEnds {
            commands: cmd_tx,
            ticks: tick_rx,
            controls: ctl_rx,
            shared,
        };
        (runner, ends)
    }

    /// Um callback: `latency` = `playback − callback` informado pelo driver.
    pub fn render(&mut self, data: &mut [f32], latency: Duration, now: Instant) {
        // Um pânico daqui em diante é do callback: o hook só guarda o local.
        let _mark = CallbackMark::enter();
        self.shared.begin_callback(latency);
        if self.shared.panicked() {
            data.fill(0.0);
            return;
        }
        let ok = std::panic::catch_unwind(AssertUnwindSafe(|| {
            self.sink.base = now + latency;
            self.sink.start_frame = self.engine.frames_processed();
            while let Ok(cmd) = self.commands.pop() {
                self.engine.apply(cmd, &mut self.sink);
            }
            self.engine.process(data, self.channels, &mut self.sink);
        }))
        .is_ok();
        if !ok {
            data.fill(0.0);
            self.shared.mark_panicked();
        }
        self.shared.end_callback(self.engine.frames_processed());
    }

    #[cfg(test)]
    pub fn is_playing(&self) -> bool {
        self.engine.is_playing()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use domain::Preset;
    use engine::{EngineConfig, SoundBank};

    pub fn runner() -> (CallbackRunner, StreamEnds) {
        CallbackRunner::new(Engine::new(Arc::new(SoundBank::build(48_000, None))), 2)
    }

    #[test]
    fn classify_follows_the_plan_table() {
        use cpal::ErrorKind as K;
        assert_eq!(
            classify(K::DeviceBusy, ""),
            ErrorClass::Lost(LostCode::Busy)
        );
        assert_eq!(
            classify(K::ResourceExhausted, ""),
            ErrorClass::Lost(LostCode::Other)
        );
        assert_eq!(
            classify(K::StreamInvalidated, ""),
            ErrorClass::Lost(LostCode::Invalidated)
        );
        // Outro tempo-limite (`ERROR_SEM_TIMEOUT`, 0x80070079) não é o da ativação: a
        // palavra “timeout” no texto não decide nada (I8-2).
        assert_eq!(
            classify(
                K::BackendError,
                "The semaphore timeout period has expired. (os error -2147024775)"
            ),
            ErrorClass::Lost(LostCode::Other)
        );
        // O texto real: `io::Error` do HRESULT, com a mensagem localizada do Windows.
        let real = std::io::Error::from_raw_os_error(-2_147_023_436).to_string();
        assert_eq!(
            classify(K::BackendError, &real),
            ErrorClass::Lost(LostCode::Host),
            "{real}"
        );
        assert_eq!(
            classify(
                K::BackendError,
                "Tempo limite da operação de espera excedido. (os error -2147023436)"
            ),
            ErrorClass::Lost(LostCode::Host)
        );
        assert_eq!(
            classify(K::BackendError, "boom"),
            ErrorClass::Lost(LostCode::Other)
        );
        assert_eq!(classify(K::Xrun, ""), ErrorClass::Xrun);
        assert_eq!(classify(K::DeviceChanged, ""), ErrorClass::Rerouted);
        assert_eq!(classify(K::RealtimeDenied, ""), ErrorClass::RealtimeDenied);
    }

    #[test]
    fn errors_are_recorded_for_the_ui() {
        let shared = StreamShared::default();
        assert!(shared.on_error(&cpal::Error::with_message(
            cpal::ErrorKind::Other,
            "falhou X",
        )));
        assert!(!shared.on_error(&cpal::Error::new(cpal::ErrorKind::Xrun)));
        assert!(!shared.on_error(&cpal::Error::new(cpal::ErrorKind::DeviceChanged)));
        assert_eq!(shared.lost(), LostCode::Other);
        assert!(shared.detail().contains("falhou X"));
        assert_eq!(shared.xruns(), 1);
    }

    /// A 1ª perda vence: a seguinte não troca o código nem o texto e não é aceita (não acorda
    /// a UI de novo) (I13-2).
    #[test]
    fn the_first_loss_wins() {
        let shared = StreamShared::default();
        assert!(shared.on_error(&cpal::Error::with_message(
            cpal::ErrorKind::DeviceNotAvailable,
            "sumiu I13-2",
        )));
        assert!(!shared.on_error(&cpal::Error::with_message(
            cpal::ErrorKind::StreamInvalidated,
            "mudou I13-2",
        )));
        assert_eq!(shared.lost(), LostCode::DeviceGone);
        assert!(
            shared.detail().contains("sumiu I13-2"),
            "{}",
            shared.detail()
        );
    }

    #[test]
    fn a_backend_timeout_is_a_host_loss_with_its_text() {
        let shared = StreamShared::default();
        assert!(shared.on_error(&cpal::Error::with_message(
            cpal::ErrorKind::BackendError,
            "espera excedida (os error -2147023436)",
        )));
        assert_eq!(shared.lost(), LostCode::Host);
        assert!(shared.detail().contains("-2147023436"));
    }

    #[test]
    fn runner_plays_commands_and_reports_progress() {
        let (mut runner, mut ends) = runner();
        let config = EngineConfig::from_preset(&Preset::default(), 0);
        ends.commands
            .push(EngineCommand::Start {
                generation: 1,
                config,
                seed: 1,
                resume: None,
            })
            .unwrap();
        let mut data = vec![0.0f32; 2 * 512];
        runner.render(&mut data, Duration::from_millis(10), Instant::now());
        assert!(data.iter().any(|s| s.abs() > 0.0));
        assert!(ends.ticks.pop().is_ok());
        assert_eq!(
            ends.shared.progress(),
            Progress {
                frames: 512,
                callbacks: 1
            }
        );
        assert_eq!(ends.shared.latency_us(), 10_000);
    }
}

/// RNF-02 também no invólucro do callback (`CallbackRunner` + filas rtrb).
#[cfg(test)]
#[allow(unsafe_code)]
mod no_alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    use super::*;
    use crate::test_support::CountingWaker;
    use domain::Preset;
    use engine::EngineConfig;

    thread_local! {
        static COUNTING: Cell<bool> = const { Cell::new(false) };
        static ALLOCS: Cell<usize> = const { Cell::new(0) };
    }

    struct CountingAlloc;

    // SAFETY: delega ao alocador do sistema; só incrementa um contador por thread.
    unsafe impl GlobalAlloc for CountingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if COUNTING.with(Cell::get) {
                ALLOCS.with(|c| c.set(c.get() + 1));
            }
            // SAFETY: mesmo contrato de `GlobalAlloc::alloc`.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if COUNTING.with(Cell::get) {
                ALLOCS.with(|c| c.set(c.get() + 1));
            }
            // SAFETY: `ptr` veio de `System.alloc` com o mesmo `layout`.
            unsafe { System.dealloc(ptr, layout) }
        }
    }

    #[global_allocator]
    static GLOBAL: CountingAlloc = CountingAlloc;

    #[test]
    fn callback_wrapper_does_not_allocate() {
        let (mut runner, mut ends) = tests::runner();
        let config = EngineConfig::from_preset(&Preset::default(), 1);
        let mut data = vec![0.0f32; 2 * 441];
        let now = Instant::now();
        ends.commands
            .push(EngineCommand::Start {
                generation: 1,
                config,
                seed: 3,
                resume: None,
            })
            .unwrap();
        ALLOCS.with(|c| c.set(0));
        COUNTING.with(|c| c.set(true));
        for i in 0..400 {
            if i == 200 {
                let _ = ends.commands.push(EngineCommand::Update(config));
            }
            runner.render(&mut data, Duration::from_millis(12), now);
        }
        COUNTING.with(|c| c.set(false));
        assert_eq!(ALLOCS.with(Cell::get), 0);
        let mut ticks = 0;
        while ends.ticks.pop().is_ok() {
            ticks += 1;
        }
        assert!(ticks >= 10, "{ticks}");
    }

    /// Xrun e tempo real recusado no callback de erro: sem alocar e sem acordar a UI; uma
    /// perda acorda.
    #[test]
    fn counters_in_the_error_callback_neither_allocate_nor_wake() {
        let shared = Arc::new(StreamShared::default());
        let waker = Arc::new(CountingWaker::default());
        let mut on_error = StreamErrors::new(Arc::clone(&shared), waker.clone()).callback();
        let xruns: Vec<cpal::Error> = (0..50)
            .map(|_| cpal::Error::new(cpal::ErrorKind::Xrun))
            .collect();
        let denied = cpal::Error::new(cpal::ErrorKind::RealtimeDenied);
        let mut errors = xruns.into_iter();
        ALLOCS.with(|c| c.set(0));
        COUNTING.with(|c| c.set(true));
        for error in errors.by_ref() {
            on_error(error);
        }
        on_error(denied);
        COUNTING.with(|c| c.set(false));
        assert_eq!(ALLOCS.with(Cell::get), 0);
        assert_eq!(waker.count(), 0, "contadores não acordam a UI");
        assert_eq!(shared.xruns(), 50);
        assert!(shared.realtime_denied());
        on_error(cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable));
        assert_eq!(waker.count(), 1, "a perda acorda");
        assert_eq!(shared.lost(), LostCode::DeviceGone);
    }
}
