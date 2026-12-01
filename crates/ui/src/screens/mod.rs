//! Telas: uma struct por tela, todas atrás do trait `Screen`.

mod compact;
mod edit_buffer;
mod item_table;
mod metronome;
mod poly;
mod practice;
mod routines;
mod save_dialog;
mod setlists;
mod settings;
mod trainer;

use application::AppAction;

pub use compact::CompactScreen;

use crate::context::ScreenContext;
use crate::router::ScreenId;

/// Uma tela do app (as seis da barra lateral e o modo compacto): a moldura só fala com
/// ela por este trait.
pub trait Screen {
    fn show(&mut self, ui: &mut egui::Ui, ctx: &mut ScreenContext<'_, '_>);
    /// Envia edições ainda em buffers locais (ao sair do app).
    fn flush(&mut self, _actions: &mut Vec<AppAction>) {}
}

/// Uma instância de cada tela da barra lateral.
#[derive(Default)]
pub struct ScreenSet {
    metronome: metronome::MetronomeScreen,
    trainer: trainer::TrainerScreen,
    poly: poly::PolyScreen,
    setlists: setlists::SetlistsScreen,
    practice: practice::PracticeScreen,
    settings: settings::SettingsScreen,
}

impl ScreenSet {
    pub fn get(&mut self, id: ScreenId) -> &mut dyn Screen {
        match id {
            ScreenId::Metronome => &mut self.metronome,
            ScreenId::Trainer => &mut self.trainer,
            ScreenId::Poly => &mut self.poly,
            ScreenId::Setlists => &mut self.setlists,
            ScreenId::Practice => &mut self.practice,
            ScreenId::Settings => &mut self.settings,
        }
    }

    /// Esvazia os buffers locais de todas as telas.
    pub fn flush_all(&mut self, actions: &mut Vec<AppAction>) {
        for id in ScreenId::ALL {
            self.get(id).flush(actions);
        }
    }
}

/// Formata mm:ss.
pub fn mmss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}
