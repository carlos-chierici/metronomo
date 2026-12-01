//! Tema visual: tokens de cor (escuro/claro), estilos do egui e verificação de contraste.

use std::sync::LazyLock;

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};

use domain::ThemeChoice;

const fn hex(rgb: u32) -> Color32 {
    // Os deslocamentos isolam cada byte.
    #[allow(clippy::cast_possible_truncation)]
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Tokens de cor de um tema.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub field: Color32,
    pub field_hover: Color32,
    pub nav_active: Color32,
    pub border: Color32,
    pub control_border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent_fill: Color32,
    pub accent_border: Color32,
    pub accent_text: Color32,
    pub accent_graphic: Color32,
    pub on_accent: Color32,
    pub normal: Color32,
    pub soft: Color32,
    pub on_normal: Color32,
    /// Marca apagada (pontos e blocos inativos dos indicadores).
    pub mark_off: Color32,
    pub danger_text: Color32,
    pub danger_border: Color32,
    pub warn_bg: Color32,
    pub error_bg: Color32,
}

/// Opacidade do azul normal no fundo da seleção de texto.
const SELECTION_ALPHA: f32 = 0.45;

impl Palette {
    pub const DARK: Self = Self {
        dark: true,
        bg: hex(0x0E1014),
        sidebar: hex(0x12151B),
        card: hex(0x171B22),
        field: hex(0x1E232C),
        field_hover: hex(0x262C37),
        nav_active: hex(0x1F2530),
        border: hex(0x2A303B),
        control_border: hex(0x707A8A),
        text: hex(0xECEEF2),
        text2: hex(0xA0A8B6),
        text3: hex(0x8A93A3),
        accent_fill: hex(0xFFB020),
        accent_border: hex(0xFFB020),
        accent_text: hex(0xFFB020),
        accent_graphic: hex(0xFFB020),
        on_accent: hex(0x1A1200),
        normal: hex(0x46B4FF),
        soft: hex(0x3480B5),
        on_normal: hex(0x06121C),
        mark_off: hex(0x687182),
        danger_text: hex(0xFF9B9B),
        danger_border: hex(0xC25555),
        warn_bg: hex(0x3A2E12),
        error_bg: hex(0x3A1717),
    };

    pub const LIGHT: Self = Self {
        dark: false,
        bg: hex(0xF4F5F7),
        sidebar: hex(0xECEEF2),
        card: hex(0xFFFFFF),
        field: hex(0xEEF0F3),
        field_hover: hex(0xE3E6EB),
        nav_active: hex(0xE6E9EE),
        border: hex(0xCDD2DA),
        control_border: hex(0x767E8A),
        text: hex(0x14171C),
        text2: hex(0x4A5260),
        text3: hex(0x5C6470),
        accent_fill: hex(0xF0A000),
        accent_border: hex(0xB57700),
        accent_text: hex(0x8F5B00),
        accent_graphic: hex(0xB57700),
        on_accent: hex(0x1A1200),
        normal: hex(0x1A64A8),
        soft: hex(0x4F86BC),
        on_normal: hex(0xFFFFFF),
        mark_off: hex(0x7D8591),
        danger_text: hex(0xB42318),
        danger_border: hex(0xB42318),
        warn_bg: hex(0xFFF4D6),
        error_bg: hex(0xFDECEC),
    };

    /// Fundo da seleção de texto (translúcido, pré-multiplicado).
    pub fn selection_fill(&self) -> Color32 {
        self.normal.gamma_multiply(SELECTION_ALPHA)
    }

    /// Texto selecionado: a cor do texto (≥ 4,5:1 sobre a seleção composta nos dois temas).
    pub fn selection_text(&self) -> Color32 {
        self.text
    }

    /// Pares (frente, fundo, mínimo) que os widgets usam; o teste verifica todos.
    #[cfg(test)]
    fn contrast_pairs(&self) -> Vec<(String, Color32, Color32, f32)> {
        let mut list = PairList::default();
        self.text_pairs(&mut list);
        self.graphic_pairs(&mut list);
        list.0
    }

    /// Fundos com nome (para os pares).
    #[cfg(test)]
    fn backgrounds(&self) -> Backgrounds {
        Backgrounds {
            bg: ("fundo", self.bg),
            sidebar: ("barra", self.sidebar),
            card: ("card", self.card),
            field: ("campo", self.field),
            hover: ("campo em foco", self.field_hover),
            nav: ("nav ativo", self.nav_active),
            warn: ("aviso", self.warn_bg),
            error: ("erro", self.error_bg),
        }
    }

    /// Textos: ≥ 4,5:1.
    #[cfg(test)]
    fn text_pairs(&self, list: &mut PairList) {
        let b = self.backgrounds();
        let all = b.controls();
        let (text, text2) = (("texto", self.text), ("secundário", self.text2));
        list.cross(&[text, text2, ("terciário", self.text3)], &all, 4.5);
        list.cross(&[text, text2], &[b.warn, b.error], 4.5);
        let accent = [("acento texto", self.accent_text)];
        list.cross(&accent, &[b.bg, b.sidebar, b.card, b.nav, b.field], 4.5);
        list.cross(
            &[("normal (texto TAP)", self.normal)],
            &[b.field, b.hover],
            4.5,
        );
        list.cross(
            &[("perigo texto", self.danger_text)],
            &[b.field, b.card],
            4.5,
        );
        let on_accent = [("texto sobre acento", self.on_accent)];
        list.cross(&on_accent, &[("acento", self.accent_fill)], 4.5);
        let on_normal = [("texto sobre normal", self.on_normal)];
        list.cross(&on_normal, &[("normal", self.normal)], 4.5);
    }

    /// Bordas de controle e gráficos: ≥ 3:1 (o azul normal também é o anel de foco).
    #[cfg(test)]
    fn graphic_pairs(&self, list: &mut PairList) {
        let b = self.backgrounds();
        list.cross(
            &[("borda controle", self.control_border)],
            &b.controls(),
            3.0,
        );
        let accent = [("acento gráfico", self.accent_graphic)];
        list.cross(&accent, &[b.field, b.card, b.sidebar], 3.0);
        let normal = [("normal", self.normal)];
        list.cross(&normal, &[b.field, b.card, b.sidebar, b.bg, b.hover], 3.0);
        list.cross(&[("fraco", self.soft)], &[b.field, b.card], 3.0);
        let off = [("marca apagada", self.mark_off)];
        list.cross(&off, &[b.card, b.field, b.sidebar, b.bg], 3.0);
        let border = [("borda acento", self.accent_border)];
        list.cross(&border, &[b.bg, b.card, b.warn, b.nav], 3.0);
        let danger = [("perigo borda", self.danger_border)];
        list.cross(&danger, &[b.field, b.card, b.error], 3.0);
    }
}

/// Cor com nome (para as mensagens do teste de contraste).
#[cfg(test)]
type Named = (&'static str, Color32);

/// Fundos da paleta com nome.
#[cfg(test)]
#[derive(Clone, Copy)]
struct Backgrounds {
    bg: Named,
    sidebar: Named,
    card: Named,
    field: Named,
    hover: Named,
    nav: Named,
    warn: Named,
    error: Named,
}

#[cfg(test)]
impl Backgrounds {
    /// Fundos onde ficam textos e controles.
    fn controls(self) -> [Named; 6] {
        [
            self.bg,
            self.sidebar,
            self.card,
            self.field,
            self.hover,
            self.nav,
        ]
    }
}

/// Lista de pares (frente × fundo, mínimo).
#[cfg(test)]
#[derive(Default)]
struct PairList(Vec<(String, Color32, Color32, f32)>);

#[cfg(test)]
impl PairList {
    fn cross(&mut self, fronts: &[Named], backs: &[Named], min: f32) {
        for (f, fc) in fronts {
            for (b, bc) in backs {
                self.0.push((format!("{f} × {b}"), *fc, *bc, min));
            }
        }
    }
}

/// Luminância relativa (WCAG 2.x).
#[cfg(test)]
fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| {
        let s = f32::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// Cor `top` (pré-multiplicada, como o egui mistura) composta sobre o fundo opaco `under`.
#[cfg(test)]
fn over(top: Color32, under: Color32) -> Color32 {
    let keep = 1.0 - f32::from(top.a()) / 255.0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mix = |t: u8, u: u8| (f32::from(t) + f32::from(u) * keep).round().min(255.0) as u8;
    Color32::from_rgb(
        mix(top.r(), under.r()),
        mix(top.g(), under.g()),
        mix(top.b(), under.b()),
    )
}

/// Razão de contraste entre duas cores.
#[cfg(test)]
fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Família da fonte em negrito (registrada pelo `FontLoader`); criada uma vez só.
static BOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name("bold".into()));

pub fn bold_family() -> FontFamily {
    BOLD.clone()
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

/// Tema ativo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    palette: Palette,
}

impl Default for Theme {
    fn default() -> Self {
        Self::resolve(ThemeChoice::Dark, None)
    }
}

/// Tema aplicado ao contexto, refeito só quando a escolha ou o tema do sistema mudam.
///
/// É aplicado **antes** do passe do egui (na criação do app e no `raw_input_hook`), então
/// todo quadro, o primeiro inclusive, sai inteiro com um estilo só.
#[derive(Clone, Copy, Debug, Default)]
pub struct ThemeCache {
    theme: Theme,
    key: Option<(ThemeChoice, Option<egui::Theme>)>,
}

impl ThemeCache {
    /// Aplica o tema se a escolha ou o tema do sistema (`system`, lido da entrada do
    /// quadro) mudaram.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        choice: ThemeChoice,
        system: Option<egui::Theme>,
    ) {
        let key = (choice, system);
        if self.key != Some(key) {
            self.theme = Theme::resolve(choice, system.map(|t| t == egui::Theme::Dark));
            self.theme.apply(ctx);
            self.key = Some(key);
        }
    }

    /// Paleta do tema aplicado.
    pub fn palette(&self) -> Palette {
        *self.theme.palette()
    }
}

impl Theme {
    pub fn resolve(choice: ThemeChoice, system_dark: Option<bool>) -> Self {
        let dark = match choice {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => system_dark.unwrap_or(true),
        };
        Self {
            palette: if dark { Palette::DARK } else { Palette::LIGHT },
        }
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Aplica cores, espaçamentos e tipografia ao contexto do egui.
    ///
    /// O egui guarda um estilo escuro e um claro e escolhe pelo tema do sistema: os dois
    /// recebem as cores do app e a preferência fica fixa no tema resolvido, então trocar o
    /// tema do Windows nunca mistura o estilo padrão do egui com o do app.
    pub fn apply(&self, ctx: &egui::Context) {
        let visuals = self.visuals();
        ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
        ctx.set_visuals_of(egui::Theme::Light, visuals);
        ctx.set_theme(if self.palette.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.all_styles_mut(Self::apply_spacing_and_text);
    }

    /// Cores do egui (painéis, janelas, seleção) a partir da paleta.
    fn visuals(&self) -> Visuals {
        let p = &self.palette;
        let mut visuals = if p.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = p.bg;
        visuals.window_fill = p.card;
        visuals.window_stroke = Stroke::new(1.0, p.border);
        visuals.extreme_bg_color = p.field;
        visuals.faint_bg_color = p.field;
        visuals.code_bg_color = p.field;
        visuals.override_text_color = Some(p.text);
        // Dica dos campos de texto e textos fracos do egui: o terciário (≥ 4,5:1).
        visuals.weak_text_color = Some(p.text3);
        visuals.hyperlink_color = p.normal;
        visuals.selection.bg_fill = p.selection_fill();
        visuals.selection.stroke = Stroke::new(1.0, p.selection_text());
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.warn_fg_color = p.accent_text;
        visuals.error_fg_color = p.danger_text;
        self.apply_widget_visuals(&mut visuals.widgets);
        visuals
    }

    /// Estados dos widgets nativos do egui (caixa de seleção, campos de texto).
    fn apply_widget_visuals(&self, w: &mut egui::style::Widgets) {
        let p = &self.palette;
        for (state, fill, stroke) in [
            (&mut w.noninteractive, p.card, p.border),
            (&mut w.inactive, p.field, p.control_border),
            (&mut w.hovered, p.field_hover, p.control_border),
            (&mut w.active, p.field_hover, p.accent_border),
            (&mut w.open, p.field_hover, p.control_border),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, stroke);
            state.fg_stroke = Stroke::new(1.0, p.text);
            state.corner_radius = CornerRadius::same(8);
            state.expansion = 0.0;
        }
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text2);
    }

    /// Espaçamentos (alvos ≥ 32 px) e tipografia.
    fn apply_spacing_and_text(style: &mut egui::Style) {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size = egui::vec2(32.0, 32.0);
        style.spacing.window_margin = Margin::same(18);
        style.text_styles = [
            (TextStyle::Small, font(11.0)),
            (TextStyle::Body, font(14.0)),
            (TextStyle::Button, font(14.0)),
            (TextStyle::Heading, bold(24.0)),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
    }
}

#[cfg(test)]
impl Theme {
    /// Pares das cores que o egui deriva do tema: a dica dos campos e o texto selecionado
    /// sobre a seleção translúcida já composta no campo, no campo em foco e no card.
    fn derived_pairs(&self) -> Vec<(String, Color32, Color32, f32)> {
        let p = self.palette;
        let v = self.visuals();
        let mut list = PairList::default();
        let fields = [
            ("campo", p.field),
            ("campo em foco", p.field_hover),
            ("card", p.card),
        ];
        list.cross(&[("dica do campo", v.weak_text_color())], &fields, 4.5);
        for (name, under) in fields {
            list.0.push((
                format!("texto selecionado × seleção sobre {name}"),
                v.selection.stroke.color,
                over(v.selection.bg_fill, under),
                4.5,
            ));
        }
        list.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_used_pair_meets_contrast_in_both_themes() {
        let mut failures = Vec::new();
        for palette in [Palette::DARK, Palette::LIGHT] {
            let mut pairs = palette.contrast_pairs();
            pairs.extend(Theme { palette }.derived_pairs());
            for (name, fg, bg, min) in pairs {
                let c = contrast(fg, bg);
                if c < min {
                    failures.push(format!(
                        "{} {name}: {c:.2} < {min}",
                        if palette.dark { "escuro" } else { "claro" }
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn contrast_formula() {
        assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 0.01);
    }

    #[test]
    fn composite_mixes_premultiplied_over_opaque() {
        let mixed = over(Color32::WHITE.gamma_multiply(0.5), Color32::BLACK);
        assert!((i16::from(mixed.r()) - 128).abs() <= 1, "{mixed:?}");
        assert_eq!(
            over(Color32::RED, Color32::BLUE),
            Color32::RED,
            "opaco cobre"
        );
    }

    #[test]
    fn both_egui_styles_get_the_app_colors_and_the_theme_is_fixed() {
        let ctx = egui::Context::default();
        Theme::resolve(ThemeChoice::Light, Some(true)).apply(&ctx);
        for which in [egui::Theme::Dark, egui::Theme::Light] {
            let style = ctx.style_of(which);
            assert_eq!(style.visuals.panel_fill, Palette::LIGHT.bg, "{which:?}");
            assert_eq!(style.visuals.weak_text_color, Some(Palette::LIGHT.text3));
        }
        assert_eq!(
            ctx.options(|o| o.theme_preference),
            egui::ThemePreference::Light,
            "o tema do sistema não troca o estilo do app"
        );
    }
}
