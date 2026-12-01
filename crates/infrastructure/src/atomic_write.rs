//! Escrita e cópia atômicas de arquivos (`.tmp` → `sync_all` → `.bak` → `rename`; cópia por
//! `.tmp` e `rename`), com novas tentativas, e a regra de quando o `.bak` pode ser renovado
//! (`BakPolicy`).

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// Novas tentativas de leitura, cópia e `rename` (antivírus, indexador, backup segurando o
/// arquivo).
pub(crate) const ATTEMPTS: u32 = 5;
pub(crate) const ATTEMPT_WAIT: Duration = Duration::from_millis(100);

/// Repete `op` (até 5 vezes, a cada 100 ms) enquanto o erro pode ser passageiro;
/// `is_final` diz qual erro não adianta repetir.
pub(crate) fn retrying<T>(
    mut op: impl FnMut() -> std::io::Result<T>,
    is_final: impl Fn(&std::io::Error) -> bool,
) -> std::io::Result<T> {
    let mut attempt = 1;
    loop {
        match op() {
            Err(e) if !is_final(&e) && attempt < ATTEMPTS => {
                attempt += 1;
                thread::sleep(ATTEMPT_WAIT);
            }
            other => return other,
        }
    }
}

pub(crate) fn not_found(e: &std::io::Error) -> bool {
    e.kind() == ErrorKind::NotFound
}

/// `arquivo` + `suffix` na mesma pasta.
pub(crate) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// A cópia `.bak` do principal (`arquivo.bak`): dono único do nome, usado na renovação
/// (`write_atomic`), na leitura e no backup (`JsonFileRepository::backup_path`).
pub(crate) fn backup_of(path: &Path) -> PathBuf {
    sibling(path, ".bak")
}

/// Dono único da regra do `.bak`: só renova a cópia a partir de um principal válido (lido
/// nesta execução ou gravado por ela).
#[derive(Default)]
pub(crate) struct BakPolicy {
    trusted: HashSet<PathBuf>,
}

impl BakPolicy {
    pub fn trust(&mut self, path: PathBuf) {
        self.trusted.insert(path);
    }

    pub fn may_rotate(&self, path: &Path) -> bool {
        self.trusted.contains(path)
    }
}

/// Copia `source` para `dest` como uma gravação (dono único da regra de cópia: renovação do
/// `.bak`, backup e `.corrompido-…`): cópia para `dest.tmp`, `sync_all` e `rename`, com novas
/// tentativas. Um `dest` preso por um instante é trocado depois; preso de vez, ou com a cópia
/// interrompida (origem presa no meio, queda), ele fica como estava, nunca truncado nem
/// apagado. O `.tmp` não fica para trás. Origem ausente: `NotFound` sem novas tentativas.
pub(crate) fn copy_atomic(source: &Path, dest: &Path) -> std::io::Result<()> {
    let tmp = sibling(dest, ".tmp");
    let copied = retrying(|| copy_contents(source, &tmp), not_found);
    let renamed = copied.and_then(|()| retrying(|| fs::rename(&tmp, dest), |_| false));
    if renamed.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    renamed
}

/// Copia o conteúdo de `source` para `tmp` por fluxo e o grava no disco (`sync_all` no
/// próprio arquivo criado). Só o conteúdo: os atributos da origem não vêm junto — o
/// `CopyFileEx` do `fs::copy` levaria o somente leitura para o `.tmp`, que depois não abriria
/// para escrita (I13-6).
fn copy_contents(source: &Path, tmp: &Path) -> std::io::Result<()> {
    let mut from = File::open(source)?;
    let mut to = File::create(tmp)?;
    io::copy(&mut from, &mut to)?;
    to.sync_all()
}

/// Renova o `.bak` a partir do principal (`….bak.tmp` → `….bak`, por [`copy_atomic`]): preso
/// de vez, ou com uma queda no meio, o `.bak` antigo fica inteiro.
fn rotate_bak(path: &Path) -> std::io::Result<()> {
    copy_atomic(path, &backup_of(path))
}

/// `tmp` → `sync_all` → (`.bak`) → `rename`, com novas tentativas. O `.tmp` não fica para trás.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8], rotate: bool) -> Result<(), String> {
    let tmp = sibling(path, ".tmp");
    let written = File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    if rotate
        && path.exists()
        && let Err(e) = rotate_bak(path)
    {
        log::warn!(
            "não foi possível atualizar o .bak de {}: {e}",
            path.display()
        );
    }
    retrying(|| fs::rename(&tmp, path), |_| false).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::test_support::{TempDir, count_with, lock, release_later};

    /// Uma cópia interrompida (a origem travada por outro programa no meio da leitura) não
    /// trunca nem apaga o destino com o nome final (I12-2).
    #[test]
    fn an_interrupted_copy_leaves_the_destination_whole() {
        let dir = TempDir::new("copiainterrompida");
        let source = dir.join("settings.json");
        let dest = dir.join("copia.json");
        fs::write(&source, vec![b'a'; 200_000]).unwrap();
        fs::write(&dest, b"antigo").unwrap();
        let held = File::options()
            .read(true)
            .write(true)
            .open(&source)
            .unwrap();
        // Trava de região do arquivo inteiro: abrir dá certo, ler falha.
        held.lock().unwrap();
        assert!(copy_atomic(&source, &dest).is_err());
        drop(held);
        assert_eq!(
            fs::read(&dest).unwrap(),
            b"antigo",
            "inteiro, com o nome final"
        );
        assert_eq!(count_with(&dir, ".tmp"), 0, "o .tmp não fica para trás");
    }

    /// Liga ou desliga o somente leitura de um arquivo.
    #[allow(clippy::permissions_set_readonly_false)] // Windows: só o atributo READONLY.
    fn set_read_only(path: &Path, read_only: bool) {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_readonly(read_only);
        fs::set_permissions(path, permissions).unwrap();
    }

    /// Uma origem somente leitura é copiada, e a cópia não herda o atributo (I13-6).
    #[test]
    fn a_read_only_source_is_copied() {
        let dir = TempDir::new("origemsomenteleitura");
        let source = dir.join("settings.json");
        let dest = dir.join("copia.json");
        fs::write(&source, b"principal").unwrap();
        set_read_only(&source, true);
        let copied = copy_atomic(&source, &dest);
        // Sem o atributo, o `TempDir` consegue apagar a pasta.
        set_read_only(&source, false);
        copied.unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"principal");
        assert!(
            !fs::metadata(&dest).unwrap().permissions().readonly(),
            "a cópia é gravável"
        );
        assert_eq!(count_with(&dir, ".tmp"), 0, "o .tmp não fica para trás");
    }

    #[test]
    fn rename_retries_until_a_short_lock_is_released() {
        let dir = TempDir::new("renamelock");
        let path = dir.join("state.json");
        fs::write(&path, b"velho").unwrap();
        let released = release_later(lock(&path), Duration::from_millis(150));
        let started = std::time::Instant::now();
        write_atomic(&path, b"novo", false).unwrap();
        assert!(started.elapsed() >= ATTEMPT_WAIT, "tentou de novo");
        assert_eq!(fs::read(&path).unwrap(), b"novo");
        assert_eq!(count_with(&dir, ".tmp"), 0);
        released.join().unwrap();
    }

    #[test]
    fn a_briefly_held_bak_is_renewed_after_retrying() {
        let dir = TempDir::new("baklock");
        let path = dir.join("settings.json");
        let bak = backup_of(&path);
        fs::write(&path, b"principal").unwrap();
        fs::write(&bak, b"antigo").unwrap();
        let released = release_later(lock(&bak), Duration::from_millis(150));
        write_atomic(&path, b"novo", true).unwrap();
        released.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"novo");
        assert_eq!(fs::read(&bak).unwrap(), b"principal", "o .bak foi renovado");
        assert_eq!(count_with(&dir, ".tmp"), 0, "nem .tmp nem .bak.tmp");
    }

    #[test]
    fn a_bak_held_for_good_stays_whole_and_the_write_goes_on() {
        let dir = TempDir::new("bakheld");
        let path = dir.join("settings.json");
        let bak = backup_of(&path);
        fs::write(&path, b"principal").unwrap();
        fs::write(&bak, b"antigo").unwrap();
        let held = lock(&bak);
        write_atomic(&path, b"novo", true).unwrap();
        drop(held);
        assert_eq!(fs::read(&path).unwrap(), b"novo");
        assert_eq!(
            fs::read(&bak).unwrap(),
            b"antigo",
            "o .bak antigo ficou inteiro"
        );
        assert_eq!(count_with(&dir, ".tmp"), 0, "o .bak.tmp não fica para trás");
    }
}
