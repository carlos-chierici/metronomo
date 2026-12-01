//! Tabela de itens da tela 4: textos das linhas em cache, busca e as linhas visíveis.
//!
//! - Os textos de uma linha só são remontados quando o item daquela posição muda (id ou
//!   preset); a verificação por quadro é uma comparação, sem formatar nem calcular hash.
//! - A busca (e as linhas visíveis com os vizinhos) é refeita só quando o texto buscado
//!   ou alguma linha muda.
//! - O card do item selecionado lê os mesmos textos (resumo das rotinas, BPM, compasso e
//!   subdivisão) em vez de formatá-los de novo.
//! - Com busca ativa, ↑/↓ e o arrastar operam entre as linhas **visíveis**: o vizinho de
//!   uma linha é a linha visível anterior/seguinte, e o destino é o índice real dele.

use domain::poly::Pulses;
use domain::{ItemRef, Meter, PlaybackMode, Preset, Pulse, Setlist, SetlistLibrary, TimeSignature};
use egui::{Color32, FontId, Ui};

use crate::screens::routines::RoutineSummary;
use crate::theme::{Palette, bold, font};
use crate::widgets::rows::{ItemRow, ItemRowOutput};
use crate::widgets::table::{Cell, HEADER_SIZE};

/// Tamanho do texto das células da tabela de itens.
const CELL_SIZE: f32 = 13.0;

/// Textos de uma linha (e do card do item selecionado).
pub struct RowTexts {
    pub number: String,
    pub name: String,
    pub bpm: String,
    pub signature: String,
    pub sub: String,
    /// Resumo das rotinas ligadas (“Nenhuma rotina ligada” sem rotina), como no card do
    /// item.
    pub routines: String,
    /// Alguma rotina ligada (sem rotina, a linha da tabela deixa o resumo vazio).
    has_routines: bool,
    pub accessible: String,
    /// Rótulos (e dicas) de ↑/↓ com o nome do item.
    pub move_up: String,
    pub move_down: String,
}

impl RowTexts {
    fn of(index: usize, preset: &Preset) -> Self {
        let name = preset.display_name().to_owned();
        let summary = RoutineSummary::of(preset);
        let mut texts = Self {
            number: (index + 1).to_string(),
            move_up: ItemRow::move_label(&name, -1),
            move_down: ItemRow::move_label(&name, 1),
            name,
            bpm: preset.bpm.rounded().to_string(),
            signature: preset.measure().meter().label(),
            sub: preset.sub_label(),
            routines: summary.details(),
            has_routines: !summary.is_empty(),
            accessible: String::new(),
        };
        texts.accessible = Self::spoken(&texts, preset);
        texts
    }

    /// Texto lido pelo leitor de tela (U5-7): as unidades por extenso no lugar dos glifos
    /// da tabela (“120 BPM de semínima pontuada, compasso 6/8, Colcheias (3 por tempo)”);
    /// na polirritmia, a proporção.
    fn spoken(texts: &Self, preset: &Preset) -> String {
        let (number, name, bpm) = (&texts.number, &texts.name, &texts.bpm);
        let meter = preset.measure().meter();
        let signature = meter.signature().label();
        let mut spoken = match preset.mode {
            PlaybackMode::Meter => format!(
                "{number}. {name}, {bpm} BPM de {}, compasso {signature}, {}",
                meter.unit().name(),
                preset.subdivision_text().label,
            ),
            PlaybackMode::Poly => format!(
                "{number}. {name}, {bpm} BPM, compasso {signature}, polirritmia {}",
                texts.sub
            ),
        };
        // Sem rotina ligada, a frase termina no item (sem “, ” solto — U6-9).
        let routines = texts.table_routines();
        if !routines.is_empty() {
            spoken.push_str(", ");
            spoken.push_str(routines);
        }
        spoken
    }

    /// Resumo das rotinas na tabela: vazio sem rotina (o texto repetido só poluía).
    pub fn table_routines(&self) -> &str {
        if self.has_routines {
            &self.routines
        } else {
            ""
        }
    }

    /// Células na ordem das colunas (o resumo das rotinas fica sob o nome).
    pub fn cells(&self, p: &Palette, highlighted: bool) -> [Cell<'_>; 5] {
        let name = Cell {
            text: &self.name,
            font: bold(CELL_SIZE),
            color: if highlighted { p.accent_text } else { p.text },
            detail: Some(self.table_routines()),
        };
        [
            Cell::plain(&self.number, font(CELL_SIZE), p.text2),
            name,
            Cell::plain(&self.bpm, font(CELL_SIZE), p.text),
            Cell::plain(&self.signature, font(CELL_SIZE), p.text),
            Cell::plain(&self.sub, font(CELL_SIZE), p.text),
        ]
    }
}

/// Largura da coluna SUBDIV. (U6-8): o texto mais largo que ela pode mostrar na fonte das
/// células — os `symbol()` de todas as unidades do domain (“Semifusas”, “Semicolch.”) e a
/// maior proporção da polirritmia —, ou o título. Medida uma vez pela tela.
pub fn subdivision_column_width(ui: &Ui, title: &str) -> f32 {
    let cell = font(CELL_SIZE);
    let measure = |text: &str, font: FontId| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
            .size()
            .x
    };
    let units = TimeSignature::DENOMINATORS.iter().flat_map(|den| {
        Pulse::ALL.map(|pulse| Meter::new(TimeSignature::new(6, *den), pulse).unit())
    });
    let symbols = units.flat_map(|unit| {
        unit.subdivisions()
            .iter()
            .map(move |s| unit.subdivision_text(*s).symbol())
    });
    let widest_ratio = format!("{}:{}", Pulses::MAX, Pulses::MAX);
    symbols
        .map(|text| measure(text, cell.clone()))
        .chain([
            measure(&widest_ratio, cell.clone()),
            measure(title, font(HEADER_SIZE)),
        ])
        .fold(0.0, f32::max)
        .ceil()
}

/// Linha guardada: de que item (e com que preset) os textos saíram.
struct CachedRow {
    id: u64,
    preset: Preset,
    texts: RowTexts,
}

/// Modelo da tabela de itens do setlist selecionado.
#[derive(Default)]
pub struct ItemTable {
    setlist: Option<u64>,
    rows: Vec<CachedRow>,
    /// Muda quando alguma linha muda (invalida a busca).
    generation: u64,
    filter_key: Option<(u64, String)>,
    /// Linhas que passam pela busca, com os vizinhos visíveis (refeitas com a busca).
    visible: Vec<VisibleRow>,
}

impl ItemTable {
    /// Acompanha o setlist: remonta só as linhas cujo item mudou.
    pub fn sync(&mut self, setlist: &Setlist) {
        let mut changed = false;
        if self.setlist != Some(setlist.id) {
            self.setlist = Some(setlist.id);
            self.rows.clear();
            changed = true;
        }
        if self.rows.len() > setlist.items.len() {
            self.rows.truncate(setlist.items.len());
            changed = true;
        }
        for (index, item) in setlist.items.iter().enumerate() {
            let fresh = self
                .rows
                .get(index)
                .is_some_and(|row| row.id == item.id && row.preset == item.preset);
            if fresh {
                continue;
            }
            let row = CachedRow {
                id: item.id,
                preset: item.preset.clone(),
                texts: RowTexts::of(index, &item.preset),
            };
            if index < self.rows.len() {
                self.rows[index] = row;
            } else {
                self.rows.push(row);
            }
            changed = true;
        }
        if changed {
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Aplica a busca: refaz as linhas visíveis só quando a busca ou as linhas mudam
    /// (sem busca, todas). Lidas depois por [`Self::visible`].
    pub fn filter(&mut self, library: &SetlistLibrary, query: &str) {
        let query = query.trim();
        let fresh = self
            .filter_key
            .as_ref()
            .is_some_and(|(generation, q)| *generation == self.generation && q == query);
        if fresh {
            return;
        }
        let indices: Vec<usize> = match self.setlist {
            Some(id) if !query.is_empty() => {
                let found: Vec<u64> = library.search(id, query).iter().map(|i| i.id).collect();
                (0..self.rows.len())
                    .filter(|&i| found.contains(&self.rows[i].id))
                    .collect()
            }
            _ => (0..self.rows.len()).collect(),
        };
        self.visible = VisibleRow::list(&indices);
        self.filter_key = Some((self.generation, query.to_owned()));
    }

    /// As linhas visíveis da última [`Self::filter`] (índices reais e vizinhos).
    pub fn visible(&self) -> &[VisibleRow] {
        &self.visible
    }

    /// Textos da linha de índice real `index`.
    pub fn texts(&self, index: usize) -> Option<&RowTexts> {
        self.rows.get(index).map(|r| &r.texts)
    }

    /// Textos do item `id` (o card do item selecionado).
    pub fn texts_of(&self, id: u64) -> Option<&RowTexts> {
        self.rows.iter().find(|r| r.id == id).map(|r| &r.texts)
    }

    /// Geração dos textos (para os testes do cache).
    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// Uma linha visível: índice real e os vizinhos visíveis (índices reais).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleRow {
    pub index: usize,
    pub above: Option<usize>,
    pub below: Option<usize>,
}

impl VisibleRow {
    /// As linhas visíveis com os vizinhos de cada uma.
    pub fn list(visible: &[usize]) -> Vec<Self> {
        visible
            .iter()
            .enumerate()
            .map(|(k, &index)| Self {
                index,
                above: k.checked_sub(1).map(|j| visible[j]),
                below: visible.get(k + 1).copied(),
            })
            .collect()
    }
}

/// O que as linhas pediram neste quadro (aplicado depois do laço).
#[derive(Default, Debug, PartialEq, Eq)]
pub struct RowEvents {
    pub select: Option<u64>,
    pub load: Option<ItemRef>,
    /// (item, índice real de destino).
    pub move_to: Option<(u64, usize)>,
}

impl RowEvents {
    pub fn collect(&mut self, out: &ItemRowOutput, setlist: &Setlist, row: VisibleRow, r: ItemRef) {
        if out.response.clicked() {
            self.select = Some(r.item);
        }
        if out.response.double_clicked() {
            self.load = Some(r);
        }
        let neighbor = match out.step {
            Some(step) if step < 0 => row.above,
            Some(_) => row.below,
            None => None,
        };
        if let Some(to) = neighbor {
            self.move_to = Some((r.item, to));
        }
        // Soltar sobre a própria linha não é mover: um clique longo na linha vira arrasto e
        // é solto nela mesma (↑/↓ ficam ao lado das células e não passam por aqui).
        if let Some(moved) = out
            .dropped
            .filter(|from| *from != row.index)
            .and_then(|from| setlist.items.get(from))
        {
            self.move_to = Some((moved.id, row.index));
        }
    }
}

#[cfg(test)]
mod tests {
    use domain::{IdGenerator, Subdivision};

    use super::*;

    fn library(names: &[&str]) -> (SetlistLibrary, u64) {
        let mut ids = IdGenerator::new(3);
        let mut lib = SetlistLibrary::default();
        let s = lib.create_setlist("S", &mut ids);
        for n in names {
            lib.add_item(
                s,
                Preset::named(n, 100.0, 4, 4, Subdivision::Eighth),
                &mut ids,
            );
        }
        (lib, s)
    }

    #[test]
    fn texts_are_rebuilt_only_for_rows_that_changed() {
        let (mut lib, s) = library(&["Alfa", "Beta"]);
        let mut table = ItemTable::default();
        table.sync(lib.setlist(s).unwrap());
        let generation = table.generation();
        table.sync(lib.setlist(s).unwrap());
        assert_eq!(table.generation(), generation, "nada mudou: sem remontar");
        let first = lib.setlist(s).unwrap().items[0].id;
        lib.rename_item(
            ItemRef {
                setlist: s,
                item: first,
            },
            "Alfa 2",
        );
        table.sync(lib.setlist(s).unwrap());
        assert_ne!(table.generation(), generation);
        assert_eq!(table.texts(0).map(|t| t.name.as_str()), Some("Alfa 2"));
    }

    #[test]
    fn search_keeps_real_indices_and_visible_neighbors() {
        let (lib, s) = library(&["Alfa", "Beta", "Alfa 2", "Gama"]);
        let mut table = ItemTable::default();
        table.sync(lib.setlist(s).unwrap());
        table.filter(&lib, "alfa");
        let rows = table.visible();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            VisibleRow {
                index: 0,
                above: None,
                below: Some(2)
            }
        );
        assert_eq!(
            rows[1],
            VisibleRow {
                index: 2,
                above: Some(0),
                below: None
            }
        );
        table.filter(&lib, " ");
        assert_eq!(table.visible().len(), 4, "busca vazia mostra tudo");
    }

    /// As linhas visíveis ficam guardadas: refeitas só quando a busca ou as linhas mudam.
    #[test]
    fn visible_rows_are_kept_until_the_search_or_the_rows_change() {
        let (mut lib, s) = library(&["Alfa", "Beta"]);
        let mut table = ItemTable::default();
        table.sync(lib.setlist(s).unwrap());
        table.filter(&lib, "");
        let kept = table.visible().as_ptr();
        table.filter(&lib, "");
        assert_eq!(
            table.visible().as_ptr(),
            kept,
            "nada mudou: as mesmas linhas"
        );
        table.filter(&lib, "beta");
        assert_eq!(table.visible().len(), 1);
        let second = lib.setlist(s).unwrap().items[1].id;
        lib.rename_item(
            ItemRef {
                setlist: s,
                item: second,
            },
            "Gama",
        );
        table.sync(lib.setlist(s).unwrap());
        table.filter(&lib, "beta");
        assert!(table.visible().is_empty(), "linha mudou: busca refeita");
    }

    /// Os textos da linha servem à tabela e ao card do item: sem rotina, o card mostra o
    /// aviso e a tabela deixa vazio; ↑/↓ têm o nome do item.
    #[test]
    fn row_texts_serve_the_table_and_the_detail() {
        let (lib, s) = library(&["Alfa"]);
        let mut table = ItemTable::default();
        table.sync(lib.setlist(s).unwrap());
        let id = lib.setlist(s).unwrap().items[0].id;
        let texts = table.texts_of(id).unwrap();
        assert_eq!(texts.routines, RoutineSummary::NONE);
        assert_eq!(texts.table_routines(), "");
        assert_eq!(texts.bpm, "100");
        assert_eq!(texts.move_up, ItemRow::move_label("Alfa", -1));
        assert_eq!(texts.move_down, ItemRow::move_label("Alfa", 1));
        assert!(table.texts_of(id + 1000).is_none());
    }

    /// Tabela e detalhe do setlist dizem o pulso: “6/8 (♩.)” e o glifo das colcheias do
    /// tempo pontuado; o 6/8 na figura continua “6/8” (R1-5).
    #[test]
    fn row_texts_name_the_dotted_pulse() {
        let mut dotted = Preset::named("Seis", 60.0, 4, 4, domain::Subdivision::Quarter);
        dotted.choose_signature(domain::TimeSignature::new(6, 8));
        let texts = RowTexts::of(0, &dotted);
        assert_eq!(
            (texts.signature.as_str(), texts.sub.as_str()),
            ("6/8 (♩.)", "♪♪♪")
        );
        // O leitor de tela ouve as unidades por extenso, sem glifos (U5-7).
        assert_eq!(
            texts.accessible,
            "1. Seis, 60 BPM de semínima pontuada, compasso 6/8, Colcheias (3 por tempo)",
            "sem rotina, sem “, ” no fim (U6-9)"
        );
        assert!(!texts.accessible.contains('♩') && !texts.accessible.contains('♪'));
        let figure = Preset::named("Seis", 180.0, 6, 8, domain::Subdivision::Quarter);
        let texts = RowTexts::of(0, &figure);
        assert_eq!(texts.signature, "6/8");
        assert!(
            texts
                .accessible
                .contains("180 BPM de colcheia, compasso 6/8, Colcheia (1 por tempo)"),
            "{}",
            texts.accessible
        );
    }

    /// Com rotina ligada, o resumo dela fecha a frase (U6-9).
    #[test]
    fn spoken_row_ends_with_the_routines_only_when_there_are_any() {
        let mut preset = Preset::named("Escala", 90.0, 4, 4, domain::Subdivision::Quarter);
        preset.gap.enabled = true;
        let texts = RowTexts::of(0, &preset);
        let routines = texts.table_routines().to_owned();
        assert!(!routines.is_empty());
        assert!(
            texts.accessible.ends_with(&format!(", {routines}")),
            "{}",
            texts.accessible
        );
    }
}
