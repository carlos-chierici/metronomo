//! O que cada tela recebe por quadro: leitura do app, rascunhos editáveis e saída de ações.

use std::time::Instant;

use application::AppAction;
use application::view::AppView;
use domain::{AppSettings, BeatUnit, Bpm, Meter, Noun, PlaybackMode, PolyShape, Preset};

use crate::router::ScreenId;
use crate::theme::Palette;
use crate::widgets::PlayState;

/// Pedidos das telas à moldura (navegação, janela e estado modal).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiRequests {
    pub navigate: Option<ScreenId>,
    pub enter_compact: bool,
    pub leave_compact: bool,
    pub toggle_pin: bool,
    /// Um diálogo modal ficou aberto neste quadro: os atalhos ficam suspensos no próximo.
    pub modal_open: bool,
}

impl UiRequests {
    /// Algum pedido muda a janela ou a tela (pede outro quadro)?
    pub fn changes_frame(&self) -> bool {
        self.navigate.is_some() || self.enter_compact || self.leave_compact || self.toggle_pin
    }
}

/// O que as telas chamam de compasso num modo (U11-3, U12-1): o compasso no Compasso; o
/// ciclo na polirritmia, em que o ciclo conta como compasso (E10-1). O substantivo vem da
/// regra única do domain ([`PlaybackMode::bar_noun`], E12-1); daqui saem só as formas da
/// ui (“Compasso 3”, “Ciclos mudos…”). As telas pegam o do modo descrito por
/// [`ScreenContext::bar_word`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BarWord(PlaybackMode);

impl BarWord {
    pub const fn of(mode: PlaybackMode) -> Self {
        Self(mode)
    }

    /// O modo de que a palavra saiu.
    pub const fn mode(self) -> PlaybackMode {
        self.0
    }

    /// “1 compasso”/“2 ciclos”.
    pub const fn noun(self) -> Noun {
        self.0.bar_noun()
    }

    /// No começo de uma frase ou como rótulo: “Compasso”, “Ciclo” (“Compasso 3”).
    pub fn title(self) -> String {
        capitalized(self.noun().of(1_u8))
    }

    /// O plural no começo de uma frase: “Compassos”, “Ciclos” (“Ciclos mudos…”).
    pub fn plural_title(self) -> String {
        capitalized(self.noun().plural())
    }
}

/// `text` com a primeira letra maiúscula.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub struct ScreenContext<'a, 'v> {
    pub view: &'a AppView<'v>,
    /// Rascunho do preset corrente (vira `AppAction::EditPreset` se mudar).
    pub draft: &'a mut Preset,
    /// Rascunho das configurações (vira `AppAction::EditSettings` se mudar).
    pub settings: &'a mut AppSettings,
    pub actions: &'a mut Vec<AppAction>,
    pub palette: &'a Palette,
    pub now: Instant,
    pub requests: &'a mut UiRequests,
    /// Modo compacto com o pino ligado (sempre no topo).
    pub pinned: bool,
    /// Modo do Play e do Espaço da tela visível, vindo do router (`ScreenId::play_mode`,
    /// U11-7); `None` nas telas sem modo próprio e no compacto, que tocam o do preset.
    pub screen_mode: Option<PlaybackMode>,
}

impl ScreenContext<'_, '_> {
    /// BPM a mostrar (regra única das telas): o que soa tocando, senão o do rascunho (que
    /// já tem a edição deste quadro).
    pub fn shown_bpm(&self) -> Bpm {
        self.view.shown_bpm_or(self.draft.bpm)
    }

    /// Fórmula da unidade do BPM mostrado (regra única, X5-3): a do tick que soa quando o
    /// BPM mostrado é o que soa; senão a do rascunho (parado, ou com uma troca de pulso
    /// pendente, quando o BPM mostrado já é o do rascunho).
    pub fn shown_meter(&self) -> Meter {
        match self.view.sounding_bpm() {
            Some(_) => self.view.visual.meter,
            None => self.draft.measure().meter(),
        }
    }

    /// Modo do Play e do Espaço desta tela (regra única, U11-7): o da tela
    /// ([`Self::screen_mode`]) ou, nas telas sem modo próprio, o do preset.
    pub fn play_mode(&self) -> PlaybackMode {
        self.screen_mode.unwrap_or(self.view.preset.mode)
    }

    /// Modo que a tela descreve (regra única, U11-1): tocando, o que soa; parado, o do
    /// Play e do Espaço desta tela ([`Self::play_mode`]). Dá a unidade do BPM, o que conta
    /// como compasso no treinador e os textos que dependem do modo.
    pub fn described_mode(&self) -> PlaybackMode {
        if self.view.playing {
            self.view.preset.mode
        } else {
            self.play_mode()
        }
    }

    /// O que conta como compasso no modo que a tela descreve ([`Self::described_mode`],
    /// U12-1): a pílula “Compasso”/“Ciclo” do Metrônomo e as palavras do Treinador.
    pub fn bar_word(&self) -> BarWord {
        BarWord::of(self.described_mode())
    }

    /// Unidade do BPM mostrado (regra única, U10-4): a de [`Self::shown_meter`] quando a
    /// tela descreve o Compasso ([`Self::described_mode`]); na polirritmia, `None` (o BPM
    /// conta os pulsos da referência, ou o ciclo de 1 tempo, não uma figura).
    pub fn shown_unit(&self) -> Option<BeatUnit> {
        (self.described_mode() == PlaybackMode::Meter).then(|| self.shown_meter().unit())
    }

    /// Tocando, com um tick da geração corrente já soado (regra única das telas, U13-1:
    /// `VisualState::has_sounded`, a contagem incluída). Antes dele, o `VisualState` guarda
    /// os padrões ou um tick da geração anterior: as telas mostram o rascunho e nenhum
    /// compasso.
    pub fn has_sounded(&self) -> bool {
        self.view.playing && self.view.visual.has_sounded()
    }

    /// Compasso (o ciclo, na poli) que soa, contado de 1: tocando, já com um tick soado
    /// ([`Self::has_sounded`]) e fora da contagem; `None` parado, antes do 1º tick ou na
    /// contagem. A pílula do cabeçalho do Metrônomo.
    pub fn sounding_bar(&self) -> Option<u32> {
        (self.has_sounded() && !self.view.visual.count_in).then_some(self.view.visual.bar + 1)
    }

    /// Fórmula do tick que soa no modo Compasso (tempos do círculo), já com um tick
    /// soado ([`Self::has_sounded`]); `None` parado. Até a virada de uma troca de compasso
    /// difere do rascunho.
    pub fn sounding_meter(&self) -> Option<Meter> {
        (self.playing_in(PlaybackMode::Meter) && self.has_sounded())
            .then_some(self.view.visual.meter)
    }

    /// Forma da poli do tick que soa na polirritmia (anéis, ponteiro, grade e blocos do
    /// compacto), já com um tick soado ([`Self::has_sounded`]); `None` parado ou no
    /// Compasso. Até a virada do ciclo de uma troca de proporção, referência ou ciclo,
    /// difere do rascunho (U7-3).
    pub fn sounding_poly(&self) -> Option<PolyShape> {
        (self.playing_in(PlaybackMode::Poly) && self.has_sounded()).then_some(self.view.visual.poly)
    }

    /// Forma da poli a desenhar (regra única das telas): a que soa, tocando a poli; senão
    /// a do rascunho.
    pub fn shown_poly(&self) -> PolyShape {
        self.sounding_poly()
            .unwrap_or_else(|| self.draft.poly.shape())
    }

    /// Tocando neste modo (regra única das telas): o Play da tela vira Stop e as
    /// animações do modo andam.
    pub fn playing_in(&self, mode: PlaybackMode) -> bool {
        self.view.playing && self.view.preset.mode == mode
    }

    /// Estado do Play da tela, no modo dela ([`Self::play_mode`], U10-2): parar se já toca
    /// neste modo, iniciar se nada toca e, com outro modo tocando, trocar de modo — o único
    /// caso em que o Espaço (`TogglePlay`, que só para) não faz o mesmo que o botão, e o
    /// nome dele não promete o Espaço.
    pub fn play_state(&self) -> PlayState {
        let mode = self.play_mode();
        if self.playing_in(mode) {
            PlayState::Stop
        } else if self.view.playing {
            PlayState::Switch(mode)
        } else {
            PlayState::Start
        }
    }

    /// Ação do Play/Stop da tela, no modo dela ([`Self::play_mode`]): para se já toca
    /// neste modo, senão toca nele.
    pub fn play_or_stop(&self) -> AppAction {
        let mode = self.play_mode();
        if self.playing_in(mode) {
            AppAction::Stop
        } else {
            AppAction::Play(mode)
        }
    }
}

#[cfg(test)]
mod tests {
    use application::view::VisualState;

    use super::*;
    use crate::testkit::{controller, with_context};

    /// O “já soou” é a regra única do `VisualState` (U13-1): tocando com um tick da
    /// geração anterior (BPM, compasso e forma guardados, `sounded` falso), nem a fórmula,
    /// nem a forma da poli, nem o compasso que soa aparecem; com um tick da geração
    /// corrente, sim (fora da contagem, para o compasso).
    #[test]
    fn sounding_reads_wait_for_a_tick_of_the_current_generation() {
        let ctl = controller();
        let now = Instant::now();
        let mut poly = ctl.view(now).preset.clone();
        poly.mode = PlaybackMode::Poly;
        let stale = VisualState {
            bpm: 90.0,
            bar: 4,
            ..VisualState::default()
        };
        let sounded = VisualState {
            sounded: true,
            ..stale.clone()
        };
        let counting = VisualState {
            count_in: true,
            ..sounded.clone()
        };
        let mut view = ctl.view(now);
        view.playing = true;
        let reads = |view: &AppView<'_>| {
            with_context(view, None, |c| {
                (
                    c.has_sounded(),
                    c.sounding_bar(),
                    c.sounding_meter().is_some(),
                )
            })
        };
        view.visual = &stale;
        assert_eq!(reads(&view), (false, None, false), "geração anterior");
        view.visual = &sounded;
        assert_eq!(reads(&view), (true, Some(5), true));
        view.visual = &counting;
        assert_eq!(
            reads(&view),
            (true, None, true),
            "na contagem, sem compasso"
        );
        view.preset = &poly;
        for (visual, shown) in [(&stale, false), (&sounded, true)] {
            view.visual = visual;
            assert_eq!(
                with_context(&view, None, |c| c.sounding_poly().is_some()),
                shown
            );
        }
        view.playing = false;
        assert_eq!(reads(&view), (false, None, false), "parado");
    }

    fn other(mode: PlaybackMode) -> PlaybackMode {
        match mode {
            PlaybackMode::Meter => PlaybackMode::Poly,
            PlaybackMode::Poly => PlaybackMode::Meter,
        }
    }

    /// A tela descreve o modo que soa, tocando, e o do Play dela, parado; as telas sem
    /// modo próprio descrevem o do preset. A unidade do BPM mostrado só existe quando ela
    /// descreve o Compasso (a poli conta pulsos) (U10-4, U11-1).
    #[test]
    fn described_mode_and_shown_unit_follow_the_screen_and_what_sounds() {
        let ctl = controller();
        let now = Instant::now();
        let mut preset = ctl.view(now).preset.clone();
        for mode in [PlaybackMode::Meter, PlaybackMode::Poly] {
            preset.mode = mode;
            let mut view = ctl.view(now);
            view.preset = &preset;
            for screen in [None, Some(mode), Some(other(mode))] {
                let stopped = screen.unwrap_or(mode);
                let (described, unit) =
                    with_context(&view, screen, |c| (c.described_mode(), c.shown_unit()));
                assert_eq!(described, stopped, "parado na tela {screen:?}");
                assert_eq!(unit.is_some(), stopped == PlaybackMode::Meter, "{unit:?}");
            }
            view.playing = true;
            for screen in [None, Some(mode), Some(other(mode))] {
                let (described, unit) =
                    with_context(&view, screen, |c| (c.described_mode(), c.shown_unit()));
                assert_eq!(described, mode, "tocando, o que soa ({screen:?})");
                assert_eq!(unit.is_some(), mode == PlaybackMode::Meter, "{unit:?}");
            }
        }
    }

    /// As palavras do que conta como compasso saem do substantivo do domain
    /// (`PlaybackMode::bar_noun`, E12-1), pelo modo descrito (U12-1).
    #[test]
    fn bar_word_follows_the_noun_of_the_described_mode() {
        for (mode, title, plural) in [
            (PlaybackMode::Meter, "Compasso", "Compassos"),
            (PlaybackMode::Poly, "Ciclo", "Ciclos"),
        ] {
            let word = BarWord::of(mode);
            assert_eq!(word.noun(), mode.bar_noun());
            assert_eq!(
                (word.title().as_str(), word.plural_title().as_str()),
                (title, plural)
            );
        }
        let ctl = controller();
        let mut view = ctl.view(Instant::now());
        let mut preset = view.preset.clone();
        preset.mode = PlaybackMode::Poly;
        view.preset = &preset;
        view.playing = true;
        let word = with_context(&view, Some(PlaybackMode::Meter), |c| c.bar_word());
        assert_eq!(word, BarWord::of(PlaybackMode::Poly), "tocando, o que soa");
    }

    /// O Play da tela toca no modo dela (o do preset nas telas sem modo próprio) e promete
    /// o Espaço só quando o Espaço faz o mesmo: com outro modo tocando, troca de modo
    /// (U10-2, U11-7).
    #[test]
    fn play_state_uses_the_mode_of_the_screen() {
        let ctl = controller();
        let now = Instant::now();
        let mut preset = ctl.view(now).preset.clone();
        for mode in [PlaybackMode::Meter, PlaybackMode::Poly] {
            preset.mode = mode;
            let mut view = ctl.view(now);
            view.preset = &preset;
            for screen in [None, Some(mode), Some(other(mode))] {
                assert_eq!(
                    with_context(&view, screen, |c| c.play_mode()),
                    screen.unwrap_or(mode)
                );
                assert_eq!(
                    with_context(&view, screen, |c| c.play_state()),
                    PlayState::Start
                );
            }
            view.playing = true;
            for screen in [None, Some(mode)] {
                assert_eq!(
                    with_context(&view, screen, |c| c.play_state()),
                    PlayState::Stop
                );
            }
            assert_eq!(
                with_context(&view, Some(other(mode)), |c| c.play_state()),
                PlayState::Switch(other(mode))
            );
        }
    }

    /// O Play da tela para só o modo que está tocando; nos outros casos toca no modo dela.
    #[test]
    fn play_or_stop_stops_only_the_mode_that_is_playing() {
        let ctl = controller();
        let now = Instant::now();
        let mut meter = ctl.view(now).preset.clone();
        meter.mode = PlaybackMode::Meter;
        for playing in [false, true] {
            let mut view = ctl.view(now);
            view.preset = &meter;
            view.playing = playing;
            let meter_action = if playing {
                AppAction::Stop
            } else {
                AppAction::Play(PlaybackMode::Meter)
            };
            for screen in [None, Some(PlaybackMode::Meter)] {
                assert_eq!(
                    with_context(&view, screen, |c| c.play_or_stop()),
                    meter_action
                );
            }
            assert_eq!(
                with_context(&view, Some(PlaybackMode::Poly), |c| c.play_or_stop()),
                AppAction::Play(PlaybackMode::Poly)
            );
        }
    }
}
