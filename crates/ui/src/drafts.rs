//! Rascunhos editados pelas telas (§4.0): regra única da moldura e do `ScreenHarness` dos
//! testes (U6-14).

use application::AppAction;
use application::view::AppView;
use domain::{AppSettings, Preset};

/// Rascunhos do preset e das configurações: ficam entre os quadros e só são reclonados
/// quando a versão do preset ou das configurações muda (ou depois de enviar uma edição,
/// para recomeçar do valor que o controlador aceitou).
#[derive(Default)]
pub struct Drafts {
    pub preset: Preset,
    preset_version: Option<u64>,
    pub settings: AppSettings,
    settings_version: Option<u64>,
}

impl Drafts {
    /// Recarrega o que mudou no controlador.
    pub fn sync(&mut self, view: &AppView<'_>) {
        if self.preset_version != Some(view.preset_version) {
            self.preset.clone_from(view.preset);
            self.preset_version = Some(view.preset_version);
        }
        if self.settings_version != Some(view.settings_version) {
            self.settings.clone_from(view.settings);
            self.settings_version = Some(view.settings_version);
        }
    }

    /// Rascunhos alterados viram ações (e são recarregados no próximo quadro).
    pub fn take_edits(&mut self, view: &AppView<'_>, actions: &mut Vec<AppAction>) {
        if self.preset != *view.preset {
            let edited = std::mem::take(&mut self.preset);
            actions.push(AppAction::EditPreset(Box::new(edited)));
            self.preset_version = None;
        }
        if self.settings != *view.settings {
            let edited = std::mem::take(&mut self.settings);
            actions.push(AppAction::EditSettings(Box::new(edited)));
            self.settings_version = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::testkit::controller;

    /// O rascunho fica na moldura: sem mudança não é reclonado nem vira ação; uma edição
    /// vira uma única ação e o rascunho volta a seguir a versão nova (U2-10).
    #[test]
    fn drafts_follow_the_versions_and_send_one_edit() {
        let ctl = controller();
        let mut drafts = Drafts::default();
        let now = Instant::now();
        let view = ctl.view(now);
        drafts.sync(&view);
        let mut actions = Vec::new();
        drafts.take_edits(&view, &mut actions);
        assert!(actions.is_empty(), "sem mudança, sem ação");
        let mix = drafts.preset.measure().accents().levels().as_ptr();
        drafts.sync(&view);
        assert_eq!(
            drafts.preset.measure().accents().levels().as_ptr(),
            mix,
            "mesma versão: sem reclonar"
        );
        drafts.preset.count_in = !drafts.preset.count_in;
        drafts.take_edits(&view, &mut actions);
        assert!(matches!(actions.as_slice(), [AppAction::EditPreset(_)]));
        assert_eq!(drafts.preset_version, None, "recarrega no próximo quadro");
        drafts.sync(&view);
        assert_eq!(drafts.preset, *view.preset);
    }
}
