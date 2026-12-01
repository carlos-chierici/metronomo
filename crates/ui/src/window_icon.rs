//! Ícone da janela (64×64) gerado em código: quadrado âmbar com o metrônomo.

const SIZE: u32 = 64;
const CORNER: f32 = 14.0;
const STROKE: f32 = 2.6;
const AMBER: [u8; 4] = [0xFF, 0xB0, 0x20, 0xFF];
const INK: [u8; 4] = [0x1A, 0x12, 0x00, 0xFF];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

type Point = (f32, f32);

/// Traços do desenho (corpo trapezoidal e haste).
const LINES: [(Point, Point); 5] = [
    ((21.0, 56.0), (43.0, 56.0)),
    ((43.0, 56.0), (36.0, 8.0)),
    ((36.0, 8.0), (28.0, 8.0)),
    ((28.0, 8.0), (21.0, 56.0)),
    ((32.0, 43.0), (45.0, 19.0)),
];

/// Distância do ponto ao segmento `a`–`b`.
fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

/// O ponto cai dentro do quadrado de cantos arredondados?
fn inside_rounded_square(p: Point) -> bool {
    #[allow(clippy::cast_precision_loss)]
    let side = SIZE as f32;
    let cx = p.0.clamp(CORNER, side - CORNER);
    let cy = p.1.clamp(CORNER, side - CORNER);
    (p.0 - cx).powi(2) + (p.1 - cy).powi(2) <= CORNER * CORNER
}

/// Cor do pixel cujo centro é `p`.
fn pixel(p: Point) -> [u8; 4] {
    if !inside_rounded_square(p) {
        CLEAR
    } else if LINES
        .iter()
        .any(|(a, b)| segment_distance(p, *a, *b) < STROKE)
    {
        INK
    } else {
        AMBER
    }
}

/// Ícone da janela em RGBA.
pub fn window_icon() -> egui::IconData {
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            #[allow(clippy::cast_precision_loss)]
            let center = (x as f32 + 0.5, y as f32 + 0.5);
            rgba.extend_from_slice(&pixel(center));
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_transparent_corners_and_ink_strokes() {
        let icon = window_icon();
        assert_eq!(icon.rgba.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(&icon.rgba[0..4], &CLEAR, "canto transparente");
        assert_eq!(pixel((32.0, 56.0)), INK, "base do metrônomo");
        assert_eq!(pixel((10.0, 32.0)), AMBER, "fundo âmbar");
    }
}
