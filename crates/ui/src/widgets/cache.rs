//! Cache de um valor derivado por chave (U6-6): o texto (ou outro valor) é montado só
//! quando a chave muda, e a verificação por quadro é uma comparação, sem formatar nem
//! alocar. Regra única dos caches de texto das telas e dos widgets.
//!
//! A regra (U7-9): nenhum texto composto — montado com `format!`, juntado ou medido para
//! posicionar — é refeito a cada quadro sem mudança; fica num `Keyed` pela chave do que ele
//! mostra (a casa mostrada, não o valor contínuo: a latência em décimos de ms). Duas
//! exceções: um número simples que o painter pinta direto (`v.to_string()`, `{v:.0}`), já
//! que o `Painter::text` copia o texto a cada quadro de qualquer forma e o cache não
//! pouparia a alocação; e o nome montado no closure do `widget_info`, que só roda com o
//! AccessKit ligado ou num evento do controle.

use std::borrow::Borrow;

/// Um valor e a chave de que ele saiu.
#[derive(Debug)]
pub struct Keyed<K, V> {
    slot: Option<(K, V)>,
    /// Quantas vezes o valor foi montado (os testes conferem que não remonta).
    #[cfg(test)]
    builds: usize,
}

impl<K, V> Default for Keyed<K, V> {
    fn default() -> Self {
        Self {
            slot: None,
            #[cfg(test)]
            builds: 0,
        }
    }
}

impl<K, V> Keyed<K, V> {
    /// A chave do valor guardado (os testes conferem a invalidação por ela).
    #[cfg(test)]
    pub fn key(&self) -> Option<&K> {
        self.slot.as_ref().map(|(key, _)| key)
    }

    /// Quantas vezes o valor foi montado: um ponteiro igual não prova que não remontou
    /// (o alocador pode devolver o mesmo endereço).
    #[cfg(test)]
    pub fn builds(&self) -> usize {
        self.builds
    }

    /// Esvazia o slot para montar de novo, contando a montagem.
    fn rebuild(&mut self) {
        self.slot = None;
        #[cfg(test)]
        {
            self.builds += 1;
        }
    }

    /// O valor guardado se `same` aceita a chave dele; senão monta chave e valor com
    /// `build` e os guarda. Base dos outros acessos: a chave pode ser comparada com algo
    /// emprestado (um `&str` contra um `String` guardado) sem alocar.
    pub fn get_or(&mut self, same: impl FnOnce(&K) -> bool, build: impl FnOnce() -> (K, V)) -> &V {
        if !self.slot.as_ref().is_some_and(|(key, _)| same(key)) {
            self.rebuild();
        }
        &self.slot.get_or_insert_with(build).1
    }
}

impl<K: PartialEq, V> Keyed<K, V> {
    /// O valor da chave `key`, montado por `build` só quando ela difere da guardada.
    pub fn get(&mut self, key: K, build: impl FnOnce(&K) -> V) -> &V {
        if !self.slot.as_ref().is_some_and(|(stored, _)| *stored == key) {
            self.rebuild();
        }
        let entry = self.slot.get_or_insert_with(|| {
            let value = build(&key);
            (key, value)
        });
        &entry.1
    }

    /// Como [`Self::get`], com a chave emprestada (`&str`, `&[T]`): só vira dono (aloca)
    /// quando muda.
    pub fn get_by<Q>(&mut self, key: &Q, build: impl FnOnce(&Q) -> V) -> &V
    where
        K: Borrow<Q>,
        Q: PartialEq + ToOwned<Owned = K> + ?Sized,
    {
        self.get_or(
            |stored| stored.borrow() == key,
            || (key.to_owned(), build(key)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_is_rebuilt_only_when_the_key_changes() {
        let mut cache: Keyed<u32, String> = Keyed::default();
        let mut builds = 0;
        let text = |cache: &mut Keyed<u32, String>, n: u32, builds: &mut u32| {
            cache
                .get(n, |n| {
                    *builds += 1;
                    format!("{n} toques")
                })
                .as_ptr()
        };
        let first = text(&mut cache, 3, &mut builds);
        assert_eq!(
            text(&mut cache, 3, &mut builds),
            first,
            "mesma chave: mesmo texto"
        );
        assert_eq!(builds, 1);
        text(&mut cache, 4, &mut builds);
        assert_eq!(builds, 2, "chave nova monta de novo");
        assert_eq!(cache.get(4, |_| String::new()), "4 toques");
    }

    #[test]
    fn borrowed_keys_compare_without_owning() {
        let mut cache: Keyed<String, usize> = Keyed::default();
        let mut builds = 0;
        for name in ["Ensaio", "Ensaio", "Show", "Show", "Ensaio"] {
            let len = *cache.get_by(name, |n| {
                builds += 1;
                n.len()
            });
            assert_eq!(len, name.len());
        }
        assert_eq!(builds, 3, "só nas trocas de nome");
        let mut slices: Keyed<Vec<u8>, usize> = Keyed::default();
        assert_eq!(*slices.get_by(&[1, 2][..], <[u8]>::len), 2);
        assert_eq!(*slices.get_by(&[1, 2][..], |_| 99), 2, "mesma fatia");
    }

    #[test]
    fn custom_comparison_builds_key_and_value_together() {
        let mut cache: Keyed<(String, u8), String> = Keyed::default();
        let line = |cache: &mut Keyed<(String, u8), String>, name: &str, i: u8| {
            cache
                .get_or(
                    |(n, k)| n == name && *k == i,
                    || ((name.to_owned(), i), format!("{name} · item {i}")),
                )
                .clone()
        };
        assert_eq!(line(&mut cache, "Ensaio", 1), "Ensaio · item 1");
        let ptr = cache.get_or(|_| true, || unreachable!()).as_ptr();
        assert_eq!(
            cache
                .get_or(|(n, k)| n == "Ensaio" && *k == 1, || unreachable!())
                .as_ptr(),
            ptr
        );
        assert_eq!(line(&mut cache, "Ensaio", 2), "Ensaio · item 2");
    }
}
