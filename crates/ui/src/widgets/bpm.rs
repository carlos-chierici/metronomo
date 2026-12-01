//! Controles do BPM: a leitura grande e os botões de passo (−5/−1/+1/+5), com o bloqueio
//! do treinador e a dica dele num lugar só (Metrônomo, Polirritmia e modo compacto).

use domain::{BeatUnit, Bpm, TempoMarking};
use egui::{Align2, Color32, FontId, Role, Sense, Ui, Vec2, WidgetInfo, vec2};

use crate::theme::{Palette, bold};
use crate::widgets::cache::Keyed;
use crate::widgets::controls::{Button, hint};

/// Um botão de passo do BPM: texto, dica (também o nome lido pelo leitor de tela), passo
/// e tamanho.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BpmStep {
    pub label: &'static str,
    pub hint: &'static str,
    pub delta: i32,
    pub size: Vec2,
}

impl BpmStep {
    pub const fn new(label: &'static str, hint: &'static str, delta: i32, size: Vec2) -> Self {
        Self {
            label,
            hint,
            delta,
            size,
        }
    }
}

/// Grupo de botões de passo do BPM, desenhados no layout corrente. Bloqueados enquanto o
/// treinador controla o BPM: a dica de hover de cada botão vira
/// [`BpmNudges::LOCKED_HINT`] (diz por quê, também no modo compacto, que não mostra a
/// dica fixa).
pub struct BpmNudges<'a> {
    steps: &'a [BpmStep],
    locked: bool,
}

impl<'a> BpmNudges<'a> {
    /// Por que os botões (e o slider) estão bloqueados.
    pub const LOCKED_HINT: &'static str = "O treinador controla o BPM enquanto toca.";

    pub fn new(steps: &'a [BpmStep], locked: bool) -> Self {
        Self { steps, locked }
    }

    /// Soma das larguras dos botões (sem os espaços entre eles).
    pub fn buttons_width(&self) -> f32 {
        self.steps.iter().map(|s| s.size.x).sum()
    }

    /// Largura do grupo com `gap` entre os botões.
    pub fn width(&self, gap: f32) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let gaps = self.steps.len().saturating_sub(1) as f32;
        self.buttons_width() + gaps * gap
    }

    /// Desenha os botões no layout corrente; devolve o passo clicado.
    pub fn show(&self, ui: &mut Ui, p: &Palette) -> Option<i32> {
        let mut clicked = None;
        for step in self.steps {
            if Button::new(step.label)
                .min_size(step.size)
                .enabled(!self.locked)
                .hint(step.hint)
                .disabled_hint(Self::LOCKED_HINT)
                .show(ui, p)
                .clicked()
            {
                clicked = Some(step.delta);
            }
        }
        clicked
    }

    /// Desenha numa linha própria, centralizada, com `gap` entre os botões; devolve o
    /// passo clicado.
    pub fn show_centered(&self, ui: &mut Ui, p: &Palette, gap: f32) -> Option<i32> {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.add_space(((ui.available_width() - self.width(gap)) / 2.0).max(0.0));
            self.show(ui, p)
        })
        .inner
    }

    /// A dica do bloqueio, só quando bloqueado.
    pub fn lock_hint(ui: &mut Ui, p: &Palette, locked: bool) {
        if locked {
            hint(ui, p, Self::LOCKED_HINT);
        }
    }
}

/// Nome do andamento em caixa alta (“ALLEGRO”), a legenda da leitura grande na
/// Polirritmia e no compacto e o rótulo acima dela no Metrônomo: refeito só quando o
/// andamento muda (U6-5).
#[derive(Default)]
pub struct MarkingCaption {
    text: Keyed<TempoMarking, String>,
}

impl MarkingCaption {
    pub fn get(&mut self, bpm: Bpm) -> &str {
        self.text.get(bpm.marking(), |m| m.name().to_uppercase())
    }
}

/// Leitura grande do BPM com uma legenda embaixo (“♩. = 60” ou o nome do andamento).
pub struct BpmReadout<'a> {
    pub bpm: Bpm,
    /// Unidade que o BPM conta (lida pelo leitor de tela: “60 BPM de semínima pontuada”);
    /// `None` quando o BPM não é de uma figura (polirritmia: pulsos da referência ou o ciclo
    /// de 1 tempo).
    pub unit: Option<BeatUnit>,
    pub size: Vec2,
    pub number_font: f32,
    pub caption: &'a str,
    pub caption_font: FontId,
    pub caption_color: Color32,
}

impl BpmReadout<'_> {
    /// Texto lido pelo leitor de tela: o número, a unidade por extenso (a legenda só tem o
    /// glifo) e o andamento.
    fn accessible(&self) -> String {
        let marking = self.bpm.marking().name();
        match self.unit {
            Some(unit) => format!("{} BPM de {}, {marking}", self.bpm.rounded(), unit.name()),
            None => format!("{} BPM, {marking}", self.bpm.rounded()),
        }
    }

    pub fn show(self, ui: &mut Ui, p: &Palette) {
        let (rect, response) = ui.allocate_exact_size(self.size, Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, self.accessible()));
        let painter = ui.painter();
        painter.text(
            rect.center() - vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            self.bpm.rounded().to_string(),
            bold(self.number_font),
            p.text,
        );
        painter.text(
            rect.center_bottom() - vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            self.caption,
            self.caption_font,
            self.caption_color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{UiHarness, description_of, is_disabled, nodes_labeled};

    const STEPS: [BpmStep; 2] = [
        BpmStep::new("−5", "−5 BPM", -5, vec2(52.0, 52.0)),
        BpmStep::new("+1", "+1 BPM", 1, vec2(44.0, 44.0)),
    ];

    #[test]
    fn width_adds_the_buttons_and_the_gaps() {
        let nudges = BpmNudges::new(&STEPS, false);
        assert!((nudges.buttons_width() - 96.0).abs() < 0.01);
        assert!((nudges.width(6.0) - 102.0).abs() < 0.01);
    }

    /// Cada botão tem o tamanho e a dica do passo; bloqueados, ficam desabilitados e a dica
    /// do treinador aparece.
    #[test]
    fn steps_keep_their_size_and_lock_with_the_trainer() {
        for locked in [false, true] {
            let mut h = UiHarness::new(400.0, 200.0);
            let out = h.frame_output(|ui, p| {
                ui.horizontal(|ui| BpmNudges::new(&STEPS, locked).show(ui, p));
                BpmNudges::lock_hint(ui, p, locked);
            });
            let big = nodes_labeled(&out, "−5")[0];
            assert!((big.width() - 52.0).abs() < 0.5 && (big.height() - 52.0).abs() < 0.5);
            assert_eq!(is_disabled(&out, "+1"), Some(locked));
            assert_eq!(
                nodes_labeled(&out, BpmNudges::LOCKED_HINT).len(),
                usize::from(locked)
            );
        }
    }

    /// A leitura diz a unidade por extenso (a legenda só tem o glifo) — U5-7.
    #[test]
    fn readout_reads_the_unit_by_name() {
        let mut preset = domain::Preset::default();
        preset.choose_signature(domain::TimeSignature::new(6, 8));
        let unit = preset.measure().meter().unit();
        for (unit, expected) in [
            (Some(unit), "60 BPM de semínima pontuada, Larghetto"),
            (None, "60 BPM, Larghetto"),
        ] {
            let mut h = UiHarness::new(400.0, 200.0);
            let out = h.frame_output(|ui, p| {
                BpmReadout {
                    bpm: Bpm::new(60.0),
                    unit,
                    size: vec2(200.0, 100.0),
                    number_font: 60.0,
                    caption: "♩. = 60",
                    caption_font: bold(13.0),
                    caption_color: p.text2,
                }
                .show(ui, p);
            });
            assert_eq!(nodes_labeled(&out, expected).len(), 1, "{expected}");
        }
    }

    /// Bloqueado, o hover de cada botão diz por quê (o compacto não tem a dica fixa);
    /// liberado, mostra o passo.
    #[test]
    fn locked_buttons_hover_with_the_trainer_hint() {
        for (locked, expected) in [(false, "+1 BPM"), (true, BpmNudges::LOCKED_HINT)] {
            let mut h = UiHarness::new(400.0, 200.0);
            let out = h.frame_output(|ui, p| {
                ui.horizontal(|ui| BpmNudges::new(&STEPS, locked).show(ui, p));
            });
            assert_eq!(description_of(&out, "+1").as_deref(), Some(expected));
        }
    }

    #[test]
    fn marking_caption_is_rebuilt_only_when_the_marking_changes() {
        let mut caption = MarkingCaption::default();
        let first = caption.get(Bpm::new(120.0)).as_ptr();
        assert_eq!(
            caption.get(Bpm::new(130.0)).as_ptr(),
            first,
            "mesmo Allegro"
        );
        assert_eq!(caption.get(Bpm::new(130.0)), "ALLEGRO");
        assert_eq!(caption.get(Bpm::new(60.0)), "LARGHETTO");
    }
}
