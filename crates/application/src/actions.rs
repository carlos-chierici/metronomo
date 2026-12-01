//! Ações que a interface envia ao controlador (padrão Comando).

use domain::{AppSettings, ItemRef, Pitch, PlaybackMode, Preset, SoundKind};

/// Onde gravar o preset atual.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTarget {
    /// Sobrescreve o item indicado (o carregado quando o diálogo abriu).
    Update(ItemRef),
    /// Novo item no setlist indicado (`None` = “Meus presets”).
    NewIn(Option<u64>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppAction {
    // Transporte
    Play(PlaybackMode),
    Stop,
    /// Espaço: alterna; `Some(modo)` quando a tela visível define o modo.
    TogglePlay(Option<PlaybackMode>),
    Tap,
    NudgeBpm(i32),
    /// Numerador do compasso (teclas 1–9), pela regra de escolha do domain
    /// (`Preset::choose_signature`: o pulso e o BPM seguem a regra do pontuado).
    SetNumerator(u8),
    /// Rascunho editado pelas telas.
    EditPreset(Box<Preset>),
    PreviewSound(SoundKind, Pitch),
    TestSound,
    // Setlists
    LoadItem(ItemRef),
    StepItem(i32),
    /// Sai do setlist: nenhum item carregado, o preset corrente continua como está.
    LeaveSetlist,
    SavePreset {
        name: String,
        target: SaveTarget,
    },
    CreateSetlist(String),
    RenameSetlist(u64, String),
    DeleteSetlist(u64),
    /// Recria o setlist de exemplo (se ainda não existe um com o nome dele).
    RestoreSampleSetlist,
    DuplicateItem(ItemRef),
    DeleteItem(ItemRef),
    RenameItem(ItemRef, String),
    MoveItem(ItemRef, usize),
    EditItemNotes(ItemRef, String),
    ImportSetlists,
    ExportSetlist(u64),
    // Prática
    ExportCsv,
    SetDailyGoal(i32),
    // Configurações
    /// Configurações editadas pelas telas (dispositivo e margem do áudio incluídos).
    EditSettings(Box<AppSettings>),
    RefreshDevices,
    RetryAudio,
    OpenDataFolder,
    Backup,
    RestoreDefaults,
    // Interface
    DismissNotice(u64),
    SetScreen(String),
}
