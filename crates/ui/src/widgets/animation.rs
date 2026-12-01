//! Animação dos flashes (regra única do brilho): os indicadores de tempo, os anéis e a
//! grade da polirritmia e o pisca-borda usam estas funções. Módulo neutro: `beat`, `charts`
//! e `chrome` dependem dele, e ele de nenhum widget (U9-11).

use std::time::Instant;

use application::view::Flash;

/// Brilho (1 → 0) nos primeiros `secs` segundos depois de `at` (0 antes de `at`).
///
/// Função única de brilho: flashes de tempo, pulsos e o pisca-borda usam esta.
pub fn glow(at: Option<Instant>, now: Instant, secs: f32) -> f32 {
    at.map_or(0.0, |at| {
        if now < at {
            0.0
        } else {
            (1.0 - now.saturating_duration_since(at).as_secs_f32() / secs).clamp(0.0, 1.0)
        }
    })
}

/// Instante do flash, se houver.
pub fn flash_at(flash: Option<&Flash>) -> Option<Instant> {
    flash.map(|f| f.at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glow_fades_and_is_zero_before_the_flash() {
        let t0 = Instant::now();
        assert!((glow(Some(t0), t0, 0.12) - 1.0).abs() < f32::EPSILON);
        assert!(glow(Some(t0 + std::time::Duration::from_secs(1)), t0, 0.12).abs() < f32::EPSILON);
        assert!(glow(None, t0, 0.12).abs() < f32::EPSILON);
    }
}
