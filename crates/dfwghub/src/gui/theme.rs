//! Thème et tailles partagées de l'interface DFWGHub.
//!
//! Palette sombre « bleu nuit » proche de DFW Audio Router et DFWOptimizer :
//! surfaces en dégradé discret de bleu-gris, accent cyan, cartes à bordure
//! fine et coins arrondis. Les jetons de base restent ceux du thème
//! gpui-component embarqué (`themes/openlogi.json`, adapté d'OpenLogi).

use gpui::{App, FontWeight, Hsla, Pixels, Rgba, Styled, hsla, relative, rems, rgb};
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode, ThemeRegistry};

/// Accent de marque : cyan lumineux (#4FD1E8).
pub const ACCENT_CYAN: u32 = 0x004f_d1e8;

/// L'accent de marque sous forme de `Hsla`.
pub fn accent() -> Hsla {
    rgb(ACCENT_CYAN).into()
}

/// Couleurs d'état.
pub const STATUS_CONNECTED: u32 = 0x004a_de_80;
pub const STATUS_CONNECTING: u32 = 0x00fb_bf24;
pub const STATUS_OFFLINE: u32 = 0x0064_7085;

/// Tailles communes à plusieurs composants.
pub const HEADER_H: f32 = 52.;
pub const FOOTER_H: f32 = 28.;
/// Hauteur des contrôles de formulaire (boutons, champs).
pub const CONTROL_H: f32 = 30.;

/// Espacements sémantiques (en rems pour suivre la taille de base de la fenêtre).
pub const SCREEN_PAD: f32 = 0.875;
pub const CARD_PAD: f32 = 0.75;
pub const CARD_GAP: f32 = 0.5625;

const THEME_JSON: &str = include_str!("../../themes/openlogi.json");

pub const THEME_NAME: &str = "OpenLogi Dark";

/// Contraste minimal WCAG pour du texte normal.
const MIN_TEXT_CONTRAST: f32 = 4.5;
/// Contraste minimal WCAG pour un indicateur non textuel.
const MIN_NON_TEXT_CONTRAST: f32 = 3.;
/// Chroma en dessous duquel la couleur `primary` est considérée neutre.
const MIN_ACCENT_CHROMA: f32 = 0.15;

/// Palette de surfaces et de texte dérivée du thème gpui-component actif.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub page: Hsla,
    pub panel: Hsla,
    pub control: Hsla,
    pub control_hover: Hsla,
    pub control_active: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub text_primary: Hsla,
    pub text_muted: Hsla,
    pub card_radius: Pixels,
    pub control_radius: Pixels,
    pub text_danger: Hsla,
}

fn contrast_ratio(foreground: Hsla, background: Hsla) -> f32 {
    fn luminance(color: Rgba) -> f32 {
        let linear = |channel: f32| {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    }

    let background = background.to_rgb();
    let foreground = background.blend(foreground.to_rgb());
    let (lighter, darker) = {
        let foreground = luminance(foreground);
        let background = luminance(background);
        if foreground > background {
            (foreground, background)
        } else {
            (background, foreground)
        }
    };
    (lighter + 0.05) / (darker + 0.05)
}

fn minimum_text_contrast(color: Hsla, background: Hsla, surface: Hsla) -> f32 {
    contrast_ratio(color, background).min(contrast_ratio(color, surface))
}

fn accessible_muted_text(muted: Hsla, foreground: Hsla, background: Hsla, surface: Hsla) -> Hsla {
    if minimum_text_contrast(muted, background, surface) >= MIN_TEXT_CONTRAST {
        return muted;
    }

    let softened = foreground.opacity(0.6);
    if minimum_text_contrast(softened, background, surface) >= MIN_TEXT_CONTRAST {
        return softened;
    }

    [foreground, Hsla::black(), Hsla::white()]
        .into_iter()
        .max_by(|a, b| {
            minimum_text_contrast(*a, background, surface)
                .total_cmp(&minimum_text_contrast(*b, background, surface))
        })
        .unwrap_or(foreground)
}

/// `color` en conservant teinte et saturation, éclaircie ou assombrie jusqu'à
/// atteindre le contraste minimal sur les deux surfaces.
fn legible_tint(color: Hsla, background: Hsla, surface: Hsla) -> Hsla {
    let step = if background.l > 0.5 { -0.02 } else { 0.02 };
    let mut tint = color;
    while minimum_text_contrast(tint, background, surface) < MIN_TEXT_CONTRAST
        && (0.0..=1.0).contains(&(tint.l + step))
    {
        tint.l += step;
    }
    tint
}

fn normalize_theme_text_contrast(theme: &mut Theme) {
    theme.muted_foreground = accessible_muted_text(
        theme.muted_foreground,
        theme.foreground,
        theme.background,
        theme.group_box,
    );
}

fn normalize_theme_accent(theme: &mut Theme) {
    let stands_out = |fill: Hsla| {
        contrast_ratio(fill, theme.secondary).min(contrast_ratio(fill, theme.background))
            >= MIN_NON_TEXT_CONTRAST
    };
    if stands_out(theme.accent) {
        return;
    }

    let primary = theme.primary;
    let chroma = (1. - (2. * primary.l - 1.).abs()) * primary.s;
    let base = if chroma >= MIN_ACCENT_CHROMA {
        primary
    } else {
        accent()
    };
    let row_contrast = |fill: Hsla| contrast_ratio(theme.foreground, fill).min(MIN_TEXT_CONTRAST);
    let text_contrast = contrast_ratio(theme.foreground, theme.background);
    let distance = |fill: Hsla| (fill.l - base.l).abs();
    let Some(fill) = (0..=1000u16)
        .map(|step| Hsla {
            l: f32::from(step) / 1000.,
            a: 1.,
            ..base
        })
        .filter(|fill| {
            stands_out(*fill) && contrast_ratio(*fill, theme.background) <= text_contrast
        })
        .max_by(|a, b| {
            row_contrast(*a)
                .total_cmp(&row_contrast(*b))
                .then_with(|| distance(*b).total_cmp(&distance(*a)))
        })
    else {
        return;
    };

    theme.accent_foreground = [
        theme.accent_foreground,
        theme.primary_foreground,
        Hsla::white(),
    ]
    .into_iter()
    .find(|label| contrast_ratio(*label, fill) >= MIN_TEXT_CONTRAST)
    .unwrap_or(Hsla::black());
    theme.accent = fill;
    theme.tokens.accent = fill.into();
}

/// Répare les contrastes trop faibles du thème actif.
pub fn normalize_theme_contrast(theme: &mut Theme) {
    normalize_theme_text_contrast(theme);
    normalize_theme_accent(theme);
}

/// Couleurs partagées entre l'en-tête GPUI et la barre de titre Windows (DWM).
pub const SURFACE_INSET_RGB: (u8, u8, u8) = (0x0b, 0x10, 0x18);
pub const BORDER_RGB: (u8, u8, u8) = (0x1c, 0x27, 0x38);
pub const CAPTION_TEXT_RGB: (u8, u8, u8) = (0x8e, 0xa1, 0xbc);

/// Dimensions logiques par défaut et minimales de la fenêtre principale.
pub const DEFAULT_WINDOW_W: f32 = 1140.;
pub const DEFAULT_WINDOW_H: f32 = 690.;
pub const MIN_WINDOW_W: f32 = 1080.;
pub const MIN_WINDOW_H: f32 = 660.;

/// Surface encastrée (en-tête, barre d'état, tuiles métriques, piste segmentée).
pub fn surface_inset() -> Hsla {
    let (r, g, b) = SURFACE_INSET_RGB;
    let hex = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    rgb(hex).into()
}

/// Dérive la palette de l'application depuis les jetons sémantiques du thème actif.
pub fn palette(cx: &App) -> Palette {
    let t = cx.theme();
    Palette {
        page: t.background,
        panel: t.group_box,
        control: t.secondary,
        control_hover: t.secondary_hover,
        control_active: t.secondary_active,
        muted: t.muted,
        border: t.border,
        text_primary: t.foreground,
        text_muted: t.muted_foreground,
        card_radius: Pixels::from(12.),
        control_radius: Pixels::from(8.),
        text_danger: legible_tint(t.danger, t.background, t.group_box),
    }
}

/// Enregistre le thème embarqué et applique la palette sombre.
pub fn init(cx: &mut App) {
    {
        let registry = ThemeRegistry::global_mut(cx);
        if let Err(error) = registry.load_themes_from_str(THEME_JSON) {
            eprintln!("DFWGHub : thème illisible : {error}");
        }
    }
    let dark = {
        let registry = ThemeRegistry::global(cx);
        registry.themes().get(THEME_NAME).cloned()
    };
    {
        let theme = Theme::global_mut(cx);
        if let Some(dark) = dark {
            theme.dark_theme = dark;
        }
    }
    Theme::change(ThemeMode::Dark, None, cx);
    normalize_theme_contrast(Theme::global_mut(cx));
}

/// Teinte d'accent pour une ligne ou une puce sélectionnée.
pub fn accent_tint() -> Hsla {
    hsla(0.52, 0.82, 0.62, 0.14)
}

/// Teinte d'accent au survol d'un élément déjà sélectionné.
pub fn accent_tint_hover() -> Hsla {
    hsla(0.52, 0.82, 0.62, 0.21)
}

/// Teinte d'accent à l'appui sur un élément déjà sélectionné.
pub fn accent_tint_active() -> Hsla {
    hsla(0.52, 0.82, 0.62, 0.28)
}

/// Échelle typographique sémantique compacte.
pub trait Typography: Styled + Sized {
    fn text_heading(self) -> Self {
        self.text_size(rems(1.125))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.3))
    }

    fn text_subheading(self) -> Self {
        self.text_size(rems(0.8125))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.4))
    }

    fn text_body(self) -> Self {
        self.text_size(rems(0.8125)).line_height(relative(1.45))
    }

    fn text_caption(self) -> Self {
        self.text_size(rems(0.75)).line_height(relative(1.4))
    }
}

impl<E: Styled> Typography for E {}