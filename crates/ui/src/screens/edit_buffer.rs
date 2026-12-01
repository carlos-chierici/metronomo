//! Buffer local de texto ligado a um dono (item ou setlist), com estado “sujo” (§4.0).
//!
//! - Ao trocar de dono, a edição pendente do dono anterior é devolvida **antes** de o
//!   buffer recarregar o texto do novo dono.
//! - Sem edição pendente e sem foco, o buffer acompanha mudanças externas do texto.
//! - Um campo que envia ao perder o foco termina pela regra única [`FieldExit`]: Esc
//!   descarta a edição ([`EditBuffer::revert`]); Enter, Tab ou um clique fora confirmam.

use egui::{Key, Response};

/// Como um campo com envio ao sair perdeu o foco neste quadro (U9-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldExit {
    /// Enter, Tab ou clique fora: envia a edição.
    Confirm,
    /// Esc: descarta a edição e volta ao texto guardado, sem enviar.
    Cancel,
}

impl FieldExit {
    /// `None` enquanto o campo não perdeu o foco. O egui tira o foco no próprio quadro do
    /// Esc (e o `lost_focus` ainda vale no seguinte, já sem Esc: lá não há mais pendência).
    pub fn of(field: &Response) -> Option<Self> {
        if !field.lost_focus() {
            return None;
        }
        let escape = field.ctx.input(|i| i.key_pressed(Key::Escape));
        Some(if escape { Self::Cancel } else { Self::Confirm })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditBuffer<K> {
    owner: Option<K>,
    text: String,
    dirty: bool,
}

impl<K> Default for EditBuffer<K> {
    fn default() -> Self {
        Self {
            owner: None,
            text: String::new(),
            dirty: false,
        }
    }
}

impl<K: Copy + PartialEq> EditBuffer<K> {
    pub fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    /// Ressincroniza com o dono atual e o texto guardado (`source`). Se o dono mudou,
    /// devolve a edição pendente do anterior.
    pub fn sync(&mut self, owner: Option<K>, source: &str, focused: bool) -> Option<(K, String)> {
        if self.owner != owner {
            let pending = self.take_pending();
            self.owner = owner;
            self.reload(source);
            return pending;
        }
        if !self.dirty && !focused && self.text != source {
            self.reload(source);
        }
        None
    }

    /// O usuário mudou o texto.
    pub fn mark_edited(&mut self) {
        self.dirty = true;
    }

    /// Edição pendente (dono e texto), já marcada como enviada.
    pub fn take_pending(&mut self) -> Option<(K, String)> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.owner.map(|owner| (owner, self.text.clone()))
    }

    /// Descarta a edição (Esc, [`FieldExit::Cancel`]): o texto volta a `source`, o guardado
    /// do dono, e nada fica pendente.
    pub fn revert(&mut self, source: &str) {
        self.reload(source);
    }

    fn reload(&mut self, source: &str) {
        source.clone_into(&mut self.text);
        self.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_change_hands_back_the_pending_edit_first() {
        let mut b = EditBuffer::<u64>::default();
        assert_eq!(b.sync(Some(1), "um", false), None);
        b.text_mut().push_str(" editado");
        b.mark_edited();
        assert_eq!(
            b.sync(Some(2), "dois", false),
            Some((1, "um editado".to_owned()))
        );
        assert_eq!(b.text_mut(), "dois");
        assert_eq!(b.take_pending(), None);
    }

    #[test]
    fn follows_external_changes_only_when_clean_and_unfocused() {
        let mut b = EditBuffer::<u64>::default();
        b.sync(Some(1), "a", false);
        b.sync(Some(1), "b", true);
        assert_eq!(b.text_mut(), "a", "com foco não troca o texto");
        b.sync(Some(1), "b", false);
        assert_eq!(b.text_mut(), "b", "limpo e sem foco acompanha");
        b.mark_edited();
        b.sync(Some(1), "c", false);
        assert_eq!(b.text_mut(), "b", "sujo não perde a edição");
    }

    #[test]
    fn revert_drops_the_edit() {
        let mut b = EditBuffer::<u64>::default();
        b.sync(Some(1), "a", false);
        b.text_mut().push_str(" editado");
        b.mark_edited();
        b.revert("a");
        assert_eq!(b.text_mut(), "a");
        assert_eq!(b.take_pending(), None, "nada a enviar");
    }
}
