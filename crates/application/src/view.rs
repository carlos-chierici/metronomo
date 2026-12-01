//! Leitura do estado para as telas (sem acesso a serviços nem infraestrutura). Os dados
//! que vêm das portas (`StreamInfo`, `LatencyInfo`, `OutputDevice`, `ReadOnlyReason`) têm
//! o caminho único `application::ports`.

use std::time::{Duration, Instant};

use chrono::NaiveDate;
use domain::{AppSettings, Bpm, ItemRef, PracticeLog, Preset, SetlistLibrary};
use engine::EngineConfig;

pub use crate::metronome::AudioPhase;
use crate::notices::Notice;
pub use crate::persistence::FileKind;
use crate::ports::{LatencyInfo, OutputDevice, ReadOnlyReason, StreamInfo};
pub use crate::visual_clock::{Flash, VisualState};

/// Fotografia de leitura do aplicativo para um quadro.
pub struct AppView<'a> {
    pub preset: &'a Preset,
    /// Muda a cada mudança do preset (as telas ressincronizam o rascunho por ela).
    pub preset_version: u64,
    pub playing: bool,
    /// Tocando com o treinador: os controles de BPM e a linha “Pulso” ficam desabilitados
    /// (a troca de pulso converte o BPM e é recusada, §4.6.3).
    pub trainer_locked: bool,
    pub tap_count: usize,
    pub timer_remaining: Option<Duration>,
    pub audio_phase: &'a AudioPhase,
    pub stream: Option<&'a StreamInfo>,
    pub latency: LatencyInfo,
    pub voice_available: bool,
    /// A contagem falada vai ficar disponível: ainda sendo sintetizada, ou pronta esperando
    /// o motor parar (e o stream reabrir) para entrar.
    pub voice_pending: bool,
    pub voice_message: Option<&'a str>,
    pub library: &'a SetlistLibrary,
    pub loaded: Option<ItemRef>,
    pub settings: &'a AppSettings,
    /// Muda a cada troca das configurações (ressincroniza o rascunho delas).
    pub settings_version: u64,
    pub devices: &'a [OutputDevice],
    pub log: &'a PracticeLog,
    pub session_since: Option<Instant>,
    /// Posição, BPM e status do treinador no instante em que soam.
    pub visual: &'a VisualState,
    pub offset_limited: bool,
    pub notices: &'a [Notice],
    pub dialog_busy: bool,
    /// Arquivos que não serão gravados nesta sessão (faixa fixa).
    pub read_only_files: &'a [(FileKind, ReadOnlyReason)],
    pub screen: &'a str,
    pub today: NaiveDate,
}

impl AppView<'_> {
    /// BPM que está soando agora (o do treinador incluído), se o metrônomo toca, um tick da
    /// geração corrente já soou (`VisualState::has_sounded`, U13-1) e o tick conta a mesma
    /// unidade de número do preset. Com uma troca de pulso pendente (o motor
    /// ainda toca ♪ = 180 até a virada e o preset já diz ♩. = 60), `None`: as telas mostram
    /// o BPM do preset, na unidade que elas mostram. Uma troca que não converte o número
    /// (outro denominador, 4/4 → 6/8) segue mostrando o que soa (o treinador incluído).
    pub fn sounding_bpm(&self) -> Option<Bpm> {
        let same_unit = !self
            .visual
            .meter
            .converts_tempo_to(self.preset.measure().meter());
        (self.playing && self.visual.has_sounded() && same_unit)
            .then(|| Bpm::new(f64::from(self.visual.bpm)))
    }

    /// BPM a mostrar: o que soa, tocando; senão o do preset (regra única das telas).
    pub fn shown_bpm(&self) -> Bpm {
        self.shown_bpm_or(self.preset.bpm)
    }

    /// Como [`Self::shown_bpm`], com `stopped` no lugar do BPM do preset (o rascunho de
    /// uma tela, que já mostra a edição deste quadro).
    pub fn shown_bpm_or(&self, stopped: Bpm) -> Bpm {
        self.sounding_bpm().unwrap_or(stopped)
    }

    /// Tempos da contagem inicial do preset antes do compasso 0 (0 sem contagem), pela
    /// mesma regra do motor (`EngineConfig::lead_in_beats`).
    pub fn lead_in_beats(&self) -> u32 {
        EngineConfig::from_preset(self.preset, self.settings.behavior.count_in_bars.as_u8())
            .lead_in_beats()
    }

    /// Tempo da sessão aberta.
    pub fn session_elapsed(&self, now: Instant) -> Option<Duration> {
        self.session_since.map(|s| now.saturating_duration_since(s))
    }
}
