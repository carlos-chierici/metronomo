//! Cabeçalho da tela Metrônomo (Q3): o item carregado do setlist (com anterior/próximo e
//! “sair”) ou o exercício livre, a sessão, o compasso atual (o ciclo, com a poli tocando)
//! e “Salvar preset”.

use std::time::Instant;

use application::AppAction;
use application::view::AppView;
use egui::Ui;

use crate::context::{BarWord, ScreenContext};
use crate::router::ScreenId;
use crate::screens::mmss;
use crate::screens::save_dialog::SavePresetDialog;
use crate::theme::Palette;
use crate::widgets::icons::Icon;
use crate::widgets::{Button, FocusPair, HeaderBar, InfoPill, Keyed, TARGET, Tone, title_lines};

/// Largura mínima do bloco “anterior · item · próximo” no cabeçalho.
const NAV_MIN: f32 = 300.0;

/// Textos do cabeçalho, refeitos só quando mudam (U6-5): os da esquerda e os das
/// pílulas ficam separados (cada lado do `HeaderBar` empresta o seu).
#[derive(Default)]
pub(super) struct HeaderTexts {
    nav: NavTexts,
    pills: PillTexts,
}

/// Textos da esquerda do cabeçalho.
#[derive(Default)]
struct NavTexts {
    /// “Ensaio · item 1 de 2”, pelo nome do setlist e pela posição.
    context: Keyed<(String, (usize, usize)), String>,
}

impl NavTexts {
    fn context(&mut self, setlist: &str, position: (usize, usize)) -> &str {
        self.context.get_or(
            |(name, at)| name == setlist && *at == position,
            || {
                let (i, n) = position;
                let text = format!("{setlist} · item {i} de {n}");
                ((setlist.to_owned(), position), text)
            },
        )
    }
}

/// Textos das pílulas do cabeçalho.
#[derive(Default)]
struct PillTexts {
    /// Sessão em mm:ss, pelos segundos da sessão aberta (`None`: nenhuma). A sessão é a
    /// da application: a troca de pulso não a zera (A6-1), e a chave só segue os segundos.
    session: Keyed<Option<u64>, String>,
    /// Compasso atual, contado de 1 (`None`: parado ou na contagem).
    bar: Keyed<Option<u32>, String>,
    /// Título da pílula do compasso (“Compasso”, “Ciclo”), pelo modo descrito (U12-1).
    bar_title: Keyed<BarWord, String>,
}

impl PillTexts {
    fn session(&mut self, secs: Option<u64>) -> &str {
        self.session
            .get(secs, |secs| secs.map_or_else(|| "00:00".to_owned(), mmss))
    }

    /// Título e valor da pílula do compasso: o compasso (ou ciclo) `bar` contado em `word`.
    fn bar(&mut self, word: BarWord, bar: Option<u32>) -> (&str, &str) {
        let title = self.bar_title.get(word, |word| word.title());
        let value = self.bar.get(bar, |bar| {
            bar.map_or_else(|| "—".to_owned(), |b| b.to_string())
        });
        (title, value)
    }
}

/// O que o cabeçalho pediu neste quadro.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HeaderRequest {
    #[default]
    None,
    /// Anterior/próximo dentro do setlist (PgUp/PgDn).
    Step(i32),
    /// Sair do setlist e continuar livre.
    Leave,
    /// Ir para “Presets e setlists” escolher um exercício.
    Choose,
}

/// Desenha o cabeçalho e aplica o que ele pediu (passo no setlist, sair, escolher, abrir o
/// “Salvar preset”).
pub(super) fn show(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut HeaderTexts,
    save: &mut SavePresetDialog,
) {
    let view = ctx.view;
    let now = ctx.now;
    let word = ctx.bar_word();
    let bar = ctx.sounding_bar();
    let mut request = HeaderRequest::None;
    let mut save_clicked = false;
    HeaderBar::new(ui, "metronomo").left_min(NAV_MIN).show(
        ui,
        |ui| request = LoadedHeader::of(view).show(ui, p, &mut texts.nav),
        |ui| save_clicked = header_actions(ui, view, now, word, bar, p, &mut texts.pills),
    );
    match request {
        HeaderRequest::None => {}
        HeaderRequest::Step(delta) => ctx.actions.push(AppAction::StepItem(delta)),
        HeaderRequest::Leave => ctx.actions.push(AppAction::LeaveSetlist),
        HeaderRequest::Choose => ctx.requests.navigate = Some(ScreenId::Setlists),
    }
    if save_clicked {
        let preferred = view.loaded.map(|r| r.setlist);
        save.open(&view.preset.name, view.loaded, preferred, view.library);
    }
}

/// Esquerda do cabeçalho (Q3): o item carregado do setlist, com anterior/próximo e “sair”,
/// ou o exercício livre com o atalho para escolher um item salvo. A tela não carrega
/// setlists; isso é feito em “Presets e setlists”.
enum LoadedHeader<'v> {
    Free,
    Item {
        setlist: &'v str,
        position: (usize, usize),
        name: &'v str,
        can_prev: bool,
        can_next: bool,
    },
}

impl<'v> LoadedHeader<'v> {
    const FREE_TITLE: &'static str = "Exercício livre";
    const FREE_SUBTITLE: &'static str = "Configure à vontade ou escolha um exercício salvo";
    const CHOOSE: &'static str = "Escolher do setlist";
    const LEAVE_HINT: &'static str = "Sair do setlist (continuar livre)";

    /// O item carregado, ou o exercício livre quando não há item (ou ele não está mais na
    /// biblioteca: sem posição não há “item i de n” a mostrar).
    fn of(view: &AppView<'v>) -> Self {
        let library = view.library;
        let Some((r, s, (i, n))) = view.loaded.and_then(|r| {
            let s = library.setlist(r.setlist)?;
            Some((r, s, library.position(r)?))
        }) else {
            return Self::Free;
        };
        Self::Item {
            setlist: &s.name,
            position: (i + 1, n),
            name: view.preset.display_name(),
            can_prev: library.neighbor(r, -1).is_some(),
            can_next: library.neighbor(r, 1).is_some(),
        }
    }

    fn show(&self, ui: &mut Ui, p: &Palette, texts: &mut NavTexts) -> HeaderRequest {
        let mut request = HeaderRequest::None;
        ui.horizontal(|ui| match self {
            Self::Free => {
                let spacing = ui.spacing().item_spacing.x;
                let button_w = Button::new(Self::CHOOSE).natural_width(ui);
                let text_w = (ui.available_width() - button_w - spacing).max(80.0);
                title_lines(ui, p, text_w, Self::FREE_TITLE, Self::FREE_SUBTITLE, false);
                if Button::new(Self::CHOOSE)
                    .hint("Abre “Presets e setlists” para carregar um exercício salvo")
                    .show(ui, p)
                    .clicked()
                {
                    request = HeaderRequest::Choose;
                }
            }
            Self::Item {
                setlist,
                position,
                name,
                can_prev,
                can_next,
            } => {
                // A seta que chega à ponta do setlist com o foco o passa à outra (U12-4).
                let mut arrows = FocusPair::default();
                let prev =
                    Button::icon(Icon::Prev, "Item anterior do setlist (PgUp)").enabled(*can_prev);
                if arrows.show(ui, p, prev).clicked() {
                    request = HeaderRequest::Step(-1);
                }
                let spacing = ui.spacing().item_spacing.x;
                let text_w = (ui.available_width() - 2.0 * (TARGET + spacing)).max(80.0);
                let context = texts.context(setlist, *position);
                title_lines(ui, p, text_w, name, context, true);
                let next =
                    Button::icon(Icon::Next, "Próximo item do setlist (PgDn)").enabled(*can_next);
                if arrows.show(ui, p, next).clicked() {
                    request = HeaderRequest::Step(1);
                }
                if Button::icon(Icon::Close, Self::LEAVE_HINT)
                    .tone(Tone::Ghost)
                    .show(ui, p)
                    .clicked()
                {
                    request = HeaderRequest::Leave;
                }
            }
        });
        request
    }
}

/// Sessão, compasso atual e “Salvar preset”; devolve se “Salvar preset” foi clicado. As
/// pílulas reservam a largura do valor mais largo (U2-6). O compasso `bar` é o que soa
/// (`ScreenContext::sounding_bar`, a regra única do “já soou”, U13-1), contado em `word`,
/// o do modo descrito (`ScreenContext::bar_word`): com a poli tocando, o ciclo (U12-1).
fn header_actions(
    ui: &mut Ui,
    view: &AppView<'_>,
    now: Instant,
    word: BarWord,
    bar: Option<u32>,
    p: &Palette,
    texts: &mut PillTexts,
) -> bool {
    let session = view.session_elapsed(now).map(|d| d.as_secs());
    InfoPill::new("Sessão", texts.session(session))
        .reserve("00:00")
        .show(ui, p);
    let (title, value) = texts.bar(word, bar);
    InfoPill::new(title, value).reserve("0000").show(ui, p);
    Button::new("Salvar preset").show(ui, p).clicked()
}

#[cfg(test)]
mod tests {
    use super::super::MetronomeScreen;
    use super::super::fixtures::{harness, playing_at};
    use super::*;
    use crate::testkit::{
        ScreenHarness, ViewTweak, add_setlist, controller, is_disabled, node_ids_labeled,
        nodes_labeled,
    };

    /// Sem item carregado: “Exercício livre”, o atalho para a tela de setlists e nenhuma
    /// seta (Q3).
    #[test]
    fn free_exercise_header_offers_to_choose_from_a_setlist() {
        let mut h = harness(controller());
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(nodes_labeled(&out, "Exercício livre").len(), 1);
        assert_eq!(
            nodes_labeled(&out, "Configure à vontade ou escolha um exercício salvo").len(),
            1
        );
        assert!(nodes_labeled(&out, "Item anterior do setlist (PgUp)").is_empty());
        assert!(nodes_labeled(&out, "Sair do setlist (continuar livre)").is_empty());
        let choose = nodes_labeled(&out, "Escolher do setlist")[0];
        let actions = h.click(choose);
        assert!(actions.is_empty(), "só navega: {actions:?}");
        assert_eq!(h.requests.navigate, Some(ScreenId::Setlists));
    }

    /// Com item carregado: “setlist · item i de n”, o nome, as setas (desabilitadas nas
    /// pontas) e o “×” que sai do setlist (Q3).
    #[test]
    fn loaded_item_header_steps_and_leaves_the_setlist() {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Primeiro", "Segundo"]);
        ctl.dispatch(AppAction::LoadItem(refs[0]), Instant::now());
        let mut h = harness(ctl);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(nodes_labeled(&out, "Ensaio · item 1 de 2").len(), 1);
        assert_eq!(nodes_labeled(&out, "Primeiro").len(), 1);
        assert!(nodes_labeled(&out, "Escolher do setlist").is_empty());
        assert_eq!(
            is_disabled(&out, "Item anterior do setlist (PgUp)"),
            Some(true)
        );
        assert_eq!(
            is_disabled(&out, "Próximo item do setlist (PgDn)"),
            Some(false)
        );
        let next = nodes_labeled(&out, "Próximo item do setlist (PgDn)")[0];
        assert_eq!(h.click(next), vec![AppAction::StepItem(1)]);
        let leave = nodes_labeled(&out, "Sair do setlist (continuar livre)")[0];
        let actions = h.click(leave);
        assert_eq!(actions, vec![AppAction::LeaveSetlist]);
        h.dispatch(actions);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            nodes_labeled(&out, "Exercício livre").len(),
            1,
            "volta ao livre"
        );
    }

    /// Pelo teclado, o ▶ que leva ao último item do setlist passa o foco ao ◀ em vez de
    /// perdê-lo ao se desabilitar (U12-4).
    #[test]
    fn next_item_up_to_the_last_hands_the_focus_to_previous() {
        use crate::testkit::{AppHarness, focused_label};
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Primeiro", "Segundo", "Terceiro"]);
        let now = Instant::now();
        ctl.dispatch(AppAction::LoadItem(refs[1]), now);
        ctl.dispatch(
            AppAction::SetScreen(ScreenId::Metronome.key().to_owned()),
            now,
        );
        let mut h = AppHarness::new(ctl, egui::vec2(1280.0, 860.0));
        h.focus("Próximo item do setlist (PgDn)");
        let out = h.press(egui::Key::Enter);
        assert_eq!(nodes_labeled(&out, "Ensaio · item 3 de 3").len(), 1);
        assert_eq!(
            is_disabled(&out, "Próximo item do setlist (PgDn)"),
            Some(true)
        );
        assert_eq!(
            focused_label(&out).as_deref(),
            Some("Item anterior do setlist (PgUp)")
        );
    }

    /// Item carregado que não está mais na biblioteca (sem posição): o cabeçalho mostra o
    /// exercício livre em vez de “item 1 de 0” (U3-11).
    #[test]
    fn loaded_item_without_position_shows_the_free_header() {
        let mut ctl = controller();
        let refs = add_setlist(&mut ctl, "Ensaio", &["Primeiro"]);
        let now = Instant::now();
        let gone = domain::ItemRef {
            setlist: refs[0].setlist,
            item: refs[0].item + 1000,
        };
        let view = AppView {
            loaded: Some(gone),
            ..ctl.view(now)
        };
        assert!(matches!(LoadedHeader::of(&view), LoadedHeader::Free));
        let view = AppView {
            loaded: Some(refs[0]),
            ..ctl.view(now)
        };
        assert!(matches!(
            LoadedHeader::of(&view),
            LoadedHeader::Item {
                position: (1, 1),
                ..
            }
        ));
    }

    /// A ~950 px de janela, “Compasso” com 1, 2 e 3 dígitos (e parado) não faz o cabeçalho
    /// alternar de arranjo nem muda o id do slider de BPM (U2-6).
    #[test]
    fn bar_counter_keeps_the_header_arrangement_and_the_slider_id() {
        let width = 950.0 - crate::widgets::chrome::SIDEBAR_WIDTH - 56.0;
        let mut h = ScreenHarness::new(controller(), MetronomeScreen::default(), width, 900.0);
        let mut seen = Vec::new();
        for tweak in [
            ViewTweak::default(),
            playing_at(0),
            playing_at(9),
            playing_at(99),
        ] {
            let mut out = h.frame_with(&tweak).1;
            for _ in 0..3 {
                out = h.frame_with(&tweak).1;
            }
            let slider = node_ids_labeled(&out, "Andamento");
            assert_eq!(slider.len(), 1);
            let nav = nodes_labeled(&out, "Escolher do setlist")[0];
            let save = nodes_labeled(&out, "Salvar preset")[0];
            let single = (save.center().y - nav.center().y).abs() < 20.0;
            seen.push((single, slider[0]));
        }
        assert!(
            seen.windows(2).all(|w| w[0] == w[1]),
            "arranjo e id estáveis: {seen:?}"
        );
    }

    /// A pílula do compasso conta o que o modo descrito conta (U12-1): com a poli tocando
    /// na tela 1, “Ciclo”; tocando o Compasso ou parada (o Play da tela toca o Compasso),
    /// “Compasso”.
    #[test]
    fn bar_pill_counts_cycles_while_the_poly_plays() {
        let pill = |out: &egui::FullOutput| {
            (
                nodes_labeled(out, "Compasso").len(),
                nodes_labeled(out, "Ciclo").len(),
            )
        };
        let poly = crate::testkit::controller_in(domain::PlaybackMode::Poly, |_| {});
        let mut h = harness(poly);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(pill(&out), (1, 0), "parada: o Compasso do Play da tela");
        h.frame_with(&playing_at(2));
        let out = h.frame_with(&playing_at(2)).1;
        assert_eq!(pill(&out), (0, 1), "a poli tocando conta ciclos");
        assert_eq!(nodes_labeled(&out, "3").len(), 1, "ciclo 3");
        let mut h = harness(controller());
        h.frame_with(&playing_at(2));
        let out = h.frame_with(&playing_at(2)).1;
        assert_eq!(pill(&out), (1, 0), "o Compasso tocando");
    }

    /// A pílula segue a regra única do “já soou” (`ScreenContext::sounding_bar`, U13-1):
    /// tocando com o tick da geração anterior ainda guardado (Stop + Play), fica vazia;
    /// com um tick da geração corrente, mostra o compasso dele.
    #[test]
    fn bar_pill_waits_for_a_tick_of_the_current_generation() {
        let mut stale = playing_at(4);
        if let Some(visual) = stale.visual.as_mut() {
            visual.sounded = false;
        }
        let mut h = harness(controller());
        h.frame_with(&stale);
        let out = h.frame_with(&stale).1;
        assert_eq!(nodes_labeled(&out, "—").len(), 1, "ainda nada soou");
        assert!(nodes_labeled(&out, "5").is_empty());
        h.frame_with(&playing_at(4));
        let out = h.frame_with(&playing_at(4)).1;
        assert_eq!(nodes_labeled(&out, "5").len(), 1, "compasso 5");
        assert!(nodes_labeled(&out, "—").is_empty());
    }

    /// Sessão, compasso e contexto do setlist são refeitos só quando mudam (U6-5).
    #[test]
    fn header_texts_are_rebuilt_only_on_change() {
        let mut texts = PillTexts::default();
        let session = texts.session(Some(65)).as_ptr();
        assert_eq!(texts.session(Some(65)).as_ptr(), session, "mesmo segundo");
        assert_eq!(texts.session(Some(65)), "01:05");
        assert_eq!(texts.session(None), "00:00");
        let word = BarWord::of(domain::PlaybackMode::Meter);
        let (title, bar) = texts.bar(word, Some(12));
        let (title, bar) = (title.as_ptr(), bar.as_ptr());
        let (again_title, again) = texts.bar(word, Some(12));
        assert_eq!(
            (again_title.as_ptr(), again.as_ptr()),
            (title, bar),
            "mesmo compasso"
        );
        assert_eq!(texts.bar(word, None), ("Compasso", "—"));
        assert_eq!(
            texts.bar(BarWord::of(domain::PlaybackMode::Poly), None),
            ("Ciclo", "—")
        );
        let mut texts = NavTexts::default();
        let line = texts.context("Ensaio", (1, 2)).as_ptr();
        assert_eq!(texts.context("Ensaio", (1, 2)).as_ptr(), line);
        assert_eq!(texts.context("Ensaio", (2, 2)), "Ensaio · item 2 de 2");
        assert_eq!(texts.context("Show", (2, 2)), "Show · item 2 de 2");
    }
}
