//! Thread de controle de áudio: abre, fecha e pausa streams e enumera dispositivos
//! (COM/WASAPI), fora da thread da UI. O stream fica sempre com ela.
//!
//! Partes: `StreamBackend` (a fronteira com o cpal, implementada por `CpalBackend` em
//! `cpal_backend`; um dublê nos testes), `ControlLoop` (o protocolo de pedidos e respostas,
//! com o pânico contido por pedido), `AudioControlThread` (a thread e os canais) e
//! `ControllerSlot` (troca a thread parada ou travada, com limite).
//!
//! A thread entra no apartamento MTA antes de qualquer chamada do backend
//! ([`MultiThreadedApartment`], com o `unsafe` do COM em `com_apartment`), e toda chamada do
//! cpal é feita nela (as threads novas do `ControllerSlot` também entram). Com um stream que
//! segue o padrão do Windows, a thread o confere a cada [`WATCH_EVERY`] entre os pedidos
//! (`DefaultRoute`, V13-1); sem nada a conferir, ela só acorda com um pedido.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use application::ports::{LostReason, OutputDevice, StreamInfo, VoiceSamples, Waker};
use domain::BufferMargin;

use crate::com_apartment::MultiThreadedApartment;
use crate::stream_callback::StreamEnds;

/// Intervalo entre as conferências do stream aberto (a troca do dispositivo padrão).
const WATCH_EVERY: Duration = Duration::from_millis(500);

/// O que o usuário vê de um pânico contido no áudio (ao abrir o stream ou no motor).
const INTERNAL_FAILURE: &str = "falha interna no áudio";

/// Motivo da perda (ou da falha de abertura) por um pânico contido no áudio: o mesmo para a
/// thread de controle e para o motor no callback.
pub(crate) fn internal_failure() -> LostReason {
    LostReason::Other(INTERNAL_FAILURE.to_owned())
}

pub(crate) enum CtlRequest {
    Open {
        seq: u64,
        device: Option<String>,
        margin: BufferMargin,
        voice: Option<Arc<VoiceSamples>>,
        active: bool,
    },
    SetActive(bool),
    Enumerate,
    /// Fecha o stream (libera o dispositivo) sem abrir outro.
    Close,
}

impl CtlRequest {
    /// Trabalho que pode bloquear e que o port acompanha com prazo.
    fn work(&self) -> Option<Work> {
        match self {
            Self::Open { seq, .. } => Some(Work::Open { seq: *seq }),
            Self::Enumerate => Some(Work::Enumerate),
            Self::SetActive(_) | Self::Close => None,
        }
    }

    /// Como responder se o atendimento deste pedido entrar em pânico.
    fn on_panic(&self) -> PanicReply {
        match self {
            Self::Open { seq, .. } => PanicReply::OpenFailed { seq: *seq },
            Self::Enumerate => PanicReply::NoDevices,
            Self::SetActive(true) => PanicReply::Activated,
            Self::SetActive(false) | Self::Close => PanicReply::Nothing,
        }
    }
}

/// A resposta a um pânico contido, conforme o pedido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanicReply {
    /// A abertura falhou (o stream é descartado).
    OpenFailed { seq: u64 },
    /// A enumeração deu a lista vazia.
    NoDevices,
    /// O play: com o stream aberto, confirma mesmo assim. O port arma o watchdog no
    /// `Activated`, e sem nenhum callback em 3 s ele dá `Lost(Stalled)`; sem a resposta, o
    /// watchdog ficaria desarmado e o app tocaria mudo sem aviso.
    Activated,
    /// Pausar e fechar não respondem nada.
    Nothing,
}

/// Trabalho demorado em andamento na thread (o prazo do port conta do começo dele).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    Open { seq: u64 },
    Enumerate,
}

pub(crate) enum CtlReply {
    /// A thread começou um trabalho que pode bloquear, no instante `at` (o prazo conta
    /// daqui; a UI é acordada para agendá-lo).
    Began {
        work: Work,
        at: Instant,
    },
    /// O stream aberto recebeu `play()` (o watchdog do 1º callback conta daqui).
    Activated,
    /// O stream anterior foi fechado (as filas dele já podem ser drenadas).
    Closed,
    Opened {
        seq: u64,
        info: StreamInfo,
        ends: StreamEnds,
        /// A thread deu `play()` ao abrir (o `active` do pedido `Open`, não o atual do port).
        playing: bool,
    },
    OpenFailed {
        seq: u64,
        reason: LostReason,
    },
    Devices(Vec<OutputDevice>),
}

/// Quem atende os pedidos de stream (a thread real, ou um dublê nos testes do port).
pub(crate) trait StreamController {
    /// `false` se o controlador não está mais rodando.
    fn send(&mut self, request: CtlRequest) -> bool;
    fn try_recv(&mut self) -> Result<CtlReply, TryRecvError>;
}

/// As operações de stream que a thread executa: a fronteira com o cpal/WASAPI
/// (`cpal_backend::CpalBackend`; um dublê nos testes).
pub(crate) trait StreamBackend {
    type Stream;
    fn open(
        &mut self,
        device: Option<&str>,
        margin: BufferMargin,
        voice: Option<&VoiceSamples>,
        waker: Arc<dyn Waker>,
    ) -> Result<(Self::Stream, StreamInfo, StreamEnds), LostReason>;
    fn set_playing(&mut self, stream: &Self::Stream, active: bool);
    fn enumerate(&mut self) -> Vec<OutputDevice>;
    /// O stream aberto ainda tem o que conferir (segue o padrão do Windows, a troca não foi
    /// informada e ele não foi perdido por outro erro). `false` = a thread não acorda para
    /// conferi-lo e espera o próximo pedido.
    fn watched(&self, stream: &Self::Stream) -> bool;
    /// Conferência periódica do stream aberto (a troca do dispositivo padrão).
    fn watch(&mut self, stream: &mut Self::Stream);
}

/// Atende os pedidos em ordem. Um pânico é contido e respondido conforme o pedido
/// ([`PanicReply`]): só a abertura descarta o stream e vira falha; enumerar devolve a lista
/// vazia; o play com o stream aberto é confirmado (o watchdog confere se ele toca); pausar e
/// fechar não respondem nada. Entre os pedidos, a cada `watch_every`, confere o stream
/// aberto enquanto ele tem o que conferir ([`StreamBackend::watched`]); sem isso, bloqueia
/// até o próximo pedido. Com a UI fora (canal largado), sai sem atender o resto e o stream é
/// solto com ela.
struct ControlLoop<B: StreamBackend> {
    backend: B,
    stream: Option<B::Stream>,
    replies: Sender<CtlReply>,
    waker: Arc<dyn Waker>,
    watch_every: Duration,
}

impl<B: StreamBackend> ControlLoop<B> {
    fn new(
        backend: B,
        replies: Sender<CtlReply>,
        waker: Arc<dyn Waker>,
        watch_every: Duration,
    ) -> Self {
        Self {
            backend,
            stream: None,
            replies,
            waker,
            watch_every,
        }
    }

    fn run(mut self, requests: Receiver<CtlRequest>) {
        // A próxima conferência, só enquanto o stream aberto tem o que conferir.
        let mut next_watch: Option<Instant> = None;
        loop {
            if !self.watching() {
                next_watch = None;
            } else if next_watch.is_none() {
                next_watch = Some(Instant::now() + self.watch_every);
            }
            let received = match next_watch {
                Some(at) => requests.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => requests.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match received {
                Ok(request) => {
                    if !self.serve(request) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if next_watch.is_some_and(|at| Instant::now() >= at) {
                self.watch();
                next_watch = None;
            }
        }
    }

    /// Há um stream aberto com o que conferir.
    fn watching(&self) -> bool {
        self.stream
            .as_ref()
            .is_some_and(|stream| self.backend.watched(stream))
    }

    /// Confere o stream aberto; um pânico ali é contido (o stream segue).
    fn watch(&mut self) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        let backend = &mut self.backend;
        if std::panic::catch_unwind(AssertUnwindSafe(|| backend.watch(stream))).is_err() {
            log::error!("pânico ao conferir o dispositivo padrão de áudio");
        }
    }

    /// Um pedido; `false` se a UI não ouve mais.
    fn serve(&mut self, request: CtlRequest) -> bool {
        let work = request.work();
        let on_panic = request.on_panic();
        if let Some(work) = work {
            let began = CtlReply::Began {
                work,
                at: Instant::now(),
            };
            if self.replies.send(began).is_err() {
                return false;
            }
            // O port só confere os prazos quando a UI roda: acorda-a para agendar este.
            self.waker.wake();
        }
        let handled = std::panic::catch_unwind(AssertUnwindSafe(|| self.handle(request)));
        let keep_going = handled.unwrap_or_else(|_| self.contain_panic(on_panic));
        self.waker.wake();
        keep_going
    }

    fn contain_panic(&mut self, on_panic: PanicReply) -> bool {
        let reply = match on_panic {
            PanicReply::OpenFailed { seq } => {
                log::error!("pânico ao abrir o stream de áudio");
                self.stream = None;
                CtlReply::OpenFailed {
                    seq,
                    reason: internal_failure(),
                }
            }
            PanicReply::NoDevices => {
                log::error!("pânico ao enumerar os dispositivos de áudio");
                CtlReply::Devices(Vec::new())
            }
            PanicReply::Activated if self.stream.is_some() => {
                log::error!("pânico ao dar play no stream de áudio; o watchdog confere se toca");
                CtlReply::Activated
            }
            PanicReply::Activated | PanicReply::Nothing => {
                log::error!("pânico na thread de controle de áudio (play/pause ou fechar)");
                return true;
            }
        };
        self.replies.send(reply).is_ok()
    }

    /// Fecha o stream aberto e avisa (o closure do callback e os produtores das filas
    /// somem com ele); `false` se a UI não ouve mais.
    fn close(&mut self) -> bool {
        if self.stream.take().is_some() {
            return self.replies.send(CtlReply::Closed).is_ok();
        }
        true
    }

    fn handle(&mut self, request: CtlRequest) -> bool {
        let reply = match request {
            CtlRequest::Open {
                seq,
                device,
                margin,
                voice,
                active,
            } => {
                if !self.close() {
                    return false;
                }
                match self.backend.open(
                    device.as_deref(),
                    margin,
                    voice.as_deref(),
                    Arc::clone(&self.waker),
                ) {
                    Ok((stream, info, ends)) => {
                        self.backend.set_playing(&stream, active);
                        self.stream = Some(stream);
                        CtlReply::Opened {
                            seq,
                            info,
                            ends,
                            playing: active,
                        }
                    }
                    Err(reason) => CtlReply::OpenFailed { seq, reason },
                }
            }
            CtlRequest::SetActive(active) => {
                let Some(stream) = self.stream.as_ref() else {
                    return true;
                };
                self.backend.set_playing(stream, active);
                if !active {
                    return true;
                }
                CtlReply::Activated
            }
            CtlRequest::Close => return self.close(),
            CtlRequest::Enumerate => CtlReply::Devices(self.backend.enumerate()),
        };
        self.replies.send(reply).is_ok()
    }
}

/// Controlador sobre a thread `metronomo-audio-ctl`.
pub(crate) struct AudioControlThread {
    requests: Sender<CtlRequest>,
    replies: Receiver<CtlReply>,
}

impl StreamController for AudioControlThread {
    fn send(&mut self, request: CtlRequest) -> bool {
        self.requests.send(request).is_ok()
    }

    fn try_recv(&mut self) -> Result<CtlReply, TryRecvError> {
        self.replies.try_recv()
    }
}

impl AudioControlThread {
    /// Thread de controle com o backend indicado (`CpalBackend`; um dublê nos testes).
    pub fn spawn<B>(backend: B, waker: Arc<dyn Waker>) -> Self
    where
        B: StreamBackend + Send + 'static,
    {
        let (req_tx, req_rx) = mpsc::channel::<CtlRequest>();
        let (rep_tx, rep_rx) = mpsc::channel::<CtlReply>();
        let spawned = thread::Builder::new()
            .name("metronomo-audio-ctl".into())
            .spawn(move || {
                let _apartment = MultiThreadedApartment::enter();
                ControlLoop::new(backend, rep_tx, waker, WATCH_EVERY).run(req_rx);
            });
        if let Err(e) = spawned {
            log::error!("não foi possível iniciar a thread de áudio: {e}");
        }
        Self {
            requests: req_tx,
            replies: rep_rx,
        }
    }
}

/// Cria um controlador novo (a thread real, ou um dublê nos testes).
pub(crate) type ControllerFactory = Box<dyn FnMut() -> Box<dyn StreamController>>;

/// Dono do controlador de streams: troca o que parou ou travou por um novo, no máximo uma
/// vez por intervalo. Uma thread que nem inicia não é recriada a cada consulta: o slot fica
/// vazio (pedidos recusados) até o intervalo passar.
pub(crate) struct ControllerSlot {
    factory: ControllerFactory,
    current: Option<Box<dyn StreamController>>,
    respawn_every: Duration,
    next_spawn: Instant,
}

impl ControllerSlot {
    pub const RESPAWN_INTERVAL: Duration = Duration::from_secs(1);

    pub fn new(mut factory: ControllerFactory, respawn_every: Duration, now: Instant) -> Self {
        let current = Some(factory());
        Self {
            factory,
            current,
            respawn_every,
            next_spawn: now + respawn_every,
        }
    }

    fn spawn(&mut self, now: Instant) {
        self.current = Some((self.factory)());
        self.next_spawn = now + self.respawn_every;
    }

    /// `false` se não há controlador rodando (nem pôde ser criado agora).
    pub fn send(&mut self, request: CtlRequest, now: Instant) -> bool {
        if self.current.is_none() && now >= self.next_spawn {
            self.spawn(now);
        }
        self.current.as_mut().is_some_and(|c| c.send(request))
    }

    pub fn try_recv(&mut self) -> Result<CtlReply, TryRecvError> {
        self.current
            .as_mut()
            .map_or(Err(TryRecvError::Empty), |c| c.try_recv())
    }

    /// O controlador parou ou travou: é abandonado; outro nasce se o intervalo permitir.
    pub fn replace(&mut self, now: Instant) {
        self.current = None;
        if now >= self.next_spawn {
            self.spawn(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream_callback::tests::runner;
    use crate::test_support::{CountingWaker, NoWake};

    /// Backend dublê: abre “streams” de mentira, conta as conferências (e as vezes que a
    /// thread perguntou se havia o que conferir) e entra em pânico onde for pedido.
    #[derive(Default)]
    struct FakeBackend {
        panic_on_open: bool,
        panic_on_enumerate: bool,
        panic_on_play: bool,
        panic_on_watch: bool,
        /// O stream não segue o padrão (nada a conferir).
        without_route: bool,
        watched: Arc<std::sync::atomic::AtomicUsize>,
        asked: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl StreamBackend for FakeBackend {
        type Stream = ();

        fn open(
            &mut self,
            _device: Option<&str>,
            _margin: BufferMargin,
            _voice: Option<&VoiceSamples>,
            _waker: Arc<dyn Waker>,
        ) -> Result<((), StreamInfo, StreamEnds), LostReason> {
            assert!(!self.panic_on_open, "pânico simulado ao abrir");
            let (_, ends) = runner();
            Ok(((), StreamInfo::default(), ends))
        }

        fn set_playing(&mut self, _stream: &(), active: bool) {
            assert!(!(active && self.panic_on_play), "pânico simulado no play");
        }

        fn enumerate(&mut self) -> Vec<OutputDevice> {
            assert!(!self.panic_on_enumerate, "pânico simulado ao enumerar");
            vec![OutputDevice {
                id: "x".into(),
                name: "X".into(),
                is_default: true,
            }]
        }

        fn watched(&self, _stream: &()) -> bool {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            !self.without_route
        }

        fn watch(&mut self, _stream: &mut ()) {
            self.watched
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert!(!self.panic_on_watch, "pânico simulado ao conferir");
        }
    }

    fn thread(backend: FakeBackend) -> AudioControlThread {
        AudioControlThread::spawn(backend, Arc::new(NoWake))
    }

    fn open(seq: u64) -> CtlRequest {
        open_with(seq, true)
    }

    fn open_with(seq: u64, active: bool) -> CtlRequest {
        CtlRequest::Open {
            seq,
            device: None,
            margin: BufferMargin::Auto,
            voice: None,
            active,
        }
    }

    /// Próximas `n` respostas, resumidas.
    fn replies(t: &AudioControlThread, n: usize) -> Vec<String> {
        (0..n)
            .map(|_| {
                match t
                    .replies
                    .recv_timeout(Duration::from_secs(5))
                    .expect("resposta")
                {
                    CtlReply::Began {
                        work: Work::Open { seq },
                        ..
                    } => format!("began open {seq}"),
                    CtlReply::Began {
                        work: Work::Enumerate,
                        ..
                    } => "began enumerate".into(),
                    CtlReply::Activated => "activated".into(),
                    CtlReply::Closed => "closed".into(),
                    CtlReply::Opened { seq, .. } => format!("opened {seq}"),
                    CtlReply::OpenFailed { seq, .. } => format!("failed {seq}"),
                    CtlReply::Devices(list) => format!("devices {}", list.len()),
                }
            })
            .collect()
    }

    #[test]
    fn panic_while_enumerating_keeps_the_stream_and_answers_an_empty_list() {
        let mut t = thread(FakeBackend {
            panic_on_enumerate: true,
            ..FakeBackend::default()
        });
        assert!(t.send(open(1)));
        assert!(t.send(CtlRequest::Enumerate));
        assert!(t.send(open(2)));
        assert_eq!(
            replies(&t, 6),
            [
                "began open 1",
                "opened 1",
                "began enumerate",
                "devices 0",
                "began open 2",
                "closed",
            ],
            "o stream sobreviveu à enumeração (o 2º Open fecha o 1º)"
        );
        assert_eq!(replies(&t, 1), ["opened 2"]);
    }

    #[test]
    fn panic_while_opening_answers_that_open_and_the_thread_goes_on() {
        let mut t = thread(FakeBackend {
            panic_on_open: true,
            ..FakeBackend::default()
        });
        assert!(t.send(open(7)));
        assert!(t.send(CtlRequest::SetActive(true)));
        assert!(t.send(CtlRequest::Close));
        assert!(t.send(CtlRequest::Enumerate));
        assert_eq!(
            replies(&t, 4),
            ["began open 7", "failed 7", "began enumerate", "devices 1"],
            "play/pause e fechar sem stream não respondem nada"
        );
    }

    /// Um pânico no play com o stream aberto ainda confirma: o port arma o watchdog no
    /// `Activated` (sem ele, um stream mudo nunca seria avisado) (I10-2).
    #[test]
    fn panic_while_playing_an_open_stream_still_confirms_it() {
        let mut t = thread(FakeBackend {
            panic_on_play: true,
            ..FakeBackend::default()
        });
        assert!(t.send(open_with(1, false)));
        assert!(t.send(CtlRequest::SetActive(true)));
        assert!(t.send(CtlRequest::SetActive(false)));
        assert!(t.send(CtlRequest::Enumerate));
        assert_eq!(
            replies(&t, 5),
            [
                "began open 1",
                "opened 1",
                "activated",
                "began enumerate",
                "devices 1"
            ],
            "o stream segue aberto e a thread segue atendendo"
        );
    }

    #[test]
    fn play_is_confirmed_and_pause_is_not() {
        let mut t = thread(FakeBackend::default());
        assert!(t.send(open(1)));
        assert!(t.send(CtlRequest::SetActive(false)));
        assert!(t.send(CtlRequest::SetActive(true)));
        assert_eq!(replies(&t, 3), ["began open 1", "opened 1", "activated"]);
    }

    #[test]
    fn began_carries_its_instant_and_wakes_the_ui() {
        let waker = Arc::new(CountingWaker::default());
        let (req_tx, req_rx) = mpsc::channel();
        let (rep_tx, rep_rx) = mpsc::channel();
        let mut control =
            ControlLoop::new(FakeBackend::default(), rep_tx, waker.clone(), WATCH_EVERY);
        let before = Instant::now();
        drop(req_tx);
        assert!(control.serve(CtlRequest::Enumerate));
        let CtlReply::Began { work, at } = rep_rx.try_recv().unwrap() else {
            panic!("esperava Began");
        };
        assert_eq!(work, Work::Enumerate);
        assert!(at >= before && at <= Instant::now());
        // Uma vez ao começar e outra ao responder.
        assert_eq!(waker.count(), 2);
        control.run(req_rx);
    }

    /// Stream de mentira que avisa quando é solto.
    struct Tracked(Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Tracked {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Backend que conta as aberturas e entrega streams rastreados.
    struct CountingBackend {
        opens: Arc<std::sync::atomic::AtomicUsize>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
    }

    impl StreamBackend for CountingBackend {
        type Stream = Tracked;

        fn open(
            &mut self,
            _device: Option<&str>,
            _margin: BufferMargin,
            _voice: Option<&VoiceSamples>,
            _waker: Arc<dyn Waker>,
        ) -> Result<(Tracked, StreamInfo, StreamEnds), LostReason> {
            self.opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (_, ends) = runner();
            Ok((
                Tracked(Arc::clone(&self.dropped)),
                StreamInfo::default(),
                ends,
            ))
        }

        fn set_playing(&mut self, _stream: &Tracked, _active: bool) {}

        fn enumerate(&mut self) -> Vec<OutputDevice> {
            Vec::new()
        }

        fn watched(&self, _stream: &Tracked) -> bool {
            false
        }

        fn watch(&mut self, _stream: &mut Tracked) {}
    }

    #[test]
    fn with_the_ui_gone_the_loop_skips_a_pending_open_and_frees_the_stream() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let opens = Arc::new(AtomicUsize::new(0));
        let dropped = Arc::new(AtomicBool::new(false));
        let (req_tx, req_rx) = mpsc::channel();
        let (rep_tx, rep_rx) = mpsc::channel();
        let control = ControlLoop::new(
            CountingBackend {
                opens: Arc::clone(&opens),
                dropped: Arc::clone(&dropped),
            },
            rep_tx,
            Arc::new(NoWake),
            WATCH_EVERY,
        );
        let worker = thread::spawn(move || control.run(req_rx));
        req_tx.send(open(1)).unwrap();
        let first: Vec<bool> = (0..2)
            .map(|_| {
                matches!(
                    rep_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                    CtlReply::Opened { .. }
                )
            })
            .collect();
        assert_eq!(first, [false, true], "Began e Opened do 1º pedido");
        assert!(!dropped.load(Ordering::SeqCst));
        // A UI some: o próximo Open não é executado e o loop sai soltando o stream.
        drop(rep_rx);
        req_tx.send(open(2)).unwrap();
        worker.join().unwrap();
        assert_eq!(opens.load(Ordering::SeqCst), 1);
        assert!(dropped.load(Ordering::SeqCst), "stream solto");
    }

    /// Toda chamada ao backend — abrir, enumerar e a conferência periódica — roda numa thread
    /// que entrou ela mesma no MTA, também a thread nova que o `ControllerSlot` cria depois de
    /// trocar a travada; e cada thread chegou a conferir o stream (V1, V13-1, I13-5).
    #[cfg(windows)]
    #[test]
    fn every_backend_call_runs_in_the_multithreaded_apartment() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        /// Recusa abrir fora do MTA, conta as chamadas feitas fora dele e as conferências.
        struct MtaOnly {
            outside: Arc<AtomicUsize>,
            watches: Arc<AtomicUsize>,
        }
        impl MtaOnly {
            fn check(&self) -> bool {
                let inside = MultiThreadedApartment::is_current();
                if !inside {
                    self.outside.fetch_add(1, Ordering::SeqCst);
                }
                inside
            }
        }
        impl StreamBackend for MtaOnly {
            type Stream = ();

            fn open(
                &mut self,
                _device: Option<&str>,
                _margin: BufferMargin,
                _voice: Option<&VoiceSamples>,
                _waker: Arc<dyn Waker>,
            ) -> Result<((), StreamInfo, StreamEnds), LostReason> {
                if !self.check() {
                    return Err(LostReason::Other("fora do MTA".to_owned()));
                }
                let (_, ends) = runner();
                Ok(((), StreamInfo::default(), ends))
            }

            fn set_playing(&mut self, _stream: &(), _active: bool) {
                self.check();
            }

            fn enumerate(&mut self) -> Vec<OutputDevice> {
                self.check();
                Vec::new()
            }

            fn watched(&self, _stream: &()) -> bool {
                self.check();
                true
            }

            fn watch(&mut self, _stream: &mut ()) {
                self.check();
                self.watches.fetch_add(1, Ordering::SeqCst);
            }
        }

        let outside = Arc::new(AtomicUsize::new(0));
        let watches = Arc::new(AtomicUsize::new(0));
        let (spawned_outside, spawned_watches) = (Arc::clone(&outside), Arc::clone(&watches));
        let t0 = Instant::now();
        let mut slot = ControllerSlot::new(
            Box::new(move || {
                let backend = MtaOnly {
                    outside: Arc::clone(&spawned_outside),
                    watches: Arc::clone(&spawned_watches),
                };
                Box::new(AudioControlThread::spawn(backend, Arc::new(NoWake)))
            }),
            Duration::ZERO,
            t0,
        );
        let recv = |slot: &mut ControllerSlot| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                match slot.try_recv() {
                    Ok(CtlReply::Opened { .. }) => return "opened",
                    Ok(CtlReply::OpenFailed { .. }) => return "failed",
                    Ok(_) => {}
                    Err(_) => {
                        assert!(Instant::now() < deadline, "sem resposta");
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            }
        };
        for seq in 1..=2 {
            let before = watches.load(Ordering::SeqCst);
            assert!(slot.send(open(seq), t0));
            assert_eq!(recv(&mut slot), "opened", "thread {seq}");
            assert!(slot.send(CtlRequest::Enumerate, t0));
            assert!(slot.send(CtlRequest::SetActive(true), t0));
            // A conferência do stream aberto (a cada `WATCH_EVERY`) também, nesta thread.
            let deadline = Instant::now() + WATCH_EVERY * 10;
            while watches.load(Ordering::SeqCst) == before {
                assert!(Instant::now() < deadline, "thread {seq} sem conferência");
                thread::sleep(Duration::from_millis(10));
            }
            // A thread “travou”: o slot cria outra, que também entra no MTA.
            slot.replace(t0);
        }
        assert_eq!(outside.load(Ordering::SeqCst), 0, "nada fora do MTA");
    }

    /// Com o stream aberto, a thread o confere a cada intervalo, entre os pedidos; sem
    /// stream, não; um pânico na conferência é contido e a thread segue (V13-1).
    #[test]
    fn an_open_stream_is_watched_between_requests() {
        use std::sync::atomic::Ordering;
        let watched = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (req_tx, req_rx) = mpsc::channel();
        let (rep_tx, rep_rx) = mpsc::channel();
        let backend = FakeBackend {
            panic_on_watch: true,
            watched: Arc::clone(&watched),
            ..FakeBackend::default()
        };
        let every = Duration::from_millis(5);
        let control = ControlLoop::new(backend, rep_tx, Arc::new(NoWake), every);
        let worker = thread::spawn(move || control.run(req_rx));
        thread::sleep(Duration::from_millis(60));
        assert_eq!(
            watched.load(Ordering::SeqCst),
            0,
            "sem stream, nada a conferir"
        );
        req_tx.send(open(1)).unwrap();
        let wait = |n: usize| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while watched.load(Ordering::SeqCst) < n {
                assert!(Instant::now() < deadline, "sem conferências");
                thread::sleep(Duration::from_millis(2));
            }
        };
        wait(3);
        // A thread segue atendendo depois dos pânicos contidos.
        req_tx.send(CtlRequest::Enumerate).unwrap();
        let devices = (0..4).any(|_| {
            matches!(
                rep_rx.recv_timeout(Duration::from_secs(5)),
                Ok(CtlReply::Devices(_))
            )
        });
        assert!(devices, "a enumeração foi atendida");
        req_tx.send(CtlRequest::Close).unwrap();
        thread::sleep(Duration::from_millis(30));
        let after_close = watched.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(60));
        assert!(
            watched.load(Ordering::SeqCst) <= after_close + 1,
            "fechado, não confere mais"
        );
        drop(req_tx);
        worker.join().unwrap();
    }

    /// Um stream sem nada a conferir (não segue o padrão, ou a troca já foi informada) não faz
    /// a thread acordar a cada intervalo: ela espera o próximo pedido (I13-4).
    #[test]
    fn a_stream_with_nothing_to_watch_does_not_wake_the_thread() {
        use std::sync::atomic::Ordering;
        let backend = FakeBackend {
            without_route: true,
            ..FakeBackend::default()
        };
        let (watched, asked) = (Arc::clone(&backend.watched), Arc::clone(&backend.asked));
        let (req_tx, req_rx) = mpsc::channel();
        let (rep_tx, rep_rx) = mpsc::channel();
        let control = ControlLoop::new(backend, rep_tx, Arc::new(NoWake), Duration::from_millis(5));
        let worker = thread::spawn(move || control.run(req_rx));
        req_tx.send(open(1)).unwrap();
        let opened = (0..2).any(|_| {
            matches!(
                rep_rx.recv_timeout(Duration::from_secs(5)),
                Ok(CtlReply::Opened { .. })
            )
        });
        assert!(opened);
        // A pergunta logo depois de atender a abertura (antes de esperar o próximo pedido).
        thread::sleep(Duration::from_millis(20));
        let after_open = asked.load(Ordering::SeqCst);
        thread::sleep(Duration::from_millis(80));
        assert_eq!(
            asked.load(Ordering::SeqCst),
            after_open,
            "sem pedido, a thread não acordou"
        );
        assert_eq!(watched.load(Ordering::SeqCst), 0, "nada conferido");
        drop(req_tx);
        worker.join().unwrap();
    }

    #[test]
    fn slot_does_not_respawn_more_than_once_per_interval() {
        struct Dead;
        impl StreamController for Dead {
            fn send(&mut self, _request: CtlRequest) -> bool {
                false
            }
            fn try_recv(&mut self) -> Result<CtlReply, TryRecvError> {
                Err(TryRecvError::Disconnected)
            }
        }
        let spawned = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = std::rc::Rc::clone(&spawned);
        let t0 = Instant::now();
        let mut slot = ControllerSlot::new(
            Box::new(move || {
                count.set(count.get() + 1);
                Box::new(Dead)
            }),
            Duration::from_secs(1),
            t0,
        );
        for _ in 0..10 {
            slot.replace(t0);
            assert!(!slot.send(CtlRequest::Enumerate, t0));
            assert!(matches!(slot.try_recv(), Err(TryRecvError::Empty)));
        }
        assert_eq!(spawned.get(), 1, "sem recriar a cada consulta");
        assert!(!slot.send(CtlRequest::Enumerate, t0 + Duration::from_secs(1)));
        assert_eq!(spawned.get(), 2, "uma tentativa depois do intervalo");
    }
}
