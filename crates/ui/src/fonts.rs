//! Fontes: Segoe UI (normal e negrito) e Segoe UI Symbol (♩ ♪ ♫ ♬), com reserva no padrão do egui.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// Bytes das fontes lidas pela raiz de composição (as ausentes ficam `None`).
#[derive(Clone, Debug, Default)]
pub struct FontBytes {
    pub regular: Option<Vec<u8>>,
    pub bold: Option<Vec<u8>>,
    pub symbol: Option<Vec<u8>>,
}

pub struct FontLoader;

impl FontLoader {
    pub fn install(ctx: &egui::Context, fonts: FontBytes) {
        let mut defs = FontDefinitions::default();
        let base: Vec<String> = defs
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        let mut add = |name: &str, bytes: Option<Vec<u8>>| -> Option<String> {
            let bytes = bytes?;
            defs.font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            Some(name.to_owned())
        };
        let regular = add("segoe", fonts.regular);
        let bold = add("segoe-bold", fonts.bold);
        let symbol = add("segoe-symbol", fonts.symbol);

        let mut proportional: Vec<String> = regular.iter().cloned().collect();
        proportional.extend(base.iter().cloned());
        proportional.extend(symbol.iter().cloned());
        let mut bold_family: Vec<String> = bold.or(regular).into_iter().collect();
        bold_family.extend(base);
        bold_family.extend(symbol.iter().cloned());
        if let Some(mono) = defs.families.get_mut(&FontFamily::Monospace) {
            mono.extend(symbol);
        }
        defs.families.insert(FontFamily::Proportional, proportional);
        defs.families
            .insert(crate::theme::bold_family(), bold_family);
        ctx.set_fonts(defs);
    }
}
