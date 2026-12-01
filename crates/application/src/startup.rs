//! Inicialização: transforma o que foi lido do disco em estado inicial e avisos.

use std::time::Instant;

use domain::{AppSettings, IdGenerator, Noun, PracticeLog, SetlistLibrary};

use crate::library::add_sample_setlist;
use crate::notices::{NoticeKind, Notices};
use crate::persistence::{FileKind, Loaded};
use crate::ports::{BackupIssue, LoadOutcome};
use crate::state::AppState;

/// Estado inicial dos serviços.
pub(crate) struct Startup {
    pub settings: AppSettings,
    pub state: AppState,
    pub library: SetlistLibrary,
    pub log: PracticeLog,
    /// Arquivos cuja versão da memória difere do disco: gravados uma vez, mesmo sem outra
    /// mudança (a persistência pula os protegidos). Regra única: o que a leitura não trouxe
    /// tal como está no disco (`LoadOutcome::differs_from_disk`) e o que a inicialização
    /// trocou (biblioteca de exemplo, estado novo, item carregado que não existe mais numa
    /// biblioteca lida).
    pub rewrite: Vec<FileKind>,
}

impl Startup {
    /// Aplica as regras de inicialização e publica os avisos de leitura.
    pub fn from_loaded(
        loaded: Loaded,
        ids: &mut IdGenerator,
        notices: &mut Notices,
        now: Instant,
    ) -> Self {
        report(FileKind::Settings, &loaded.settings, notices, now);
        report(FileKind::State, &loaded.state, notices, now);
        report(FileKind::Setlists, &loaded.setlists, notices, now);
        report(FileKind::History, &loaded.history, notices, now);
        let mut rewrite = Rewrite::default();
        rewrite.read(FileKind::Settings, &loaded.settings);
        rewrite.read(FileKind::State, &loaded.state);
        rewrite.read(FileKind::Setlists, &loaded.setlists);
        rewrite.read(FileKind::History, &loaded.history);

        let settings = loaded.settings.value;
        let count_in = settings.behavior.count_in_default;
        // Nada veio do disco e o arquivo ficou protegido (preso, ou ilegível sem cópia): a
        // biblioteca vazia da memória não diz quais itens existem no disco (A11-2).
        // 1ª execução: nada veio do disco e o arquivo pode ser gravado (ausente, ausente com
        // `.bak` ilegível guardado como `.corrompido`, ou ilegível guardado sem `.bak`).
        // Assim a 2ª abertura repete a 1ª, tenha a gravação do exemplo dado certo ou não.
        let unknown_library = loaded.setlists.used_default() && loaded.setlists.read_only.is_some();
        let first_run = loaded.setlists.used_default() && !unknown_library;
        let library = if first_run {
            rewrite.changed(FileKind::Setlists);
            sample_library(ids, count_in)
        } else {
            loaded.setlists.value
        };
        // Sem a última configuração (desligada, ausente, ilegível ou protegida sem .bak), o
        // preset inicial é um preset novo e segue “contagem em presets novos”.
        let restore = settings.behavior.restore_last && !loaded.state.used_default();
        let mut state = if restore {
            loaded.state.value
        } else {
            rewrite.changed(FileKind::State);
            let mut fresh = AppState::default();
            fresh.current.count_in = count_in;
            fresh
        };
        // O item carregado que não existe mais sai do estado; com a biblioteca desconhecida
        // ele fica (A11-2): o `LibraryService` o grava até o usuário carregar ou sair de um
        // item.
        if !unknown_library && state.loaded.is_some_and(|r| library.item(r).is_none()) {
            state.loaded = None;
            rewrite.changed(FileKind::State);
        }
        Self {
            settings,
            state,
            library,
            log: loaded.history.value,
            rewrite: rewrite.0,
        }
    }
}

/// Arquivos a regravar, sem repetição.
#[derive(Default)]
struct Rewrite(Vec<FileKind>);

impl Rewrite {
    /// A memória difere do que está no disco.
    fn changed(&mut self, file: FileKind) {
        if !self.0.contains(&file) {
            self.0.push(file);
        }
    }

    /// O que a leitura trouxe não é o conteúdo do disco.
    fn read<T>(&mut self, file: FileKind, outcome: &LoadOutcome<T>) {
        if outcome.differs_from_disk() {
            self.changed(file);
        }
    }
}

/// Setlist de exemplo da 1ª execução, com a contagem de “presets novos”.
fn sample_library(ids: &mut IdGenerator, count_in: bool) -> SetlistLibrary {
    let mut library = SetlistLibrary::default();
    add_sample_setlist(&mut library, ids, count_in);
    library
}

fn report<T>(file: FileKind, outcome: &LoadOutcome<T>, notices: &mut Notices, now: Instant) {
    let name = file.file_name();
    if let Some(text) = read_problem(name, outcome) {
        notices.push_sticky(NoticeKind::Warning, text);
    } else if outcome.issues > 0 {
        notices.push(
            NoticeKind::Info,
            corrected_notice(name, outcome.issues),
            now,
        );
    }
}

/// Aviso fixo de um arquivo que não foi lido tal como está no disco, montado do que houve
/// com cada arquivo (A10-1): o principal (ilegível, ausente ou preso), a cópia `.bak`, se
/// ela também falhou ([`BackupIssue`]), e de onde veio o conteúdo (da cópia ou os valores
/// padrão). O principal ausente recuperado da cópia só diz isso. `None`: o principal foi
/// lido (as correções têm o aviso delas), ou não existia e a cópia também não (1ª
/// execução). A gravação desativada de um arquivo protegido é explicada pela faixa fixa da
/// interface; o texto só a diz quando um ilegível não pôde ser guardado como `.corrompido`
/// (o principal não será sobrescrito, ou o arquivo não será gravado nesta sessão).
fn read_problem<T>(name: &str, outcome: &LoadOutcome<T>) -> Option<String> {
    let primary = if outcome.corrupted {
        let kept = if outcome.preserved {
            "guardado como .corrompido"
        } else {
            "não pôde ser guardado como .corrompido e não será sobrescrito nesta sessão"
        };
        format!("{name} estava ilegível ({kept})")
    } else if outcome.missing {
        if outcome.from_backup {
            return Some(format!(
                "{name} não foi encontrado e foi recuperado da cópia .bak."
            ));
        }
        // Ausente sem problema na cópia: 1ª execução, sem aviso.
        outcome.backup?;
        format!("{name} não foi encontrado")
    } else if outcome.primary_unreadable() {
        format!("{name} não pôde ser lido (em uso por outro programa?)")
    } else {
        return None;
    };
    let source = if outcome.from_backup {
        "os dados vieram da cópia .bak"
    } else {
        "foram usados os valores padrão"
    };
    Some(match outcome.backup.map(backup_problem) {
        Some(backup) => format!("{primary}; {backup}; {source}."),
        None => format!("{primary}; {source}."),
    })
}

/// O trecho do aviso sobre a cópia `.bak` que não pôde ser usada.
fn backup_problem(issue: BackupIssue) -> &'static str {
    match issue {
        BackupIssue::Illegible { preserved: true } => {
            "a cópia .bak estava ilegível (guardada como .corrompido)"
        }
        BackupIssue::Illegible { preserved: false } => {
            "a cópia .bak estava ilegível (não pôde ser guardada como .corrompido e o arquivo \
             não será gravado nesta sessão)"
        }
        BackupIssue::Unreadable => "a cópia .bak não pôde ser lida (em uso por outro programa?)",
    }
}

/// “state.json: 1 valor inválido corrigido.” (concordando em número, U7-12).
fn corrected_notice(name: &str, issues: usize) -> String {
    let values = Noun::new("valor inválido corrigido", "valores inválidos corrigidos");
    format!("{name}: {}.", values.count(issues))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ReadOnlyReason;
    use domain::ItemRef;

    #[test]
    fn corrected_notice_agrees_in_number() {
        assert_eq!(
            corrected_notice("state.json", 1),
            "state.json: 1 valor inválido corrigido."
        );
        assert_eq!(
            corrected_notice("state.json", 2),
            "state.json: 2 valores inválidos corrigidos."
        );
    }

    fn loaded(state: LoadOutcome<AppState>, settings: AppSettings) -> Loaded {
        Loaded {
            settings: LoadOutcome {
                missing: false,
                ..LoadOutcome::fresh(settings)
            },
            state,
            setlists: LoadOutcome {
                missing: false,
                ..LoadOutcome::fresh(SetlistLibrary::default())
            },
            history: LoadOutcome::fresh(PracticeLog::default()),
        }
    }

    #[test]
    fn new_preset_follows_count_in_default_when_not_restoring() {
        let mut settings = AppSettings::default();
        settings.behavior.restore_last = false;
        settings.behavior.count_in_default = false;
        let mut saved = AppState::default();
        saved.current.count_in = true;
        let state = LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(saved)
        };
        let mut notices = Notices::default();
        let s = Startup::from_loaded(
            loaded(state, settings),
            &mut IdGenerator::new(1),
            &mut notices,
            Instant::now(),
        );
        assert!(!s.state.current.count_in);
        assert_eq!(s.rewrite, vec![FileKind::State], "estado novo, sem exemplo");
    }

    #[test]
    fn what_was_not_read_as_it_is_on_disk_is_rewritten() {
        let mut data = loaded(
            LoadOutcome {
                missing: false,
                ..LoadOutcome::fresh(AppState::default())
            },
            AppSettings::default(),
        );
        data.settings.issues = 2;
        data.history.from_backup = true;
        let s = Startup::from_loaded(
            data,
            &mut IdGenerator::new(1),
            &mut Notices::default(),
            Instant::now(),
        );
        assert_eq!(s.rewrite, vec![FileKind::Settings, FileKind::History]);
    }

    #[test]
    fn nothing_is_rewritten_when_memory_matches_the_disk() {
        let state = LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(AppState::default())
        };
        let s = Startup::from_loaded(
            loaded(state, AppSettings::default()),
            &mut IdGenerator::new(1),
            &mut Notices::default(),
            Instant::now(),
        );
        assert!(s.rewrite.is_empty(), "{:?}", s.rewrite);
    }

    /// Ilegível sem `.bak` (guardado como `.corrompido`) começa como ausente: o exemplo.
    #[test]
    fn unreadable_setlists_without_backup_start_like_missing_ones() {
        let open = |setlists: LoadOutcome<SetlistLibrary>| {
            let mut data = loaded(
                LoadOutcome::fresh(AppState::default()),
                AppSettings::default(),
            );
            data.setlists = setlists;
            Startup::from_loaded(
                data,
                &mut IdGenerator::new(1),
                &mut Notices::default(),
                Instant::now(),
            )
        };
        let corrupted = open(LoadOutcome {
            missing: false,
            corrupted: true,
            preserved: true,
            ..LoadOutcome::fresh(SetlistLibrary::default())
        });
        let missing = open(LoadOutcome::fresh(SetlistLibrary::default()));
        assert!(!corrupted.library.setlists().is_empty());
        assert_eq!(corrupted.library, missing.library);
        assert!(corrupted.rewrite.contains(&FileKind::Setlists));
        // Não pôde ser guardado: fica protegido e sem exemplo (a próxima abertura o lê igual).
        let kept = open(LoadOutcome {
            corrupted: true,
            ..crate::testing::read_only_outcome(
                SetlistLibrary::default(),
                ReadOnlyReason::Unreadable,
            )
        });
        assert!(kept.library.setlists().is_empty());
    }

    #[test]
    fn lost_state_is_a_new_preset_and_backup_recovery_is_reported() {
        let mut settings = AppSettings::default();
        settings.behavior.count_in_default = false;
        let state = LoadOutcome {
            missing: false,
            corrupted: true,
            preserved: true,
            ..LoadOutcome::fresh(AppState::default())
        };
        let mut data = loaded(state, settings);
        data.history.from_backup = true;
        let mut notices = Notices::default();
        let s = Startup::from_loaded(data, &mut IdGenerator::new(1), &mut notices, Instant::now());
        assert!(!s.state.current.count_in);
        let texts: Vec<&str> = notices.list().iter().map(|n| n.text.as_str()).collect();
        assert!(
            texts
                .iter()
                .any(|t| t.contains("state.json estava ilegível (guardado como .corrompido)"))
        );
        assert!(
            texts
                .iter()
                .any(|t| t.contains("history.json não foi encontrado"))
        );
    }

    #[test]
    fn unreadable_state_without_backup_counts_as_lost() {
        let mut settings = AppSettings::default();
        settings.behavior.count_in_default = false;
        let mut saved = AppState::default();
        saved.current.count_in = true;
        let state = crate::testing::read_only_outcome(saved, ReadOnlyReason::Unreadable);
        let s = Startup::from_loaded(
            loaded(state, settings),
            &mut IdGenerator::new(1),
            &mut Notices::default(),
            Instant::now(),
        );
        assert!(
            !s.state.current.count_in,
            "preset novo, não o padrão como “restaurado”"
        );
    }

    /// Os avisos de `settings.json` lido com `outcome`.
    fn settings_notices(settings: LoadOutcome<AppSettings>) -> Vec<String> {
        let mut data = loaded(
            LoadOutcome::fresh(AppState::default()),
            AppSettings::default(),
        );
        data.settings = settings;
        let mut notices = Notices::default();
        Startup::from_loaded(data, &mut IdGenerator::new(1), &mut notices, Instant::now());
        notices.list().iter().map(|n| n.text.clone()).collect()
    }

    /// Sem o principal e com o `.bak` ilegível (I9-2), o aviso diz que o principal não
    /// existia e que a cópia estava ilegível, não que o principal estava (A9-6, A10-1).
    #[test]
    fn an_illegible_backup_is_reported_as_the_backup() {
        let texts = settings_notices(LoadOutcome {
            backup: Some(BackupIssue::Illegible { preserved: true }),
            ..LoadOutcome::fresh(AppSettings::default())
        });
        assert_eq!(
            texts,
            vec![
                "settings.json não foi encontrado; a cópia .bak estava ilegível (guardada como .corrompido); foram usados os valores padrão."
            ],
        );
    }

    /// Principal ilegível guardado e `.bak` preso: o arquivo fica protegido pela cópia, e o
    /// aviso não diz que o principal não pôde ser guardado (A10-1).
    #[test]
    fn a_locked_backup_behind_a_preserved_illegible_primary_is_reported_as_the_backup() {
        let texts = settings_notices(LoadOutcome {
            corrupted: true,
            preserved: true,
            backup: Some(BackupIssue::Unreadable),
            ..crate::testing::read_only_outcome(AppSettings::default(), ReadOnlyReason::Unreadable)
        });
        assert_eq!(
            texts,
            vec![
                "settings.json estava ilegível (guardado como .corrompido); a cópia .bak não pôde ser lida (em uso por outro programa?); foram usados os valores padrão."
            ],
        );
    }

    /// Principal ilegível guardado e `.bak` ilegível sem cópia: quem não pôde ser guardado é
    /// a cópia (A10-1).
    #[test]
    fn an_unpreserved_illegible_backup_is_reported_as_the_backup() {
        let texts = settings_notices(LoadOutcome {
            corrupted: true,
            preserved: true,
            backup: Some(BackupIssue::Illegible { preserved: false }),
            ..crate::testing::read_only_outcome(AppSettings::default(), ReadOnlyReason::Unreadable)
        });
        assert_eq!(
            texts,
            vec![
                "settings.json estava ilegível (guardado como .corrompido); a cópia .bak estava ilegível (não pôde ser guardada como .corrompido e o arquivo não será gravado nesta sessão); foram usados os valores padrão."
            ],
        );
    }

    /// Principal ausente e `.bak` preso: o principal não existia (não “não pôde ser lido”)
    /// e a cópia não abriu; o arquivo fica protegido, sem 1ª execução (A10-1).
    #[test]
    fn a_locked_backup_without_the_primary_is_reported_as_the_backup() {
        let outcome = LoadOutcome {
            missing: true,
            backup: Some(BackupIssue::Unreadable),
            ..crate::testing::read_only_outcome(AppSettings::default(), ReadOnlyReason::Unreadable)
        };
        assert!(outcome.used_default() && !outcome.primary_unreadable());
        let texts = settings_notices(outcome);
        assert_eq!(
            texts,
            vec![
                "settings.json não foi encontrado; a cópia .bak não pôde ser lida (em uso por outro programa?); foram usados os valores padrão."
            ],
        );
    }

    /// O principal preso continua com o aviso dele, com ou sem a cópia (A10-1).
    #[test]
    fn a_locked_primary_is_reported_as_the_primary() {
        let locked =
            crate::testing::read_only_outcome(AppSettings::default(), ReadOnlyReason::Unreadable);
        assert!(locked.primary_unreadable());
        assert_eq!(
            settings_notices(locked.clone()),
            vec![
                "settings.json não pôde ser lido (em uso por outro programa?); foram usados os valores padrão."
            ],
        );
        let recovered = LoadOutcome {
            from_backup: true,
            ..locked
        };
        assert_eq!(
            settings_notices(recovered),
            vec![
                "settings.json não pôde ser lido (em uso por outro programa?); os dados vieram da cópia .bak."
            ],
        );
    }

    #[test]
    fn corrupted_and_not_preserved_is_reported_as_corrupted() {
        let state = LoadOutcome {
            corrupted: true,
            ..crate::testing::read_only_outcome(AppState::default(), ReadOnlyReason::Unreadable)
        };
        let mut notices = Notices::default();
        Startup::from_loaded(
            loaded(state, AppSettings::default()),
            &mut IdGenerator::new(1),
            &mut notices,
            Instant::now(),
        );
        assert!(notices.list().iter().any(|n| {
            n.text
                .contains("state.json estava ilegível (não pôde ser guardado como .corrompido")
        }));
    }

    /// Abertura com o `setlists.json` lido como `setlists` e o `state.json` com um item
    /// carregado que não está na biblioteca padrão.
    fn open_with_a_loaded_item(setlists: LoadOutcome<SetlistLibrary>) -> (Startup, ItemRef) {
        let r = ItemRef {
            setlist: 41,
            item: 42,
        };
        let state = LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(AppState {
                loaded: Some(r),
                ..AppState::default()
            })
        };
        let mut data = loaded(state, AppSettings::default());
        data.setlists = setlists;
        let s = Startup::from_loaded(
            data,
            &mut IdGenerator::new(1),
            &mut Notices::default(),
            Instant::now(),
        );
        (s, r)
    }

    /// `setlists.json` sem leitura do disco e protegido (o principal preso; ausente com o
    /// `.bak` preso): a biblioteca vazia não diz se o item carregado existe, e ele fica no
    /// estado, sem regravá-lo (A11-2). Lida a biblioteca, o item que não existe sai.
    #[test]
    fn a_loaded_item_is_kept_while_the_setlists_could_not_be_read() {
        let locked = crate::testing::read_only_outcome(
            SetlistLibrary::default(),
            ReadOnlyReason::Unreadable,
        );
        let locked_backup = LoadOutcome {
            missing: true,
            backup: Some(BackupIssue::Unreadable),
            ..locked.clone()
        };
        for setlists in [locked, locked_backup] {
            let (s, r) = open_with_a_loaded_item(setlists);
            assert!(s.library.setlists().is_empty(), "sem exemplo");
            assert_eq!(s.state.loaded, Some(r));
            assert!(s.rewrite.is_empty(), "{:?}", s.rewrite);
        }
        let (read, _) = open_with_a_loaded_item(LoadOutcome {
            missing: false,
            ..LoadOutcome::fresh(SetlistLibrary::default())
        });
        assert_eq!(read.state.loaded, None);
        assert_eq!(read.rewrite, vec![FileKind::State]);
    }

    /// Sem o principal e com o `.bak` ilegível guardado como `.corrompido` (A11-3): nada
    /// veio do disco e o arquivo pode ser gravado, então é a 1ª execução, com o exemplo.
    #[test]
    fn a_missing_setlists_with_a_preserved_illegible_backup_creates_the_sample() {
        let (s, _) = open_with_a_loaded_item(LoadOutcome {
            backup: Some(BackupIssue::Illegible { preserved: true }),
            ..LoadOutcome::fresh(SetlistLibrary::default())
        });
        assert!(!s.library.setlists().is_empty(), "o exemplo");
        assert!(s.rewrite.contains(&FileKind::Setlists));
        assert_eq!(s.state.loaded, None, "o item não está no exemplo");
    }

    #[test]
    fn sample_library_follows_count_in_default() {
        let mut settings = AppSettings::default();
        settings.behavior.count_in_default = false;
        let mut data = loaded(LoadOutcome::fresh(AppState::default()), settings);
        data.setlists = LoadOutcome::fresh(SetlistLibrary::default());
        let s = Startup::from_loaded(
            data,
            &mut IdGenerator::new(1),
            &mut Notices::default(),
            Instant::now(),
        );
        assert!(s.rewrite.contains(&FileKind::Setlists), "1ª execução");
        let items = &s.library.setlists()[0].items;
        assert!(!items.is_empty());
        assert!(items.iter().all(|i| !i.preset.count_in));
    }
}
