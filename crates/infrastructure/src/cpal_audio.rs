//! `CpalAudioPort`: implementação da porta de áudio sobre cpal/WASAPI.
//!
//! O port conversa com a thread de controle e aplica as guardas do lado da UI (§4.4). Partes:
//! `RequestTracker` (número da abertura corrente e os pedidos à espera da thread — abertura e
//! enumeração sem começar, trabalho em andamento, play sem confirmação — com os prazos deles:
//! qualquer chamada ao WASAPI na thread de controle, também a conferência periódica do padrão
//! entre os pedidos, pode travar sem prazo próprio), `StreamSlot` (filas do stream aberto e
//! sobras do que foi fechado), `ControllerSlot` (thread parada ou travada trocada por outra)
//! e `StreamWatchdog` (stream sem progresso). O tempo vem de um `MonotonicClock` injetado.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use application::ports::{
    AudioPort, LatencyInfo, LostReason, PortHealth, PortStatus, SendRejected, StreamInfo,
    TimedTick, VoiceSamples, Waker,
};
use domain::BufferMargin;
use engine::{ControlEvent, EngineCommand};

use crate::audio_control::{
    AudioControlThread, ControllerFactory, ControllerSlot, CtlReply, CtlRequest, Work,
    internal_failure,
};
use crate::cpal_backend::CpalBackend;
use crate::stream_callback::{Progress, StreamEnds, StreamShared};
use crate::stream_watch::{LatencyAverage, StreamDiagnostics, StreamWatchdog};

/// Um trabalho começado na thread (abrir, enumerar) sem resposta neste prazo: a thread é
/// dada como travada e trocada por uma nova.
const WORK_DEADLINE: Duration = Duration::from_secs(4);

/// Motivo da troca da thread de controle quando ela morreu (canal fechado).
const CONTROL_THREAD_STOPPED: &str = "a thread de áudio parou";
/// Um pedido que espera a thread além deste prazo — abertura ou enumeração que nem começou
/// (sem `Began`), play sem `Activated` — a dá como presa em outro pedido ou na conferência do
/// padrão. Folgado: cobre o que pode estar na frente na fila (cada trabalho começado tem os
/// seus 4 s).
const QUEUE_DEADLINE: Duration = Duration::from_secs(10);

/// Relógio monotônico (injetado: os testes de prazo avançam o tempo sem esperar).
trait MonotonicClock {
    fn now(&self) -> Instant;
}

/// O relógio monotônico do sistema (`Instant::now`).
struct InstantClock;

impl MonotonicClock for InstantClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Formato do stream aberto (zerado sem stream).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct StreamFormat {
    sample_rate: u32,
    channels: u16,
    period: Option<u32>,
}

impl StreamFormat {
    fn of(info: &StreamInfo) -> Self {
        Self {
            sample_rate: info.sample_rate,
            channels: info.channels,
            period: info.period_frames,
        }
    }
}

/// Pedidos à thread de controle e seus prazos: o número da abertura corrente (respostas de
/// aberturas antigas são descartadas), a abertura pedida e ainda sem resposta, as enumerações
/// pedidas que a thread ainda não começou, o play à espera da confirmação e o trabalho que a
/// thread começou e ainda não respondeu.
#[derive(Clone, Debug, Default)]
struct RequestTracker {
    seq: u64,
    /// Abertura pedida e ainda sem resposta: (pedido, quando foi pedida).
    opening: Option<(u64, Instant)>,
    /// Enumerações pedidas e ainda sem `Began`, em ordem: quando cada uma foi pedida.
    enumerations: VecDeque<Instant>,
    /// Play pedido com o stream aberto e ainda sem `Activated`: desde quando. Sem a
    /// confirmação, o watchdog fica desarmado e o app tocaria mudo sem aviso.
    activating: Option<Instant>,
    /// Trabalho que a thread começou e ainda não respondeu: (qual, desde).
    working: Option<(Work, Instant)>,
}

impl RequestTracker {
    /// Nova abertura; devolve o número dela.
    fn begin_open(&mut self, now: Instant) -> u64 {
        self.seq += 1;
        self.opening = Some((self.seq, now));
        self.seq
    }

    /// Um fechamento torna velhos qualquer abertura em andamento e o play à espera da
    /// confirmação.
    fn supersede(&mut self) {
        self.seq += 1;
        self.opening = None;
        self.activating = None;
    }

    fn is_current(&self, seq: u64) -> bool {
        seq == self.seq
    }

    /// Uma enumeração foi pedida (o prazo dela conta daqui até o `Began`).
    fn ask_devices(&mut self, now: Instant) {
        self.enumerations.push_back(now);
    }

    /// O play foi pedido a um stream aberto: a thread vai responder `Activated`.
    fn expect_activation(&mut self, now: Instant) {
        self.activating.get_or_insert(now);
    }

    /// O play não espera mais a confirmação: confirmado ou pausado, ou o stream foi perdido
    /// ou não abriu.
    fn activation_settled(&mut self) {
        self.activating = None;
    }

    /// A thread começou um trabalho (o prazo conta daqui).
    fn began(&mut self, work: Work, at: Instant) {
        if work == Work::Enumerate {
            self.enumerations.pop_front();
        }
        self.working = Some((work, at));
    }

    /// O trabalho terminou (mesmo de um pedido antigo: a thread está livre).
    fn finished(&mut self, work: Work) {
        if self.working.is_some_and(|(w, _)| w == work) {
            self.working = None;
        }
    }

    /// A abertura corrente respondeu.
    fn open_answered(&mut self) {
        self.opening = None;
    }

    /// A thread foi abandonada (o que esperava por ela não vem mais); `true` se havia
    /// abertura pendente.
    fn abandon(&mut self) -> bool {
        self.working = None;
        self.enumerations.clear();
        self.activating = None;
        self.opening.take().is_some()
    }

    /// A abertura pendente já está em execução na thread.
    fn open_running(&self) -> bool {
        self.opening
            .is_some_and(|(seq, _)| self.working.map(|(w, _)| w) == Some(Work::Open { seq }))
    }

    fn work_deadline(&self) -> Option<Instant> {
        self.working.map(|(_, since)| since + WORK_DEADLINE)
    }

    /// Prazo da abertura que ainda não começou (começada, vale o do trabalho).
    fn open_queue_deadline(&self) -> Option<Instant> {
        if self.open_running() {
            return None;
        }
        self.opening.map(|(_, since)| since + QUEUE_DEADLINE)
    }

    /// Prazo da enumeração mais antiga que ainda não começou.
    fn enumeration_deadline(&self) -> Option<Instant> {
        self.enumerations
            .front()
            .map(|&since| since + QUEUE_DEADLINE)
    }

    /// Prazo da confirmação do play.
    fn activation_deadline(&self) -> Option<Instant> {
        self.activating.map(|since| since + QUEUE_DEADLINE)
    }

    /// Motivo para dar a thread como travada, se algum prazo venceu.
    fn overdue(&self, now: Instant) -> Option<&'static str> {
        let due = |deadline: Option<Instant>| deadline.is_some_and(|at| now >= at);
        if due(self.work_deadline()) {
            Some("a thread de áudio não respondeu")
        } else if due(self.open_queue_deadline()) {
            Some("a abertura do áudio não começou")
        } else if due(self.enumeration_deadline()) {
            Some("a enumeração dos dispositivos de áudio não começou")
        } else if due(self.activation_deadline()) {
            Some("o play do áudio não foi confirmado")
        } else {
            None
        }
    }

    /// O mais cedo dos prazos em andamento.
    fn next_deadline(&self) -> Option<Instant> {
        [
            self.open_queue_deadline(),
            self.enumeration_deadline(),
            self.activation_deadline(),
        ]
        .into_iter()
        .fold(self.work_deadline(), earliest)
    }
}

/// O mais cedo de dois prazos opcionais.
fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Filas do stream aberto e as sobras do stream fechado (snapshot e `Finished` não se
/// perdem ao fechar).
#[derive(Default)]
struct StreamSlot {
    ends: Option<StreamEnds>,
    leftover_ticks: Vec<TimedTick>,
    leftover_controls: Vec<ControlEvent>,
}

impl StreamSlot {
    /// Instala as filas do stream novo (as do anterior, se ainda houver, viram sobras).
    fn install(&mut self, ends: StreamEnds) {
        self.retire();
        self.ends = Some(ends);
    }

    /// Esvazia as filas do stream que está sendo fechado.
    fn retire(&mut self) {
        if let Some(mut old) = self.ends.take() {
            while let Ok(t) = old.ticks.pop() {
                self.leftover_ticks.push(t);
            }
            while let Ok(c) = old.controls.pop() {
                self.leftover_controls.push(c);
            }
        }
    }

    /// Sobras primeiro, depois o que o stream aberto produziu.
    fn drain(&mut self, ticks: &mut Vec<TimedTick>, controls: &mut Vec<ControlEvent>) {
        ticks.append(&mut self.leftover_ticks);
        controls.append(&mut self.leftover_controls);
        if let Some(ends) = &mut self.ends {
            while let Ok(t) = ends.ticks.pop() {
                ticks.push(t);
            }
            while let Ok(c) = ends.controls.pop() {
                controls.push(c);
            }
        }
    }

    fn send(&mut self, command: EngineCommand) -> Result<(), SendRejected> {
        match &mut self.ends {
            Some(ends) => ends
                .commands
                .push(command)
                .map_err(|_| SendRejected::QueueFull),
            None => Err(SendRejected::NoStream),
        }
    }

    /// O motor do stream que fica com uma thread abandonada para (sem dois metrônomos).
    fn silence(&mut self) {
        if let Some(ends) = &mut self.ends
            && ends.commands.push(EngineCommand::Stop).is_err()
        {
            log::warn!("não foi possível silenciar o stream abandonado (fila cheia)");
        }
    }

    fn shared(&self) -> Option<Arc<StreamShared>> {
        self.ends.as_ref().map(|e| Arc::clone(&e.shared))
    }

    /// Contadores do stream aberto (`None` sem stream).
    fn open_progress(&self) -> Option<Progress> {
        self.ends.as_ref().map(|e| e.shared.progress())
    }

    fn progress(&self) -> Progress {
        self.open_progress().unwrap_or_default()
    }
}

pub struct CpalAudioPort {
    controller: ControllerSlot,
    clock: Box<dyn MonotonicClock>,
    requests: RequestTracker,
    stream: StreamSlot,
    format: Option<StreamFormat>,
    status: VecDeque<PortStatus>,
    health: PortHealth,
    active: bool,
    watchdog: StreamWatchdog,
    latency: LatencyAverage,
    diagnostics: StreamDiagnostics,
    voice: Option<Arc<VoiceSamples>>,
}

impl CpalAudioPort {
    pub fn new(waker: Arc<dyn Waker>) -> Self {
        Self::with_parts(
            Box::new(move || Box::new(AudioControlThread::spawn(CpalBackend, Arc::clone(&waker)))),
            ControllerSlot::RESPAWN_INTERVAL,
            Box::new(InstantClock),
        )
    }

    /// Porta com o fabricante de controladores e o relógio injetados (dublês nos testes).
    fn with_parts(
        factory: ControllerFactory,
        respawn_every: Duration,
        clock: Box<dyn MonotonicClock>,
    ) -> Self {
        let now = clock.now();
        Self {
            controller: ControllerSlot::new(factory, respawn_every, now),
            clock,
            requests: RequestTracker::default(),
            stream: StreamSlot::default(),
            format: None,
            status: VecDeque::new(),
            health: PortHealth::Closed,
            active: false,
            watchdog: StreamWatchdog::new(now),
            latency: LatencyAverage::default(),
            diagnostics: StreamDiagnostics::default(),
            voice: None,
        }
    }

    fn send(&mut self, request: CtlRequest) {
        let now = self.clock.now();
        if !self.controller.send(request, now) {
            self.controller_stopped(CONTROL_THREAD_STOPPED, now);
        }
    }

    /// A thread de controle morreu ou travou: troca por uma nova e reporta a falha.
    fn controller_stopped(&mut self, why: &str, now: Instant) {
        log::error!("{why}; recriando a thread de controle de áudio");
        // A thread abandonada pode seguir com o stream: o motor dele para (fica mudo).
        self.stream.silence();
        self.retire_stream();
        self.format = None;
        self.controller.replace(now);
        if self.requests.abandon() {
            // Só uma abertura pendente vira falha de abertura.
            self.health = PortHealth::Closed;
            self.status
                .push_back(PortStatus::OpenFailed(LostReason::HostUnavailable));
        } else if self.health == PortHealth::Ok {
            self.health = PortHealth::Lost(LostReason::Other(why.to_owned()));
        }
        // O watchdog fica como está: sem stream ele não é consultado, e a próxima abertura
        // (que leva o estado ativo à thread nova) o arma de novo.
    }

    /// O stream corrente vai ser fechado: o total de estalos dele vai para o log (uma vez).
    fn stream_closing(&mut self) {
        if let Some(shared) = self.stream.shared() {
            self.diagnostics.closed(&shared);
        }
    }

    /// Esvazia as filas do stream que está sendo fechado.
    fn retire_stream(&mut self) {
        self.stream_closing();
        self.stream.retire();
    }

    fn pump_replies(&mut self) {
        loop {
            match self.controller.try_recv() {
                Ok(reply) => self.on_reply(reply),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.controller_stopped(CONTROL_THREAD_STOPPED, self.clock.now());
                    break;
                }
            }
        }
        let now = self.clock.now();
        if let Some(why) = self.requests.overdue(now) {
            self.controller_stopped(why, now);
        }
    }

    fn on_reply(&mut self, reply: CtlReply) {
        match reply {
            CtlReply::Began { work, at } => self.requests.began(work, at),
            CtlReply::Activated => {
                self.requests.activation_settled();
                // Conta o 1º callback a partir da confirmação (a thread pode ter atendido
                // uma enumeração antes do play); uma pausa pedida depois vale mais.
                if self.active {
                    let now = self.clock.now();
                    self.watchdog.set_active(true, self.stream.progress(), now);
                }
            }
            CtlReply::Closed => self.retire_stream(),
            CtlReply::Opened {
                seq,
                info,
                ends,
                playing,
            } => {
                self.requests.finished(Work::Open { seq });
                if !self.requests.is_current(seq) {
                    // Abertura antiga: o pedido seguinte (abrir ou fechar) fecha esta.
                    drop(ends);
                    return;
                }
                // Fechar → drenar → instalar (a drenagem pode não ter vindo com `Closed`).
                self.requests.open_answered();
                self.retire_stream();
                self.stream.install(ends);
                self.format = Some(StreamFormat::of(&info));
                self.health = PortHealth::Ok;
                // Só arma se a thread abriu tocando e o port ainda quer tocar; um play pedido
                // depois do `Open` arma no `Activated` (o `SetActive` pode esperar na fila),
                // e a confirmação dele passa a ter prazo.
                let now = self.clock.now();
                self.watchdog.opened(playing && self.active, now);
                if self.active && !playing {
                    self.requests.expect_activation(now);
                }
                self.diagnostics.reset();
                self.diagnostics.opened(&info);
                self.status.push_back(PortStatus::Opened(info));
            }
            CtlReply::OpenFailed { seq, reason } => {
                self.requests.finished(Work::Open { seq });
                if !self.requests.is_current(seq) {
                    return;
                }
                self.requests.open_answered();
                self.requests.activation_settled();
                self.retire_stream();
                self.format = None;
                self.health = PortHealth::Closed;
                self.diagnostics.open_failed(&reason);
                self.status.push_back(PortStatus::OpenFailed(reason));
            }
            CtlReply::Devices(list) => {
                self.requests.finished(Work::Enumerate);
                self.status.push_back(PortStatus::Devices(list));
            }
        }
    }

    /// Perda informada pelo callback, pânico do motor ou stream travado.
    fn check_stream(&mut self) {
        let Some(shared) = self.stream.shared() else {
            return;
        };
        self.diagnostics.log(&shared);
        // O pânico e o travamento já vão para o log pelo `diagnostics` (com o local).
        let reason = if shared.panicked() {
            Some(internal_failure())
        } else if let Some(reason) = shared.lost().reason(|| shared.detail()) {
            self.diagnostics.lost(&reason);
            Some(reason)
        } else if self.watchdog.stalled(shared.progress(), self.clock.now()) {
            self.diagnostics.stalled();
            Some(LostReason::Stalled)
        } else {
            None
        };
        if let Some(reason) = reason {
            self.health = PortHealth::Lost(reason);
            self.format = None;
            self.requests.activation_settled();
        }
    }
}

impl AudioPort for CpalAudioPort {
    fn request_open(&mut self, device: Option<String>, margin: BufferMargin) {
        self.pump_replies();
        let seq = self.requests.begin_open(self.clock.now());
        self.health = PortHealth::Opening;
        self.format = None;
        let request = CtlRequest::Open {
            seq,
            device,
            margin,
            voice: self.voice.clone(),
            active: self.active,
        };
        self.send(request);
    }

    fn request_devices(&mut self) {
        self.requests.ask_devices(self.clock.now());
        self.send(CtlRequest::Enumerate);
    }

    fn request_close(&mut self) {
        self.pump_replies();
        // Uma abertura em andamento fica velha: o Close vem depois dela e a fecha.
        self.requests.supersede();
        self.stream_closing();
        self.health = PortHealth::Closed;
        self.format = None;
        self.active = false;
        self.send(CtlRequest::Close);
    }

    fn poll_status(&mut self) -> Option<PortStatus> {
        self.pump_replies();
        self.status.pop_front()
    }

    fn try_send(&mut self, command: EngineCommand) -> Result<(), SendRejected> {
        self.pump_replies();
        if self.health != PortHealth::Ok {
            return Err(SendRejected::NoStream);
        }
        self.stream.send(command)
    }

    fn drain(&mut self, ticks: &mut Vec<TimedTick>, controls: &mut Vec<ControlEvent>) {
        self.pump_replies();
        if let Some(shared) = self.stream.shared() {
            self.latency.sample(shared.latency_us());
        }
        self.stream.drain(ticks, controls);
    }

    fn set_active(&mut self, active: bool) {
        if active != self.active {
            self.active = active;
            // Ativar só arma o watchdog na confirmação (`Activated`), que tem prazo com o
            // stream aberto (sem ele a thread não responde); pausar desarma já.
            let now = self.clock.now();
            self.watchdog.set_active(false, self.stream.progress(), now);
            if !active {
                self.requests.activation_settled();
            } else if self.health == PortHealth::Ok {
                self.requests.expect_activation(now);
            }
            self.send(CtlRequest::SetActive(active));
        }
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn health(&mut self) -> PortHealth {
        self.pump_replies();
        if self.health == PortHealth::Ok {
            self.check_stream();
        }
        self.health.clone()
    }

    fn latency(&self) -> LatencyInfo {
        let format = self.format.unwrap_or_default();
        LatencyInfo {
            latency_ms: self.latency.ms(),
            period_frames: format.period,
            sample_rate: format.sample_rate,
            channels: format.channels,
        }
    }

    fn install_voice(&mut self, voice: Arc<VoiceSamples>) {
        self.voice = Some(voice);
    }

    /// Os prazos dos pedidos à thread e, com o stream aberto e saudável, o do watchdog: só a
    /// consulta da saúde o confere, e a UI ociosa (pré-escuta parada) não rodaria sozinha.
    fn next_deadline(&self) -> Option<Instant> {
        let watch = if self.health == PortHealth::Ok {
            self.stream
                .open_progress()
                .and_then(|progress| self.watchdog.next_check(progress))
        } else {
            None
        };
        earliest(self.requests.next_deadline(), watch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_control::StreamController;
    use crate::stream_callback::{LostCode, tests::runner};
    use crate::test_support::CapturedLog;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// Controlador dublê: guarda os pedidos e entrega as respostas roteirizadas.
    #[derive(Default)]
    struct Script {
        requests: Vec<String>,
        replies: VecDeque<CtlReply>,
        dead: bool,
        spawned: u32,
    }

    struct FakeController(Rc<RefCell<Script>>);

    impl StreamController for FakeController {
        fn send(&mut self, request: CtlRequest) -> bool {
            let mut s = self.0.borrow_mut();
            if s.dead {
                return false;
            }
            let name = match request {
                CtlRequest::Open { seq, .. } => format!("open {seq}"),
                CtlRequest::SetActive(a) => format!("active {a}"),
                CtlRequest::Enumerate => "enumerate".into(),
                CtlRequest::Close => "close".into(),
            };
            s.requests.push(name);
            true
        }

        fn try_recv(&mut self) -> Result<CtlReply, TryRecvError> {
            let mut s = self.0.borrow_mut();
            if s.dead {
                return Err(TryRecvError::Disconnected);
            }
            s.replies.pop_front().ok_or(TryRecvError::Empty)
        }
    }

    /// Relógio que só anda quando o teste manda.
    #[derive(Clone)]
    struct FakeClock(Rc<Cell<Instant>>);

    impl FakeClock {
        fn advance(&self, by: Duration) {
            self.0.set(self.0.get() + by);
        }

        fn get(&self) -> Instant {
            self.0.get()
        }
    }

    impl MonotonicClock for FakeClock {
        fn now(&self) -> Instant {
            self.0.get()
        }
    }

    struct Rig {
        port: CpalAudioPort,
        script: Rc<RefCell<Script>>,
        clock: FakeClock,
    }

    impl Rig {
        fn reply(&self, reply: CtlReply) {
            self.script.borrow_mut().replies.push_back(reply);
        }

        fn began(&self, work: Work) {
            self.reply(CtlReply::Began {
                work,
                at: self.clock.get(),
            });
        }

        fn spawned(&self) -> u32 {
            self.script.borrow().spawned
        }

        /// Abre o stream (próximo pedido) e devolve o lado do callback.
        fn opened(&mut self) -> crate::stream_callback::CallbackRunner {
            self.port.request_open(None, BufferMargin::Auto);
            let seq = self.port.requests.seq;
            let (runner, ends) = runner();
            self.began(Work::Open { seq });
            let playing = self.port.active;
            self.reply(CtlReply::Opened {
                seq,
                info: info(),
                ends,
                playing,
            });
            while self.port.poll_status().is_some() {}
            runner
        }
    }

    fn rig_with(respawn: Duration, revive: bool) -> Rig {
        let script = Rc::new(RefCell::new(Script::default()));
        let shared = Rc::clone(&script);
        let clock = FakeClock(Rc::new(Cell::new(Instant::now())));
        let port = CpalAudioPort::with_parts(
            Box::new(move || {
                let mut s = shared.borrow_mut();
                s.spawned += 1;
                if revive {
                    s.dead = false;
                }
                Box::new(FakeController(Rc::clone(&shared)))
            }),
            respawn,
            Box::new(clock.clone()),
        );
        Rig {
            port,
            script,
            clock,
        }
    }

    fn rig() -> Rig {
        rig_with(Duration::ZERO, true)
    }

    fn info() -> StreamInfo {
        StreamInfo {
            device_name: "Fone".into(),
            sample_rate: 48_000,
            channels: 2,
            period_frames: Some(480),
            voice_installed: false,
        }
    }

    fn start() -> EngineCommand {
        EngineCommand::Start {
            generation: 1,
            config: engine::EngineConfig::default(),
            seed: 1,
            resume: None,
        }
    }

    fn render(runner: &mut crate::stream_callback::CallbackRunner) {
        let mut data = vec![0.0f32; 2 * 256];
        runner.render(&mut data, Duration::ZERO, Instant::now());
    }

    #[test]
    fn stale_open_replies_are_ignored() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        r.port.request_open(None, BufferMargin::Auto);
        let (_, ends1) = runner();
        let (_, ends2) = runner();
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends: ends1,
            playing: false,
        });
        r.reply(CtlReply::Closed);
        r.reply(CtlReply::Opened {
            seq: 2,
            info: info(),
            ends: ends2,
            playing: false,
        });
        let mut opened = 0;
        while let Some(s) = r.port.poll_status() {
            opened += usize::from(matches!(s, PortStatus::Opened(_)));
        }
        assert_eq!(opened, 1);
        assert_eq!(r.port.health(), PortHealth::Ok);
        assert_eq!(r.port.latency().period_frames, Some(480));
    }

    #[test]
    fn an_open_answered_after_close_is_dropped_and_health_stays_closed() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        r.port.request_close();
        let (_, ends) = runner();
        let shared = Arc::clone(&ends.shared);
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends,
            playing: false,
        });
        assert!(r.port.poll_status().is_none(), "sem Opened antigo");
        assert_eq!(r.port.health(), PortHealth::Closed);
        assert_eq!(
            Arc::strong_count(&shared),
            1,
            "as filas do stream antigo foram soltas"
        );
        assert_eq!(
            r.port.try_send(EngineCommand::Notify),
            Err(SendRejected::NoStream)
        );
        assert_eq!(r.port.next_deadline(), None, "sem prazo de abertura");
    }

    #[test]
    fn dead_controller_is_replaced_and_reported() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        r.script.borrow_mut().dead = true;
        assert!(matches!(
            r.port.poll_status(),
            Some(PortStatus::OpenFailed(LostReason::HostUnavailable))
        ));
        assert_eq!(r.spawned(), 2);
    }

    #[test]
    fn a_controller_that_will_not_start_is_not_recreated_on_every_poll() {
        let mut r = rig_with(Duration::from_secs(3600), false);
        r.script.borrow_mut().dead = true;
        r.port.request_open(None, BufferMargin::Auto);
        let mut failures = 0;
        for _ in 0..20 {
            while let Some(s) = r.port.poll_status() {
                failures += usize::from(matches!(s, PortStatus::OpenFailed(_)));
            }
            r.port.health();
        }
        assert_eq!(failures, 1, "uma falha, sem laço");
        assert_eq!(r.spawned(), 1, "sem recriar a cada consulta");
    }

    #[test]
    fn stopped_controller_without_a_pending_open_reports_a_loss_not_an_open_failure() {
        let mut r = rig();
        let _runner = r.opened();
        r.script.borrow_mut().dead = true;
        assert!(r.port.poll_status().is_none(), "sem OpenFailed fantasma");
        assert!(matches!(
            r.port.health(),
            PortHealth::Lost(LostReason::Other(_))
        ));
        assert_eq!(r.port.latency().sample_rate, 0);
    }

    #[test]
    fn closing_drains_old_queues_before_installing() {
        let mut r = rig();
        let mut runner1 = r.opened();
        r.port.set_active(true);
        r.port.try_send(start()).unwrap();
        render(&mut runner1);
        r.port.request_open(None, BufferMargin::Auto);
        assert_eq!(
            r.port.latency().sample_rate,
            0,
            "formato zerado durante a abertura"
        );
        let (_, ends2) = runner();
        r.reply(CtlReply::Closed);
        r.reply(CtlReply::Opened {
            seq: 2,
            info: info(),
            ends: ends2,
            playing: true,
        });
        r.port.poll_status();
        let (mut ticks, mut controls) = (Vec::new(), Vec::new());
        r.port.drain(&mut ticks, &mut controls);
        assert!(!ticks.is_empty(), "ticks do stream antigo entregues");
        assert!(controls.contains(&ControlEvent::Started { generation: 1 }));
        assert_eq!(r.port.latency().sample_rate, 48_000);
    }

    #[test]
    fn close_frees_the_device_and_drains_the_queues() {
        let mut r = rig();
        let mut runner = r.opened();
        r.port.set_active(true);
        r.port.try_send(start()).unwrap();
        render(&mut runner);
        r.port.request_close();
        assert_eq!(r.script.borrow().requests.last().unwrap(), "close");
        assert_eq!(r.port.health(), PortHealth::Closed);
        assert!(!r.port.is_active());
        assert_eq!(r.port.latency().sample_rate, 0);
        assert_eq!(
            r.port.try_send(EngineCommand::Notify),
            Err(SendRejected::NoStream)
        );
        r.reply(CtlReply::Closed);
        let (mut ticks, mut controls) = (Vec::new(), Vec::new());
        r.port.drain(&mut ticks, &mut controls);
        assert!(controls.contains(&ControlEvent::Started { generation: 1 }));
    }

    #[test]
    fn health_reports_lost_codes_and_clears_the_format() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        let (_, ends) = runner();
        let shared = Arc::clone(&ends.shared);
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends,
            playing: false,
        });
        r.port.poll_status();
        r.port.set_active(true);
        assert_eq!(r.port.health(), PortHealth::Ok);
        shared.set_lost(LostCode::Invalidated);
        assert_eq!(r.port.health(), PortHealth::Lost(LostReason::Invalidated));
        assert_eq!(r.port.latency().sample_rate, 0, "formato zerado na perda");
    }

    /// O motivo de uma falha de abertura e de uma perda vai para o log, e a abertura também
    /// (o aviso some; o `RPC_E_CHANGED_MODE` da V13-1 não deixou rastro no `metronomo.log`).
    #[test]
    fn opens_open_failures_and_losses_are_logged_with_their_reason() {
        CapturedLog::install();
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        let failure = "falha simulada V13-1 (os error -2147417850)";
        r.reply(CtlReply::OpenFailed {
            seq: 1,
            reason: LostReason::Other(failure.into()),
        });
        assert!(matches!(
            r.port.poll_status(),
            Some(PortStatus::OpenFailed(_))
        ));
        assert!(CapturedLog::contains(failure), "motivo da falha no log");
        r.port.request_open(None, BufferMargin::Auto);
        let (_, ends) = runner();
        let shared = Arc::clone(&ends.shared);
        r.reply(CtlReply::Opened {
            seq: 2,
            info: StreamInfo {
                device_name: "Fone V13-1".into(),
                ..info()
            },
            ends,
            playing: false,
        });
        r.port.poll_status();
        assert!(CapturedLog::contains("“Fone V13-1”"), "abertura no log");
        shared.set_lost(LostCode::DeviceGone);
        assert_eq!(r.port.health(), PortHealth::Lost(LostReason::DeviceGone));
        assert!(
            CapturedLog::contains(&LostReason::DeviceGone.message()),
            "motivo da perda no log"
        );
    }

    #[test]
    fn a_began_open_without_an_answer_sets_a_deadline_and_then_fails() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        let asked = r.clock.get();
        assert_eq!(
            r.port.next_deadline(),
            Some(asked + QUEUE_DEADLINE),
            "abertura ainda não começou"
        );
        r.clock.advance(Duration::from_secs(1));
        r.began(Work::Open { seq: 1 });
        assert!(r.port.poll_status().is_none());
        let began = r.clock.get();
        assert_eq!(
            r.port.next_deadline(),
            Some(began + WORK_DEADLINE),
            "o prazo acorda a UI sem resposta da thread"
        );
        // A UI acorda no prazo e o `update` do serviço consulta a porta.
        r.clock.advance(WORK_DEADLINE);
        assert!(matches!(
            r.port.poll_status(),
            Some(PortStatus::OpenFailed(LostReason::HostUnavailable))
        ));
        assert_eq!(r.spawned(), 2, "thread de controle trocada");
        assert_eq!(r.port.next_deadline(), None);
        assert_eq!(r.port.latency().sample_rate, 0);
    }

    #[test]
    fn the_open_deadline_counts_from_when_the_thread_began_it() {
        let mut r = rig();
        r.port.request_devices();
        r.port.request_open(None, BufferMargin::Auto);
        r.began(Work::Enumerate);
        assert!(r.port.poll_status().is_none());
        // A enumeração na frente levou 3 s; 5 s depois do pedido a abertura ainda não estourou.
        r.clock.advance(Duration::from_secs(3));
        r.reply(CtlReply::Devices(Vec::new()));
        r.began(Work::Open { seq: 1 });
        assert!(matches!(r.port.poll_status(), Some(PortStatus::Devices(_))));
        r.clock.advance(Duration::from_secs(2));
        assert!(r.port.poll_status().is_none());
        assert_eq!(r.spawned(), 1);
        // Agora a abertura ficou sem resposta além do prazo do trabalho.
        r.clock.advance(Duration::from_secs(2));
        assert!(matches!(
            r.port.poll_status(),
            Some(PortStatus::OpenFailed(LostReason::HostUnavailable))
        ));
        assert_eq!(r.spawned(), 2, "thread de controle trocada");
    }

    #[test]
    fn an_open_that_never_begins_has_its_own_deadline() {
        let mut r = rig();
        r.port.request_devices();
        r.began(Work::Enumerate);
        r.port.request_open(None, BufferMargin::Auto);
        r.reply(CtlReply::Devices(Vec::new()));
        assert!(matches!(r.port.poll_status(), Some(PortStatus::Devices(_))));
        // Sem `Began` da abertura: a thread está presa em outro pedido.
        r.clock.advance(QUEUE_DEADLINE - Duration::from_millis(1));
        assert!(r.port.poll_status().is_none());
        r.clock.advance(Duration::from_millis(1));
        assert!(matches!(
            r.port.poll_status(),
            Some(PortStatus::OpenFailed(LostReason::HostUnavailable))
        ));
    }

    #[test]
    fn stuck_enumeration_replaces_the_thread_and_silences_the_old_stream() {
        let mut r = rig();
        let mut runner = r.opened();
        r.port.set_active(true);
        r.port.try_send(start()).unwrap();
        render(&mut runner);
        assert!(runner.is_playing());
        r.port.request_devices();
        r.began(Work::Enumerate);
        r.port.poll_status();
        r.clock.advance(WORK_DEADLINE);
        assert!(matches!(
            r.port.health(),
            PortHealth::Lost(LostReason::Other(_))
        ));
        assert_eq!(r.spawned(), 2);
        // O stream que ficou com a thread abandonada recebe Stop (sem dois metrônomos).
        render(&mut runner);
        assert!(!runner.is_playing());
    }

    #[test]
    fn the_first_callback_watchdog_counts_from_the_activation_reply() {
        let mut r = rig();
        let _runner = r.opened();
        // Uma enumeração na frente do play: a ativação demora.
        r.port.request_devices();
        r.began(Work::Enumerate);
        r.port.set_active(true);
        assert_eq!(r.port.health(), PortHealth::Ok);
        r.clock
            .advance(StreamWatchdog::FIRST_CALLBACK + Duration::from_millis(500));
        r.reply(CtlReply::Devices(Vec::new()));
        assert_eq!(
            r.port.health(),
            PortHealth::Ok,
            "sem Stalled falso antes da confirmação"
        );
        r.reply(CtlReply::Activated);
        assert_eq!(r.port.health(), PortHealth::Ok);
        r.clock
            .advance(StreamWatchdog::FIRST_CALLBACK + Duration::from_millis(1));
        assert_eq!(
            r.port.health(),
            PortHealth::Lost(LostReason::Stalled),
            "sem callback 3 s depois da confirmação"
        );
    }

    /// O prazo do watchdog acorda a UI ociosa (I9-1): sem ele, nada consulta a saúde e o
    /// stream ativo sem callback não vira aviso.
    #[test]
    fn the_watchdog_deadline_wakes_the_ui_while_the_stream_is_active() {
        let mut r = rig();
        let _runner = r.opened();
        assert_eq!(r.port.next_deadline(), None, "pausado: sem prazo");
        r.port.set_active(true);
        r.clock.advance(Duration::from_millis(200));
        r.reply(CtlReply::Activated);
        assert_eq!(r.port.health(), PortHealth::Ok);
        let armed = r.clock.get();
        assert_eq!(
            r.port.next_deadline(),
            Some(armed + StreamWatchdog::FIRST_CALLBACK),
            "o 1º callback conta da confirmação"
        );
        r.clock.advance(StreamWatchdog::FIRST_CALLBACK);
        assert_eq!(r.port.health(), PortHealth::Lost(LostReason::Stalled));
        assert_eq!(r.port.next_deadline(), None, "perdido: sem prazo");
    }

    #[test]
    fn the_watchdog_deadline_goes_away_when_paused() {
        let mut r = rig();
        let _runner = r.opened();
        r.port.set_active(true);
        r.reply(CtlReply::Activated);
        assert_eq!(r.port.health(), PortHealth::Ok);
        assert!(r.port.next_deadline().is_some());
        r.port.set_active(false);
        assert_eq!(r.port.next_deadline(), None, "pausado: sem prazo");
    }

    #[test]
    fn an_activation_reply_after_a_pause_does_not_arm_the_watchdog() {
        let mut r = rig();
        let _runner = r.opened();
        r.port.set_active(true);
        r.port.set_active(false);
        r.reply(CtlReply::Activated);
        r.clock.advance(Duration::from_secs(10));
        assert_eq!(r.port.health(), PortHealth::Ok);
    }

    #[test]
    fn an_open_that_played_does_not_arm_the_watchdog_if_the_port_paused_since() {
        let mut r = rig();
        r.port.set_active(true);
        r.port.request_open(None, BufferMargin::Auto);
        // A thread abriu tocando (o `active` do pedido), mas o port já pediu a pausa.
        r.port.set_active(false);
        let (_runner, ends) = runner();
        r.began(Work::Open { seq: 1 });
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends,
            playing: true,
        });
        while r.port.poll_status().is_some() {}
        r.clock
            .advance(StreamWatchdog::FIRST_CALLBACK + Duration::from_secs(1));
        assert_eq!(
            r.port.health(),
            PortHealth::Ok,
            "pausado: sem callback não é travamento"
        );
    }

    #[test]
    fn a_play_asked_after_the_open_arms_the_watchdog_only_on_activation() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        r.port.set_active(true);
        // A thread abriu pausado (o `active` do pedido); o `SetActive(true)` está na fila.
        let (_runner, ends) = runner();
        r.began(Work::Open { seq: 1 });
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends,
            playing: false,
        });
        while r.port.poll_status().is_some() {}
        r.clock
            .advance(StreamWatchdog::FIRST_CALLBACK + Duration::from_millis(500));
        assert_eq!(
            r.port.health(),
            PortHealth::Ok,
            "sem Stalled falso com o play ainda na fila"
        );
        r.reply(CtlReply::Activated);
        assert_eq!(r.port.health(), PortHealth::Ok);
        r.clock
            .advance(StreamWatchdog::FIRST_CALLBACK + Duration::from_millis(1));
        assert_eq!(
            r.port.health(),
            PortHealth::Lost(LostReason::Stalled),
            "sem callback 3 s depois da confirmação"
        );
    }

    /// O play de um stream aberto sem `Activated` (a thread presa atrás da conferência do
    /// padrão, por exemplo) tem prazo: vencido, a thread é trocada e o stream dado como
    /// perdido, em vez de tocar mudo sem aviso (I13-1).
    #[test]
    fn a_play_without_confirmation_replaces_the_thread() {
        let mut r = rig();
        let _runner = r.opened();
        r.port.set_active(true);
        let asked = r.clock.get();
        assert_eq!(r.port.next_deadline(), Some(asked + QUEUE_DEADLINE));
        r.clock.advance(QUEUE_DEADLINE - Duration::from_millis(1));
        assert_eq!(r.port.health(), PortHealth::Ok);
        r.clock.advance(Duration::from_millis(1));
        assert!(matches!(
            r.port.health(),
            PortHealth::Lost(LostReason::Other(_))
        ));
        assert_eq!(r.spawned(), 2, "thread de controle trocada");
        assert_eq!(r.port.next_deadline(), None);
    }

    /// O prazo da confirmação some com o `Activated`, a pausa, o fechamento, a falha da
    /// abertura e a perda; sem stream aberto, o play nem tem prazo (a thread não responde).
    #[test]
    fn the_play_deadline_ends_when_nothing_waits_for_the_confirmation() {
        /// O que tira o play da espera da confirmação.
        type Settle = fn(&mut Rig);
        let settle: [(&str, Settle); 4] = [
            ("confirmação", |r| r.reply(CtlReply::Activated)),
            ("pausa", |r| r.port.set_active(false)),
            ("fechamento", |r| r.port.request_close()),
            ("falha da abertura", |r| {
                r.port.request_open(None, BufferMargin::Auto);
                let seq = r.port.requests.seq;
                r.reply(CtlReply::OpenFailed {
                    seq,
                    reason: LostReason::DeviceGone,
                });
                while r.port.poll_status().is_some() {}
            }),
        ];
        for (what, settle) in settle {
            let mut r = rig();
            let _runner = r.opened();
            r.port.set_active(true);
            settle(&mut r);
            r.clock.advance(QUEUE_DEADLINE * 2);
            r.port.health();
            assert_eq!(r.spawned(), 1, "{what}: a thread segue");
        }
        // A perda.
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        let (_, ends) = runner();
        let shared = Arc::clone(&ends.shared);
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends,
            playing: false,
        });
        while r.port.poll_status().is_some() {}
        r.port.set_active(true);
        shared.set_lost(LostCode::DeviceGone);
        assert_eq!(r.port.health(), PortHealth::Lost(LostReason::DeviceGone));
        r.clock.advance(QUEUE_DEADLINE * 2);
        r.port.health();
        assert_eq!(r.spawned(), 1, "perda: a thread segue");
        // Sem stream aberto.
        let mut r = rig();
        r.port.set_active(true);
        assert_eq!(r.port.next_deadline(), None, "fechado: sem prazo");
    }

    /// Um play pedido durante a abertura, que a thread abriu pausada: a confirmação dele (o
    /// `SetActive` na fila) passa a ter prazo quando o stream abre (I13-1).
    #[test]
    fn a_play_asked_while_opening_waits_for_its_confirmation_with_a_deadline() {
        let mut r = rig();
        r.port.request_open(None, BufferMargin::Auto);
        r.port.set_active(true);
        let (_runner, ends) = runner();
        r.began(Work::Open { seq: 1 });
        r.clock.advance(Duration::from_secs(1));
        r.reply(CtlReply::Opened {
            seq: 1,
            info: info(),
            ends,
            playing: false,
        });
        while r.port.poll_status().is_some() {}
        let opened = r.clock.get();
        assert_eq!(r.port.next_deadline(), Some(opened + QUEUE_DEADLINE));
        r.clock.advance(QUEUE_DEADLINE);
        assert!(matches!(
            r.port.health(),
            PortHealth::Lost(LostReason::Other(_))
        ));
        assert_eq!(r.spawned(), 2);
    }

    /// Uma enumeração que a thread nem começa (sem `Began`) tem prazo, contado do pedido de
    /// cada uma; começada, vale o do trabalho (I13-1).
    #[test]
    fn an_enumeration_that_never_begins_has_a_deadline() {
        let mut r = rig();
        r.port.request_devices();
        let first = r.clock.get();
        r.clock.advance(Duration::from_secs(2));
        r.port.request_devices();
        let second = r.clock.get();
        assert_eq!(r.port.next_deadline(), Some(first + QUEUE_DEADLINE));
        r.began(Work::Enumerate);
        r.reply(CtlReply::Devices(Vec::new()));
        assert!(matches!(r.port.poll_status(), Some(PortStatus::Devices(_))));
        assert_eq!(
            r.port.next_deadline(),
            Some(second + QUEUE_DEADLINE),
            "a 1ª começou; a 2ª ainda não"
        );
        r.clock.advance(QUEUE_DEADLINE - Duration::from_millis(1));
        assert!(r.port.poll_status().is_none());
        assert_eq!(r.spawned(), 1);
        r.clock.advance(Duration::from_millis(1));
        assert!(r.port.poll_status().is_none());
        assert_eq!(r.spawned(), 2, "thread de controle trocada");
        assert_eq!(r.port.next_deadline(), None);
    }
}
