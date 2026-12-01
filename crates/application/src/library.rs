//! `LibraryService`: dono dos setlists e do item carregado (só memória; a gravação é do
//! `PersistenceCoordinator`).

use domain::{
    IdGenerator, ImportParse, ImportReport, ItemRef, Preset, Setlist, SetlistItem, SetlistLibrary,
};

/// Setlist onde caem os presets salvos sem destino.
pub const MY_PRESETS: &str = "Meus presets";

/// Acrescenta o setlist de exemplo com a contagem de “presets novos” (`count_in`); `None`
/// se já existe um setlist com o nome dele (não duplica).
pub(crate) fn add_sample_setlist(
    library: &mut SetlistLibrary,
    ids: &mut IdGenerator,
    count_in: bool,
) -> Option<u64> {
    let id = library.add_sample(ids)?;
    let items: Vec<(ItemRef, Preset)> = library
        .setlist(id)
        .map(|s| {
            s.items
                .iter()
                .map(|i| {
                    let mut preset = i.preset.clone();
                    preset.count_in = count_in;
                    (
                        ItemRef {
                            setlist: id,
                            item: i.id,
                        },
                        preset,
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for (r, preset) in items {
        library.update_item(r, preset);
    }
    Some(id)
}

pub(crate) struct LibraryService {
    library: SetlistLibrary,
    ids: IdGenerator,
    loaded: Option<ItemRef>,
    /// Item carregado do `state.json` que não está na biblioteca da memória: o `Startup` só
    /// o mantém com o `setlists.json` sem leitura do disco e protegido (A11-2). Não é
    /// carregado, mas continua no estado gravado ([`Self::saved_loaded`]) até o usuário
    /// carregar ou sair de um item.
    unresolved: Option<ItemRef>,
}

impl LibraryService {
    /// `loaded` é o item carregado que o `Startup` manteve no estado (a regra de quando
    /// ele sai é dele): fica carregado se existe na biblioteca, ou só no estado gravado.
    pub fn new(library: SetlistLibrary, ids: IdGenerator, loaded: Option<ItemRef>) -> Self {
        let (loaded, unresolved) = match loaded {
            Some(r) if library.item(r).is_none() => (None, Some(r)),
            resolved => (resolved, None),
        };
        Self {
            library,
            ids,
            loaded,
            unresolved,
        }
    }

    pub fn library(&self) -> &SetlistLibrary {
        &self.library
    }

    pub fn loaded(&self) -> Option<ItemRef> {
        self.loaded
    }

    /// O item carregado como vai ao `state.json`: o carregado ou, sem ele, a referência que
    /// não resolveu na abertura (A11-2).
    pub fn saved_loaded(&self) -> Option<ItemRef> {
        self.loaded.or(self.unresolved)
    }

    pub fn loaded_item(&self) -> Option<&SetlistItem> {
        self.loaded.and_then(|r| self.library.item(r))
    }

    /// Carrega um item (ou sai dele, com `None`): a referência não resolvida da abertura
    /// deixa de valer.
    pub fn set_loaded(&mut self, r: Option<ItemRef>) {
        self.loaded = r.filter(|r| self.library.item(*r).is_some());
        self.unresolved = None;
    }

    pub fn item(&self, r: ItemRef) -> Option<&SetlistItem> {
        self.library.item(r)
    }

    pub fn neighbor(&self, r: ItemRef, delta: i32) -> Option<ItemRef> {
        self.library.neighbor(r, delta)
    }

    pub fn create_setlist(&mut self, name: &str) -> u64 {
        self.library.create_setlist(name, &mut self.ids)
    }

    pub fn rename_setlist(&mut self, id: u64, name: &str) -> bool {
        self.library.rename_setlist(id, name)
    }

    /// Recria o setlist de exemplo (P7); `None` se ele já existe.
    pub fn restore_sample(&mut self, count_in: bool) -> Option<u64> {
        add_sample_setlist(&mut self.library, &mut self.ids, count_in)
    }

    pub fn delete_setlist(&mut self, id: u64) -> bool {
        if self.loaded.is_some_and(|r| r.setlist == id) {
            self.loaded = None;
        }
        self.library.delete_setlist(id)
    }

    /// Atualiza o item indicado com o preset; devolve se ele existe.
    pub fn update_item(&mut self, r: ItemRef, preset: Preset) -> bool {
        self.library.update_item(r, preset)
    }

    /// Salva como novo item (em `setlist` ou em “Meus presets”) e o carrega.
    pub fn save_new(&mut self, setlist: Option<u64>, preset: Preset) -> Option<ItemRef> {
        let target = match setlist.filter(|id| self.library.setlist(*id).is_some()) {
            Some(id) => id,
            None => self.library.ensure_setlist(MY_PRESETS, &mut self.ids),
        };
        let r = self.library.add_item(target, preset, &mut self.ids)?;
        self.set_loaded(Some(r));
        Some(r)
    }

    pub fn duplicate_item(&mut self, r: ItemRef) -> Option<ItemRef> {
        self.library.duplicate_item(r, &mut self.ids)
    }

    pub fn delete_item(&mut self, r: ItemRef) -> bool {
        if self.loaded == Some(r) {
            self.loaded = None;
        }
        self.library.delete_item(r)
    }

    pub fn rename_item(&mut self, r: ItemRef, name: &str) -> bool {
        self.library.rename_item(r, name)
    }

    pub fn move_item(&mut self, r: ItemRef, to: usize) -> bool {
        self.library.move_item(r, to)
    }

    pub fn set_item_notes(&mut self, r: ItemRef, notes: &str) -> bool {
        self.library.set_item_notes(r, notes)
    }

    /// Acrescenta setlists já lidos (na thread de E/S) com ids novos.
    pub fn import(&mut self, parse: ImportParse) -> ImportReport {
        self.library.import(parse, &mut self.ids)
    }

    /// JSON de um setlist para exportação.
    pub fn export_json(&self, id: u64) -> Option<Vec<u8>> {
        let s: &Setlist = self.library.setlist(id)?;
        serde_json::to_vec_pretty(s).ok()
    }
}
