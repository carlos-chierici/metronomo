//! Card “Compasso” (P2): leitura grande N/D, numerador com stepper redondo próprio,
//! unidade segmentada, o pulso (só em compasso composto), compassos comuns em grade e o
//! agrupamento no rodapé.

use std::sync::LazyLock;

use domain::{Meter, Pulse, TimeSignature};
use egui::{CornerRadius, Role, Sense, Ui, WidgetInfo, vec2};

use super::CAPTION_W;
use crate::context::ScreenContext;
use crate::theme::{Palette, bold};
use crate::widgets::{
    BpmNudges, ChipGrid, Keyed, Segment, Segmented, Stepper, StepperLabels, TARGET, caption,
    caption_hinted, caption_sized, card, hint, value_row,
};

/// Espaço entre as linhas da pilha ao lado da leitura do card Compasso (“Numerador”,
/// “Unidade” e a de baixo: “Cada clique = …” no simples, “2 tempos de 3 colcheias” no
/// pontuado) e até a linha “Pulso” do composto.
const METER_ROW_GAP: f32 = 4.0;

/// Textos do card Compasso e do título dos tempos de uma fórmula (U5-4, U6-5): montados
/// uma vez por fórmula, não a cada quadro.
pub(super) struct MeterTexts {
    /// “TEMPOS DO COMPASSO · 6/8 (♩.)” (título de seção, já em caixa alta).
    pub title: String,
    /// “6/8” da leitura grande e o nome dela no leitor de tela (“Compasso 6/8”).
    signature: String,
    readout_name: String,
    /// “2 tempos de 3 colcheias” (só no pontuado).
    summary: Option<String>,
    /// Agrupamento dos acentos (“Simples”, “3 + 2”…).
    grouping: String,
    /// A linha “Pulso” (só no composto).
    pulse: Option<PulseRow>,
}

impl MeterTexts {
    pub(super) fn of(meter: Meter) -> Self {
        let signature = meter.signature().label();
        Self {
            title: format!("Tempos do compasso · {}", meter.label()).to_uppercase(),
            readout_name: format!("Compasso {signature}"),
            signature,
            summary: meter.beat_summary(),
            grouping: meter.grouping().label(),
            pulse: meter.is_compound().then(|| PulseRow::of(meter)),
        }
    }
}

/// Nomes do stepper do numerador.
static NUMERATOR: LazyLock<StepperLabels> = LazyLock::new(|| StepperLabels::new("numerador"));

/// Quantos denominadores o seletor da unidade tem.
const DENOMINATORS: usize = TimeSignature::DENOMINATORS.len();

/// Textos dos denominadores (“8” e “Unidade 8 (colcheia)”), com os nomes das figuras do
/// domain (U5-5).
static DENOMINATOR_TEXTS: LazyLock<[(String, String); DENOMINATORS]> = LazyLock::new(|| {
    TimeSignature::DENOMINATORS.map(|den| {
        let figure = Meter::new(TimeSignature::new(1, den), Pulse::Figure).unit();
        (
            den.to_string(),
            format!("Unidade {den} ({})", figure.name()),
        )
    })
});

/// Denominadores como controle segmentado (rótulo curto e nome lido pelo leitor de tela).
static DENOMINATOR_SEGMENTS: LazyLock<[Segment<'static>; DENOMINATORS]> = LazyLock::new(|| {
    DENOMINATOR_TEXTS
        .each_ref()
        .map(|(label, accessible)| Segment::new(label, accessible))
});

/// Dica do rótulo “Unidade”.
const UNIT_HINT: &str = "Nota do número de baixo do compasso";

/// Dica do card Compasso sobre o efeito da unidade (numa linha só a 380 px, D25).
const UNIT_EFFECT_HINT: &str = "A unidade define a nota do clique e o agrupamento.";

/// Coluna do rótulo “Pulso” (menor que a das linhas da pilha da leitura; cabe o texto
/// com o sublinhado da dica).
const PULSE_CAPTION_W: f32 = 32.0;
/// Dica do rótulo e dos segmentos “Pulso” (no composto, no lugar da dica do rodapé).
const PULSE_HINT: &str = "No compasso composto o tempo é a figura ou a figura pontuada. \
     Trocar o pulso converte o BPM sem mudar o andamento.";

/// Desenha o card. As escolhas passam pelas regras do domain (`choose_signature`,
/// `set_pulse`); os textos vêm do cache da fórmula.
///
/// Com o treinador tocando, a linha “Pulso” fica desabilitada (sempre converte o BPM,
/// X5-1); o numerador, a unidade e os compassos comuns continuam livres e a application
/// recusa, com um aviso, só a escolha que converteria o BPM (entrar ou sair do pontuado
/// na mesma figura, §4.6.3).
pub(super) fn show(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut Keyed<Meter, MeterTexts>,
) {
    let locked = ctx.view.trainer_locked;
    card(ui, p, Some("COMPASSO"), |ui| {
        let meter = ctx.draft.measure().meter();
        let texts = texts.get(meter, |m| MeterTexts::of(*m));
        let ts = meter.signature();
        // A leitura cobre as duas linhas de controle; no simples, a unidade do tempo fica
        // logo abaixo do seletor (Q2) e, no pontuado, os tempos efetivos (“2 tempos de 3
        // colcheias”). No composto, a linha do pulso segue a pilha com o mesmo espaçamento
        // e o segmento escolhido já diz o que vale um tempo: “Cada clique/tempo = …” fica
        // só no simples e a coluna cabe a 1280×860 com folga (D25).
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = METER_ROW_GAP;
            ui.horizontal_top(|ui| {
                meter_readout(ui, p, texts);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    if let Some(num) = numerator_row(ui, p, ts) {
                        ctx.draft.choose_signature(ts.with_num(num));
                    }
                    if let Some(den) = denominator_row(ui, p, ts) {
                        ctx.draft.choose_signature(ts.with_den(den));
                    }
                    if !meter.is_compound() {
                        caption(ui, p, meter.unit().beat_line());
                    }
                    if let Some(summary) = &texts.summary {
                        caption(ui, p, summary);
                    }
                });
            });
            if let Some(pulse) = texts.pulse.as_ref().and_then(|row| row.show(ui, p, locked)) {
                ctx.draft.set_pulse(pulse);
            }
        });
        if let Some(common) = common_meters(ui, p, ts) {
            ctx.draft.choose_signature(common);
        }
        value_row(ui, p, "Agrupamento (acentos secundários)", &texts.grouping);
        // No composto a dica fica no rótulo “Pulso” (a coluna cabe a 1280×860, D25).
        if !meter.is_compound() {
            hint(ui, p, UNIT_EFFECT_HINT);
        }
    });
}

/// Linha “Pulso  [♪ colcheia | ♩. semínima pontuada]” do compasso composto. Os textos vêm
/// da unidade do domain em cada pulso (em /16: ♬ semicolcheia | ♪. colcheia pontuada); o
/// nome acessível de cada segmento é “Pulso ♩. (semínima pontuada)” e a dica do pulso é a
/// descrição dos dois (U5-6). Montada uma vez por fórmula ([`MeterTexts`]).
struct PulseRow {
    labels: [(&'static str, String); 2],
    selected: usize,
}

impl PulseRow {
    fn of(meter: Meter) -> Self {
        let labels = Pulse::ALL.map(|pulse| {
            let unit = meter.with_pulse(pulse).unit();
            (unit.choice_label(), format!("Pulso {}", unit.label()))
        });
        let selected = Pulse::ALL
            .iter()
            .position(|p| *p == meter.pulse())
            .unwrap_or(0);
        Self { labels, selected }
    }

    /// Desenha e devolve o pulso clicado. Com o treinador tocando (`locked`), os segmentos
    /// ficam desabilitados com a dica do bloqueio: trocar o pulso converteria o BPM que o
    /// treinador controla (X5-1).
    fn show(&self, ui: &mut Ui, p: &Palette, locked: bool) -> Option<Pulse> {
        let segments = self
            .labels
            .each_ref()
            .map(|(label, accessible)| Segment::new(label, accessible));
        let mut wanted = None;
        ui.horizontal(|ui| {
            // Fora da pilha da leitura: o rótulo só ocupa o que precisa (os dois nomes
            // inteiros cabem na coluna de 380 px, com folga).
            caption_hinted(ui, p, "Pulso", PULSE_CAPTION_W, PULSE_HINT);
            ui.add_enabled_ui(!locked, |ui| {
                let clicked = Segmented::new(&segments, Some(self.selected))
                    .hint(PULSE_HINT)
                    .disabled_hint(BpmNudges::LOCKED_HINT)
                    .show(ui, p);
                wanted = clicked.and_then(|i| Pulse::ALL.get(i).copied());
            });
        });
        wanted
    }
}

/// Leitura grande “N/D” (lida como “Compasso N/D”).
fn meter_readout(ui: &mut Ui, p: &Palette, texts: &MeterTexts) {
    let height = 2.0 * TARGET + METER_ROW_GAP;
    let (rect, response) = ui.allocate_exact_size(vec2(92.0, height), Sense::hover());
    let name = texts.readout_name.as_str();
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(12), p.field);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        &texts.signature,
        bold(32.0),
        p.text,
    );
}

/// “Numerador  (−) N (+)”: botões redondos de contorno (não se confundem com os chips).
fn numerator_row(ui: &mut Ui, p: &Palette, ts: TimeSignature) -> Option<u8> {
    let mut wanted = None;
    ui.horizontal(|ui| {
        caption_sized(ui, p, "Numerador", CAPTION_W);
        let mut n = i32::from(ts.num());
        if Stepper::new(&NUMERATOR, 1, i32::from(TimeSignature::MAX_BEATS))
            .round()
            .value_width(40.0)
            .show(ui, p, &mut n)
        {
            wanted = u8::try_from(n).ok();
        }
    });
    wanted
}

/// “Unidade  [2|4|8|16]” (a dica do rótulo explica o número de baixo).
fn denominator_row(ui: &mut Ui, p: &Palette, ts: TimeSignature) -> Option<u8> {
    let mut wanted = None;
    ui.horizontal(|ui| {
        caption_hinted(ui, p, "Unidade", CAPTION_W, UNIT_HINT);
        let selected = TimeSignature::DENOMINATORS
            .iter()
            .position(|d| *d == ts.den());
        if let Some(i) = Segmented::new(DENOMINATOR_SEGMENTS.as_slice(), selected).show(ui, p) {
            wanted = TimeSignature::DENOMINATORS.get(i).copied();
        }
    });
    wanted
}

/// Rótulos dos compassos comuns (“2/4”, “6/8”…), montados uma vez só.
static COMMON_METER_LABELS: LazyLock<Vec<String>> =
    LazyLock::new(|| common_meter_list().iter().map(|m| m.label()).collect());

/// Compassos comuns, na ordem de [`TimeSignature::PRESETS`].
fn common_meter_list() -> [TimeSignature; TimeSignature::PRESETS.len()] {
    TimeSignature::PRESETS.map(|(n, d)| TimeSignature::new(n, d))
}

/// Atalhos de compasso em grade de 4 colunas de mesma largura.
fn common_meters(ui: &mut Ui, p: &Palette, ts: TimeSignature) -> Option<TimeSignature> {
    let meters = common_meter_list();
    let selected = meters.iter().position(|m| *m == ts);
    ChipGrid::new(COMMON_METER_LABELS.as_slice(), selected)
        .show(ui, p)
        .and_then(|i| meters.get(i).copied())
}

#[cfg(test)]
mod tests {
    use super::super::MetronomeScreen;
    use super::super::fixtures::{dotted_six_eight, harness};
    use super::*;
    use crate::testkit::{
        ScreenHarness, ViewTweak, controller, controller_editing, nodes_labeled, nodes_where,
    };

    const PULSE_FIGURE: &str = "Pulso ♪ (colcheia)";
    const PULSE_DOTTED: &str = "Pulso ♩. (semínima pontuada)";

    /// A linha “Pulso” só aparece em compasso composto, com os nomes da unidade (/16:
    /// semicolcheia e colcheia pontuada) — R1-5.
    #[test]
    fn pulse_row_appears_only_in_compound_meters() {
        let out = harness(controller()).frame_with(&ViewTweak::default()).1;
        assert!(
            nodes_labeled(&out, PULSE_FIGURE).is_empty(),
            "4/4 sem pulso"
        );
        assert!(nodes_labeled(&out, "Pulso").is_empty());
        for (num, den, pulses) in [
            (6, 8, [PULSE_FIGURE, PULSE_DOTTED]),
            (
                9,
                16,
                ["Pulso ♬ (semicolcheia)", "Pulso ♪. (colcheia pontuada)"],
            ),
        ] {
            let ctl = controller_editing(|p| p.choose_signature(TimeSignature::new(num, den)));
            let out = harness(ctl).frame_with(&ViewTweak::default()).1;
            for pulse in pulses {
                assert_eq!(nodes_labeled(&out, pulse).len(), 1, "{num}/{den}: {pulse}");
            }
        }
        let ctl = controller_editing(|p| p.choose_signature(TimeSignature::new(7, 8)));
        let out = harness(ctl).frame_with(&ViewTweak::default()).1;
        assert!(
            nodes_labeled(&out, PULSE_FIGURE).is_empty(),
            "7/8 sem pulso"
        );
    }

    /// 6/8 pontuado: o pulso ♩. escolhido (no lugar de “Cada tempo = ♩.”, D25), “2 tempos
    /// de 3 colcheias”, a legenda “♩. = 60”, 2 blocos de tempo e só as subdivisões do tempo
    /// pontuado (R1-2, R1-5).
    #[test]
    fn dotted_meter_shows_the_dotted_beat_everywhere_on_the_screen() {
        let out = harness(controller_editing(dotted_six_eight))
            .frame_with(&ViewTweak::default())
            .1;
        assert!(
            nodes_labeled(&out, "Cada tempo = ♩. (semínima pontuada)").is_empty(),
            "no composto o segmento do pulso diz o que vale um tempo"
        );
        assert_eq!(
            crate::testkit::is_selected(&out, PULSE_DOTTED),
            Some(true),
            "pulso pontuado escolhido"
        );
        assert_eq!(nodes_labeled(&out, "2 tempos de 3 colcheias").len(), 1);
        assert_eq!(
            nodes_labeled(&out, "TEMPOS DO COMPASSO · 6/8 (♩.)").len(),
            1
        );
        let shapes = crate::testkit::text_shapes(&out);
        assert!(shapes.iter().any(|t| t == "♩. = 60"), "legenda: {shapes:?}");
        let blocks = nodes_where(&out, |l| l.starts_with("Tempo ") && l.ends_with("alterar."));
        assert_eq!(blocks.len(), 2, "um bloco por tempo pontuado");
        for chip in [
            "Semínima pontuada (1 por tempo)",
            "Colcheias (3 por tempo)",
            "Semicolcheias (6 por tempo)",
        ] {
            assert_eq!(nodes_labeled(&out, chip).len(), 1, "{chip}");
        }
        for gone in [
            "Tercinas (3 por tempo)",
            "Colcheias com swing",
            "Semínima (1 por tempo)",
        ] {
            assert!(nodes_labeled(&out, gone).is_empty(), "{gone}");
        }
        assert_eq!(nodes_labeled(&out, "Simples").len(), 1, "2 tempos: simples");
        let elided = crate::testkit::elided_texts(&out);
        assert!(elided.is_empty(), "nada cortado no card: {elided:?}");
        assert_eq!(
            crate::testkit::description_of(&out, "Pulso").as_deref(),
            Some(PULSE_HINT)
        );
        assert!(
            nodes_labeled(&out, UNIT_EFFECT_HINT).is_empty(),
            "no composto a dica do rodapé vira a dica do pulso"
        );
    }

    /// Rótulos novos do card: “Numerador”, “Unidade” com a dica do número de baixo e os
    /// segmentos “Unidade N (…)”; em modo figura continua “Cada clique = …”.
    #[test]
    fn meter_card_uses_the_new_terms() {
        let out = harness(controller()).frame_with(&ViewTweak::default()).1;
        assert_eq!(nodes_labeled(&out, "Numerador").len(), 1);
        assert!(nodes_labeled(&out, "Tempos").is_empty());
        assert!(nodes_labeled(&out, "Figura").is_empty());
        assert_eq!(
            crate::testkit::description_of(&out, "Unidade").as_deref(),
            Some(UNIT_HINT)
        );
        assert_eq!(nodes_labeled(&out, "Unidade 8 (colcheia)").len(), 1);
        assert_eq!(nodes_labeled(&out, "Cada clique = ♩ (semínima)").len(), 1);
        assert!(nodes_where(&out, |l| l.contains(" tempos de ")).is_empty());
    }

    /// O card Compasso diz a figura do clique e o BPM mostra “figura = n” (Q2).
    #[test]
    fn figure_is_shown_in_the_meter_card_and_the_bpm_caption() {
        let ctl = controller_editing(|p| p.choose_signature(TimeSignature::new(5, 16)));
        let bpm = ctl.view(std::time::Instant::now()).preset.bpm.rounded();
        let mut h = harness(ctl);
        let out = h.frame_with(&ViewTweak::default()).1;
        assert_eq!(
            nodes_labeled(&out, "Cada clique = ♬ (semicolcheia)").len(),
            1
        );
        assert_eq!(
            nodes_labeled(&out, "3 + 2").len(),
            1,
            "5/16 agrupa como 5/8"
        );
        assert_eq!(nodes_labeled(&out, UNIT_EFFECT_HINT).len(), 1);
        let shapes = crate::testkit::text_shapes(&out);
        assert!(
            shapes.iter().any(|t| t == &format!("♬ = {bpm}")),
            "legenda do BPM com a figura: {shapes:?}"
        );
    }

    /// Botões −/+ do numerador são redondos de contorno, distintos dos chips (P2).
    #[test]
    fn numerator_has_its_own_round_stepper() {
        let mut h = ScreenHarness::new(controller(), MetronomeScreen::default(), 1024.0, 900.0);
        h.frame();
        let out = h.frame_with(&ViewTweak::default()).1;
        let plus = nodes_labeled(&out, "Aumentar numerador");
        assert_eq!(plus.len(), 1);
        assert!(
            (plus[0].width() - plus[0].height()).abs() < 0.5,
            "redondo: {:?}",
            plus[0]
        );
        assert_eq!(
            nodes_labeled(&out, "Compasso 4/4").len(),
            1,
            "leitura grande N/D"
        );
        for den in ["Unidade 2 (mínima)", "Unidade 16 (semicolcheia)"] {
            assert_eq!(nodes_labeled(&out, den).len(), 1, "{den}");
        }
        let chips = ["2/4", "12/8"].map(|l| nodes_labeled(&out, l)[0].width());
        assert!(
            (chips[0] - chips[1]).abs() < 0.5,
            "chips de largura uniforme"
        );
    }

    /// Clicar no “+” do numerador vira uma edição do preset nas ações do quadro: o
    /// `ScreenHarness` segue a regra dos rascunhos da moldura (U6-14).
    #[test]
    fn numerator_click_becomes_a_preset_edit() {
        let mut h = harness(controller());
        let out = h.frame_with(&ViewTweak::default()).1;
        let actions = h.click(nodes_labeled(&out, "Aumentar numerador")[0]);
        let edited: Vec<u8> = actions
            .iter()
            .filter_map(|a| match a {
                application::AppAction::EditPreset(p) => {
                    Some(p.measure().meter().signature().num())
                }
                _ => None,
            })
            .collect();
        assert_eq!(edited, [5], "4/4 → 5/4 numa edição: {actions:?}");
    }

    /// Pelo teclado, o “+” que leva o numerador ao máximo passa o foco ao “−” em vez de
    /// perdê-lo ao se desabilitar (U12-4): 15 → Enter em “Aumentar numerador” → 16.
    #[test]
    fn numerator_at_the_limit_hands_the_focus_to_the_opposite_button() {
        use crate::testkit::{AppHarness, focused_label};
        let mut ctl = controller_editing(|p| p.choose_signature(TimeSignature::new(15, 4)));
        ctl.dispatch(
            application::AppAction::SetScreen(crate::router::ScreenId::Metronome.key().to_owned()),
            std::time::Instant::now(),
        );
        let mut h = AppHarness::new(ctl, egui::vec2(1280.0, 860.0));
        h.focus("Aumentar numerador");
        let out = h.press(egui::Key::Enter);
        let view = h.shell.controller().view(std::time::Instant::now());
        assert_eq!(view.preset.measure().meter().signature().num(), 16);
        assert_eq!(
            crate::testkit::is_disabled(&out, "Aumentar numerador"),
            Some(true)
        );
        assert_eq!(focused_label(&out).as_deref(), Some("Diminuir numerador"));
        let out = h.press(egui::Key::Enter);
        let view = h.shell.controller().view(std::time::Instant::now());
        assert_eq!(
            view.preset.measure().meter().signature().num(),
            15,
            "o “−” anda"
        );
        assert_eq!(focused_label(&out).as_deref(), Some("Diminuir numerador"));
    }

    /// Os textos do card Compasso só são refeitos quando a fórmula muda (U5-4).
    #[test]
    fn meter_texts_are_rebuilt_only_on_change() {
        let dotted = Meter::new(TimeSignature::new(6, 8), Pulse::Dotted);
        let mut cache: Keyed<Meter, MeterTexts> = Keyed::default();
        let title = cache.get(dotted, |m| MeterTexts::of(*m)).title.as_ptr();
        assert_eq!(
            cache.get(dotted, |_| unreachable!()).title.as_ptr(),
            title,
            "mesmos textos"
        );
        let texts = cache.get(dotted, |m| MeterTexts::of(*m));
        assert_eq!(texts.title, "TEMPOS DO COMPASSO · 6/8 (♩.)");
        assert_eq!(texts.signature, "6/8");
        assert_eq!(texts.readout_name, "Compasso 6/8");
        assert_eq!(texts.summary.as_deref(), Some("2 tempos de 3 colcheias"));
        assert!(texts.pulse.is_some());
        let simple = cache.get(Meter::default(), |m| MeterTexts::of(*m));
        assert_eq!(simple.title, "TEMPOS DO COMPASSO · 4/4");
        assert!(simple.pulse.is_none() && simple.summary.is_none());
    }

    /// Os rótulos dos denominadores vêm dos nomes das figuras do domain (U5-5).
    #[test]
    fn denominator_segments_name_the_domain_figures() {
        let names: Vec<(&str, &str)> = DENOMINATOR_SEGMENTS
            .iter()
            .map(|s| (s.label, s.accessible))
            .collect();
        assert_eq!(
            names,
            [
                ("2", "Unidade 2 (mínima)"),
                ("4", "Unidade 4 (semínima)"),
                ("8", "Unidade 8 (colcheia)"),
                ("16", "Unidade 16 (semicolcheia)"),
            ]
        );
    }
}
