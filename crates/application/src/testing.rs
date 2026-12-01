//! Dublês de teste das portas (feature `testing`).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone};
use domain::{BufferMargin, ImportParse, PracticeLog, SetlistLibrary};
use engine::{ArraySink, ControlEvent, Engine, EngineCommand, SoundBank};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::ports::{
    AudioPort, Clock, DialogPurpose, DialogRequest, DialogStart, FileDialogs, FileJob,
    FileJobResult, FileJobs, HistoryExporter, JobTag, LatencyInfo, LoadOutcome, LostReason,
    OutputDevice, PortHealth, PortStatus, ReadOnlyReason, Repository, SaveFailure, SaveResult,
    SendRejected, StreamInfo, SystemShell, TimedTick, VoiceSamples, VoiceSource,
};

/// Estado compartilhado do áudio simulado (o teste guarda um clone do `Rc`).
pub struct SimState {
    pub sample_rate: u32,
    pub capacity: usize,
    pub engine: Option<Engine>,
    pub queue: VecDeque<EngineCommand>,
    pub sent: Vec<EngineCommand>,
    pub active: bool,
    pub health: PortHealth,
    pub status: VecDeque<PortStatus>,
    pub ticks: Vec<TimedTick>,
    pub controls: Vec<ControlEvent>,
    pub origin: Instant,
    pub open_requests: u32,
    /// Pedidos de enumeração de dispositivos.
    pub device_requests: u32,
    /// Pedidos à porta, em ordem ("open", "devices", "close").
    pub requests: Vec<&'static str>,
    /// Abre automaticamente ao pedir (senão o teste chama `complete_open`).
    pub auto_open: bool,
    pub fail_next_open: Option<LostReason>,
    pub voice: Option<Arc<VoiceSamples>>,
    pub devices: Vec<OutputDevice>,
    /// Prazo que a porta informa em `next_deadline`.
    pub deadline: Option<Instant>,
}

impl SimState {
    /// Conclui a abertura pendente: motor novo, filas novas (eventos antigos já drenados).
    pub fn complete_open(&mut self) {
        if let Some(reason) = self.fail_next_open.take() {
            self.health = PortHealth::Closed;
            self.status.push_back(PortStatus::OpenFailed(reason));
            return;
        }
        let words = self
            .voice
            .as_ref()
            .map(|v| (v.words.as_slice(), v.sample_rate));
        let bank = Arc::new(SoundBank::build(self.sample_rate, words));
        let voice_installed = bank.has_voice();
        self.engine = Some(Engine::new(bank));
        self.queue.clear();
        self.health = PortHealth::Ok;
        self.status.push_back(PortStatus::Opened(StreamInfo {
            device_name: "Simulado".into(),
            sample_rate: self.sample_rate,
            channels: 1,
            period_frames: Some(480),
            voice_installed,
        }));
    }

    /// Simula um callback de `frames` quadros.
    pub fn render(&mut self, frames: usize) {
        if !self.active {
            return;
        }
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let mut sink = ArraySink::default();
        while let Some(cmd) = self.queue.pop_front() {
            engine.apply(cmd, &mut sink);
        }
        let mut buffer = vec![0.0f32; frames];
        engine.process(&mut buffer, 1, &mut sink);
        let sr = f64::from(self.sample_rate);
        for tick in sink.ticks {
            #[allow(clippy::cast_precision_loss)]
            let at = self.origin + Duration::from_secs_f64(tick.frame as f64 / sr);
            self.ticks.push(TimedTick { tick, at });
        }
        self.controls.extend(sink.controls);
    }

    /// Perde o stream (como um erro do dispositivo).
    pub fn lose(&mut self, reason: LostReason) {
        self.health = PortHealth::Lost(reason);
    }

    pub fn is_playing(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::is_playing)
    }
}

/// Porta de áudio que roda o `Engine` real com callbacks simulados.
pub struct SimulatedAudioPort {
    pub state: Rc<RefCell<SimState>>,
}

impl SimulatedAudioPort {
    pub fn new(capacity: usize) -> (Self, Rc<RefCell<SimState>>) {
        let state = Rc::new(RefCell::new(SimState {
            sample_rate: 48_000,
            capacity,
            engine: None,
            queue: VecDeque::new(),
            sent: Vec::new(),
            active: false,
            health: PortHealth::Closed,
            status: VecDeque::new(),
            ticks: Vec::new(),
            controls: Vec::new(),
            origin: Instant::now(),
            open_requests: 0,
            device_requests: 0,
            requests: Vec::new(),
            auto_open: true,
            fail_next_open: None,
            voice: None,
            devices: vec![OutputDevice {
                id: "sim".into(),
                name: "Simulado".into(),
                is_default: true,
            }],
            deadline: None,
        }));
        (
            Self {
                state: Rc::clone(&state),
            },
            state,
        )
    }
}

impl AudioPort for SimulatedAudioPort {
    fn request_open(&mut self, _device: Option<String>, _margin: BufferMargin) {
        let mut s = self.state.borrow_mut();
        s.open_requests += 1;
        s.requests.push("open");
        // Fecha o stream antigo: o motor some (os eventos antigos já estão em ticks/controls).
        s.engine = None;
        s.health = PortHealth::Opening;
        if s.auto_open {
            s.complete_open();
        }
    }

    fn request_devices(&mut self) {
        let mut s = self.state.borrow_mut();
        s.device_requests += 1;
        s.requests.push("devices");
        let devices = s.devices.clone();
        s.status.push_back(PortStatus::Devices(devices));
    }

    fn poll_status(&mut self) -> Option<PortStatus> {
        self.state.borrow_mut().status.pop_front()
    }

    fn try_send(&mut self, command: EngineCommand) -> Result<(), SendRejected> {
        let mut s = self.state.borrow_mut();
        if s.engine.is_none() {
            return Err(SendRejected::NoStream);
        }
        if s.queue.len() >= s.capacity {
            return Err(SendRejected::QueueFull);
        }
        s.queue.push_back(command);
        s.sent.push(command);
        Ok(())
    }

    fn drain(&mut self, ticks: &mut Vec<TimedTick>, controls: &mut Vec<ControlEvent>) {
        let mut s = self.state.borrow_mut();
        ticks.append(&mut s.ticks);
        controls.append(&mut s.controls);
    }

    fn set_active(&mut self, active: bool) {
        self.state.borrow_mut().active = active;
    }

    fn is_active(&self) -> bool {
        self.state.borrow().active
    }

    fn health(&mut self) -> PortHealth {
        self.state.borrow().health.clone()
    }

    fn latency(&self) -> LatencyInfo {
        LatencyInfo {
            latency_ms: Some(10.0),
            period_frames: Some(480),
            sample_rate: 48_000,
            channels: 1,
        }
    }

    fn install_voice(&mut self, voice: Arc<VoiceSamples>) {
        self.state.borrow_mut().voice = Some(voice);
    }

    fn request_close(&mut self) {
        let mut s = self.state.borrow_mut();
        s.requests.push("close");
        // O motor some com o stream (os eventos antigos já estão em ticks/controls).
        s.engine = None;
        s.active = false;
        s.health = PortHealth::Closed;
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.state.borrow().deadline
    }
}

/// Repositório em memória (registra o que foi salvo).
pub struct MemoryRepository<T> {
    pub saved: Rc<RefCell<Vec<T>>>,
    pub fail: Rc<RefCell<Option<String>>>,
    /// Prazos recebidos por `flush_blocking`, em ordem.
    pub flushes: Rc<RefCell<Vec<Instant>>>,
    /// Resposta de `flush_blocking` (`false` = o prazo acabou antes).
    pub flush_ok: Rc<Cell<bool>>,
    outcome: Option<LoadOutcome<T>>,
    results: Vec<SaveResult>,
    path: PathBuf,
}

impl<T: Clone + Default + Serialize + DeserializeOwned> MemoryRepository<T> {
    /// `initial = None` simula o arquivo ausente.
    pub fn new(name: &str, initial: Option<T>) -> Self {
        let outcome = match initial {
            Some(v) => LoadOutcome {
                missing: false,
                ..LoadOutcome::fresh(v)
            },
            None => LoadOutcome::fresh(T::default()),
        };
        Self::with_outcome(name, outcome)
    }

    /// Leitura com o resultado indicado (corrompido, protegido, do `.bak`…).
    pub fn with_outcome(name: &str, outcome: LoadOutcome<T>) -> Self {
        Self {
            saved: Rc::new(RefCell::new(Vec::new())),
            fail: Rc::new(RefCell::new(None)),
            flushes: Rc::new(RefCell::new(Vec::new())),
            flush_ok: Rc::new(Cell::new(true)),
            outcome: Some(outcome),
            results: Vec::new(),
            path: PathBuf::from("C:/dados").join(name),
        }
    }
}

impl<T: Clone + Default + Serialize + DeserializeOwned> Repository<T> for MemoryRepository<T> {
    fn load(&mut self) -> LoadOutcome<T> {
        self.outcome
            .take()
            .unwrap_or_else(|| LoadOutcome::fresh(T::default()))
    }

    fn save(&mut self, value: &T) {
        if let Some(message) = self.fail.borrow().clone() {
            self.results.push(Err(SaveFailure { message }));
            return;
        }
        self.saved.borrow_mut().push(value.clone());
        self.results.push(Ok(()));
    }

    fn take_results(&mut self) -> Vec<SaveResult> {
        std::mem::take(&mut self.results)
    }

    fn flush_blocking(&mut self, deadline: Instant) -> bool {
        self.flushes.borrow_mut().push(deadline);
        self.flush_ok.get()
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn backup_path(&self) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(".bak");
        PathBuf::from(name)
    }

    fn serialize(&self, value: &T) -> Result<Vec<u8>, String> {
        serde_json::to_vec_pretty(value).map_err(|e| e.to_string())
    }
}

/// Um arquivo protegido (para os testes de faixa fixa).
pub fn read_only_outcome<T>(value: T, reason: ReadOnlyReason) -> LoadOutcome<T> {
    LoadOutcome {
        missing: false,
        read_only: Some(reason),
        ..LoadOutcome::fresh(value)
    }
}

/// Diálogos que respondem com o caminho configurado.
#[derive(Default)]
pub struct FakeDialogs {
    pub answer: Rc<RefCell<Option<PathBuf>>>,
    pending: Option<DialogPurpose>,
    pub requests: Rc<RefCell<Vec<DialogRequest>>>,
    /// O próximo pedido falha ao abrir com esta mensagem.
    pub fail: Rc<RefCell<Option<String>>>,
}

impl FileDialogs for FakeDialogs {
    fn request(&mut self, purpose: DialogPurpose, request: DialogRequest) -> DialogStart {
        if self.pending.is_some() {
            return DialogStart::Busy;
        }
        if let Some(message) = self.fail.borrow_mut().take() {
            return DialogStart::Failed(message);
        }
        self.requests.borrow_mut().push(request);
        self.pending = Some(purpose);
        DialogStart::Started
    }

    fn poll(&mut self) -> Option<(DialogPurpose, Option<PathBuf>)> {
        let purpose = self.pending.take()?;
        Some((purpose, self.answer.borrow().clone()))
    }

    fn is_busy(&self) -> bool {
        self.pending.is_some()
    }
}

/// Trabalhos de arquivo em memória (a importação usa o parser real do domínio).
#[derive(Default)]
pub struct FakeFiles {
    pub texts: Rc<RefCell<Vec<(PathBuf, String)>>>,
    pub written: Rc<RefCell<Vec<FileJob>>>,
    /// Próximas gravações falham com esta mensagem.
    pub fail: Rc<RefCell<Option<String>>>,
    /// Resultado da próxima importação no lugar do parser real.
    pub next_import: Rc<RefCell<Option<Result<ImportParse, String>>>>,
    results: VecDeque<FileJobResult>,
}

impl FileJobs for FakeFiles {
    fn submit(&mut self, job: FileJob) {
        let done = |tag: JobTag, fail: &Option<String>| FileJobResult::Done {
            tag,
            result: fail.clone().map_or(Ok(()), Err),
        };
        let fail = self.fail.borrow().clone();
        match &job {
            FileJob::ReadImport { path } => {
                let text = self
                    .texts
                    .borrow()
                    .iter()
                    .find(|(p, _)| p == path)
                    .map(|(_, t)| t.clone());
                let result = self.next_import.borrow_mut().take().unwrap_or_else(|| {
                    text.ok_or_else(|| "não existe".to_owned())
                        .and_then(|t| SetlistLibrary::parse_import(&t))
                });
                self.results.push_back(FileJobResult::Imported(result));
            }
            FileJob::WriteBytes { tag, .. } | FileJob::Backup { tag, .. } => {
                self.results.push_back(done(*tag, &fail));
            }
        }
        self.written.borrow_mut().push(job);
    }

    fn poll(&mut self) -> Option<FileJobResult> {
        self.results.pop_front()
    }
}

/// Voz falsa: entrega 16 palavras curtas depois de `ready_after` consultas.
pub struct FakeVoiceSource {
    pub ready_after: u32,
    delivered: bool,
}

impl FakeVoiceSource {
    pub fn new(ready_after: u32) -> Self {
        Self {
            ready_after,
            delivered: false,
        }
    }
}

impl VoiceSource for FakeVoiceSource {
    fn poll(&mut self) -> Option<Result<VoiceSamples, String>> {
        if self.delivered {
            return None;
        }
        if self.ready_after > 0 {
            self.ready_after -= 1;
            return None;
        }
        self.delivered = true;
        Some(Ok(VoiceSamples {
            sample_rate: 24_000,
            words: vec![vec![0.5; 2400]; 16],
            language: "pt-BR".into(),
        }))
    }
}

/// Relógio fixo (ajustável).
pub struct FakeClock(pub Rc<RefCell<DateTime<Local>>>);

impl FakeClock {
    pub fn at(y: i32, m: u32, d: u32, h: u32) -> (Self, Rc<RefCell<DateTime<Local>>>) {
        let t = Local
            .with_ymd_and_hms(y, m, d, h, 0, 0)
            .single()
            .unwrap_or_else(Local::now);
        let rc = Rc::new(RefCell::new(t));
        (Self(Rc::clone(&rc)), rc)
    }
}

impl Clock for FakeClock {
    fn local_now(&self) -> DateTime<Local> {
        *self.0.borrow()
    }
}

#[derive(Default)]
pub struct FakeShell(pub Rc<RefCell<Vec<PathBuf>>>);

impl SystemShell for FakeShell {
    fn open_folder(&self, path: &Path) -> Result<(), String> {
        self.0.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
}

/// Exportador falso: o texto conta as sessões do histórico pela regra do domain
/// (`PracticeLog::sessions`: os pedaços de uma execução dividida são uma sessão só).
pub struct FakeExporter;

impl HistoryExporter for FakeExporter {
    fn export(&self, log: &PracticeLog) -> Vec<u8> {
        let sessions = log.sessions().map(|(number, _)| number).max().unwrap_or(0);
        domain::Noun::new("sessão", "sessões")
            .count(sessions)
            .into_bytes()
    }
}
