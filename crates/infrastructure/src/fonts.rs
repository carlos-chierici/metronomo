//! Fontes do sistema usadas pela interface.

use crate::paths::windows_dir;

/// Bytes das fontes do Windows usadas pela interface (as ausentes ficam `None`).
#[derive(Clone, Debug, Default)]
pub struct SystemFonts {
    pub regular: Option<Vec<u8>>,
    pub bold: Option<Vec<u8>>,
    pub symbol: Option<Vec<u8>>,
}

impl SystemFonts {
    pub fn load() -> Self {
        let dir = windows_dir().join("Fonts");
        let read = |name: &str| std::fs::read(dir.join(name)).ok();
        Self {
            regular: read("segoeui.ttf"),
            bold: read("segoeuib.ttf"),
            symbol: read("seguisym.ttf"),
        }
    }
}
