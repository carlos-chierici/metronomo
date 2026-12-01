//! Plural das contagens (U7-1, U7-12): regra única dos textos “1 compasso” / “2 compassos”
//! de todas as crates (avisos do domain, mensagens da infraestrutura, telas da ui) — o
//! singular só com 1 (“0 dias”, “1 dia”, “2 dias”), nunca “compasso(s)”.

use std::fmt::Display;

/// Um substantivo (ou uma locução: “compasso de contagem”, “rotina ligada”) no singular
/// e no plural.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noun {
    singular: &'static str,
    plural: &'static str,
}

impl Noun {
    pub const BAR: Self = Self::new("compasso", "compassos");
    /// O ciclo da polirritmia, que conta como compasso nas rotinas (E10-1, U11-3).
    pub const CYCLE: Self = Self::new("ciclo", "ciclos");

    pub const fn new(singular: &'static str, plural: &'static str) -> Self {
        Self { singular, plural }
    }

    /// A forma que concorda com `n`.
    pub fn of<T: PartialEq + From<u8>>(self, n: T) -> &'static str {
        if n == T::from(1) {
            self.singular
        } else {
            self.plural
        }
    }

    /// O plural, para concordar com mais de um substantivo coordenado (“1 setlist e
    /// 1 item importados”).
    pub const fn plural(self) -> &'static str {
        self.plural
    }

    /// “1 compasso”, “2 compassos”.
    pub fn count<T: Copy + Display + PartialEq + From<u8>>(self, n: T) -> String {
        format!("{n} {}", self.of(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn singular_only_with_one() {
        assert_eq!(Noun::BAR.count(1_u32), "1 compasso");
        assert_eq!(Noun::BAR.count(2_i32), "2 compassos");
        assert_eq!(Noun::BAR.count(0_usize), "0 compassos");
        assert_eq!(Noun::CYCLE.count(1_u32), "1 ciclo");
        assert_eq!(Noun::CYCLE.count(3_u32), "3 ciclos");
        let item = Noun::new("item", "itens");
        assert_eq!(item.of(1_u8), "item");
        assert_eq!(item.count(12_u16), "12 itens");
    }
}
