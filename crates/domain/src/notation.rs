//! Figuras musicais: a escada dos valores de nota (mínima → semifusa), com nomes e glifos,
//! e a figura do denominador do compasso. Fonte única dos nomes das figuras: a unidade do
//! tempo, o pulso e as subdivisões derivam os seus daqui.

use crate::meter::TimeSignature;

/// Valor de nota na escada das figuras: cada degrau vale metade do anterior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NoteValue {
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    SixtyFourth,
}

/// Textos de um valor de nota.
struct Names {
    name: &'static str,
    plural: &'static str,
    /// Nome curto com inicial maiúscula (chips), no singular e no plural.
    short: &'static str,
    short_plural: &'static str,
    /// Abreviação usada no nome curto do pontuado (“Semín. pont.”).
    abbr: &'static str,
    /// Glifo que representa o valor como unidade (legenda “♬ = 120”, “♩ (semínima)”): o
    /// da semicolcheia é o ♬, que desenha duas ligadas, por convenção (a fonte não tem a
    /// semicolcheia simples). Mínima, fusa e semifusa não têm glifo garantido.
    glyph: Option<&'static str>,
    /// Uma nota simples, que pode ser repetida para mostrar várias (♪♪♪ = 3 colcheias): só
    /// a semínima e a colcheia (o ♬ são duas semicolcheias e não se repete como uma).
    single: Option<&'static str>,
    /// Notas ligadas desse valor (♫ colcheias, ♬ semicolcheias).
    group: Option<&'static str>,
}

impl NoteValue {
    /// Do maior para o menor valor.
    const LADDER: [Self; 6] = [
        Self::Half,
        Self::Quarter,
        Self::Eighth,
        Self::Sixteenth,
        Self::ThirtySecond,
        Self::SixtyFourth,
    ];

    const fn names(self) -> Names {
        match self {
            Self::Half => Names {
                name: "mínima",
                plural: "mínimas",
                short: "Mínima",
                short_plural: "Mínimas",
                abbr: "Mín.",
                glyph: None,
                single: None,
                group: None,
            },
            Self::Quarter => Names {
                name: "semínima",
                plural: "semínimas",
                short: "Semínima",
                short_plural: "Semínimas",
                abbr: "Semín.",
                glyph: Some("♩"),
                single: Some("♩"),
                group: Some("♩♩"),
            },
            Self::Eighth => Names {
                name: "colcheia",
                plural: "colcheias",
                short: "Colcheia",
                short_plural: "Colcheias",
                abbr: "Colch.",
                glyph: Some("♪"),
                single: Some("♪"),
                group: Some("♫"),
            },
            Self::Sixteenth => Names {
                name: "semicolcheia",
                plural: "semicolcheias",
                short: "Semicolch.",
                short_plural: "Semicolch.",
                abbr: "Semicolch.",
                glyph: Some("♬"),
                single: None,
                group: Some("♬"),
            },
            Self::ThirtySecond => Names {
                name: "fusa",
                plural: "fusas",
                short: "Fusa",
                short_plural: "Fusas",
                abbr: "Fusa",
                glyph: None,
                single: None,
                group: None,
            },
            Self::SixtyFourth => Names {
                name: "semifusa",
                plural: "semifusas",
                short: "Semifusa",
                short_plural: "Semifusas",
                abbr: "Semifusa",
                glyph: None,
                single: None,
                group: None,
            },
        }
    }

    pub(crate) fn name(self) -> &'static str {
        self.names().name
    }

    /// Nome no plural (“3 colcheias”).
    pub(crate) fn plural(self) -> &'static str {
        self.names().plural
    }

    /// Nome curto com inicial maiúscula: `plural` escolhe “Colcheias” em vez de “Colcheia”.
    pub(crate) fn short(self, plural: bool) -> &'static str {
        let names = self.names();
        if plural {
            names.short_plural
        } else {
            names.short
        }
    }

    pub(crate) fn abbr(self) -> &'static str {
        self.names().abbr
    }

    /// Glifo do valor como unidade do tempo (o ♬ da semicolcheia desenha duas ligadas;
    /// para repetir notas, [`Self::single_glyph`]).
    pub(crate) fn glyph(self) -> Option<&'static str> {
        self.names().glyph
    }

    /// Glifo de uma nota simples, repetível (♪ → ♪♪♪); `None` na semicolcheia.
    pub(crate) fn single_glyph(self) -> Option<&'static str> {
        self.names().single
    }

    /// Glifo de notas ligadas deste valor (subdivisões: ♫, ♬).
    pub(crate) fn group_glyph(self) -> Option<&'static str> {
        self.names().group
    }

    fn step(self) -> usize {
        Self::LADDER.iter().position(|v| *v == self).unwrap_or(0)
    }

    /// O valor dividido por 2 `times` vezes (parando na semifusa).
    pub(crate) fn divided(self, times: usize) -> Self {
        Self::LADDER[(self.step() + times).min(Self::LADDER.len() - 1)]
    }

    /// O dobro do valor (parando na mínima): a figura que, pontuada, soma 3 desta.
    pub(crate) fn doubled(self) -> Self {
        Self::LADDER[self.step().saturating_sub(1)]
    }
}

/// Figura do clique: o denominador do compasso diz que nota vale cada clique (o BPM é
/// sempre de cliques por minuto dessa figura, com o pulso na figura) e se o agrupamento é
/// de figuras rápidas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Figure {
    Half,
    Quarter,
    Eighth,
    Sixteenth,
}

impl Figure {
    /// Figura do denominador, com a mesma regra de ajuste de `TimeSignature::new` (um
    /// denominador inválido vale o válido mais próximo: 6 → semínima).
    pub(crate) fn of(den: u8) -> Self {
        match TimeSignature::new(1, den).den() {
            2 => Self::Half,
            4 => Self::Quarter,
            8 => Self::Eighth,
            // Depois do ajuste só resta 16.
            _ => Self::Sixteenth,
        }
    }

    /// O valor de nota desta figura na escada (nomes e glifos vêm dele).
    pub(crate) fn note(self) -> NoteValue {
        match self {
            Self::Half => NoteValue::Half,
            Self::Quarter => NoteValue::Quarter,
            Self::Eighth => NoteValue::Eighth,
            Self::Sixteenth => NoteValue::Sixteenth,
        }
    }

    /// Colcheia e semicolcheia: agrupamento em 2 e 3; mínima e semínima: em 3 e 4.
    pub(crate) fn is_fast(self) -> bool {
        matches!(self, Self::Eighth | Self::Sixteenth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A escada desce e sobe um degrau por vez e para nas pontas.
    #[test]
    fn ladder_halves_and_doubles() {
        assert_eq!(NoteValue::Quarter.divided(1), NoteValue::Eighth);
        assert_eq!(NoteValue::Eighth.divided(2), NoteValue::ThirtySecond);
        assert_eq!(NoteValue::Sixteenth.divided(9), NoteValue::SixtyFourth);
        assert_eq!(NoteValue::Eighth.doubled(), NoteValue::Quarter);
        assert_eq!(NoteValue::Half.doubled(), NoteValue::Half);
        assert_eq!(
            (
                NoteValue::ThirtySecond.name(),
                NoteValue::ThirtySecond.plural()
            ),
            ("fusa", "fusas")
        );
        assert_eq!(NoteValue::Sixteenth.short(true), "Semicolch.");
        assert_eq!(NoteValue::Eighth.group_glyph(), Some("♫"));
        assert_eq!(NoteValue::Half.glyph(), None);
    }

    /// O ♬ representa a semicolcheia como unidade, mas não é uma nota simples: repetido
    /// diria o dobro de notas (E6-4).
    #[test]
    fn sixteenth_glyph_is_not_a_single_note() {
        assert_eq!(NoteValue::Sixteenth.glyph(), Some("♬"));
        assert_eq!(NoteValue::Sixteenth.single_glyph(), None);
        assert_eq!(NoteValue::Eighth.single_glyph(), Some("♪"));
        assert_eq!(NoteValue::Quarter.single_glyph(), Some("♩"));
        assert_eq!(NoteValue::Half.single_glyph(), None);
    }

    /// A figura de um denominador segue o mesmo ajuste do compasso (6 → semínima).
    #[test]
    fn figure_uses_the_time_signature_rule() {
        for den in 0..=u8::MAX {
            assert_eq!(
                Figure::of(den),
                TimeSignature::new(4, den).figure(),
                "{den}"
            );
        }
        assert_eq!(Figure::of(6), Figure::Quarter);
        assert_eq!(TimeSignature::new(3, 6).den(), 4);
        assert_eq!(Figure::of(12), Figure::Eighth);
        assert!(Figure::Sixteenth.is_fast() && !Figure::Quarter.is_fast());
        assert_eq!(Figure::Sixteenth.note().name(), "semicolcheia");
    }
}
