//! Linha do tempo dos segmentos: âncora `f64`, índice e comprimento.
//!
//! Cada segmento `i` começa em `âncora + i × len`; um tick de fração `f` cai em
//! `round(âncora + (i + f) × len)`. Trocar o comprimento cria uma nova âncora, sem acumular erro.

/// Posição dos segmentos no relógio do motor (em quadros).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Timeline {
    anchor: f64,
    index: u64,
    len: f64,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            anchor: 0.0,
            index: 0,
            len: 1.0,
        }
    }
}

impl Timeline {
    /// Primeiro segmento começando no quadro `frame`.
    pub fn starting_at(frame: u64, len: f64) -> Self {
        // Quadros cabem em f64 sem perda prática (< 2^53).
        #[allow(clippy::cast_precision_loss)]
        let anchor = frame as f64;
        Self {
            anchor,
            index: 0,
            len: valid_len(len),
        }
    }

    pub fn segment_start(&self) -> f64 {
        self.position(0.0)
    }

    pub fn segment_end(&self) -> f64 {
        self.position(1.0)
    }

    /// Posição (quadro fracionário) da fração `frac` do segmento corrente.
    pub fn position(&self, frac: f64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let i = self.index as f64;
        self.anchor + (i + frac) * self.len
    }

    /// Passa ao segmento seguinte, de comprimento `len`.
    pub fn advance(&mut self, len: f64) {
        let len = valid_len(len);
        if (len - self.len).abs() > 1e-9 {
            self.anchor = self.segment_end();
            self.index = 0;
            self.len = len;
        } else {
            self.index += 1;
        }
    }

    /// Muda o comprimento do segmento corrente no quadro `now`, preservando a fase:
    /// `φ = (agora − início)/len` e nova âncora `= agora − φ·len'`.
    pub fn retime(&mut self, now: u64, len: f64) {
        #[allow(clippy::cast_precision_loss)]
        let now = now as f64;
        let phi = ((now - self.segment_start()) / self.len).clamp(0.0, 1.0);
        let len = valid_len(len);
        self.anchor = now - phi * len;
        self.index = 0;
        self.len = len;
    }
}

/// Comprimento sempre finito e positivo (defesa contra divisão por zero).
fn valid_len(len: f64) -> f64 {
    if len.is_finite() && len > 0.0 {
        len
    } else {
        1.0
    }
}

/// Quadro inteiro de uma posição (arredondado; negativos e não finitos viram 0).
pub(crate) fn to_frame(position: f64) -> u64 {
    if position.is_finite() && position > 0.0 {
        // Posições são positivas e muito menores que u64::MAX.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let f = position.round() as u64;
        f
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_length_keeps_anchor_without_drift() {
        let mut t = Timeline::starting_at(100, 1000.0 / 3.0);
        for _ in 0..3000 {
            t.advance(1000.0 / 3.0);
        }
        assert_eq!(to_frame(t.segment_start()), 1_000_100);
    }

    #[test]
    fn new_length_anchors_at_segment_end() {
        let mut t = Timeline::starting_at(0, 100.0);
        t.advance(100.0);
        t.advance(50.0);
        assert_eq!((t.segment_start(), t.segment_end()), (200.0, 250.0));
    }

    #[test]
    fn retime_preserves_phase() {
        let mut t = Timeline::starting_at(0, 100.0);
        t.retime(25, 200.0);
        assert!((t.segment_start() - (-25.0)).abs() < 1e-9);
        assert!((t.segment_end() - 175.0).abs() < 1e-9);
        assert!((t.position(0.25) - 25.0).abs() < 1e-9);
    }

    #[test]
    fn invalid_lengths_are_replaced() {
        let t = Timeline::starting_at(0, f64::NAN);
        assert!((t.segment_end() - 1.0).abs() < 1e-12);
        assert_eq!(to_frame(-3.0), 0);
        assert_eq!(to_frame(f64::INFINITY), 0);
    }
}
