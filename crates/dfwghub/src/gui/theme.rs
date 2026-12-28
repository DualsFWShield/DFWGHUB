//! Thème et tailles partagées de l'interface DFWGHub.
//!
//! Adapté d'OpenLogi (`openlogi-desktop/src/ui/theme.rs`, MIT/Apache-2.0) :
//! mêmes jetons de surface, mêmes rôles typographiques et mêmes couleurs
//! d'accent, appliqués au thème « OpenLogi Light / Dark » embarqué.

use gpui::{App, FontWeight, Hsla, Pixels, Rgba, Styled, Window, hsla, relative, rems, rgb};
use gpui_kit::component::{
    ActiveTheme as _, Theme, ThemeMode, ThemeRegistry, scroll::ScrollbarMode,
};

/// Bleu d'accent OpenLogi (#3B82F6).
pub const ACCENT_BLUE: u32 = 0x003b_82f6;

/// L'accent de marque sous forme de `Hsla`.
pub fn accent() -> Hsla {
    rgb(ACCENT_BLUE).into()
}

/// Couleurs d'état (fixes, lisibles sur fond clair comme sur fond sombre).
pub const STATUS_CONNECTED: u32 = 0x0022_c55e;
pub const STATUS_CONNECTING: u32 = 0x00ea_b308;
pub const STATUS_OFFLINE: u32 = 0x006b_7280;

/// Tailles communes à plusieurs composants.
pub const HEADER_H: f32 = 48.;
pub const FOOTER_H: f32 = 40.;
pub const NAV_W: f32 = 224.;
/// Hauteur des contrôles de formulaire (boutons, champs, onglets).
pub const CONTROL_H: f32 = 30.;

/// Espacements sémantiques (en rems pour suivre la taille de base de la fenêtre).
pub const SCREEN_PAD: f32 = 1.25;
pub const CARD_PAD: f32 = 1.0;
pub const CARD_GAP: f32 = 0.75;

const OPENLOGI_THEME_JSON: &str = include_str!("../../themes/openlogi.json");

pub const OPENLOGI_LIGHT: &str = "OpenLogi Light";
pub const OPENLOGI_DARK: &str = "OpenLogi Dark";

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

/// Répare les contrastes trop faibles du thème actif. À appeler après chaque
/// `Theme::change`, qui réinitialise tous les jetons depuis le fichier de thème.
pub fn normalize_theme_contrast(theme: &mut Theme) {
    normalize_theme_text_contrast(theme);
    normalize_theme_accent(theme);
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
        card_radius: t.radius * 1.5,
        control_radius: t.radius,
        text_danger: legible_tint(t.danger, t.background, t.group_box),
    }
}

/// Enregistre le thème OpenLogi embarqué et applique le mode sombre par défaut.
/// À appeler une fois après `gpui_kit::init`.
pub fn init(cx: &mut App) {
    {
        let registry = ThemeRegistry::global_mut(cx);
        if let Err(error) = registry.load_themes_from_str(OPENLOGI_THEME_JSON) {
            eprintln!("DFWGHub : thème OpenLogi illisible : {error}");
        }
    }
    let (light, dark) = {
        let registry = ThemeRegistry::global(cx);
        let themes = registry.themes();
        (
            themes.get(OPENLOGI_LIGHT).cloned(),
            themes.get(OPENLOGI_DARK).cloned(),
        )
    };
    {
        let theme = Theme::global_mut(cx);
        if let Some(light) = light {
            theme.light_theme = light;
        }
        if let Some(dark) = dark {
            theme.dark_theme = dark;
        }
    }
    Theme::change(ThemeMode::Dark, None, cx);
    normalize_theme_contrast(Theme::global_mut(cx));
    let mode = if cx.should_auto_hide_scrollbars() {
        ScrollbarMode::Scrolling
    } else {
        ScrollbarMode::Always
    };
    Theme::set_scrollbar_mode(mode, cx);
}

/// Bascule entre les thèmes OpenLogi sombre et clair pour toutes les fenêtres.
pub fn set_mode(dark: bool, window: &mut Window, cx: &mut App) {
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, Some(window), cx);
    normalize_theme_contrast(Theme::global_mut(cx));
    cx.refresh_windows();
}

/// Teinte d'accent pour une ligne ou une puce sélectionnée.
pub fn accent_tint() -> Hsla {
    hsla(0.6, 0.9, 0.6, 0.12)
}

/// Teinte d'accent au survol d'un élément déjà sélectionné.
pub fn accent_tint_hover() -> Hsla {
    hsla(0.6, 0.9, 0.6, 0.18)
}

/// Teinte d'accent à l'appui sur un élément déjà sélectionné.
pub fn accent_tint_active() -> Hsla {
    hsla(0.6, 0.9, 0.6, 0.24)
}

/// Échelle typographique sémantique (inspirée d'OpenLogi).
pub trait Typography: Styled + Sized {
    fn text_heading(self) -> Self {
        self.text_size(rems(1.25))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.3))
    }

    fn text_subheading(self) -> Self {
        self.text_size(rems(0.875))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.4))
    }

    fn text_body(self) -> Self {
        self.text_size(rems(0.875)).line_height(relative(1.45))
    }

    fn text_caption(self) -> Self {
        self.text_size(rems(0.75)).line_height(relative(1.4))
    }
}

impl<E: Styled> Typography for E {}
