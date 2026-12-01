//! Textos da unidade do tempo e das subdivisões, derivados da escada das figuras
//! ([`NoteValue`]) pela regra do músico e guardados numa tabela montada uma vez (as telas
//! leem textos `'static` a cada quadro, sem alocar).
//!
//! Regra das subdivisões:
//! - pulso na figura: 1, 2 e 4 por tempo são a figura dividida 0, 1 e 2 vezes (unidade /8:
//!   “Colcheia”, “Semicolcheias”, “Fusas”; /2: “Mínima”, “Semínimas”, “Colcheias”); o
//!   swing é a metade da figura “com swing”; 3, 5, 6 e 7 são “Tercinas”, “Quintinas”,
//!   “Sextinas” e “Septinas”;
//! - pulso pontuado: 1 por tempo é a própria unidade pontuada (♩.), 3 é a figura do
//!   denominador e 6 a metade dela (no /16: semicolcheias e fusas, sem os glifos “3” e “6”,
//!   que pareceriam tercina e sextina).
//!
//! Glifos: 1 nota por tempo usa o glifo de nota simples (♩, ♪) e 3 no pontuado repete essa
//! nota (♪♪♪); 2 e 4 por tempo usam as notas ligadas (♫, ♬) e 6 no pontuado repete o par
//! ligado (♬♬♬ = 3 pares de semicolcheias). O ♬ não é nota simples: 1 semicolcheia por
//! tempo e 3 semicolcheias no /16 pontuado ficam sem glifo. Sem glifo garantido (mínima,
//! fusa, semifusa, semicolcheia simples) o texto não tem glifo (`SubdivisionText::glyph`
//! = `None`) e as telas mostram só o nome curto (`SubdivisionText::symbol`). O swing também
//! não tem glifo: “Sw” não é um símbolo musical, e o nome “Swing” já diz.
//!
//! O nome completo fica no singular com 1 por tempo (“Semínima (1 por tempo)”, “Semínima
//! pontuada (1 por tempo)”), sem glifo: é o texto da dica e do leitor de tela.

use std::sync::LazyLock;

use crate::meter::BeatUnit;
use crate::notation::NoteValue;
use crate::rhythm::Subdivision;

/// Textos de uma subdivisão para o músico, conforme a unidade do tempo (em 6/8 pontuado,
/// 3 por tempo são colcheias, não tercinas).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubdivisionText {
    /// Glifo grande do chip e da coluna do setlist (`None` sem glifo na fonte de símbolos:
    /// a tela mostra só o nome curto, uma vez).
    pub glyph: Option<&'static str>,
    /// Nome curto (embaixo do glifo).
    pub short: &'static str,
    /// Nome completo (dica e leitor de tela).
    pub label: &'static str,
}

impl SubdivisionText {
    /// O glifo, ou o nome curto quando não há glifo (coluna do setlist, compacto).
    pub fn symbol(&self) -> &'static str {
        self.glyph.unwrap_or(self.short)
    }
}

/// Textos de uma subdivisão, guardados na tabela.
#[derive(Debug)]
struct StoredText {
    glyph: Option<String>,
    short: String,
    label: String,
}

impl StoredText {
    fn new(glyph: Option<String>, short: impl Into<String>, label: String) -> Self {
        Self {
            glyph,
            short: short.into(),
            label,
        }
    }

    /// `count` notas do valor `value` por tempo (nome no singular com 1 por tempo).
    fn notes(value: NoteValue, count: u8, glyph: Option<String>) -> Self {
        let plural = count > 1;
        let name = if plural { value.plural() } else { value.name() };
        Self::new(
            glyph,
            value.short(plural),
            per_beat(&capitalized(name), count),
        )
    }

    /// Textos emprestados da tabela (que é `static`: valem pelo programa inteiro).
    fn view(&'static self) -> SubdivisionText {
        SubdivisionText {
            glyph: self.glyph.as_deref(),
            short: &self.short,
            label: &self.label,
        }
    }
}

/// Textos de uma unidade do tempo e das subdivisões que valem nela.
#[derive(Debug)]
pub(crate) struct UnitTexts {
    /// A unidade destes textos (decide a subdivisão que vale nela, `BeatUnit::fit`).
    unit: BeatUnit,
    name: String,
    glyph: Option<String>,
    symbol: String,
    label: String,
    choice_label: String,
    beat_line: String,
    /// Na ordem do seletor (`BeatUnit::subdivisions`).
    subs: Vec<(Subdivision, StoredText)>,
}

/// Uma entrada por unidade (4 figuras e as 2 pontuadas), montadas pela regra.
static TABLE: LazyLock<Vec<UnitTexts>> =
    LazyLock::new(|| BeatUnit::ALL.into_iter().map(UnitTexts::derive).collect());

impl UnitTexts {
    pub(crate) fn of(unit: BeatUnit) -> &'static Self {
        &TABLE[unit.index()]
    }

    fn derive(unit: BeatUnit) -> Self {
        let note = unit.note();
        let dotted = unit.is_dotted();
        let name = if dotted {
            format!("{} pontuada", note.name())
        } else {
            note.name().to_owned()
        };
        let glyph = note.glyph().map(|g| {
            if dotted {
                format!("{g}.")
            } else {
                g.to_owned()
            }
        });
        let symbol = glyph.clone().unwrap_or_else(|| name.clone());
        let (label, choice_label) = match &glyph {
            Some(g) => (format!("{g} ({name})"), format!("{g} {name}")),
            None => (name.clone(), name.clone()),
        };
        let what = if dotted { "Cada tempo" } else { "Cada clique" };
        let beat_line = format!("{what} = {label}");
        let subs = unit
            .subdivisions()
            .iter()
            .map(|sub| {
                (
                    *sub,
                    Self::subdivision_rule(unit, *sub, glyph.as_deref(), &name),
                )
            })
            .collect();
        Self {
            unit,
            name,
            glyph,
            symbol,
            label,
            choice_label,
            beat_line,
            subs,
        }
    }

    /// A regra das subdivisões (cabeçalho do módulo).
    /// `glyph` e `name` são os da unidade (o pontuado com 1 por tempo é ela mesma).
    fn subdivision_rule(
        unit: BeatUnit,
        sub: Subdivision,
        glyph: Option<&str>,
        name: &str,
    ) -> StoredText {
        let figure = unit.figure().note();
        let count = sub.count();
        if unit.is_dotted() {
            return match sub {
                Subdivision::Triplet => {
                    StoredText::notes(figure, count, figure.single_glyph().map(|g| g.repeat(3)))
                }
                Subdivision::Sextuplet => {
                    let half = figure.divided(1);
                    StoredText::notes(half, count, half.group_glyph().map(|g| g.repeat(3)))
                }
                _ => StoredText::new(
                    glyph.map(str::to_owned),
                    format!("{} pont.", unit.note().abbr()),
                    per_beat(&capitalized(name), count),
                ),
            };
        }
        let divided = |times| figure.divided(times);
        match sub {
            Subdivision::Quarter => {
                StoredText::notes(figure, count, figure.single_glyph().map(str::to_owned))
            }
            Subdivision::Eighth => StoredText::notes(
                divided(1),
                count,
                divided(1).group_glyph().map(str::to_owned),
            ),
            Subdivision::Sixteenth => StoredText::notes(
                divided(2),
                count,
                divided(2).group_glyph().map(str::to_owned),
            ),
            Subdivision::Swing => StoredText::new(
                None,
                "Swing",
                format!("{} com swing", capitalized(divided(1).plural())),
            ),
            Subdivision::Triplet
            | Subdivision::Quintuplet
            | Subdivision::Sextuplet
            | Subdivision::Septuplet => {
                let short = match count {
                    3 => "Tercinas",
                    5 => "Quintinas",
                    6 => "Sextinas",
                    _ => "Septinas",
                };
                StoredText::new(Some(count.to_string()), short, per_beat(short, count))
            }
        }
    }

    pub(crate) fn name(&'static self) -> &'static str {
        &self.name
    }

    pub(crate) fn glyph(&'static self) -> Option<&'static str> {
        self.glyph.as_deref()
    }

    pub(crate) fn symbol(&'static self) -> &'static str {
        &self.symbol
    }

    pub(crate) fn label(&'static self) -> &'static str {
        &self.label
    }

    pub(crate) fn choice_label(&'static self) -> &'static str {
        &self.choice_label
    }

    pub(crate) fn beat_line(&'static self) -> &'static str {
        &self.beat_line
    }

    /// Textos de uma subdivisão nesta unidade: a que não vale aqui usa a padrão da unidade
    /// (`BeatUnit::fit`, a mesma regra do preset).
    pub(crate) fn subdivision(&'static self, sub: Subdivision) -> SubdivisionText {
        let sub = self.unit.fit(sub);
        self.subs
            .iter()
            .find(|(s, _)| *s == sub)
            .map_or(EMPTY, |(_, text)| text.view())
    }
}

/// Só se a subdivisão de `BeatUnit::fit` faltasse na tabela (não acontece: a tabela tem
/// todas as de `BeatUnit::subdivisions`, e a padrão está entre elas).
const EMPTY: SubdivisionText = SubdivisionText {
    glyph: None,
    short: "",
    label: "",
};

/// Nome completo de uma subdivisão: “Colcheias (3 por tempo)”.
fn per_beat(name: &str, count: u8) -> String {
    format!("{name} ({count} por tempo)")
}

/// Inicial maiúscula (“semicolcheias” → “Semicolcheias”).
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
