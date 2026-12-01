//! Setlists e biblioteca de presets.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Versioned;
use crate::lenient::{count_issues, lenient, lenient_vec, note_issue};
use crate::noun::Noun;
use crate::preset::Preset;
use crate::rhythm::Subdivision;
use crate::rng::XorShift64;
use crate::training::{FinishAction, GapBars, GapKind, RampMode};

/// Gerador de ids estáveis de 63 bits, aleatórios e verificados contra colisão.
#[derive(Clone, Debug)]
pub struct IdGenerator {
    rng: XorShift64,
}

impl IdGenerator {
    /// `seed` vem de fora (tempo + id do processo); o domínio não lê relógio.
    pub fn new(seed: u64) -> Self {
        Self {
            rng: XorShift64::new(seed ^ 0x9E37_79B9_7F4A_7C15 | 1),
        }
    }

    /// Próximo id (63 bits, ≠ 0) que não satisfaz `taken`.
    pub fn next_unique(&mut self, taken: impl Fn(u64) -> bool) -> u64 {
        loop {
            let id = self.rng.next_u64() & 0x7FFF_FFFF_FFFF_FFFF;
            if id != 0 && !taken(id) {
                return id;
            }
        }
    }
}

/// Id lido sem registrar problema: 0 marca “precisa de id” e o reparo conta uma vez só.
fn id_or_zero<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_u64().unwrap_or(0))
}

/// Nome dado a um setlist importado sem nome.
const IMPORTED_NAME: &str = "Setlist importado";

/// Nome do setlist de exemplo (primeira execução e “Restaurar exemplo”).
pub const SAMPLE_SETLIST: &str = "Rotina diária · Guitarra";

/// Referência estável a um item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemRef {
    pub setlist: u64,
    pub item: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetlistItem {
    /// 0 = ausente ou ilegível: a biblioteca atribui um id novo ao carregar.
    #[serde(default, deserialize_with = "id_or_zero")]
    pub id: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub preset: Preset,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setlist {
    /// 0 = ausente ou ilegível: a biblioteca atribui um id novo ao carregar.
    #[serde(default, deserialize_with = "id_or_zero")]
    pub id: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub name: String,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub items: Vec<SetlistItem>,
}

impl Setlist {
    pub fn item(&self, id: u64) -> Option<&SetlistItem> {
        self.items.iter().find(|i| i.id == id)
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.items.iter().position(|i| i.id == id)
    }
}

/// Conteúdo lido de um arquivo de importação, antes de entrar na biblioteca.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportParse {
    pub setlists: Vec<Setlist>,
    /// Entradas que não eram setlists (descartadas inteiras).
    pub ignored_setlists: usize,
    /// Itens ilegíveis descartados.
    pub ignored_items: usize,
    /// Valores inválidos trocados pelo padrão ou limitados à faixa.
    pub corrected: usize,
}

/// Resultado de uma importação.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub setlists: usize,
    pub items: usize,
    pub ignored_setlists: usize,
    pub ignored_items: usize,
    pub corrected: usize,
}

impl ImportReport {
    /// Resumo para o aviso, concordando em número (U7-12, E8-1): “1 setlist e 2 itens
    /// importados; 1 ignorado; 2 valores corrigidos.”
    pub fn summary(&self) -> String {
        let mut text = self.imported();
        let ignored = self.ignored_setlists + self.ignored_items;
        if ignored > 0 {
            text.push_str("; ");
            text.push_str(&Noun::new("ignorado", "ignorados").count(ignored));
        }
        if self.corrected > 0 {
            text.push_str("; ");
            text.push_str(
                &Noun::new("valor corrigido", "valores corrigidos").count(self.corrected),
            );
        }
        text.push('.');
        text
    }

    /// O que entrou, só com as contagens diferentes de zero: o particípio concorda com o
    /// substantivo citado (“1 setlist importado”, “2 itens importados”) e, com os dois
    /// coordenados, fica no plural (“1 setlist e 1 item importados”); sem nada,
    /// “Nenhum setlist importado”.
    fn imported(&self) -> String {
        const PARTICIPLE: Noun = Noun::new("importado", "importados");
        let setlists = Noun::new("setlist", "setlists").count(self.setlists);
        let items = Noun::new("item", "itens").count(self.items);
        match (self.setlists, self.items) {
            (0, 0) => "Nenhum setlist importado".to_owned(),
            (n, 0) => format!("{setlists} {}", PARTICIPLE.of(n)),
            (0, n) => format!("{items} {}", PARTICIPLE.of(n)),
            _ => format!("{setlists} e {items} {}", PARTICIPLE.plural()),
        }
    }
}

/// Todos os setlists do usuário (agregado). Os ids são únicos e diferentes de 0.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "LibraryFile")]
pub struct SetlistLibrary {
    setlists: Vec<Setlist>,
}

/// Forma gravada em arquivo (a versão do formato fica com o repositório).
#[derive(Default, Deserialize)]
#[serde(default)]
struct LibraryFile {
    #[serde(deserialize_with = "lenient_vec")]
    setlists: Vec<Setlist>,
}

impl From<LibraryFile> for SetlistLibrary {
    fn from(file: LibraryFile) -> Self {
        let mut lib = Self {
            setlists: file.setlists,
        };
        lib.repair_ids();
        lib
    }
}

impl Versioned for SetlistLibrary {
    const CURRENT_VERSION: u32 = 1;
}

impl SetlistLibrary {
    pub fn setlists(&self) -> &[Setlist] {
        &self.setlists
    }

    /// Ids ausentes (0) ou repetidos ganham ids novos; cada troca conta como correção.
    fn repair_ids(&mut self) {
        // Semente fixa basta: a unicidade é garantida pela verificação de uso.
        let mut ids = IdGenerator::new(0x5E71_157D);
        let mut seen = std::collections::HashSet::new();
        let mut needs_id = Vec::new();
        for (s, setlist) in self.setlists.iter().enumerate() {
            if setlist.id == 0 || !seen.insert(setlist.id) {
                needs_id.push((s, None));
            }
            for (i, item) in setlist.items.iter().enumerate() {
                if item.id == 0 || !seen.insert(item.id) {
                    needs_id.push((s, Some(i)));
                }
            }
        }
        for (s, item) in needs_id {
            note_issue();
            let id = ids.next_unique(|id| seen.contains(&id));
            seen.insert(id);
            match item {
                None => self.setlists[s].id = id,
                Some(i) => self.setlists[s].items[i].id = id,
            }
        }
    }

    pub fn setlist(&self, id: u64) -> Option<&Setlist> {
        self.setlists.iter().find(|s| s.id == id)
    }

    fn setlist_mut(&mut self, id: u64) -> Option<&mut Setlist> {
        self.setlists.iter_mut().find(|s| s.id == id)
    }

    /// O id já é usado por algum setlist ou item?
    pub fn is_id_taken(&self, id: u64) -> bool {
        self.setlists
            .iter()
            .any(|s| s.id == id || s.items.iter().any(|i| i.id == id))
    }

    fn new_id(&self, ids: &mut IdGenerator) -> u64 {
        ids.next_unique(|id| self.is_id_taken(id))
    }

    pub fn create_setlist(&mut self, name: &str, ids: &mut IdGenerator) -> u64 {
        let id = self.new_id(ids);
        let name = if name.trim().is_empty() {
            "Novo setlist"
        } else {
            name.trim()
        };
        self.setlists.push(Setlist {
            id,
            name: name.to_owned(),
            items: Vec::new(),
        });
        id
    }

    /// Devolve o setlist com esse nome, criando-o se não existir.
    pub fn ensure_setlist(&mut self, name: &str, ids: &mut IdGenerator) -> u64 {
        match self.setlists.iter().find(|s| s.name == name) {
            Some(s) => s.id,
            None => self.create_setlist(name, ids),
        }
    }

    pub fn rename_setlist(&mut self, id: u64, name: &str) -> bool {
        let name = name.trim();
        match self.setlist_mut(id) {
            Some(s) if !name.is_empty() => {
                s.name = name.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn delete_setlist(&mut self, id: u64) -> bool {
        let before = self.setlists.len();
        self.setlists.retain(|s| s.id != id);
        self.setlists.len() != before
    }

    pub fn item(&self, r: ItemRef) -> Option<&SetlistItem> {
        self.setlist(r.setlist)?.item(r.item)
    }

    fn item_mut(&mut self, r: ItemRef) -> Option<&mut SetlistItem> {
        self.setlist_mut(r.setlist)?
            .items
            .iter_mut()
            .find(|i| i.id == r.item)
    }

    pub fn add_item(
        &mut self,
        setlist: u64,
        preset: Preset,
        ids: &mut IdGenerator,
    ) -> Option<ItemRef> {
        let id = self.new_id(ids);
        let s = self.setlist_mut(setlist)?;
        s.items.push(SetlistItem { id, preset });
        Some(ItemRef { setlist, item: id })
    }

    pub fn update_item(&mut self, r: ItemRef, preset: Preset) -> bool {
        match self.item_mut(r) {
            Some(i) => {
                i.preset = preset;
                true
            }
            None => false,
        }
    }

    pub fn rename_item(&mut self, r: ItemRef, name: &str) -> bool {
        let name = name.trim();
        match self.item_mut(r) {
            Some(i) if !name.is_empty() => {
                i.preset.name = name.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn set_item_notes(&mut self, r: ItemRef, notes: &str) -> bool {
        match self.item_mut(r) {
            Some(i) => {
                i.preset.notes = notes.to_owned();
                true
            }
            None => false,
        }
    }

    pub fn duplicate_item(&mut self, r: ItemRef, ids: &mut IdGenerator) -> Option<ItemRef> {
        let id = self.new_id(ids);
        let s = self.setlist_mut(r.setlist)?;
        let index = s.index_of(r.item)?;
        let mut copy = s.items[index].clone();
        copy.id = id;
        copy.preset.name = format!("{} (cópia)", copy.preset.display_name());
        s.items.insert(index + 1, copy);
        Some(ItemRef {
            setlist: r.setlist,
            item: id,
        })
    }

    pub fn delete_item(&mut self, r: ItemRef) -> bool {
        let Some(s) = self.setlist_mut(r.setlist) else {
            return false;
        };
        let before = s.items.len();
        s.items.retain(|i| i.id != r.item);
        s.items.len() != before
    }

    /// Move o item para a posição `to` (limitada ao tamanho da lista).
    pub fn move_item(&mut self, r: ItemRef, to: usize) -> bool {
        let Some(s) = self.setlist_mut(r.setlist) else {
            return false;
        };
        let Some(from) = s.index_of(r.item) else {
            return false;
        };
        let to = to.min(s.items.len().saturating_sub(1));
        if from == to {
            return false;
        }
        let item = s.items.remove(from);
        s.items.insert(to, item);
        true
    }

    /// Posição (0-based) e total de itens do setlist.
    pub fn position(&self, r: ItemRef) -> Option<(usize, usize)> {
        let s = self.setlist(r.setlist)?;
        Some((s.index_of(r.item)?, s.items.len()))
    }

    /// Item vizinho (`delta` = −1 anterior, +1 próximo), sem dar a volta.
    pub fn neighbor(&self, r: ItemRef, delta: i32) -> Option<ItemRef> {
        let s = self.setlist(r.setlist)?;
        let index = i64::try_from(s.index_of(r.item)?).ok()? + i64::from(delta);
        let item = s.items.get(usize::try_from(index).ok()?)?;
        Some(ItemRef {
            setlist: r.setlist,
            item: item.id,
        })
    }

    /// Itens do setlist cujo nome contém `query` (sem diferenciar maiúsculas).
    pub fn search(&self, setlist: u64, query: &str) -> Vec<&SetlistItem> {
        let q = query.trim().to_lowercase();
        self.setlist(setlist)
            .map(|s| {
                s.items
                    .iter()
                    .filter(|i| q.is_empty() || i.preset.name.to_lowercase().contains(&q))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Interpreta um JSON importado: um setlist, uma lista de setlists ou um arquivo inteiro.
    /// Conta separadamente o que foi descartado e o que foi corrigido.
    pub fn parse_import(text: &str) -> Result<ImportParse, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let value: Value = serde_json::from_str(text).map_err(|e| format!("JSON inválido: {e}"))?;
        let list = match value {
            Value::Array(items) => items,
            Value::Object(mut map) if map.contains_key("setlists") => {
                match map.remove("setlists") {
                    Some(Value::Array(items)) => items,
                    _ => Vec::new(),
                }
            }
            Value::Object(map) => vec![Value::Object(map)],
            _ => return Err("o arquivo não contém setlists".to_owned()),
        };
        let mut parse = ImportParse::default();
        for entry in list {
            let Value::Object(mut map) = entry else {
                parse.ignored_setlists += 1;
                continue;
            };
            if !Self::looks_like_setlist(&map) {
                parse.ignored_setlists += 1;
                continue;
            }
            // Os ids importados são sempre trocados: não contam como correção.
            map.remove("id");
            let items = map.remove("items");
            let (setlist, corrected) =
                count_issues(|| serde_json::from_value::<Setlist>(Value::Object(map)));
            let Ok(mut setlist) = setlist else {
                parse.ignored_setlists += 1;
                continue;
            };
            if setlist.name.trim().is_empty() {
                setlist.name = IMPORTED_NAME.to_owned();
            }
            parse.corrected += corrected;
            match items {
                Some(Value::Array(items)) => {
                    for mut item in items {
                        if let Value::Object(fields) = &mut item {
                            fields.remove("id");
                        }
                        let (read, corrected) =
                            count_issues(|| serde_json::from_value::<SetlistItem>(item));
                        match read {
                            Ok(item) => {
                                parse.corrected += corrected;
                                setlist.items.push(item);
                            }
                            Err(_) => parse.ignored_items += 1,
                        }
                    }
                }
                None | Some(Value::Null) => {}
                Some(_) => parse.corrected += 1,
            }
            parse.setlists.push(setlist);
        }
        if parse.setlists.is_empty() {
            Err("nenhum setlist reconhecido no arquivo".to_owned())
        } else {
            Ok(parse)
        }
    }

    /// Um setlist só tem `id`, `name` e `items`, com nome (texto) ou itens (lista). Outros
    /// objetos (estado, configurações, presets soltos, que também têm `name`) não viram
    /// setlists vazios.
    fn looks_like_setlist(map: &serde_json::Map<String, Value>) -> bool {
        const KEYS: [&str; 3] = ["id", "name", "items"];
        map.keys().all(|k| KEYS.contains(&k.as_str()))
            && (map.get("name").is_some_and(Value::is_string)
                || map.get("items").is_some_and(Value::is_array))
    }

    /// Acrescenta setlists importados com ids novos.
    pub fn import(&mut self, parse: ImportParse, ids: &mut IdGenerator) -> ImportReport {
        let mut report = ImportReport {
            ignored_setlists: parse.ignored_setlists,
            ignored_items: parse.ignored_items,
            corrected: parse.corrected,
            ..ImportReport::default()
        };
        // Ids em uso montados uma vez (a verificação por id fica O(1)).
        let mut taken: std::collections::HashSet<u64> = self
            .setlists
            .iter()
            .flat_map(|s| std::iter::once(s.id).chain(s.items.iter().map(|i| i.id)))
            .collect();
        let mut fresh = |ids: &mut IdGenerator| {
            let id = ids.next_unique(|id| taken.contains(&id));
            taken.insert(id);
            id
        };
        for mut s in parse.setlists {
            s.id = fresh(ids);
            for item in &mut s.items {
                item.id = fresh(ids);
            }
            report.items += s.items.len();
            report.setlists += 1;
            self.setlists.push(s);
        }
        report
    }

    /// Biblioteca da primeira execução: só o setlist de exemplo.
    pub fn sample(ids: &mut IdGenerator) -> Self {
        let mut lib = Self::default();
        lib.add_sample(ids);
        lib
    }

    /// Acrescenta o setlist de exemplo ([`SAMPLE_SETLIST`]) como um setlist novo; devolve o
    /// id dele, ou `None` (sem duplicar) se já existe um setlist com esse nome.
    pub fn add_sample(&mut self, ids: &mut IdGenerator) -> Option<u64> {
        if self.setlists.iter().any(|s| s.name == SAMPLE_SETLIST) {
            return None;
        }
        let id = self.create_setlist(SAMPLE_SETLIST, ids);
        for preset in Self::sample_presets() {
            self.add_item(id, preset, ids);
        }
        Some(id)
    }

    /// Exercícios do setlist de exemplo.
    fn sample_presets() -> Vec<Preset> {
        let mut items = vec![
            Preset::named(
                "Aquecimento cromático 1-2-3-4",
                80.0,
                4,
                4,
                Subdivision::Sixteenth,
            ),
            Preset::named(
                "Legato — hammer-on e pull-off",
                90.0,
                4,
                4,
                Subdivision::Eighth,
            ),
            Preset::named(
                "Escala maior — 3 notas por corda",
                100.0,
                4,
                4,
                Subdivision::Triplet,
            ),
            Preset::named(
                "Palhetada alternada — semicolcheias",
                110.0,
                4,
                4,
                Subdivision::Sixteenth,
            ),
            Preset::named("Arpejos de tríade", 72.0, 3, 4, Subdivision::Eighth),
            // 12/8 contado em 4 tempos de ♩. com 3 colcheias (o shuffle), ♩. = 96.
            Preset::named("Shuffle blues", 96.0, 4, 4, Subdivision::Triplet),
            Preset::named("Riff em 7/8", 120.0, 7, 8, Subdivision::Quarter),
            Preset::named("Improviso livre", 90.0, 4, 4, Subdivision::Quarter),
        ];
        items[0].trainer.enabled = true;
        items[0].trainer.target = crate::tempo::Bpm::new(120.0);
        items[2].trainer.enabled = true;
        items[2].trainer.target = crate::tempo::Bpm::new(140.0);
        items[2].trainer.ramp = RampMode::Steps;
        items[2].trainer.on_finish = FinishAction::Hold;
        items[2].notes = "Subir 4 BPM só quando sair limpo duas vezes seguidas.".to_owned();
        items[3].gap.enabled = true;
        items[3].gap.play = GapBars::new(2);
        items[3].gap.mute = GapBars::new(2);
        items[3].gap.kind = GapKind::AllMuted;
        items[3].notes = "Manter o pulso no pé durante os compassos mudos.".to_owned();
        items[5].choose_signature(crate::TimeSignature::new(12, 8));
        items[5].random_mute = crate::training::RandomMute::new(20);
        items[7].timer.enabled = true;
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> (SetlistLibrary, IdGenerator, u64) {
        let mut ids = IdGenerator::new(42);
        let mut lib = SetlistLibrary::default();
        let s = lib.create_setlist("A", &mut ids);
        for n in ["um", "dois", "três"] {
            lib.add_item(
                s,
                Preset::named(n, 100.0, 4, 4, Subdivision::Eighth),
                &mut ids,
            );
        }
        (lib, ids, s)
    }

    #[test]
    fn ids_are_unique_and_stable_across_moves() {
        let (mut lib, _, s) = lib();
        let first = lib.setlist(s).unwrap().items[0].id;
        let r = ItemRef {
            setlist: s,
            item: first,
        };
        assert!(lib.move_item(r, 2));
        assert_eq!(lib.position(r), Some((2, 3)));
        assert_eq!(lib.item(r).unwrap().preset.name, "um");
    }

    #[test]
    fn neighbors_and_duplicate() {
        let (mut lib, mut ids, s) = lib();
        let items: Vec<u64> = lib.setlist(s).unwrap().items.iter().map(|i| i.id).collect();
        let r = ItemRef {
            setlist: s,
            item: items[1],
        };
        assert_eq!(lib.neighbor(r, 1).unwrap().item, items[2]);
        assert_eq!(lib.neighbor(r, -1).unwrap().item, items[0]);
        assert!(
            lib.neighbor(
                ItemRef {
                    setlist: s,
                    item: items[2]
                },
                1
            )
            .is_none()
        );
        let d = lib.duplicate_item(r, &mut ids).unwrap();
        assert_eq!(lib.position(d), Some((2, 4)));
        assert_ne!(d.item, r.item);
    }

    #[test]
    fn import_assigns_new_ids() {
        let (mut lib, mut ids, s) = lib();
        let exported = serde_json::to_string(lib.setlist(s).unwrap()).unwrap();
        let incoming = SetlistLibrary::parse_import(&exported).unwrap();
        let report = lib.import(incoming, &mut ids);
        assert_eq!(report.items, 3);
        assert_eq!(lib.setlists().len(), 2);
        let all: Vec<u64> = lib
            .setlists()
            .iter()
            .flat_map(|s| s.items.iter().map(|i| i.id))
            .collect();
        let mut dedup = all.clone();
        dedup.sort_unstable();
        dedup.dedup();
        assert_eq!(all.len(), dedup.len());
    }

    /// O pulso vai no JSON exportado e volta na importação; um setlist antigo (sem o
    /// campo) importa na figura sem contar correção (R1-6).
    #[test]
    fn import_keeps_the_pulse() {
        let (mut lib, mut ids, s) = lib();
        let mut dotted = Preset::named("6/8", 60.0, 4, 4, Subdivision::Eighth);
        dotted.choose_signature(crate::TimeSignature::new(6, 8));
        lib.add_item(s, dotted.clone(), &mut ids);
        let exported = serde_json::to_string(lib.setlist(s).unwrap()).unwrap();
        assert!(exported.contains(r#""pulse":"Dotted""#));
        let report = lib.import(SetlistLibrary::parse_import(&exported).unwrap(), &mut ids);
        assert_eq!((report.items, report.corrected), (4, 0));
        let imported = &lib.setlists()[1].items[3].preset;
        assert_eq!(imported, &dotted);
        assert_eq!(imported.measure().beats(), 2);
        let old =
            r#"{"name":"Antigo","items":[{"preset":{"measure":{"signature":{"num":6,"den":8}}}}]}"#;
        let parse = SetlistLibrary::parse_import(old).unwrap();
        let report = lib.import(parse, &mut ids);
        assert_eq!(report.corrected, 0);
        let old_item = &lib.setlists()[2].items[0].preset;
        assert_eq!(old_item.measure().pulse(), crate::Pulse::Figure);
        assert_eq!(old_item.measure().beats(), 6);
    }

    #[test]
    fn bad_items_are_dropped_on_read() {
        let json = r#"{"version":1,"setlists":[{"id":1,"name":"X","items":[{"id":2},"lixo",7]}]}"#;
        let (lib, issues) = count_issues(|| serde_json::from_str::<SetlistLibrary>(json).unwrap());
        assert_eq!(lib.setlists()[0].items.len(), 1);
        assert_eq!(issues, 2);
    }

    #[test]
    fn missing_or_duplicate_ids_are_repaired_without_losing_setlists() {
        let json = r#"{"setlists":[
            {"name":"Sem id","items":[{"preset":{"name":"a"}}]},
            {"id":"12","name":"Id em texto","items":[{"id":5},{"id":5}]},
            {"id":5,"name":"Repetido"}
        ]}"#;
        let (lib, issues) = count_issues(|| serde_json::from_str::<SetlistLibrary>(json).unwrap());
        assert_eq!(lib.setlists().len(), 3);
        let mut ids: Vec<u64> = lib
            .setlists()
            .iter()
            .flat_map(|s| std::iter::once(s.id).chain(s.items.iter().map(|i| i.id)))
            .collect();
        assert!(ids.iter().all(|id| *id != 0));
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "ids únicos");
        // Sem id, id em texto, item repetido e setlist repetido: uma correção cada.
        assert_eq!(issues, 5);
    }

    /// O resumo da importação concorda em número com 1 e com 2 (U7-12).
    #[test]
    fn import_summary_agrees_in_number() {
        let one = ImportReport {
            setlists: 1,
            items: 1,
            ignored_setlists: 1,
            ignored_items: 0,
            corrected: 1,
        };
        assert_eq!(
            one.summary(),
            "1 setlist e 1 item importados; 1 ignorado; 1 valor corrigido."
        );
        let two = ImportReport {
            setlists: 2,
            items: 2,
            ignored_setlists: 1,
            ignored_items: 1,
            corrected: 2,
        };
        assert_eq!(
            two.summary(),
            "2 setlists e 2 itens importados; 2 ignorados; 2 valores corrigidos."
        );
        assert_eq!(
            ImportReport::default().summary(),
            "Nenhum setlist importado."
        );
    }

    /// O particípio concorda com o que foi citado: um substantivo → o número dele; os
    /// dois coordenados → plural; zeros não são citados (E8-1).
    #[test]
    fn import_summary_participle_agrees_with_the_cited_nouns() {
        let report = |setlists, items| ImportReport {
            setlists,
            items,
            ..ImportReport::default()
        };
        assert_eq!(report(1, 0).summary(), "1 setlist importado.");
        assert_eq!(report(2, 0).summary(), "2 setlists importados.");
        assert_eq!(report(0, 1).summary(), "1 item importado.");
        assert_eq!(report(1, 1).summary(), "1 setlist e 1 item importados.");
        assert_eq!(report(2, 2).summary(), "2 setlists e 2 itens importados.");
        assert_eq!(report(0, 0).summary(), "Nenhum setlist importado.");
        let ignored = ImportReport {
            ignored_setlists: 1,
            ..report(0, 0)
        };
        assert_eq!(ignored.summary(), "Nenhum setlist importado; 1 ignorado.");
    }

    #[test]
    fn import_counts_ignored_and_corrected_separately() {
        let json = "\u{feff}[{\"id\":1,\"name\":\"A\",\"items\":[{\"preset\":{\"bpm\":999}},\"x\"]},\"lixo\",{\"name\":\"B\"}]";
        let parse = SetlistLibrary::parse_import(json).unwrap();
        assert_eq!(parse.setlists.len(), 2);
        assert_eq!((parse.ignored_setlists, parse.ignored_items), (1, 1));
        assert_eq!(parse.corrected, 1, "só o BPM fora da faixa");
        let (mut lib, mut ids, _) = lib();
        let report = lib.import(parse, &mut ids);
        assert_eq!((report.setlists, report.items), (2, 1));
        assert!(report.summary().contains("2 ignorado"));
    }

    #[test]
    fn other_app_files_are_not_imported_as_setlists() {
        let state = r#"{"version":1,"current":{"bpm":100},"screen":"metronome"}"#;
        assert!(SetlistLibrary::parse_import(state).is_err());
        let presets = r#"[{"bpm":90},{"bpm":100}]"#;
        assert!(SetlistLibrary::parse_import(presets).is_err());
        let parse = SetlistLibrary::parse_import(r#"[{"items":[]},{"bpm":1}]"#).unwrap();
        assert_eq!((parse.setlists.len(), parse.ignored_setlists), (1, 1));
        assert_eq!(parse.setlists[0].name, IMPORTED_NAME);
    }

    /// Um preset solto também tem `name`: com chaves fora de `id`/`name`/`items`, o objeto
    /// é ignorado (não vira um setlist vazio).
    #[test]
    fn named_objects_with_other_keys_are_not_setlists() {
        let json = r#"[{"name":"Preset solto","bpm":100,"measure":{}},{"id":3,"name":"Só nome"}]"#;
        let parse = SetlistLibrary::parse_import(json).unwrap();
        assert_eq!((parse.setlists.len(), parse.ignored_setlists), (1, 1));
        assert_eq!(parse.setlists[0].name, "Só nome");
        let preset =
            serde_json::to_string(&Preset::named("P", 90.0, 4, 4, Subdivision::Eighth)).unwrap();
        assert!(SetlistLibrary::parse_import(&preset).is_err());
    }

    #[test]
    fn imported_ids_are_not_counted_as_corrections() {
        let json = r#"{"id":"x","name":"A","items":[{"id":"y","preset":{"bpm":100}}]}"#;
        let parse = SetlistLibrary::parse_import(json).unwrap();
        assert_eq!(parse.corrected, 0);
    }

    #[test]
    fn id_generator_skips_taken_ids() {
        let mut probe = IdGenerator::new(9);
        let first = probe.next_unique(|_| false);
        let mut ids = IdGenerator::new(9);
        let id = ids.next_unique(|id| id == first);
        assert_ne!(id, first);
        assert_ne!(id, 0);
        assert!(id <= 0x7FFF_FFFF_FFFF_FFFF);
    }

    #[test]
    fn search_ignores_case() {
        let (lib, _, s) = lib();
        assert_eq!(lib.search(s, "DO").len(), 1);
        assert_eq!(lib.search(s, "").len(), 3);
    }

    #[test]
    fn sample_has_eight_items() {
        let mut ids = IdGenerator::new(1);
        let lib = SetlistLibrary::sample(&mut ids);
        assert_eq!(lib.setlists()[0].items.len(), 8);
        assert_eq!(lib.setlists()[0].name, SAMPLE_SETLIST);
    }

    /// O shuffle do exemplo é 12/8 pontuado, ♩. = 96, com 3 colcheias por tempo (E5-10).
    #[test]
    fn sample_shuffle_is_dotted_twelve_eight() {
        let mut ids = IdGenerator::new(1);
        let lib = SetlistLibrary::sample(&mut ids);
        let shuffle = &lib.setlists()[0].items[5].preset;
        assert_eq!(shuffle.name, "Shuffle blues");
        assert_eq!(shuffle.measure().meter().label(), "12/8 (♩.)");
        assert_eq!(
            (shuffle.bpm.value(), shuffle.sub()),
            (96.0, Subdivision::Triplet)
        );
        assert_eq!(shuffle.subdivision_text().label, "Colcheias (3 por tempo)");
        assert_eq!(shuffle.random_mute.get(), 20);
    }

    #[test]
    fn add_sample_recreates_it_once_with_fresh_ids() {
        let (mut lib, mut ids, s) = lib();
        let id = lib.add_sample(&mut ids).expect("exemplo novo");
        assert_ne!(id, s);
        let sample = lib.setlist(id).expect("setlist criado");
        assert_eq!(sample.name, SAMPLE_SETLIST);
        assert_eq!(sample.items.len(), 8);
        assert!(sample.items.iter().all(|i| i.id != 0));
        assert_eq!(lib.add_sample(&mut ids), None, "não duplica");
        assert_eq!(lib.setlists().len(), 2);
        // Excluído, pode ser restaurado de novo.
        assert!(lib.delete_setlist(id));
        assert!(lib.add_sample(&mut ids).is_some());
    }
}
