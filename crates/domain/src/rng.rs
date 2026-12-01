//! Gerador pseudoaleatório xorshift64: sem alocação e determinístico com a semente.
//!
//! Usado pelos ids do setlist e, no engine, pelo silêncio aleatório e pela síntese.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XorShift64 {
    state: u64,
}

impl XorShift64 {
    /// Estado inicial quando a semente é 0 (o xorshift ficaria preso em 0).
    const ZERO_SEED: u64 = 0x2545_F491_4F6C_DD1D;

    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { Self::ZERO_SEED } else { seed },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// Número uniforme em [0, 1), com 53 bits de mantissa.
    pub fn next_f64(&mut self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let v = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        v
    }

    /// Número uniforme em [−1, 1).
    pub fn next_signed(&mut self) -> f32 {
        #[allow(clippy::cast_possible_truncation)]
        let v = (self.next_f64() * 2.0 - 1.0) as f32;
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_in_range() {
        let (mut a, mut b) = (XorShift64::new(7), XorShift64::new(7));
        for _ in 0..1000 {
            let v = a.next_f64();
            assert_eq!(v.to_bits(), b.next_f64().to_bits());
            assert!((0.0..1.0).contains(&v));
            let s = a.next_signed();
            assert_eq!(s.to_bits(), b.next_signed().to_bits());
            assert!((-1.0..1.0).contains(&s));
        }
        assert_ne!(XorShift64::new(0).next_u64(), 0);
    }
}
