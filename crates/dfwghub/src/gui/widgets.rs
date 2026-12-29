//! Petits composants visuels partagés par les onglets de DFWGHub.
//!
//! Reprend les motifs d'OpenLogi (`ui/components.rs`, `ui/callouts.rs`) en
//! version simplifiée : cartes, puces sélectionnables, badges, encarts et
//! contrôles à la hauteur maison.

use gpui::{
    AnyElement, App, Div, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, div, px, relative,
};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, Size, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;

use super::theme::{self, Palette, Typography as _};

/// Police à chasse fixe pour les valeurs techniques (clés, identifiants, hex).
pub const MONO: &str = "Consolas";

/// Icône Lucide embarquée par gpui-kit-assets (`icons/<nom>.svg`).
pub fn icon(name: &str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg"))
}

/// Bouton de formulaire à la hauteur maison (30 px).
pub fn control_button(id: impl Into<ElementId>) -> Button {
    Button::new(id).small().h(px(theme::CONTROL_H))
}

/// Champ de texte à la hauteur maison (30 px).
pub fn control_input(state: &Entity<InputState>) -> Input {
    Input::new(state).small().min_h(px(theme::CONTROL_H))
}

/// Interrupteur compact (même rendu que les bascules OpenLogi).
pub fn toggle(id: impl Into<ElementId>, checked: bool) -> Switch {
    Switch::new(id).checked(checked).with_size(Size::Small)
}

/// Intention sémantique d'un badge ou d'un encart.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Info,
    Success,
    Warning,
    Danger,
}

/// Couleurs (texte/icône, fond) d'une intention dans le thème actif.
pub fn tone_colors(cx: &App, tone: Tone) -> (Hsla, Hsla) {
    let pal = theme::palette(cx);
    let t = cx.theme();
    match tone {
        Tone::Accent => (theme::accent(), theme::accent_tint()),
        Tone::Info => (t.info, t.info.opacity(0.14)),
        Tone::Success => (t.success, t.success.opacity(0.14)),
        Tone::Warning => (t.warning, t.warning.opacity(0.14)),
        Tone::Danger => (pal.text_danger, t.danger.opacity(0.14)),
    }
}

/// Badge texte compact en pilule (statut, origine, rôle d'un bouton).
pub fn badge(cx: &App, label: impl Into<SharedString>, tone: Tone) -> Div {
    let (fg, bg) = tone_colors(cx, tone);
    h_flex()
        .flex_shrink_0()
        .items_center()
        .h(px(20.))
        .px(px(8.))
        .rounded_full()
        .border_1()
        .border_color(fg.opacity(0.28))
        .bg(bg)
        .text_caption()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(label.into())
}

/// Carte titrée avec pastille d'icône et emplacement optionnel à droite de l'en-tête.
pub fn panel_header(
    pal: Palette,
    title: impl Into<SharedString>,
    icon_name: &str,
    right: Option<AnyElement>,
    content: impl IntoElement,
) -> Div {
    let title = title.into();
    v_flex()
        .w_full()
        .min_w_0()
        .rounded(pal.card_radius)
        .border_1()
        .border_color(pal.border)
        .bg(pal.panel)
        .p(px(12.))
        .gap(px(9.))
        .when(!title.is_empty(), |this| {
            this.child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .pb(px(7.))
                    .border_b_1()
                    .border_color(pal.border.opacity(0.65))
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .size(px(22.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(theme::accent().opacity(0.28))
                                    .bg(theme::accent_tint())
                                    .child(icon(icon_name).size(px(13.)).text_color(theme::accent())),
                            )
                            .child(
                                div()
                                    .text_subheading()
                                    .text_color(pal.text_primary)
                                    .truncate()
                                    .child(title),
                            ),
                    )
                    .when_some(right, |this, el| {
                        this.child(div().flex_shrink_0().child(el))
                    }),
            )
        })
        .child(content)
}

/// Carte titrée (icône discrète + titre + contenu), motif `PanelCard` d'OpenLogi.
pub fn panel(
    pal: Palette,
    title: impl Into<SharedString>,
    icon_name: &str,
    content: impl IntoElement,
) -> Div {
    panel_header(pal, title, icon_name, None, content)
}

/// Tuile métrique compacte encastrée pour les bandeaux de télémétrie.
pub fn stat_tile(
    pal: Palette,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    sub: Option<SharedString>,
    accent: bool,
) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .px(px(11.))
        .py(px(7.))
        .gap(px(2.))
        .rounded(pal.control_radius)
        .border_1()
        .border_color(if accent {
            theme::accent().opacity(0.35)
        } else {
            pal.border
        })
        .bg(theme::surface_inset())
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(pal.text_muted)
                .truncate()
                .child(label.into()),
        )
        .child(
            h_flex()
                .w_full()
                .items_baseline()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(if accent {
                            theme::accent()
                        } else {
                            pal.text_primary
                        })
                        .truncate()
                        .child(value.into()),
                )
                .when_some(sub, |this, text| {
                    this.child(
                        div()
                            .flex_shrink_0()
                            .text_caption()
                            .text_color(pal.text_muted)
                            .child(text),
                    )
                }),
        )
}

/// Encart d'information / avertissement teinté selon l'intention.
pub fn callout(cx: &App, tone: Tone, text: impl Into<SharedString>) -> Div {
    let pal = theme::palette(cx);
    let (fg, bg) = tone_colors(cx, tone);
    let icon_name = match tone {
        Tone::Danger | Tone::Warning => "triangle-alert",
        Tone::Success => "circle-check",
        _ => "info",
    };
    h_flex()
        .w_full()
        .items_start()
        .gap_2()
        .px(px(10.))
        .py(px(7.))
        .rounded(pal.control_radius)
        .border_1()
        .border_color(fg.opacity(0.30))
        .bg(bg)
        .child(icon(icon_name).size_4().flex_shrink_0().text_color(fg))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_body()
                .text_color(pal.text_primary)
                .child(text.into()),
        )
}

/// Ligne clé / valeur pour les fiches d'identité ou d'état.
pub fn kv_row(pal: Palette, key: impl Into<SharedString>, value: impl IntoElement) -> Div {
    h_flex()
        .w_full()
        .items_start()
        .gap_3()
        .child(
            div()
                .w(px(108.))
                .flex_shrink_0()
                .text_body()
                .text_color(pal.text_muted)
                .child(key.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_body()
                .text_color(pal.text_primary)
                .child(value),
        )
}

/// Puce / pilule sélectionnable (filtres, choix de mode, paliers, profils).
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    pal: Palette,
) -> Stateful<Div> {
    let label = label.into();
    let hover = if selected {
        theme::accent_tint_hover()
    } else {
        pal.control_hover
    };
    let active = if selected {
        theme::accent_tint_active()
    } else {
        pal.control_active
    };
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap_1()
        .h(px(26.))
        .px(px(9.))
        .rounded(pal.control_radius)
        .border_1()
        .border_color(if selected {
            theme::accent().opacity(0.75)
        } else {
            pal.border
        })
        .bg(if selected {
            theme::accent_tint()
        } else {
            pal.control
        })
        .text_size(px(12.5))
        .line_height(relative(1.2))
        .font_weight(if selected {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(pal.text_primary)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(active))
        .child(label)
}

/// Barre de progression fine et arrondie (batterie).
pub fn progress_bar(pal: Palette, fraction: f32, color: Hsla) -> Div {
    let fraction = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(5.))
        .rounded_full()
        .border_1()
        .border_color(pal.border)
        .bg(theme::surface_inset())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded_full()
                .bg(color),
        )
}

/// Filet horizontal de séparation.
pub fn divider(pal: Palette) -> Div {
    div().w_full().h(px(1.)).bg(pal.border)
}

/// Libellé secondaire discret (sous-titre, metadata).
pub fn muted(text: impl Into<SharedString>, pal: Palette) -> Div {
    div()
        .text_caption()
        .text_color(pal.text_muted)
        .child(text.into())
}
