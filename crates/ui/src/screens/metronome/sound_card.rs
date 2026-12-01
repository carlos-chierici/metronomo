//! Card “Som e mixagem”: timbre (com “ouvir” e o porquê de a voz estar indisponível) e os
//! volumes.

use application::AppAction;
use application::view::{AppView, AudioPhase};
use domain::{Pitch, SoundKind};
use egui::{Id, Ui};

use super::CAPTION_W;
use crate::context::ScreenContext;
use crate::theme::Palette;
use crate::widgets::icons::Icon;
use crate::widgets::{Button, caption_hinted, caption_sized, card, volume_row};

pub(super) fn show(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    card(ui, p, Some("SOM E MIXAGEM"), |ui| {
        ui.horizontal(|ui| {
            // Por que a voz está indisponível fica na dica do rótulo (sem uma linha a mais
            // na coluna, que cabe a 1280×860 com folga, D25).
            let status = VoiceStatus::of(ctx.view);
            let label = match status.reason() {
                Some(why) => caption_hinted(ui, p, "Timbre", CAPTION_W, why),
                None => caption_sized(ui, p, "Timbre", CAPTION_W),
            };
            sound_combo(ui, ctx, status, label.id);
            if Button::icon(Icon::Speaker, "Ouvir timbre")
                .show(ui, p)
                .clicked()
            {
                ctx.actions
                    .push(AppAction::PreviewSound(ctx.draft.sound, Pitch::High));
            }
        });
        ui.spacing_mut().item_spacing.y = 2.0;
        let mix = &mut ctx.draft.mix;
        // O rótulo visível é curto; o nome falado diz que é um volume (U9-2).
        for (label, name, volume) in [
            ("Geral", "Volume geral", &mut mix.master),
            ("Acento", "Volume do acento", &mut mix.accent),
            ("Tempo", "Volume do tempo", &mut mix.beat),
            ("Subdivisão", "Volume da subdivisão", &mut mix.sub),
        ] {
            volume_row(ui, p, label, name, volume);
        }
    });
}

/// Estado da contagem falada (regra única da dica do rótulo e do sufixo na lista).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VoiceStatus<'v> {
    Available,
    /// A síntese falhou (o motivo vem da fonte da voz).
    Failed(&'v str),
    /// A voz só entra com um stream aberto: a saída de áudio está abrindo, tentando de novo
    /// ou falhou (U8-3).
    NoOutput,
    /// Sintetizando, ou pronta esperando o motor parar para entrar.
    Preparing,
    /// Indisponível sem motivo conhecido (não deveria acontecer: sem dica).
    Unknown,
}

impl<'v> VoiceStatus<'v> {
    const PREPARING: &'static str = "Preparando a contagem falada…";
    const NO_OUTPUT: &'static str =
        "A contagem falada fica disponível quando a saída de áudio abrir.";

    fn of(view: &AppView<'v>) -> Self {
        if view.voice_available {
            Self::Available
        } else if let Some(why) = view.voice_message {
            Self::Failed(why)
        } else if !matches!(view.audio_phase, AudioPhase::Ready) {
            Self::NoOutput
        } else if view.voice_pending {
            Self::Preparing
        } else {
            Self::Unknown
        }
    }

    fn available(self) -> bool {
        self == Self::Available
    }

    /// Por que a voz está indisponível agora (a dica do rótulo e do item da lista).
    fn reason(self) -> Option<&'v str> {
        match self {
            Self::Available | Self::Unknown => None,
            Self::Failed(why) => Some(why),
            Self::NoOutput => Some(Self::NO_OUTPUT),
            Self::Preparing => Some(Self::PREPARING),
        }
    }

    /// Sufixo do nome da voz na lista (“Voz (preparando…)”).
    fn suffix(self) -> &'static str {
        if self == Self::Preparing {
            "preparando…"
        } else {
            "indisponível"
        }
    }
}

/// Lista dos timbres, nomeada pelo rótulo `label` ao lado (U8-1; os nomes com o estado da
/// voz só são montados com a lista aberta).
fn sound_combo(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, status: VoiceStatus<'_>, label: Id) {
    let current = ctx.draft.sound;
    let combo = egui::ComboBox::from_id_salt("timbre")
        .selected_text(current.label())
        .width(ui.available_width() - 50.0)
        .show_ui(ui, |ui| {
            for s in SoundKind::ALL {
                let available = s != SoundKind::Voice || status.available();
                let text = if available {
                    s.label().to_owned()
                } else {
                    format!("{} ({})", s.label(), status.suffix())
                };
                let mut resp =
                    ui.add_enabled(available, egui::Button::selectable(current == s, text));
                if let Some(why) = status.reason().filter(|_| !available) {
                    resp = resp.on_disabled_hover_text(why);
                }
                if resp.clicked() {
                    ctx.draft.sound = s;
                }
            }
        });
    let _ = combo.response.labelled_by(label);
}

#[cfg(test)]
mod tests {
    use application::ports::LostReason;

    use super::*;
    use crate::testkit::{ScreenHarness, TestController, ViewTweak};

    /// Sem saída de áudio aberta (abrindo, tentando de novo ou falha), a voz sintetizada
    /// fica indisponível e o rótulo diz por quê (U8-3).
    #[test]
    fn synthesized_voice_without_output_says_why() {
        let ctl = TestController::new().with_voice().build();
        let mut h = ScreenHarness::new(
            ctl,
            crate::screens::metronome::MetronomeScreen::default(),
            1024.0,
            900.0,
        );
        h.frame();
        let retrying = AudioPhase::Retrying {
            until: std::time::Instant::now(),
            reason: LostReason::Busy,
        };
        let failed = AudioPhase::Failed(LostReason::DeviceGone);
        for phase in [AudioPhase::Opening, retrying, failed] {
            let tweak = ViewTweak {
                audio_phase: Some(phase.clone()),
                ..ViewTweak::default()
            };
            let out = h.frame_with(&tweak).1;
            let view = h.ctl.view(std::time::Instant::now());
            assert!(view.voice_message.is_none(), "voz sintetizada");
            assert_eq!(
                crate::testkit::description_of(&out, "Timbre").as_deref(),
                Some(VoiceStatus::NO_OUTPUT),
                "{phase:?}"
            );
        }
        // Aberta a saída, a voz entra e a dica sai.
        for _ in 0..3 {
            h.ctl.update(std::time::Instant::now());
        }
        assert!(h.ctl.view(std::time::Instant::now()).voice_available);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(crate::testkit::description_of(&out, "Timbre"), None);
    }

    /// A lista dos timbres tem o nome do rótulo ao lado (U8-1).
    #[test]
    fn sound_combo_is_named_by_its_caption() {
        let mut h = ScreenHarness::new(
            crate::testkit::controller(),
            crate::screens::metronome::MetronomeScreen::default(),
            1024.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let names = crate::testkit::combo_names(&out);
        assert!(names.contains(&"Timbre".to_owned()), "{names:?}");
    }

    /// Os sliders da mixagem dizem que são volumes no nome falado (U9-2).
    #[test]
    fn mix_sliders_are_named_as_volumes() {
        let mut h = ScreenHarness::new(
            crate::testkit::controller(),
            crate::screens::metronome::MetronomeScreen::default(),
            1024.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let sliders: Vec<String> = crate::testkit::nodes(&out)
            .into_iter()
            .filter(|n| n.role == egui::accesskit::Role::Slider)
            .filter_map(|n| n.label)
            .collect();
        for name in [
            "Volume geral",
            "Volume do acento",
            "Volume do tempo",
            "Volume da subdivisão",
        ] {
            assert!(sliders.iter().any(|s| s == name), "{name}: {sliders:?}");
        }
    }
}
