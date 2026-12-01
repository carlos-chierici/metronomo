//! Tela 6 — Configurações.

use std::sync::LazyLock;

use application::AppAction;
use application::ports::{LatencyInfo, OutputDevice};
use application::view::{AppView, AudioPhase};
use domain::settings::{CountInBars, VisualOffsetMs};
use domain::{BufferMargin, IndicatorStyle, ThemeChoice};
use egui::{Align, Layout, RichText, Ui, vec2};

use crate::context::ScreenContext;
use crate::screens::Screen;
use crate::screens::save_dialog::Confirm;
use crate::shortcuts::{HELP, SUSPENDED_NOTE};
use crate::theme::{Palette, bold, font};
use crate::widgets::chrome::ReadOnlyTexts;
use crate::widgets::{
    Button, Chip, Keyed, Noun, Side, Slider, Tone, caption, card, columns, hint, screen_header,
    switch_row,
};

const RIGHT_COLUMN: f32 = 420.0;

/// Chips das margens do buffer: o rótulo curto e o nome lido pelo leitor de tela, com o
/// contexto (“Margem do buffer: 256 quadros”, “Margem do buffer: automática”, U10-3),
/// montados uma vez.
static MARGIN_CHIPS: LazyLock<Vec<(BufferMargin, String, String)>> = LazyLock::new(|| {
    BufferMargin::ALL
        .into_iter()
        .map(|m| {
            let name = m.frames().map_or_else(
                || "Margem do buffer: automática".to_owned(),
                |f| format!("Margem do buffer: {f} quadros"),
            );
            (m, m.label(), name)
        })
        .collect()
});

/// Nomes falados dos chips de tema e de indicador, com o grupo (“Tema: sistema”,
/// “Indicador: pêndulo”, U10-3), na ordem de `ThemeChoice::ALL` e `IndicatorStyle::ALL`.
static THEME_NAMES: LazyLock<[String; 3]> =
    LazyLock::new(|| ThemeChoice::ALL.map(|t| format!("Tema: {}", t.label().to_lowercase())));
static INDICATOR_NAMES: LazyLock<[String; 3]> = LazyLock::new(|| {
    IndicatorStyle::ALL.map(|i| format!("Indicador: {}", i.label().to_lowercase()))
});

/// Chips dos compassos de contagem: o número e o nome lido pelo leitor de tela (“1
/// compasso de contagem”, U6-13).
static COUNT_IN_CHIPS: LazyLock<Vec<(i32, String, String)>> = LazyLock::new(|| {
    (CountInBars::MIN..=CountInBars::MAX)
        .map(|n| {
            let name = Noun::new("compasso de contagem", "compassos de contagem").count(n);
            (n, n.to_string(), name)
        })
        .collect()
});

/// Textos da tela que mudam, refeitos só quando a chave muda (U6-5).
#[derive(Default)]
struct SettingsTexts {
    /// Dispositivo escolhido: o id salvo e o nome achado na lista.
    device: Keyed<(Option<String>, Option<String>), String>,
    latency: Keyed<LatencyKey, String>,
    /// Estado da saída: a fase e o nome do dispositivo aberto.
    status: Keyed<(AudioPhase, Option<String>), String>,
    /// “+40 ms” da compensação visual.
    offset: Keyed<i32, String>,
    read_only: ReadOnlyTexts,
}

impl SettingsTexts {
    fn device(&mut self, id: Option<&str>, devices: &[OutputDevice]) -> &str {
        let found = id.and_then(|id| devices.iter().find(|d| d.id == id));
        let name = found.map(|d| d.name.as_str());
        self.device.get_or(
            |(saved, shown)| saved.as_deref() == id && shown.as_deref() == name,
            || {
                let label = match (id, name) {
                    (None, _) => "Padrão do sistema".to_owned(),
                    (Some(_), Some(name)) => name.to_owned(),
                    (Some(_), None) => "Dispositivo salvo (desconectado?)".to_owned(),
                };
                ((id.map(str::to_owned), name.map(str::to_owned)), label)
            },
        )
    }

    fn latency(&mut self, lat: LatencyInfo) -> &str {
        self.latency.get(LatencyKey::of(lat), |key| key.text())
    }

    fn status(&mut self, view: &AppView<'_>) -> &str {
        let device = view.stream.map(|s| s.device_name.as_str());
        self.status.get_or(
            |(phase, name)| phase == view.audio_phase && name.as_deref() == device,
            || {
                let key = (view.audio_phase.clone(), device.map(str::to_owned));
                (key, audio_status(view))
            },
        )
    }

    fn offset(&mut self, ms: i32) -> &str {
        self.offset.get(ms, |ms| format!("{ms:+} ms"))
    }
}

#[derive(Default)]
pub struct SettingsScreen {
    devices_requested: bool,
    confirm: Confirm,
    texts: SettingsTexts,
}

impl Screen for SettingsScreen {
    fn show(&mut self, ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>) {
        let p = *ctx.palette;
        if !self.devices_requested {
            // Enumeração cara: só na primeira vez que a tela abre; depois, pelo botão
            // “Atualizar” (a lista fica em cache no controlador).
            self.devices_requested = true;
            ctx.actions.push(AppAction::RefreshDevices);
        }
        screen_header(ui, &p, "Configurações", "", |_| {});
        ui.add_space(8.0);
        let Self { confirm, texts, .. } = self;
        columns(ui, RIGHT_COLUMN, |ui, side| match side {
            Side::Left => {
                audio_card(ui, ctx, &p, texts);
                ui.add_space(8.0);
                sync_card(ui, ctx, &p, texts);
                ui.add_space(8.0);
                shortcuts_card(ui, &p);
            }
            Side::Right => {
                appearance_card(ui, ctx, &p);
                ui.add_space(8.0);
                behavior_card(ui, ctx, &p);
                ui.add_space(8.0);
                data_card(ui, ctx, &p, confirm, &mut texts.read_only);
            }
        });
        let egui_ctx = ui.ctx().clone();
        confirm.show(&egui_ctx, ctx);
    }
}

fn audio_card(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    texts: &mut SettingsTexts,
) {
    card(ui, p, Some("ÁUDIO"), |ui| {
        let label = caption(ui, p, "Dispositivo de saída (WASAPI)");
        ui.horizontal(|ui| {
            device_combo(ui, ctx, texts, label.id);
            if Button::new("Atualizar").show(ui, p).clicked() {
                ctx.actions.push(AppAction::RefreshDevices);
            }
        });
        ui.add_space(4.0);
        caption(ui, p, "Margem do buffer (folga contra estalos)");
        ui.horizontal_wrapped(|ui| {
            for (m, label, name) in MARGIN_CHIPS.iter() {
                if Chip::new(label)
                    .accessible(name)
                    .selected(ctx.settings.audio.margin == *m)
                    .show(ui, p)
                    .clicked()
                {
                    ctx.settings.audio.margin = *m;
                }
            }
        });
        ui.label(
            RichText::new(texts.latency(ctx.view.latency))
                .font(font(12.0))
                .color(p.text),
        );
        hint(ui, p, texts.status(ctx.view));
        ui.horizontal(|ui| {
            if Button::new("Testar som").show(ui, p).clicked() {
                ctx.actions.push(AppAction::TestSound);
            }
            if matches!(ctx.view.audio_phase, AudioPhase::Failed(_))
                && Button::new("Tentar novamente")
                    .tone(Tone::Primary)
                    .show(ui, p)
                    .clicked()
            {
                ctx.actions.push(AppAction::RetryAudio);
            }
        });
    });
}

/// Lista dos dispositivos, nomeada pelo rótulo `caption` acima dela (U8-1; os nomes da
/// lista só são montados com ela aberta).
fn device_combo(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    texts: &mut SettingsTexts,
    caption: egui::Id,
) {
    let view = ctx.view;
    let label = texts.device(ctx.settings.audio.device_id.as_deref(), view.devices);
    let combo = egui::ComboBox::from_id_salt("dispositivo")
        .selected_text(label)
        .width(ui.available_width() - 110.0)
        .truncate()
        .show_ui(ui, |ui| {
            let current = ctx.settings.audio.device_id.clone();
            if ui
                .selectable_label(current.is_none(), "Padrão do sistema")
                .clicked()
            {
                ctx.settings.audio.device_id = None;
            }
            for d in view.devices {
                let text = if d.is_default {
                    format!("{} (padrão)", d.name)
                } else {
                    d.name.clone()
                };
                if ui
                    .selectable_label(current.as_deref() == Some(d.id.as_str()), text)
                    .clicked()
                {
                    ctx.settings.audio.device_id = Some(d.id.clone());
                }
            }
        });
    let _ = combo.response.labelled_by(caption);
}

/// O que o texto da latência mostra (U7-2): a média móvel em décimos de ms (a casa que
/// aparece), o período, a taxa e os canais. A média muda a cada callback; o texto só é
/// refeito quando a casa mostrada muda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LatencyKey {
    latency_tenths: Option<i64>,
    period_frames: Option<u32>,
    sample_rate: u32,
    channels: u16,
}

impl LatencyKey {
    fn of(lat: LatencyInfo) -> Self {
        #[allow(clippy::cast_possible_truncation)]
        let tenths = |ms: f32| (f64::from(ms) * 10.0).round() as i64;
        Self {
            latency_tenths: lat.latency_ms.map(tenths),
            period_frames: lat.period_frames,
            sample_rate: lat.sample_rate,
            channels: lat.channels,
        }
    }

    /// “Latência medida: 12,3 ms · período: … · taxa: … · canais” (“—” sem stream aberto).
    fn text(self) -> String {
        latency_text(self)
    }
}

/// O texto de [`LatencyKey::text`].
fn latency_text(lat: LatencyKey) -> String {
    #[allow(clippy::cast_precision_loss)]
    let latency = lat.latency_tenths.map_or_else(
        || "aparece ao tocar".to_owned(),
        |t| format!("{:.1} ms", t as f64 / 10.0).replace('.', ","),
    );
    let period = lat
        .period_frames
        .map_or_else(|| "—".to_owned(), |f| format!("{f} quadros"));
    let rate = match lat.sample_rate {
        0 => "—".to_owned(),
        hz => format!("{hz} Hz"),
    };
    let channels = match lat.channels {
        0 => "—".to_owned(),
        1 => "Mono".to_owned(),
        2 => "Estéreo".to_owned(),
        n => format!("{n} canais"),
    };
    format!("Latência medida: {latency} · período: {period} · taxa: {rate} · {channels}")
}

fn audio_status(view: &AppView<'_>) -> String {
    match view.audio_phase {
        AudioPhase::Opening => "Abrindo o dispositivo…".to_owned(),
        AudioPhase::Ready => view
            .stream
            .map_or_else(String::new, |s| format!("Saída: {}", s.device_name)),
        AudioPhase::Retrying { reason, .. } => {
            format!("{} Tentando de novo…", reason.message())
        }
        AudioPhase::Failed(reason) => reason.message(),
    }
}

fn sync_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette, texts: &mut SettingsTexts) {
    card(ui, p, Some("SINCRONIA VISUAL"), |ui| {
        ui.horizontal(|ui| {
            #[allow(clippy::cast_precision_loss)]
            let mut v = ctx.settings.visual_offset_ms.get() as f32;
            let w = ui.available_width() - 80.0;
            #[allow(clippy::cast_precision_loss)]
            let range = VisualOffsetMs::MIN as f32..=VisualOffsetMs::MAX as f32;
            if Slider::new("Compensação visual", range)
                .step(5.0)
                .width(w)
                .show(ui, p, &mut v)
                .changed()
            {
                #[allow(clippy::cast_possible_truncation)]
                let ms = v.round() as i32;
                ctx.settings.visual_offset_ms = VisualOffsetMs::new(ms);
            }
            ui.label(
                RichText::new(texts.offset(ctx.settings.visual_offset_ms.get()))
                    .font(bold(15.0))
                    .color(p.text),
            );
        });
        hint(
            ui,
            p,
            "Ajuste até o piscar coincidir com o clique que você ouve (fones Bluetooth costumam precisar de +80 a +150 ms).",
        );
        if ctx.view.offset_limited {
            hint(
                ui,
                p,
                "O valor negativo está limitado à latência medida (a imagem não pode adiantar o som).",
            );
        }
    });
}

/// Altura de uma linha da lista de atalhos (só texto: menor que a de um controle, para a
/// tela caber a 1280×860 com as fontes do Windows).
const SHORTCUT_ROW: f32 = 24.0;

fn shortcuts_card(ui: &mut Ui, p: &Palette) {
    card(ui, p, Some("ATALHOS DE TECLADO"), |ui| {
        for help in HELP {
            let row = vec2(ui.available_width(), SHORTCUT_ROW);
            ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new(help.action).font(font(13.0)).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(help.keys).font(bold(12.0)).color(p.text2));
                });
            });
        }
        hint(ui, p, SUSPENDED_NOTE);
    });
}

fn appearance_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    card(ui, p, Some("APARÊNCIA"), |ui| {
        ui.horizontal_wrapped(|ui| {
            caption(ui, p, "Tema");
            for (t, name) in ThemeChoice::ALL.into_iter().zip(THEME_NAMES.iter()) {
                if Chip::new(t.label())
                    .accessible(name)
                    .selected(ctx.settings.theme == t)
                    .show(ui, p)
                    .clicked()
                {
                    ctx.settings.theme = t;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            caption(ui, p, "Indicador de tempo");
            for (i, name) in IndicatorStyle::ALL.into_iter().zip(INDICATOR_NAMES.iter()) {
                if Chip::new(i.label())
                    .accessible(name)
                    .selected(ctx.settings.indicator == i)
                    .show(ui, p)
                    .clicked()
                {
                    ctx.settings.indicator = i;
                }
            }
        });
    });
}

fn behavior_card(ui: &mut Ui, ctx: &mut ScreenContext<'_, '_>, p: &Palette) {
    card(ui, p, Some("COMPORTAMENTO"), |ui| {
        let b = &mut ctx.settings.behavior;
        for (value, label, help) in [
            (
                &mut b.always_on_top,
                "Sempre no topo",
                "Mantém a janela acima de partituras e DAW.",
            ),
            (
                &mut b.flash_bar,
                "Piscar a tela no tempo 1",
                "Pisca a borda da janela; útil com amplificador alto.",
            ),
            (
                &mut b.restore_last,
                "Abrir com a última configuração",
                "BPM, compasso e som da sessão anterior.",
            ),
            (
                &mut b.count_in_default,
                "Contagem inicial em presets novos",
                "Usada ao começar sem configuração salva.",
            ),
        ] {
            switch_row(ui, p, value, label, help);
        }
        count_in_bars_row(ui, p, &mut b.count_in_bars);
        ui.separator();
        switch_row(
            ui,
            p,
            &mut b.track_sessions,
            "Registrar sessões de prática",
            "Alimenta a tela Prática.",
        );
    });
}

/// Compassos de contagem (1 ou 2); os chips “1”/“2” dizem o que contam no leitor de
/// tela (U6-13).
fn count_in_bars_row(ui: &mut Ui, p: &Palette, bars: &mut CountInBars) {
    ui.horizontal(|ui| {
        caption(ui, p, "Compassos de contagem");
        for (n, label, name) in COUNT_IN_CHIPS.iter() {
            if Chip::new(label)
                .accessible(name)
                .selected(bars.get() == *n)
                .show(ui, p)
                .clicked()
            {
                *bars = CountInBars::new(*n);
            }
        }
    });
}

fn data_card(
    ui: &mut Ui,
    ctx: &mut ScreenContext<'_, '_>,
    p: &Palette,
    confirm: &mut Confirm,
    read_only: &mut ReadOnlyTexts,
) {
    let view = ctx.view;
    card(ui, p, Some("DADOS"), |ui| {
        hint(
            ui,
            p,
            "Presets, setlists, histórico e configurações ficam em %APPDATA%\\Metronomo (JSON).",
        );
        for message in read_only.messages(view.read_only_files) {
            ui.label(RichText::new(message).font(font(12.0)).color(p.danger_text));
        }
        ui.horizontal_wrapped(|ui| {
            if Button::new("Abrir pasta").show(ui, p).clicked() {
                ctx.actions.push(AppAction::OpenDataFolder);
            }
            if Button::new("Fazer backup")
                .enabled(!view.dialog_busy)
                .show(ui, p)
                .clicked()
            {
                ctx.actions.push(AppAction::Backup);
            }
            if Button::new("Restaurar padrões")
                .tone(Tone::Danger)
                .show(ui, p)
                .clicked()
            {
                confirm.ask(
                    "Restaurar as configurações padrão? Setlists e histórico não são alterados; uma cópia das configurações atuais fica em backups.",
                    AppAction::RestoreDefaults,
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    impl crate::testkit::ScreenKind for SettingsScreen {
        const ID: Option<crate::router::ScreenId> = Some(crate::router::ScreenId::Settings);
    }

    #[test]
    fn latency_without_stream_shows_dashes() {
        let text = LatencyKey::of(LatencyInfo::default()).text();
        assert!(text.contains("taxa: —"), "{text}");
        assert!(!text.contains("0 Hz"));
        let open = LatencyKey::of(LatencyInfo {
            latency_ms: Some(12.0),
            period_frames: Some(480),
            sample_rate: 48_000,
            channels: 2,
        })
        .text();
        assert!(
            open.contains("12,0 ms") && open.contains("taxa: 48000 Hz") && open.contains("Estéreo"),
            "{open}"
        );
        let mono = LatencyKey::of(LatencyInfo {
            channels: 1,
            ..LatencyInfo::default()
        })
        .text();
        assert!(mono.ends_with(" · Mono"), "{mono}");
    }

    /// A média móvel da latência muda a cada callback: o texto só é refeito quando a casa
    /// mostrada (0,1 ms) muda (U7-2).
    #[test]
    fn latency_text_follows_the_shown_tenth() {
        let mut texts = SettingsTexts::default();
        let at = |ms| LatencyInfo {
            latency_ms: Some(ms),
            period_frames: Some(480),
            sample_rate: 48_000,
            channels: 2,
        };
        let first = texts.latency(at(12.31)).as_ptr();
        assert_eq!(texts.latency(at(12.34)).as_ptr(), first, "mesma casa: 12,3");
        assert!(
            texts
                .latency(at(12.34))
                .starts_with("Latência medida: 12,3 ms")
        );
        assert_eq!(
            texts.latency.builds(),
            1,
            "montado uma vez para 12,31 e 12,34"
        );
        assert_eq!(LatencyKey::of(at(12.31)), LatencyKey::of(at(12.34)));
        assert_ne!(LatencyKey::of(at(12.34)), LatencyKey::of(at(12.4)));
        let next = texts.latency(at(12.4));
        assert!(
            next.starts_with("Latência medida: 12,4 ms"),
            "casa nova: {next}"
        );
    }

    /// Os chips “1” e “2” da contagem dizem o que contam no leitor de tela, e o clique
    /// edita as configurações (U6-13).
    #[test]
    fn count_in_chips_have_accessible_names() {
        let mut h = crate::testkit::ScreenHarness::new(
            crate::testkit::controller(),
            SettingsScreen::default(),
            1004.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&crate::testkit::ViewTweak::default()).1;
        for name in ["1 compasso de contagem", "2 compassos de contagem"] {
            assert_eq!(crate::testkit::nodes_labeled(&out, name).len(), 1, "{name}");
        }
        assert!(crate::testkit::nodes_labeled(&out, "2").is_empty());
        let actions = h.click(crate::testkit::nodes_labeled(&out, "2 compassos de contagem")[0]);
        let bars: Vec<i32> = actions
            .iter()
            .filter_map(|a| match a {
                AppAction::EditSettings(s) => Some(s.behavior.count_in_bars.get()),
                _ => None,
            })
            .collect();
        assert_eq!(bars, [2], "{actions:?}");
    }

    /// Os chips de rótulo curto dizem o grupo no nome falado: a margem do buffer com a
    /// unidade, o tema e o indicador (U10-3); o selecionado continua marcado.
    #[test]
    fn short_chips_say_their_group() {
        let mut h = crate::testkit::ScreenHarness::new(
            crate::testkit::controller(),
            SettingsScreen::default(),
            1004.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&crate::testkit::ViewTweak::default()).1;
        for name in [
            "Margem do buffer: automática",
            "Margem do buffer: 128 quadros",
            "Margem do buffer: 256 quadros",
            "Margem do buffer: 512 quadros",
            "Margem do buffer: 1024 quadros",
            "Tema: escuro",
            "Tema: claro",
            "Tema: sistema",
            "Indicador: blocos",
            "Indicador: pêndulo",
            "Indicador: círculo",
        ] {
            assert_eq!(crate::testkit::nodes_labeled(&out, name).len(), 1, "{name}");
        }
        for loose in ["256", "Automático", "Sistema", "Pêndulo"] {
            assert!(
                crate::testkit::nodes_labeled(&out, loose).is_empty(),
                "sem o rótulo solto {loose}"
            );
        }
        assert_eq!(
            crate::testkit::is_selected(&out, "Margem do buffer: automática"),
            Some(true)
        );
        let actions =
            h.click(crate::testkit::nodes_labeled(&out, "Margem do buffer: 256 quadros")[0]);
        assert!(
            actions.iter().any(|a| matches!(
                a,
                AppAction::EditSettings(s) if s.audio.margin == BufferMargin::Frames256
            )),
            "{actions:?}"
        );
    }

    /// A lista dos dispositivos tem o nome do rótulo acima dela (U8-1).
    #[test]
    fn device_combo_is_named_by_its_caption() {
        let mut h = crate::testkit::ScreenHarness::new(
            crate::testkit::controller(),
            SettingsScreen::default(),
            1004.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&crate::testkit::ViewTweak::default()).1;
        assert_eq!(
            crate::testkit::combo_names(&out),
            ["Dispositivo de saída (WASAPI)"]
        );
    }

    /// Os textos do áudio e da compensação só são refeitos quando mudam (U6-5).
    #[test]
    fn audio_texts_are_rebuilt_only_on_change() {
        let ctl = crate::testkit::controller();
        let view = ctl.view(std::time::Instant::now());
        let mut texts = SettingsTexts::default();
        let status = texts.status(&view).as_ptr();
        assert_eq!(texts.status(&view).as_ptr(), status, "mesma fase");
        let latency = texts.latency(LatencyInfo::default()).as_ptr();
        assert_eq!(texts.latency(LatencyInfo::default()).as_ptr(), latency);
        let device = texts.device(None, &[]).as_ptr();
        assert_eq!(texts.device(None, &[]).as_ptr(), device);
        assert_eq!(
            texts.device(Some("x"), &[]),
            "Dispositivo salvo (desconectado?)"
        );
        assert_eq!(texts.offset(40), "+40 ms");
    }

    /// A lista de atalhos diz o que as teclas 1–9 escolhem: o numerador (U5-3).
    #[test]
    fn shortcut_list_names_the_numerator() {
        let mut h = crate::testkit::ScreenHarness::new(
            crate::testkit::controller(),
            SettingsScreen::default(),
            1004.0,
            900.0,
        );
        h.frame();
        let out = h.frame_with(&crate::testkit::ViewTweak::default()).1;
        assert_eq!(
            crate::testkit::nodes_labeled(&out, "Numerador do compasso").len(),
            1
        );
        assert!(crate::testkit::nodes_labeled(&out, "Tempos por compasso").is_empty());
        assert_eq!(crate::testkit::nodes_labeled(&out, "1 – 9").len(), 1);
    }
}
