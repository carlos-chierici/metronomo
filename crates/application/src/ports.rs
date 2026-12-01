//! Portas (interfaces) que a camada de aplicação usa e a infraestrutura implementa.

use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::{DateTime, Local};
use domain::{BufferMargin, ImportParse, PracticeLog};
use engine::{ControlEvent, EngineCommand, TickEvent};

/// Tick com o instante previsto em que soa (calculado no wrapper do callback).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedTick {
    pub tick: TickEvent,
    pub at: Instant,
}

/// Observa a reprodução (padrão Observador): relógio visual e rastreador de sessões.
pub trait TransportObserver {
    fn on_tick(&mut self, tick: &TimedTick);
    fn on_control(&mut self, event: &ControlEvent, now: Instant);
}

/// Palavras da contagem falada (mono) e a taxa em que foram geradas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceSamples {
    pub sample_rate: u32,
    pub words: Vec<Vec<f32>>,
    pub language: String,
}

/// Informações do stream aberto.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamInfo {
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// Período do dispositivo em quadros, quando o driver informa.
    pub period_frames: Option<u32>,
    pub voice_installed: bool,
}

/// Dispositivo de saída listado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDevice {
    /// Id estável (`DeviceId` em texto).
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Motivo da perda (ou da falha ao abrir) do stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LostReason {
    DeviceGone,
    Busy,
    HostUnavailable,
    Stalled,
    /// A saída mudou (ex.: outro dispositivo padrão) e o stream precisa ser refeito.
    Invalidated,
    Other(String),
}

impl LostReason {
    /// Vale a pena tentar de novo com espera crescente?
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Busy | Self::HostUnavailable)
    }

    pub fn message(&self) -> String {
        match self {
            Self::DeviceGone => "O dispositivo de áudio foi desconectado.".to_owned(),
            Self::Busy => "Dispositivo em uso exclusivo por outro programa.".to_owned(),
            Self::HostUnavailable => "Serviço de áudio do Windows indisponível.".to_owned(),
            Self::Stalled => "O áudio parou de responder.".to_owned(),
            Self::Invalidated => "A saída de áudio mudou (dispositivo padrão trocado).".to_owned(),
            Self::Other(msg) => format!("Erro de áudio: {msg}"),
        }
    }
}

/// Saúde do stream aberto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortHealth {
    /// Sem stream (antes da 1ª abertura ou depois de uma falha).
    Closed,
    Opening,
    Ok,
    Lost(LostReason),
}

/// Respostas assíncronas da porta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortStatus {
    Opened(StreamInfo),
    OpenFailed(LostReason),
    Devices(Vec<OutputDevice>),
}

/// Latência medida e formato do stream.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LatencyInfo {
    /// Média móvel de `playback − callback` em ms (mantida entre recriações).
    pub latency_ms: Option<f32>,
    /// Período do dispositivo em quadros.
    pub period_frames: Option<u32>,
    /// 0 = sem stream aberto.
    pub sample_rate: u32,
    pub channels: u16,
}

/// Motivo de um comando recusado pela porta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendRejected {
    NoStream,
    QueueFull,
}

/// Saída de áudio (implementada por `CpalAudioPort` e por `SimulatedAudioPort` nos testes).
pub trait AudioPort {
    /// Abre (ou reabre) o stream na thread de controle; resposta em `poll_status`.
    fn request_open(&mut self, device: Option<String>, margin: BufferMargin);
    /// Enumera dispositivos na thread de controle; resposta em `poll_status`.
    fn request_devices(&mut self);
    fn poll_status(&mut self) -> Option<PortStatus>;
    /// Nunca bloqueia; recusa se não há stream ou a fila está cheia (o serviço reenvia).
    fn try_send(&mut self, command: EngineCommand) -> Result<(), SendRejected>;
    fn drain(&mut self, ticks: &mut Vec<TimedTick>, controls: &mut Vec<ControlEvent>);
    /// Só executa `play()`/`pause()`; a política de ociosidade é do serviço.
    fn set_active(&mut self, active: bool);
    fn is_active(&self) -> bool;
    fn health(&mut self) -> PortHealth;
    fn latency(&self) -> LatencyInfo;
    /// Entra na próxima abertura do stream.
    fn install_voice(&mut self, voice: std::sync::Arc<VoiceSamples>);
    /// Fecha o stream sem abrir outro (libera o dispositivo depois de uma falha). As filas
    /// do stream fechado são drenadas como numa recriação; a saúde volta a `Closed`.
    fn request_close(&mut self);
    /// Próximo prazo da própria porta (ex.: trabalho na thread de controle sem resposta):
    /// a UI precisa rodar nele para a porta conferir o prazo.
    fn next_deadline(&self) -> Option<Instant>;
}

/// Por que um arquivo ficou protegido (sem gravação) nesta sessão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnlyReason {
    /// Gravado por uma versão mais nova do app.
    NewerVersion,
    /// Existe mas não pôde ser lido (bloqueado, sem permissão): nunca é sobrescrito.
    Unreadable,
}

/// O que houve com a cópia `.bak` consultada (o principal ausente, ilegível ou preso) e que
/// não pôde ser usada (A10-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupIssue {
    /// Abre mas não é um arquivo válido; `preserved`: guardada como `….bak.corrompido-…`
    /// (sem cópia, o arquivo fica protegido nesta sessão).
    Illegible { preserved: bool },
    /// Existe mas não abre (presa por outro programa, sem permissão): o arquivo fica
    /// protegido nesta sessão (ela pode ser a única cópia boa).
    Unreadable,
}

/// Resultado da leitura de um arquivo: o valor e o que houve com cada arquivo lido, o
/// principal (`missing`, `corrupted`/`preserved`, [`Self::primary_unreadable`]) e a cópia
/// `.bak` (`from_backup`, `backup`). O `.bak` só é consultado sem o principal utilizável.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadOutcome<T> {
    pub value: T,
    /// Campos corrigidos ou itens descartados.
    pub issues: usize,
    /// O conteúdo veio da cópia `.bak`.
    pub from_backup: bool,
    /// O principal existia e era ilegível (só o principal; o `.bak` ilegível está em
    /// [`Self::backup`]).
    pub corrupted: bool,
    /// Com [`Self::corrupted`]: o principal ilegível foi guardado como `.corrompido-…` (sem
    /// cópia, ele nunca é sobrescrito nesta sessão).
    pub preserved: bool,
    /// A cópia `.bak` foi consultada e não pôde ser usada (`None`: ausente, lida ou não
    /// consultada) (A10-1).
    pub backup: Option<BackupIssue>,
    /// Gravação desativada nesta sessão (por qualquer dos dois arquivos).
    pub read_only: Option<ReadOnlyReason>,
    /// O principal não existia (com ou sem `.bak`: o que houve com ele diz
    /// `from_backup`/[`Self::backup`]).
    pub missing: bool,
}

impl<T> LoadOutcome<T> {
    /// Valor padrão de um arquivo ausente (ponto de partida da leitura).
    pub fn fresh(value: T) -> Self {
        Self {
            value,
            issues: 0,
            from_backup: false,
            corrupted: false,
            preserved: false,
            backup: None,
            read_only: None,
            missing: true,
        }
    }

    /// O principal existia mas não abriu (preso, sem permissão). Derivado: lido, ele não
    /// leva ao `.bak` nem protege o arquivo por ilegível; ausente ou ilegível, os outros
    /// campos dizem; o que sobra de `Unreadable` é ele.
    pub fn primary_unreadable(&self) -> bool {
        !self.missing && !self.corrupted && self.read_only == Some(ReadOnlyReason::Unreadable)
    }

    /// Nada veio do disco: o valor é o padrão (o principal ausente, ilegível ou preso, sem
    /// `.bak` utilizável).
    pub fn used_default(&self) -> bool {
        !self.from_backup
            && (self.missing
                || self.corrupted
                || self.read_only == Some(ReadOnlyReason::Unreadable))
    }

    /// O valor lido não é o que está no disco: veio do `.bak`, o principal ilegível (ou o
    /// `.bak` ilegível, com o principal ausente) foi trocado (pelo `.bak` ou pelo padrão)
    /// ou a leitura tolerante corrigiu valores. O arquivo deve ser regravado uma vez, mesmo
    /// sem outra mudança (os protegidos não são).
    pub fn differs_from_disk(&self) -> bool {
        self.from_backup
            || self.corrupted
            || matches!(self.backup, Some(BackupIssue::Illegible { .. }))
            || self.issues > 0
    }
}

/// Falha de gravação reportada de forma assíncrona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveFailure {
    pub message: String,
}

/// Resultado de uma gravação (na ordem em que foram feitas).
pub type SaveResult = Result<(), SaveFailure>;

/// Persistência de um agregado.
pub trait Repository<T> {
    fn load(&mut self) -> LoadOutcome<T>;
    /// Serializa e enfileira a gravação; não bloqueia. Ignorado se protegido.
    fn save(&mut self, value: &T);
    /// Resultados das gravações terminadas desde a última consulta (sucessos e falhas).
    fn take_results(&mut self) -> Vec<SaveResult>;
    /// Espera as gravações pendentes até `deadline` (só no encerramento); `false` se o prazo
    /// acabou antes. O prazo é o mesmo para todos os arquivos (total, não por arquivo).
    fn flush_blocking(&mut self, deadline: Instant) -> bool;
    /// Caminho do arquivo principal (para o backup copiar do disco).
    fn path(&self) -> &Path;
    /// Caminho da cópia `.bak` do principal (regra do nome da infra; o backup copia com
    /// este nome, A12-3): o backup de um arquivo protegido por não poder ser lido ou cujo
    /// conteúdo veio dela (`LoadOutcome::from_backup`) a leva junto (ela pode ser a cópia
    /// boa; A11-4, A12-1).
    fn backup_path(&self) -> PathBuf;
    /// Conteúdo serializado (backup de dados que não chegaram ao disco).
    fn serialize(&self, value: &T) -> Result<Vec<u8>, String>;
}

/// Gera a contagem falada (roda numa thread própria).
pub trait VoiceSynthesizer: Send {
    fn synthesize_counts(&self, max: u8) -> Result<VoiceSamples, String>;
}

/// Entrega a contagem falada quando ficar pronta (sem bloquear a UI).
pub trait VoiceSource {
    /// `Some` uma única vez: as amostras ou o motivo da indisponibilidade.
    fn poll(&mut self) -> Option<Result<VoiceSamples, String>>;
}

/// Para que serve um diálogo de arquivo (volta junto com a resposta).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogPurpose {
    Import,
    Export(u64),
    Csv,
    Backup,
}

/// Pedido de diálogo de arquivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogRequest {
    OpenJson,
    SaveJson { suggested: String },
    SaveCsv { suggested: String },
    PickFolder,
}

/// Resposta imediata a um pedido de diálogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogStart {
    /// O diálogo foi aberto; a resposta vem por `poll`.
    Started,
    /// Já há um diálogo aberto.
    Busy,
    /// Não foi possível abrir (ex.: a thread do diálogo não iniciou).
    Failed(String),
}

/// Diálogos nativos, um por vez, fora da thread da UI.
pub trait FileDialogs {
    fn request(&mut self, purpose: DialogPurpose, request: DialogRequest) -> DialogStart;
    /// Resposta de um diálogo: o caminho escolhido ou `None` (cancelado).
    fn poll(&mut self) -> Option<(DialogPurpose, Option<PathBuf>)>;
    fn is_busy(&self) -> bool;
}

/// Identifica o trabalho de arquivo na resposta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobTag {
    Export,
    Csv,
    Backup,
    /// Cópia das configurações antes de “Restaurar padrões”.
    SettingsBackup,
}

/// Trabalhos de arquivo fora da UI, numa fila única (depois das gravações pendentes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileJob {
    /// Lê e interpreta um JSON de setlists (limite de tamanho, BOM aceito).
    ReadImport { path: PathBuf },
    WriteBytes {
        tag: JobTag,
        path: PathBuf,
        bytes: Vec<u8>,
    },
    /// Cria `dir` com cópias de arquivos do disco e conteúdos vindos da memória.
    Backup {
        tag: JobTag,
        dir: PathBuf,
        copies: Vec<(String, PathBuf)>,
        files: Vec<(String, Vec<u8>)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum FileJobResult {
    Imported(Result<ImportParse, String>),
    Done {
        tag: JobTag,
        result: Result<(), String>,
    },
}

pub trait FileJobs {
    fn submit(&mut self, job: FileJob);
    fn poll(&mut self) -> Option<FileJobResult>;
}

/// Formata o histórico para exportação.
pub trait HistoryExporter {
    fn export(&self, log: &PracticeLog) -> Vec<u8>;
}

/// Acorda a thread da UI (chamado por outras threads).
pub trait Waker: Send + Sync {
    fn wake(&self);
}

/// Relógio de parede local.
pub trait Clock {
    fn local_now(&self) -> DateTime<Local>;
}

/// Integração com o sistema (abrir pasta no Explorer).
pub trait SystemShell {
    fn open_folder(&self, path: &Path) -> Result<(), String>;
}
