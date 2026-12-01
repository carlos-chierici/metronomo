//! `SettingsService`: dono das configurações e do cache de dispositivos (só memória).

use domain::AppSettings;

use crate::ports::OutputDevice;

pub(crate) struct SettingsService {
    settings: AppSettings,
    /// Muda a cada troca das configurações (as telas ressincronizam o rascunho por ela).
    version: u64,
    devices: Vec<OutputDevice>,
}

impl SettingsService {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            settings,
            version: 1,
            devices: Vec::new(),
        }
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// Substitui as configurações; devolve as anteriores se mudaram.
    pub fn replace(&mut self, next: AppSettings) -> Option<AppSettings> {
        if next == self.settings {
            return None;
        }
        self.version += 1;
        Some(std::mem::replace(&mut self.settings, next))
    }

    /// Cache da enumeração (cara) de dispositivos.
    pub fn devices(&self) -> &[OutputDevice] {
        &self.devices
    }

    pub fn set_devices(&mut self, devices: Vec<OutputDevice>) {
        self.devices = devices;
    }
}
