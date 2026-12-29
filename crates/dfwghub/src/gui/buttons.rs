//! Onglet « Boutons & macros » : remap visuel des boutons (schéma de la
//! souris, points chauds et cartes d'action) puis éditeur de macros.
//!
//! La disposition s'inspire des vues « Boutons » d'OpenLogi et de G HUB : les
//! visuels officiels du G502 X PLUS (vue de dessus et vue de profil) au
//! centre, des points cliquables sur chacun des 11 boutons physiques et des
//! cartes d'action autour, le panneau de droite permettant de changer
//! l'action du bouton sélectionné.
//!
//! Le remap universel (mode hôte + mappage 0x8110 + espion de boutons) rend
//! les 11 boutons modifiables : les boutons remappés sont muets côté firmware
//! et lus par l'espion ; ceux laissés en « défaut natif » avec un bouton HID
//! standard (clics, palettes) gardent leur canal direct, sans hook ni
//! réinjection. Sur un périphérique sans espion, seuls les canaux historiques
//! du hook (0x0052, 0x0053, 0x0056) restent modifiables ; les autres
//! affichent alors leur action native (firmware uniquement).

use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, Context, Div, FontWeight, Image, ImageFormat, InteractiveElement as _, IntoElement,
    ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div, img,
    px,
};
use gpui::prelude::FluentBuilder as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use logi_hid::DeviceSnapshot;

use super::theme::{self, Palette, Typography as _};
use super::widgets::{
    MONO, Tone, badge, callout, chip, control_button, control_input, divider, icon, muted, panel,
    toggle,
};
use super::{BINDING_KINDS, BindingTarget, GHubApp, STEP_KINDS, binding_kind, step_kind};
use crate::engine::SharedState;
use crate::model::{
    self, Binding, DEFAULT_PROFILE, MacroMouseButton, MacroPlayMode, MacroStep, Profile,
};
use crate::platform;

/// Dimensions logiques de la scène « souris » (en px).
const STAGE_W: f32 = 484.;
const STAGE_H: f32 = 382.;

/// Côté de la scène où est posée la carte d'action d'un contrôle.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CalloutSide {
    Left,
    Right,
}

/// Vue du schéma sur laquelle se trouve le point chaud du contrôle.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlView {
    /// Vue de dessus : boutons principaux, molette, inclinaisons, G7/G8/G9.
    Top,
    /// Vue de profil : palettes latérales G4/G5 et pavé G du repose-pouce.
    Side,
}

/// Emplacement d'un contrôle sur le schéma de souris.
#[derive(Clone, Copy)]
struct ControlSlot {
    cid: u16,
    name: &'static str,
    /// Action native complète (affichée dans le panneau de détail).
    native: &'static str,
    /// Centre du point chaud (px logiques) : scène « dessus » ou scène
    /// « profil » selon `view`.
    hotspot: (f32, f32),
    view: ControlView,
    side: CalloutSide,
    /// Bord supérieur de la carte d'action dans la scène de dessus (px logiques).
    card_top: f32,
}

/// Les 11 boutons physiques du G502 X PLUS, répartis sur deux vues (dessus et
/// profil) comme dans G HUB, dans l'ordre des emplacements 1 à 11 de la table
/// canonique `crate::slots` : tous remappables quand le remap universel est actif.
const CONTROL_SLOTS: [ControlSlot; 11] = [
    // ---------- Vue de dessus, colonne de gauche ----------
    ControlSlot {
        cid: 0x0050,
        name: "Clic gauche",
        native: "Clic gauche (bouton principal)",
        hotspot: (200., 80.),
        view: ControlView::Top,
        side: CalloutSide::Left,
        card_top: 38.,
    },
    ControlSlot {
        cid: 0x00C5,
        name: "G8",
        native: "Palier DPI suivant (bouton G8, en haut près du clic gauche)",
        hotspot: (169., 87.),
        view: ControlView::Top,
        side: CalloutSide::Left,
        card_top: 118.,
    },
    ControlSlot {
        cid: 0x00C6,
        name: "G7",
        native: "Palier DPI précédent (bouton G7, sous le bouton G8)",
        hotspot: (167., 113.),
        view: ControlView::Top,
        side: CalloutSide::Left,
        card_top: 198.,
    },
    ControlSlot {
        cid: 0x005B,
        name: "Inclinaison gauche",
        native: "Inclinaison de la molette vers la gauche (défilement horizontal)",
        hotspot: (232., 107.),
        view: ControlView::Top,
        side: CalloutSide::Left,
        card_top: 278.,
    },
    // ---------- Vue de dessus, colonne de droite ----------
    ControlSlot {
        cid: 0x0051,
        name: "Clic droit",
        native: "Clic droit (bouton secondaire)",
        hotspot: (290., 87.),
        view: ControlView::Top,
        side: CalloutSide::Right,
        card_top: 38.,
    },
    ControlSlot {
        cid: 0x0052,
        name: "Clic molette",
        native: "Clic central (appui sur la molette)",
        hotspot: (254., 107.),
        view: ControlView::Top,
        side: CalloutSide::Right,
        card_top: 118.,
    },
    ControlSlot {
        cid: 0x005D,
        name: "Inclinaison droite",
        native: "Inclinaison de la molette vers la droite (défilement horizontal)",
        hotspot: (277., 107.),
        view: ControlView::Top,
        side: CalloutSide::Right,
        card_top: 198.,
    },
    ControlSlot {
        cid: 0x00C4,
        name: "G9",
        native: "Profil suivant (bouton G9, sous la molette)",
        hotspot: (260., 191.),
        view: ControlView::Top,
        side: CalloutSide::Right,
        card_top: 278.,
    },
    // ---------- Vue de profil ----------
    ControlSlot {
        cid: 0x0056,
        name: "Palette avant (G5)",
        native: "Bouton avancer (X2) — palette latérale avant",
        hotspot: (237., 113.),
        view: ControlView::Side,
        side: CalloutSide::Left,
        card_top: 0.,
    },
    ControlSlot {
        cid: 0x0053,
        name: "Palette arrière (G4)",
        native: "Bouton retour (X1) — palette latérale arrière",
        hotspot: (299., 106.),
        view: ControlView::Side,
        side: CalloutSide::Left,
        card_top: 0.,
    },
    ControlSlot {
        cid: 0x00C3,
        name: "Pavé G",
        native: "Bouton du repose-pouce (maintien DPI Shift par défaut)",
        hotspot: (186., 153.),
        view: ControlView::Side,
        side: CalloutSide::Left,
        card_top: 0.,
    },
];

/// Dimensions logiques de la scène « vue de profil » (en px).
const SIDE_W: f32 = 484.;
const SIDE_H: f32 = 232.;
/// Emplacement du visuel de profil dans sa scène (px logiques). Le visuel
/// recadré (700×302, fond transparent) est affiché à 448×193.
const SIDE_IMG_X: f32 = 18.;
const SIDE_IMG_Y: f32 = 24.;
const SIDE_IMG_W: f32 = 448.;
const SIDE_IMG_H: f32 = 193.;

/// Visuel officiel du G502 X PLUS, vue de profil (image fournie dans les
/// assets, recadrée sur la souris et embarquée dans l'exécutable).
const MOUSE_SIDE_PNG: &[u8] = include_bytes!("../../assets/g502x_plus_side.png");

/// Image GPUI du visuel de profil, décodée une seule fois puis réutilisée.
fn mouse_side_image() -> Arc<Image> {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                MOUSE_SIDE_PNG.to_vec(),
            ))
        })
        .clone()
}

/// Emplacement du visuel de la souris dans la scène (px logiques).
/// Le visuel officiel du G502 X PLUS (602×1000, fond transparent) est centré
/// entre les deux colonnes de cartes ; les points chauds sont exprimés dans
/// le repère de ce visuel puis convertis par `slot`.
const MOUSE_W: f32 = 224.;
const MOUSE_H: f32 = 372.;
const MOUSE_X: f32 = (STAGE_W - MOUSE_W) / 2.;
const MOUSE_Y: f32 = (STAGE_H - MOUSE_H) / 2.;

/// Visuel officiel du G502 X PLUS (page produit Logitech G), recadré sur la
/// souris et embarqué dans l'exécutable.
const MOUSE_IMAGE_PNG: &[u8] = include_bytes!("../../assets/g502x_plus.png");

/// Image GPUI du visuel de la souris, décodée une seule fois puis réutilisée.
pub(super) fn mouse_image() -> Arc<Image> {
    static IMAGE: OnceLock<Arc<Image>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                MOUSE_IMAGE_PNG.to_vec(),
            ))
        })
        .clone()
}

/// Vrai si le bouton est réellement remappable dans l'état courant : remap
/// universel actif (les 11 emplacements) ou, à défaut, canaux historiques du
/// hook souris (clic molette, X1, X2).
fn slot_is_remappable(cid: u16, remap_active: bool) -> bool {
    remap_active || platform::is_hook_control(cid)
}

/// Carte d'action d'un bouton (nom + liaison configurée), cliquable pour
/// sélectionner le bouton.
fn slot_card(
    slot: ControlSlot,
    profile: &Profile,
    gshift_layer: bool,
    selected_cid: u16,
    remap_active: bool,
    card_w: f32,
    pal: Palette,
    cx: &mut Context<GHubApp>,
) -> Stateful<Div> {
    let cid = slot.cid;
    let remappable = slot_is_remappable(cid, remap_active);
    let selected = cid == selected_cid;
    let map = if gshift_layer {
        &profile.gshift_buttons
    } else {
        &profile.buttons
    };
    let binding = map
        .get(&cid)
        .cloned()
        .unwrap_or(Binding::Passthrough);
    let summary = if remappable {
        if gshift_layer && profile.is_gshift_trigger(cid) {
            "Déclencheur G-Shift".to_string()
        } else {
            match &binding {
                Binding::Passthrough => {
                    if gshift_layer {
                        "Hérite primaire".to_string()
                    } else {
                        "Action native".to_string()
                    }
                }
                Binding::Macro { macro_id } if macro_id.is_empty() => "Macro (aucune)".to_string(),
                Binding::Macro { macro_id } => format!("Macro : {macro_id}"),
                other => model::binding_label(other),
            }
        }
    } else {
        "Firmware uniquement".to_string()
    };
    let accent = theme::accent();
    let dot_color = if remappable { accent } else { pal.text_muted };
    let hover_bg = if selected {
        theme::accent_tint_hover()
    } else {
        pal.control_hover
    };
    div()
        .id(("callout", cid as usize))
        .w(px(card_w))
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(8.))
        .py(px(6.))
        .rounded(pal.control_radius)
        .border_1()
        .border_color(if selected { accent } else { pal.border })
        .bg(if selected {
            theme::accent_tint()
        } else {
            pal.panel
        })
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .on_click(cx.listener(move |this, _, _, cx| this.select_control(cid, cx)))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(6.))
                        .rounded_full()
                        .bg(dot_color),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_caption()
                        .text_color(pal.text_muted)
                        .child(slot.name),
                )
                .child(
                    icon("chevron-right")
                        .size_3()
                        .flex_shrink_0()
                        .text_color(pal.text_muted),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_body()
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(pal.text_primary)
                .child(summary),
        )
}

/// Point chaud cliquable d'un bouton sur l'un des visuels.
fn hotspot_pin(
    slot: ControlSlot,
    remap_active: bool,
    pal: Palette,
    cx: &mut Context<GHubApp>,
) -> Stateful<Div> {
    let cid = slot.cid;
    let remappable = slot_is_remappable(cid, remap_active);
    let (hx, hy) = slot.hotspot;
    let accent = theme::accent();
    let dot_style = if remappable {
        div()
            .bg(accent)
            .border_color(gpui::Hsla::white().opacity(0.85))
            .child(div().size(px(6.)).rounded_full().bg(gpui::Hsla::white()))
    } else {
        div()
            .bg(pal.panel)
            .border_color(pal.text_muted.opacity(0.65))
            .child(div().size(px(6.)).rounded_full().bg(pal.text_muted))
    };
    dot_style
        .id(("hotspot", cid as usize))
        .absolute()
        .left(px(hx - 10.))
        .top(px(hy - 10.))
        .flex()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded_full()
        .border_2()
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| this.select_control(cid, cx)))
}

/// Halo autour du point chaud du bouton sélectionné.
fn selection_halo(slot: ControlSlot) -> Div {
    let (sx, sy) = slot.hotspot;
    let accent = theme::accent();
    div()
        .absolute()
        .left(px(sx - 17.))
        .top(px(sy - 17.))
        .size(px(34.))
        .rounded_full()
        .bg(accent.opacity(0.20))
        .border_1()
        .border_color(accent.opacity(0.55))
}

impl GHubApp {
    pub(super) fn buttons_view(
        &mut self,
        shared: &SharedState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(snap) = self.current_snapshot(shared) else {
            return self.no_device_view(shared, cx).into_any_element();
        };
        let pal = theme::palette(cx);

        if self.config.profile(&self.profile_name).is_none() {
            self.profile_name = self
                .config
                .profiles
                .first()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| DEFAULT_PROFILE.to_string());
        }
        let current_profile = self
            .config
            .profile(&self.profile_name)
            .cloned()
            .unwrap_or_else(Profile::default_profile);
        let macro_choices: Vec<(String, String)> = self
            .config
            .macros
            .iter()
            .map(|m| (m.id.clone(), m.display_name().to_string()))
            .collect();

        // ---------- En-tête : titre + sous-onglets (Boutons | Macros) ----------
        let mut section_tabs = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.panel);
        for (index, label) in ["Boutons", "Macros"].iter().enumerate() {
            let selected = self.buttons_section == index;
            let hover = if selected {
                theme::accent_tint_hover()
            } else {
                pal.control_hover
            };
            section_tabs = section_tabs.child(
                div()
                    .id(("buttons-section", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(26.))
                    .px(px(14.))
                    .rounded(pal.control_radius)
                    .bg(if selected {
                        theme::accent_tint()
                    } else {
                        pal.panel
                    })
                    .text_body()
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if selected {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    })
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.buttons_section != index {
                            this.buttons_section = index;
                            cx.notify();
                        }
                    }))
                    .child(*label),
            );
        }
        let header = h_flex()
            .flex_shrink_0()
            .w_full()
            .items_center()
            .justify_between()
            .child(self.view_title("Boutons & macros", pal))
            .child(section_tabs);

        // ---------- Bandeau commun : remappings + profil édité ----------
        let common = self.buttons_common_panel(shared, pal, cx);

        // ---------- Contenu du sous-onglet ----------
        let section: AnyElement = if self.buttons_section == 0 {
            self.buttons_remap_section(
                shared,
                &snap,
                &current_profile,
                &macro_choices,
                pal,
                window,
                cx,
            )
        } else {
            self.buttons_macros_section(pal, window, cx)
        };

        let content = v_flex().w_full().gap_3().child(common).child(section);

        v_flex()
            .size_full()
            .gap_3()
            .child(header)
            .child(Self::scroll_area("scroll-buttons", content))
            .into_any_element()
    }

    /// Bandeau « Remappings » : interrupteur, état de la surveillance souris,
    /// relance en administrateur et sélecteur du profil édité.
    fn buttons_common_panel(
        &mut self,
        shared: &SharedState,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let routing_toggle = toggle("routing-enabled", self.config.routing_enabled)
            .accessibility_label("Activer les remappings de boutons définis dans le profil actif")
            .tooltip("Active le remap universel (mode hôte + mappage 0x8110 + espion) : les boutons remappés sont pilotés par DFWGHub, ceux laissés en défaut natif gardent leur entrée HID directe (sans hook ni réinjection). Nécessite que DFWGHub reste lancé ; fermer la fenêtre le laisse dans la zone de notification.")
            .on_click(Self::on_switch(cx, |this, checked, _window, cx| {
                this.set_routing_enabled(checked, cx)
            }));
        let hook_status = if let Some(err) = &shared.hooks_error {
            badge(cx, format!("Hook : {err}"), Tone::Danger)
        } else if shared.hooks_active {
            badge(cx, "Hook actif", Tone::Success)
        } else {
            badge(cx, "Hook en cours…", Tone::Warning)
        };

        let mut toolbar = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(routing_toggle)
            .child(
                div()
                    .text_body()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_primary)
                    .child("Remappings"),
            )
            .child(div().w(px(1.)).h(px(18.)).bg(pal.border).mx(px(2.)));
        // Couche Primaire | G-Shift
        for (is_gshift, label) in [(false, "Primaire"), (true, "G-Shift")] {
            let sel = self.buttons_gshift_layer == is_gshift;
            toolbar = toolbar.child(
                chip(("buttons-layer", is_gshift as usize), label, sel, pal)
                    .h(px(24.))
                    .px(px(8.))
                    .text_size(px(11.5))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.buttons_gshift_layer = is_gshift;
                        cx.notify();
                    })),
            );
        }
        if shared.gshift_active {
            toolbar = toolbar.child(badge(cx, "G-SHIFT ACTIF", Tone::Accent));
        }
        toolbar = toolbar.child(div().flex_1().min_w(px(8.))).child(hook_status);
        if platform::is_elevated() {
            toolbar = toolbar
                .child(badge(cx, "Admin", Tone::Success))
                .child(
                    toggle("buttons-admin-startup", self.admin_startup_installed)
                        .disabled(self.admin_startup_busy)
                        .accessibility_label("Démarrer DFWGHub en administrateur sans invite UAC")
                        .tooltip("Lance DFWGHub en administrateur à chaque session Windows sans invite UAC (Tâche planifiée officielle)")
                        .on_click(Self::on_switch(cx, |this, checked, _window, cx| {
                            this.toggle_admin_startup(checked, cx)
                        })),
                )
                .child(
                    div()
                        .text_caption()
                        .text_color(pal.text_muted)
                        .child("Admin au démarrage"),
                );
        } else {
            toolbar = toolbar.child(
                control_button("buttons-relaunch-admin")
                    .outline()
                    .label("Mode admin")
                    .loading(self.admin_relaunch_pending)
                    .disabled(self.admin_relaunch_pending)
                    .tooltip("Relance DFWGHub en administrateur (invite UAC unique) et configure le démarrage admin sans prompt UAC (tâche planifiée officielle).")
                    .on_click(cx.listener(|this, _, _, cx| this.relaunch_as_admin(cx))),
            );
        }
        // Barre d'outils compacte sur une seule ligne.
        div()
            .w_full()
            .min_w_0()
            .px(px(12.))
            .py(px(7.))
            .rounded(pal.card_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.panel)
            .child(toolbar)
    }

    /// Sous-onglet « Boutons » : schéma de la souris + panneau d'action.
    fn buttons_remap_section(
        &mut self,
        shared: &SharedState,
        snap: &DeviceSnapshot,
        profile: &Profile,
        macro_choices: &[(String, String)],
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let remap_active = shared.remap_active;
        let reported: Vec<u16> = snap.buttons.iter().map(|b| b.cid).collect();
        let extras: Vec<String> = snap
            .buttons
            .iter()
            .filter(|b| !CONTROL_SLOTS.iter().any(|slot| slot.cid == b.cid))
            .map(|b| {
                if b.name.trim().is_empty() {
                    format!("Contrôle {:04X}", b.cid)
                } else {
                    format!("{} ({:04X})", b.name.trim(), b.cid)
                }
            })
            .collect();
        if !CONTROL_SLOTS.iter().any(|slot| slot.cid == self.buttons_selected) {
            self.buttons_selected = 0x0052;
        }
        let selected = CONTROL_SLOTS
            .iter()
            .copied()
            .find(|slot| slot.cid == self.buttons_selected)
            .unwrap_or(CONTROL_SLOTS[0]);

        // ---------- Colonne gauche : liste des 11 boutons ----------
        let mut list_body = v_flex().w_full().gap(px(1.));
        for (view, view_label) in [
            (ControlView::Top, "VUE DE DESSUS"),
            (ControlView::Side, "VUE DE PROFIL"),
        ] {
            list_body = list_body.child(
                div()
                    .px(px(8.))
                    .pt(px(3.))
                    .text_size(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_muted)
                    .child(view_label),
            );
            for slot in CONTROL_SLOTS.iter().copied().filter(|slot| slot.view == view) {
                let cid = slot.cid;
                let is_selected = cid == self.buttons_selected;
                let remappable = slot_is_remappable(cid, remap_active);
                let is_trigger = profile.is_gshift_trigger(cid);
                let is_remapped = !matches!(
                    self.active_buttons_map(profile).get(&cid),
                    None | Some(Binding::Passthrough)
                );
                let warn_color = super::widgets::tone_colors(cx, Tone::Warning).0;
                let (dot_size, dot_color) = if self.buttons_gshift_layer && is_trigger {
                    (6., warn_color)
                } else if is_remapped {
                    (7., theme::accent())
                } else if remappable {
                    (6., theme::accent().opacity(0.45))
                } else {
                    (5., pal.text_muted.opacity(0.45))
                };
                list_body = list_body.child(
                    h_flex()
                        .id(("button-list", cid as usize))
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(7.))
                        .h(px(24.))
                        .px(px(7.))
                        .rounded(pal.control_radius)
                        .when(is_selected, |this| this.bg(theme::accent_tint()))
                        .cursor_pointer()
                        .hover(move |style| {
                            style.bg(if is_selected {
                                theme::accent_tint_hover()
                            } else {
                                pal.control_hover
                            })
                        })
                        .child(
                            div()
                                .flex_shrink_0()
                                .size(px(dot_size))
                                .rounded_full()
                                .bg(dot_color),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_body()
                                .font_weight(if is_selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_selected {
                                    pal.text_primary
                                } else {
                                    pal.text_muted
                                })
                                .child(slot.name),
                        )
                        .when(is_trigger, |this| {
                            this.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(theme::accent_tint())
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::accent())
                                    .child("G"),
                            )
                        })
                        .when(is_selected, |this| {
                            this.child(
                                icon("chevron-right")
                                    .size_3()
                                    .flex_shrink_0()
                                    .text_color(theme::accent()),
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.select_control(cid, cx))),
                );
            }
        }
        let mut left_col = v_flex()
            .w(px(192.))
            .flex_shrink_0()
            .gap_2()
            .child(panel(pal, "Boutons", "mouse", list_body));
        // Messages d'état : le cas nominal actif est couvert par la légende.
        if !self.config.routing_enabled {
            left_col = left_col.child(callout(
                cx,
                Tone::Warning,
                "Remappings désactivés : action native des boutons.",
            ));
        } else if let Some(exe) = &shared.remap_suspended {
            left_col = left_col.child(callout(
                cx,
                Tone::Warning,
                format!(
                    "Remap suspendu : {exe} (administrateur) refuse les clics réinjectés. Les boutons suivent leur action native tant qu'elle garde le focus ; le remap reprend ensuite."
                ),
            ));
        } else if !remap_active {
            if let Some(err) = &shared.remap_error {
                left_col = left_col.child(callout(
                    cx,
                    Tone::Danger,
                    format!(
                        "Remap universel impossible : {err}. Seuls les canaux du hook (clic molette, X1, X2) restent modifiables."
                    ),
                ));
            } else {
                left_col = left_col.child(callout(
                    cx,
                    Tone::Info,
                    "Remap universel en attente du périphérique (espion de boutons 0x8110)…",
                ));
            }
        }

        // ---------- Colonne centrale : schéma (dessus ou profil) ----------
        let mut segmented = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.page);
        for (index, label) in ["Dessus", "Profil"].iter().enumerate() {
            let side = index == 1;
            let active = self.buttons_diagram_side == side;
            segmented = segmented.child(
                div()
                    .id(("diagram-view", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(24.))
                    .px(px(12.))
                    .rounded(px(7.))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    })
                    .when(active, |this| this.bg(theme::accent_tint()))
                    .cursor_pointer()
                    .hover(move |style| {
                        style.bg(if active {
                            theme::accent_tint_hover()
                        } else {
                            pal.control_hover
                        })
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.buttons_diagram_side != side {
                            this.buttons_diagram_side = side;
                            cx.notify();
                        }
                    }))
                    .child(*label),
            );
        }
        let stage: AnyElement = if self.buttons_diagram_side {
            self.buttons_side_stage(shared, profile, cx).into_any_element()
        } else {
            h_flex()
                .w_full()
                .justify_center()
                .child(self.buttons_stage(shared, profile, cx))
                .into_any_element()
        };
        let mut legend = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(10.))
                            .rounded_full()
                            .bg(theme::accent()),
                    )
                    .child(muted(
                        if remap_active {
                            "Remappable — remap universel actif (les 11 boutons)"
                        } else {
                            "Remappable via le hook souris (clic molette, X1, X2)"
                        },
                        pal,
                    )),
            );
        if !remap_active {
            legend = legend.child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(10.))
                            .rounded_full()
                            .border_1()
                            .border_color(pal.text_muted)
                            .bg(pal.panel),
                    )
                    .child(muted("Firmware uniquement (non interceptable)", pal)),
            );
        }
        let mut diagram_panel = v_flex()
            .w_full()
            .min_w_0()
            .rounded(pal.card_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.panel)
            .p(px(theme::CARD_PAD * 16.))
            .gap(px(theme::CARD_GAP * 16.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(icon("mouse").size_4().text_color(theme::accent().opacity(0.85)))
                    .child(
                        div()
                            .text_subheading()
                            .text_color(pal.text_primary)
                            .child("Schéma des boutons"),
                    )
                    .child(div().flex_1())
                    .when(snap.simulated, |this| {
                        this.child(badge(cx, "SIMULATEUR", Tone::Warning))
                    })
                    .child(segmented),
            )
            .child(stage)
            .child(legend);
        if !extras.is_empty() {
            diagram_panel = diagram_panel.child(muted(
                format!(
                    "Autres contrôles signalés par le périphérique (hors schéma) : {}.",
                    extras.join(", ")
                ),
                pal,
            ));
        }

        // ---------- Colonne droite : action du bouton sélectionné ----------
        let detail_panel = self.buttons_detail_panel(
            shared,
            selected,
            profile,
            reported.contains(&selected.cid),
            macro_choices,
            pal,
            window,
            cx,
        );

        h_flex()
            .w_full()
            .items_start()
            .gap(px(10.))
            .child(left_col)
            .child(div().flex_shrink_0().w(px(STAGE_W + 26.)).child(diagram_panel))
            .child(div().flex_1().min_w_0().child(detail_panel))
            .into_any_element()
    }


    /// Scène « souris » : visuel officiel du G502 X PLUS + cartes d'action et
    /// points chauds cliquables des boutons de la vue de dessus.
    fn buttons_stage(&self, shared: &SharedState, profile: &Profile, cx: &mut Context<Self>) -> Div {
        let pal = theme::palette(cx);
        let remap_active = shared.remap_active;
        let selected_cid = self.buttons_selected;

        // ---------- Visuel de la souris (image officielle Logitech G) ----------
        let mouse = img(mouse_image())
            .absolute()
            .left(px(MOUSE_X))
            .top(px(MOUSE_Y))
            .w(px(MOUSE_W))
            .h(px(MOUSE_H));

        let mut stage = div()
            .relative()
            .flex_shrink_0()
            .w(px(STAGE_W))
            .h(px(STAGE_H))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.page)
            .overflow_hidden()
            .child(mouse);

        // ---------- Cartes d'action des boutons de la vue de dessus ----------
        for slot in CONTROL_SLOTS.iter().copied().filter(|slot| slot.view == ControlView::Top) {
            let card = slot_card(
                slot,
                profile,
                self.buttons_gshift_layer,
                selected_cid,
                remap_active,
                138.,
                pal,
                cx,
            );
            let card = match slot.side {
                CalloutSide::Left => card.absolute().left(px(8.)).top(px(slot.card_top)),
                CalloutSide::Right => card.absolute().right(px(8.)).top(px(slot.card_top)),
            };
            stage = stage.child(card);
        }

        // ---------- Halo et points chauds cliquables (vue de dessus) ----------
        if let Some(slot) = CONTROL_SLOTS
            .iter()
            .copied()
            .find(|slot| slot.cid == selected_cid && slot.view == ControlView::Top)
        {
            stage = stage.child(selection_halo(slot));
        }
        for slot in CONTROL_SLOTS.iter().copied().filter(|slot| slot.view == ControlView::Top) {
            stage = stage.child(hotspot_pin(slot, remap_active, pal, cx));
        }

        stage
    }

    /// Scène « vue de profil » : visuel officiel de la souris de côté, points
    /// chauds et cartes d'action des palettes G4/G5 et du pavé G.
    fn buttons_side_stage(&self, shared: &SharedState, profile: &Profile, cx: &mut Context<Self>) -> Div {
        let pal = theme::palette(cx);
        let remap_active = shared.remap_active;
        let selected_cid = self.buttons_selected;

        let mouse = img(mouse_side_image())
            .absolute()
            .left(px(SIDE_IMG_X))
            .top(px(SIDE_IMG_Y))
            .w(px(SIDE_IMG_W))
            .h(px(SIDE_IMG_H));

        let mut stage = div()
            .relative()
            .flex_shrink_0()
            .w(px(SIDE_W))
            .h(px(SIDE_H))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.page)
            .overflow_hidden()
            .child(mouse)
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .top(px(8.))
                    .text_caption()
                    .text_color(pal.text_muted)
                    .child("Vue de profil"),
            );

        // ---------- Halo et points chauds cliquables (vue de profil) ----------
        if let Some(slot) = CONTROL_SLOTS
            .iter()
            .copied()
            .find(|slot| slot.cid == selected_cid && slot.view == ControlView::Side)
        {
            stage = stage.child(selection_halo(slot));
        }
        for slot in CONTROL_SLOTS.iter().copied().filter(|slot| slot.view == ControlView::Side) {
            stage = stage.child(hotspot_pin(slot, remap_active, pal, cx));
        }

        // ---------- Cartes d'action sous le visuel de profil ----------
        let mut cards = h_flex().w_full().justify_center().gap_2();
        for slot in CONTROL_SLOTS.iter().copied().filter(|slot| slot.view == ControlView::Side) {
            cards = cards.child(slot_card(
                slot,
                profile,
                self.buttons_gshift_layer,
                selected_cid,
                remap_active,
                156.,
                pal,
                cx,
            ));
        }

        v_flex().w_full().items_center().gap_2().child(stage).child(cards)
    }

    /// Panneau de droite : action actuelle et choix d'action du contrôle
    /// sélectionné (ou explication « firmware uniquement »).
    fn buttons_detail_panel(
        &mut self,
        shared: &SharedState,
        slot: ControlSlot,
        profile: &Profile,
        reported: bool,
        macro_choices: &[(String, String)],
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let cid = slot.cid;
        let remap_active = shared.remap_active;
        let remappable = slot_is_remappable(cid, remap_active);
        let primary = profile
            .buttons
            .get(&cid)
            .cloned()
            .unwrap_or(Binding::Passthrough);
        let secondary = profile
            .gshift_buttons
            .get(&cid)
            .cloned()
            .unwrap_or(Binding::Passthrough);
        let is_trigger = profile.is_gshift_trigger(cid);
        let trigger_names: Vec<&'static str> = profile
            .gshift_trigger_cids()
            .into_iter()
            .filter_map(|tcid| CONTROL_SLOTS.iter().find(|s| s.cid == tcid).map(|s| s.name))
            .collect();
        let current = if self.buttons_gshift_layer {
            secondary.clone()
        } else {
            primary.clone()
        };
        let mut body = v_flex().w_full().min_w_0().gap_2();

        // Nom, identifiant HID++ et badges d'état.
        let mut badges = h_flex().w_full().flex_wrap().items_center().gap_2();
        if remap_active {
            badges = badges.child(badge(cx, "REMAPPABLE (remap universel)", Tone::Success));
        } else if remappable {
            badges = badges.child(badge(cx, "REMAPPABLE (hook souris)", Tone::Success));
        } else {
            badges = badges.child(badge(cx, "FIRMWARE UNIQUEMENT", Tone::Warning));
        }
        if reported {
            badges = badges.child(badge(cx, "HID++", Tone::Info));
        }
        if remappable && !self.config.routing_enabled {
            badges = badges.child(badge(cx, "REMAP EN PAUSE", Tone::Warning));
        }
        if is_trigger {
            badges = badges.child(badge(cx, "DÉCLENCHEUR G-SHIFT", Tone::Accent));
        }
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_subheading()
                        .text_color(pal.text_primary)
                        .child(slot.name),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(MONO)
                        .text_body()
                        .text_color(pal.text_muted)
                        .child(format!("0x{cid:04X}")),
                ),
        );
        body = body.child(badges);

        if remappable {
            let warn_color = super::widgets::tone_colors(cx, Tone::Warning).0;
            // Sélecteur côte à côte : Action primaire | Secondaire (G-Shift)
            let primary_summary = if matches!(primary, Binding::Passthrough) {
                "Action native".to_string()
            } else {
                model::binding_label(&primary)
            };
            let secondary_summary = if is_trigger {
                "Verrouillé (déclencheur)".to_string()
            } else if matches!(secondary, Binding::Passthrough) {
                "Hérite du primaire".to_string()
            } else {
                model::binding_label(&secondary)
            };
            let layer_cards = h_flex()
                .w_full()
                .items_stretch()
                .gap(px(6.))
                .child(
                    div()
                        .id(("layer-card-primary", cid as usize))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .p(px(8.))
                        .rounded(pal.control_radius)
                        .border_1()
                        .border_color(if !self.buttons_gshift_layer {
                            theme::accent()
                        } else {
                            pal.border
                        })
                        .bg(if !self.buttons_gshift_layer {
                            theme::accent_tint()
                        } else {
                            theme::surface_inset()
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme::accent_tint_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.buttons_gshift_layer = false;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if !self.buttons_gshift_layer {
                                    theme::accent()
                                } else {
                                    pal.text_muted
                                })
                                .child("ACTION PRIMAIRE"),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_body()
                                .text_color(pal.text_primary)
                                .child(primary_summary),
                        ),
                )
                .child(
                    div()
                        .id(("layer-card-gshift", cid as usize))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .p(px(8.))
                        .rounded(pal.control_radius)
                        .border_1()
                        .border_color(if self.buttons_gshift_layer {
                            theme::accent()
                        } else {
                            pal.border
                        })
                        .bg(if self.buttons_gshift_layer {
                            theme::accent_tint()
                        } else {
                            theme::surface_inset()
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme::accent_tint_hover()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.buttons_gshift_layer = true;
                            cx.notify();
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if self.buttons_gshift_layer {
                                            theme::accent()
                                        } else {
                                            pal.text_muted
                                        })
                                        .child("SECONDAIRE (G-SHIFT)"),
                                )
                                .when(is_trigger, |this| {
                                    this.child(icon("lock").size(px(10.)).text_color(warn_color))
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_body()
                                .text_color(if is_trigger {
                                    warn_color
                                } else {
                                    pal.text_primary
                                })
                                .child(secondary_summary),
                        ),
                );
            body = body.child(divider(pal)).child(layer_cards);

            if self.config.routing_enabled && !remap_active {
                let message = match &shared.remap_error {
                    Some(err) => format!(
                        "Remap universel inactif : {err}. Seuls le clic molette (0x0052), le bouton retour (0x0053) et le bouton avancer (0x0056) passent par le hook souris sur ce périphérique."
                    ),
                    None => "Remap universel en attente du périphérique (espion de boutons 0x8110)…".to_string(),
                };
                body = body.child(callout(cx, Tone::Warning, message));
            }

            if self.buttons_gshift_layer && is_trigger {
                body = body
                    .child(callout(
                        cx,
                        Tone::Info,
                        "Ce bouton est le déclencheur G-Shift : son remap secondaire est bloqué pour éviter tout conflit pendant qu'il est maintenu. Repassez sur « Action primaire » pour le modifier ou choisissez un autre bouton à configurer en G-Shift.",
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                control_button("gshift-go-primary")
                                    .outline()
                                    .label("Action primaire")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.buttons_gshift_layer = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                control_button("gshift-go-other")
                                    .outline()
                                    .label("Configurer un autre bouton →")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_gshift_secondary_editor(cid, cx);
                                    })),
                            ),
                    );
            } else {
                if self.buttons_gshift_layer {
                    if trigger_names.is_empty() {
                        body = body
                            .child(callout(
                                cx,
                                Tone::Warning,
                                "Aucun déclencheur G-Shift défini dans ce profil : assignez « G-Shift » à un bouton (ex. Pavé G) pour pouvoir activer cette couche.",
                            ))
                            .child(
                                control_button("gshift-assign-pave-g")
                                    .outline()
                                    .label("Assigner au Pavé G (recommandé)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.assign_pave_g_as_gshift(cx);
                                    })),
                            );
                    } else {
                        body = body.child(muted(
                            format!(
                                "Actif tant que {} est maintenu.",
                                trigger_names.join(" ou ")
                            ),
                            pal,
                        ));
                    }
                }

                let kind = binding_kind(&current);
                let mut kinds_row = h_flex().w_full().flex_wrap().items_center().gap_2();
                for (index, label) in BINDING_KINDS.iter().enumerate() {
                    if self.buttons_gshift_layer && index == 5 {
                        continue;
                    }
                    let selected = index == kind;
                    kinds_row = kinds_row.child(
                        chip(
                            format!("binding-kind-{cid:04x}-{index}"),
                            *label,
                            selected,
                            pal,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_binding_kind(cid, index, cx)
                        })),
                    );
                }
                body = body.child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .child(muted("Choisir une action", pal))
                        .child(kinds_row),
                );

                match &current {
                    Binding::GShift => {
                        body = body
                            .child(callout(
                                cx,
                                Tone::Info,
                                "Maintenir ce bouton active la couche secondaire (G-Shift) sur tous les autres boutons. Son propre remap secondaire est automatiquement bloqué.",
                            ))
                            .child(
                                control_button("gshift-edit-secondary")
                                    .outline()
                                    .label("Configurer les actions secondaires →")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_gshift_secondary_editor(cid, cx);
                                    })),
                            );
                    }
                    Binding::MultiAction {
                        tap,
                        hold,
                        double_tap,
                        hold_ms,
                    } => {
                        body = body.child(self.render_multi_action_editor(
                            cid,
                            tap,
                            hold.as_deref(),
                            double_tap.as_deref(),
                            *hold_ms,
                            remap_active,
                            macro_choices,
                            pal,
                            window,
                            cx,
                        ));
                    }
                    other => {
                        body = body.child(self.render_leaf_binding_editor(
                            BindingTarget::Direct(cid),
                            other,
                            remap_active,
                            macro_choices,
                            pal,
                            window,
                            cx,
                        ));
                    }
                }
            }
        } else {
            body = body.child(callout(
                cx,
                Tone::Danger,
                "Ce bouton n'est pas remappable sur ce périphérique : le remap universel nécessite l'espion de boutons HID++ 0x8110 (G502 X PLUS et souris compatibles), ou à défaut l'un des canaux du hook souris (clic molette 0x0052, bouton retour 0x0053, bouton avancer 0x0056). Son action native reste définie par le firmware ou un profil embarqué.",
            ));
            body = body.child(muted(format!("Action native : {}", slot.native), pal));
        }

        panel(pal, "Action du bouton", "square-pen", body)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_multi_action_editor(
        &mut self,
        cid: u16,
        tap: &Binding,
        hold: Option<&Binding>,
        double_tap: Option<&Binding>,
        hold_ms: u32,
        remap_active: bool,
        macro_choices: &[(String, String)],
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let hold_key = format!("multi_hold_ms:{cid:04x}");
        self.set_input_if_changed(&hold_key, hold_ms.to_string(), "350", window, cx);
        let hold_input = self.input(&hold_key, hold_ms.to_string(), "350", window, cx);
        let active_slot = self.multi_active_slot.min(2);

        let mut tabs_row = h_flex().w_full().items_stretch().gap(px(5.));
        for (slot_idx, slot_title, opt_binding) in [
            (0usize, "Appui court", Some(tap)),
            (1, "Appui long", hold),
            (2, "Double-clic", double_tap),
        ] {
            let selected = slot_idx == active_slot;
            let subtitle = match opt_binding {
                None | Some(Binding::Passthrough) => "Aucune".to_string(),
                Some(b) => model::binding_label(b),
            };
            tabs_row = tabs_row.child(
                div()
                    .id(("multi-tab", (cid as usize) * 8 + slot_idx))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(7.))
                    .py(px(6.))
                    .rounded(pal.control_radius)
                    .border_1()
                    .border_color(if selected { theme::accent() } else { pal.border })
                    .bg(if selected {
                        theme::accent_tint()
                    } else {
                        pal.panel
                    })
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme::accent_tint_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.multi_active_slot = slot_idx;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected {
                                theme::accent()
                            } else {
                                pal.text_muted
                            })
                            .child(slot_title),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(pal.text_primary)
                            .child(subtitle),
                    ),
            );
        }

        let active_binding = match active_slot {
            0 => tap.clone(),
            1 => hold.cloned().unwrap_or(Binding::Passthrough),
            _ => double_tap.cloned().unwrap_or(Binding::Passthrough),
        };
        let cur_kind = binding_kind(&active_binding);
        let mut kind_chips = h_flex().w_full().flex_wrap().items_center().gap(px(4.));
        for (k, lbl) in super::LEAF_BINDING_KINDS {
            kind_chips = kind_chips.child(
                chip(
                    format!("multi-{cid:04x}-{active_slot}-{k}"),
                    lbl,
                    cur_kind == k,
                    pal,
                )
                .h(px(22.))
                .px(px(7.))
                .text_size(px(11.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_multi_slot_kind(cid, active_slot, k, cx);
                })),
            );
        }

        let slot_editor = self.render_leaf_binding_editor(
            BindingTarget::MultiSlot(cid, active_slot),
            &active_binding,
            remap_active,
            macro_choices,
            pal,
            window,
            cx,
        );

        v_flex()
            .w_full()
            .gap(px(8.))
            .p(px(8.))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(theme::surface_inset())
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(muted("Gestes du bouton", pal))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(5.))
                            .child(muted("Seuil long :", pal))
                            .child(div().w(px(64.)).child(control_input(&hold_input)))
                            .child(muted("ms", pal)),
                    ),
            )
            .child(tabs_row)
            .child(divider(pal))
            .child(kind_chips)
            .child(slot_editor)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_leaf_binding_editor(
        &mut self,
        target: BindingTarget,
        binding: &Binding,
        remap_active: bool,
        macro_choices: &[(String, String)],
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (key_prefix, app_path_prefix, app_args_prefix, id_tag) = match target {
            BindingTarget::Direct(cid) => (
                format!("binding_key:{cid:04x}"),
                format!("binding_app_path:{cid:04x}"),
                format!("binding_app_args:{cid:04x}"),
                format!("d-{cid:04x}"),
            ),
            BindingTarget::MultiSlot(cid, slot) => (
                format!("multi_key:{cid:04x}:{slot}"),
                format!("multi_app_path:{cid:04x}:{slot}"),
                format!("multi_app_args:{cid:04x}:{slot}"),
                format!("m-{cid:04x}-{slot}"),
            ),
        };
        let mut body = v_flex().w_full().min_w_0().gap(px(6.));
        match binding {
            Binding::Passthrough => {
                body = body.child(muted(
                    if matches!(target, BindingTarget::MultiSlot(_, _)) {
                        "Aucune action configurée pour ce geste."
                    } else if remap_active {
                        "Le bouton garde son action native : DFWGHub intercepte l'appui et réémet lui-même le clic ou le geste d'origine (clics gauche/droit, palettes X1/X2, clic molette, inclinaisons, DPI Shift du pavé G, profil suivant du G9, paliers DPI des G7/G8)."
                    } else {
                        "Le bouton garde son action native."
                    },
                    pal,
                ));
            }
            Binding::Disabled => {
                body = body.child(muted(
                    "Le clic est avalé : le bouton ne fait plus rien.",
                    pal,
                ));
            }
            Binding::DpiCycle => {
                body = body.child(muted(
                    "Chaque appui passe au palier DPI suivant du périphérique.",
                    pal,
                ));
            }
            Binding::SmartShiftToggle => {
                body = body.child(muted(
                    "Chaque appui bascule entre roue libre et roue crantée (si le matériel accepte l'écriture ; sinon l'action est consignée en erreur dans le journal).",
                    pal,
                ));
            }
            Binding::ProfileNext => {
                body = body.child(muted(
                    "Chaque appui active le profil suivant de la liste.",
                    pal,
                ));
            }
            Binding::MicMuteToggle => {
                body = body.child(muted(
                    "Coupe ou réactive le micro Windows par défaut (WASAPI : Discord, jeux, navigateur). Avec « Micro muté (Windows / WASAPI) » actif dans Éclairage → API, la souris passe instantanément en rouge.",
                    pal,
                ));
            }
            Binding::Key {
                key,
                ctrl,
                alt,
                shift,
                win,
            } => {
                self.set_input_if_changed(
                    &key_prefix,
                    key.clone(),
                    "ex. F13, A, ESPACE",
                    window,
                    cx,
                );
                let key_input =
                    self.input(&key_prefix, key.clone(), "ex. F13, A, ESPACE", window, cx);
                let capturing = self
                    .key_capture_rx
                    .as_ref()
                    .is_some_and(|(cap_target, _)| *cap_target == target);
                body = body.child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_body()
                                .text_color(pal.text_muted)
                                .child("Touche :"),
                        )
                        .child(div().w(px(120.)).child(control_input(&key_input)))
                        .child(
                            control_button(format!("binding-capture-{id_tag}"))
                                .outline()
                                .label(if capturing {
                                    "Appuyez…"
                                } else {
                                    "Capturer…"
                                })
                                .disabled(capturing)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.start_key_capture(target, cx);
                                })),
                        ),
                );
                let mut mods = h_flex().w_full().flex_wrap().items_center().gap_3();
                for (which, label, checked) in [
                    (0usize, "Ctrl", *ctrl),
                    (1, "Alt", *alt),
                    (2, "Maj", *shift),
                    (3, "Win", *win),
                ] {
                    mods = mods.child(
                        toggle(format!("binding-mod-{id_tag}-{which}"), checked)
                            .label(label)
                            .accessibility_label(format!("Modificateur {label}"))
                            .on_click(Self::on_switch(cx, move |this, value, _window, cx| {
                                this.set_target_modifier(target, which, value, cx)
                            })),
                    );
                }
                body = body.child(mods);
                if model::key_to_vk(key).is_none() {
                    body = body.child(
                        div()
                            .text_body()
                            .text_color(pal.text_danger)
                            .child(format!(
                                "Touche inconnue : « {key} ». Choisissez dans la liste ci-dessous ou saisissez F13, A, ESPACE, MEDIAPLAY, LWIN."
                            )),
                    );
                }
                let cat_idx = self.buttons_key_cat.min(model::KEY_CATEGORIES.len() - 1);
                let mut cat_row = h_flex().w_full().flex_wrap().items_center().gap(px(4.));
                for (idx, cat) in model::KEY_CATEGORIES.iter().enumerate() {
                    cat_row = cat_row.child(
                        chip(
                            format!("key-cat-{id_tag}-{idx}"),
                            cat.name,
                            idx == cat_idx,
                            pal,
                        )
                        .h(px(22.))
                        .px(px(7.))
                        .text_size(px(11.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.buttons_key_cat = idx;
                            cx.notify();
                        })),
                    );
                }
                let current_vk = model::key_to_vk(key);
                let mut keys_grid = h_flex().w_full().flex_wrap().items_center().gap(px(4.));
                for (k_idx, opt) in model::KEY_CATEGORIES[cat_idx].keys.iter().enumerate() {
                    let opt_vk = model::key_to_vk(opt.vk_name);
                    let is_selected = current_vk.is_some() && current_vk == opt_vk;
                    let vk_name = opt.vk_name;
                    keys_grid = keys_grid.child(
                        chip(
                            format!("key-opt-{id_tag}-{cat_idx}-{k_idx}"),
                            opt.label,
                            is_selected,
                            pal,
                        )
                        .h(px(22.))
                        .px(px(7.))
                        .text_size(px(11.))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_target_key(target, vk_name, window, cx);
                        })),
                    );
                }
                body = body.child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .p(px(8.))
                        .rounded(pal.control_radius)
                        .border_1()
                        .border_color(pal.border)
                        .bg(if matches!(target, BindingTarget::MultiSlot(_, _)) {
                            pal.panel
                        } else {
                            theme::surface_inset()
                        })
                        .child(cat_row)
                        .child(divider(pal))
                        .child(keys_grid),
                );
            }
            Binding::LaunchApp { path, args } => {
                self.set_input_if_changed(
                    &app_path_prefix,
                    path.clone(),
                    "ex. wt.exe ou C:\\...\\app.exe",
                    window,
                    cx,
                );
                self.set_input_if_changed(
                    &app_args_prefix,
                    args.clone(),
                    "arguments facultatifs",
                    window,
                    cx,
                );
                let path_input = self.input(
                    &app_path_prefix,
                    path.clone(),
                    "ex. wt.exe ou C:\\...\\app.exe",
                    window,
                    cx,
                );
                let args_input = self.input(
                    &app_args_prefix,
                    args.clone(),
                    "arguments facultatifs",
                    window,
                    cx,
                );
                let mut quick = h_flex().w_full().flex_wrap().items_center().gap(px(4.));
                for (idx, (label, exe, default_args)) in [
                    ("Terminal", "wt.exe", ""),
                    ("Calculatrice", "calc.exe", ""),
                    ("Explorateur", "explorer.exe", ""),
                    ("Bloc-notes", "notepad.exe", ""),
                ]
                .iter()
                .enumerate()
                {
                    let exe = *exe;
                    let default_args = *default_args;
                    quick = quick.child(
                        chip(
                            format!("app-preset-{id_tag}-{idx}"),
                            *label,
                            path.eq_ignore_ascii_case(exe),
                            pal,
                        )
                        .h(px(22.))
                        .px(px(7.))
                        .text_size(px(11.))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_target_app_preset(target, exe, default_args, window, cx);
                        })),
                    );
                }
                body = body.child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(muted("Exécutable", pal))
                                .child(div().flex_1().min_w(px(100.)).child(control_input(&path_input)))
                                .child(
                                    control_button(format!("binding-browse-{id_tag}"))
                                        .outline()
                                        .label("Parcourir…")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.browse_binding_app(target, cx);
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(muted("Arguments", pal))
                                .child(div().flex_1().min_w(px(120.)).child(control_input(&args_input))),
                        )
                        .child(quick),
                );
            }
            Binding::Macro { macro_id } => {
                let mut row = h_flex().w_full().flex_wrap().items_center().gap_2();
                for (index, (id, name)) in macro_choices.iter().enumerate() {
                    let selected = id == macro_id;
                    let id_owned = id.clone();
                    row = row.child(
                        chip(
                            format!("binding-macro-{id_tag}-{index}"),
                            name.clone(),
                            selected,
                            pal,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_target_macro(target, id_owned.clone(), cx)
                        })),
                    );
                }
                body = body.child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .child(muted("Macro à jouer", pal))
                        .child(row),
                );
                if macro_choices.is_empty() {
                    body = body.child(muted(
                        "Aucune macro définie : créez-en une dans le sous-onglet « Macros ».",
                        pal,
                    ));
                } else if !macro_id.is_empty()
                    && !macro_choices.iter().any(|(id, _)| id == macro_id)
                {
                    body = body.child(muted(
                        format!("Macro introuvable : {macro_id} (choisissez-en une autre)."),
                        pal,
                    ));
                }
            }
            Binding::GShift | Binding::MultiAction { .. } => {}
        }
        body
    }

    /// Sélectionne un contrôle (point chaud, carte d'action ou liste) et
    /// affiche la vue du schéma (dessus ou profil) où il se trouve.
    pub(super) fn select_control(&mut self, cid: u16, cx: &mut Context<Self>) {
        let changed = self.buttons_selected != cid;
        let prev_side = self.buttons_diagram_side;
        self.buttons_selected = cid;
        if changed {
            self.multi_active_slot = 0;
        }
        if let Some(slot) = CONTROL_SLOTS.iter().find(|slot| slot.cid == cid) {
            self.buttons_diagram_side = slot.view == ControlView::Side;
        }
        if changed || prev_side != self.buttons_diagram_side {
            cx.notify();
        }
    }

    /// Sous-onglet « Macros » : liste des macros à gauche, éditeur d'étapes à droite.
    fn buttons_macros_section(
        &mut self,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // ---------- Liste des macros + création ----------
        let mut list_body = v_flex()
            .w_full()
            .gap_2()
            .child(muted(
                "Combinez touches, raccourcis, texte Unicode (AZERTY/accents), pauses, lancement d'apps, URLs, commandes PowerShell, clics et molette.",
                pal,
            ));
        let macro_input = self.input(
            "macro_new",
            self.new_macro_name.clone(),
            "Nom de la macro",
            window,
            cx,
        );
        list_body = list_body.child(
            h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w(px(150.)).child(control_input(&macro_input)))
                .child(
                    control_button("macro-create")
                        .outline()
                        .icon(icon("plus"))
                        .label("Créer")
                        .on_click(cx.listener(|this, _, window, cx| this.create_macro(window, cx))),
                ),
        );

        if !self.config.macros.is_empty() {
            if self.macro_idx >= self.config.macros.len() {
                self.macro_idx = self.config.macros.len() - 1;
            }
            let choices: Vec<(usize, String)> = self
                .config
                .macros
                .iter()
                .enumerate()
                .map(|(index, m)| (index, m.display_name().to_string()))
                .collect();
            let mut chips_row = h_flex().w_full().flex_wrap().items_center().gap_2();
            for (index, name) in choices {
                let selected = index == self.macro_idx;
                chips_row = chips_row.child(
                    chip(("macro-chip", index), name, selected, pal).on_click(
                        cx.listener(move |this, _, _, cx| {
                            if this.macro_idx != index {
                                this.macro_idx = index;
                                this.step_sync_sig.clear();
                            }
                            cx.notify();
                        }),
                    ),
                );
            }
            list_body = list_body.child(chips_row);
        } else {
            list_body = list_body.child(muted("Aucune macro pour le moment.", pal));
        }
        list_body = list_body.child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    control_button("macro-export")
                        .ghost()
                        .icon(icon("download"))
                        .label("Exporter")
                        .on_click(cx.listener(|this, _, _, cx| this.export_bundle_dialog(cx))),
                )
                .child(
                    control_button("macro-import")
                        .ghost()
                        .icon(icon("upload"))
                        .label("Importer")
                        .on_click(cx.listener(|this, _, _, cx| this.import_bundle_dialog(cx))),
                ),
        );
        let list_panel = div()
            .w(px(330.))
            .flex_shrink_0()
            .child(panel(pal, "Macros", "zap", list_body));

        // ---------- Éditeur d'étapes ----------
        let editor_panel: Div = if self.config.macros.is_empty() {
            panel(
                pal,
                "Étapes de la macro",
                "file-text",
                muted(
                    "Créez une macro à gauche pour en éditer les étapes.",
                    pal,
                ),
            )
        } else {
            let macro_def = self.config.macros[self.macro_idx].clone();
            let id = macro_def.id.clone();
            let name_key = format!("macro_name:{id}");
            self.set_input_if_changed(
                &name_key,
                macro_def.name.clone(),
                "nom de la macro",
                window,
                cx,
            );
            let name_input =
                self.input(&name_key, macro_def.name.clone(), "nom de la macro", window, cx);

            let mut editor = v_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .p(px(12.))
                .rounded(pal.control_radius)
                .border_1()
                .border_color(pal.border)
                .bg(pal.page)
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(muted("Macro", pal))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_body()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_primary)
                                .child(id.clone()),
                        )
                        .child(muted("Nom :", pal))
                        .child(div().w(px(200.)).child(control_input(&name_input)))
                        .child(
                            control_button("macro-delete")
                                .danger()
                                .icon(icon("x"))
                                .label("Supprimer la macro")
                                .on_click(cx.listener(|this, _, _, cx| this.delete_macro(cx))),
                        ),
                )
                .child({
                    let recording = self.macro_recorder.is_some();
                    let mut mode_row = h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(muted("Lecture :", pal));
                    for mode in MacroPlayMode::ALL {
                        mode_row = mode_row.child(
                            chip(
                                format!("macro-mode-{id}-{}", mode.label()),
                                mode.label(),
                                macro_def.play_mode == mode,
                                pal,
                            )
                            .h(px(22.))
                            .px(px(8.))
                            .text_size(px(11.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_macro_play_mode(mode, cx);
                            })),
                        );
                    }
                    mode_row
                        .child(div().w(px(1.)).h(px(18.)).bg(pal.border).mx(px(2.)))
                        .child(
                            control_button("macro-record")
                                .outline()
                                .icon(icon(if recording { "square" } else { "circle-dot" }))
                                .label(if recording { "Arrêter" } else { "Enregistrer" })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_macro_record(cx);
                                })),
                        )
                        .child(
                            toggle("macro-rec-delays", self.macro_record_delays)
                                .label("Délais")
                                .disabled(recording)
                                .accessibility_label("Enregistrer les délais entre actions")
                                .on_click(Self::on_switch(cx, |this, val, _, cx| {
                                    this.macro_record_delays = val;
                                    cx.notify();
                                })),
                        )
                })
                .child(
                    div()
                        .text_subheading()
                        .text_color(pal.text_primary)
                        .child("Étapes"),
                );

            if macro_def.steps.is_empty() {
                editor = editor.child(muted(
                    "Aucune étape : ajoutez-en avec les boutons ci-dessous.",
                    pal,
                ));
            }

            // Les saisies des étapes sont resynchronisées quand la structure
            // change (ajout, retrait, conversion, changement de macro).
            let kinds: Vec<usize> = macro_def.steps.iter().map(step_kind).collect();
            let sig = format!("{}:{}:{:?}", id, macro_def.steps.len(), kinds);
            let resync = self.step_sync_sig != sig;
            if resync {
                self.step_sync_sig = sig;
            }

            for (index, step) in macro_def.steps.iter().enumerate() {
                let key_key = format!("step_key:{id}:{index}");
                let text_key = format!("step_text:{id}:{index}");
                let ms_key = format!("step_ms:{id}:{index}");
                let path_key = format!("step_path:{id}:{index}");
                let args_key = format!("step_args:{id}:{index}");
                let url_key = format!("step_url:{id}:{index}");
                let cmd_key = format!("step_cmd:{id}:{index}");
                let delta_key = format!("step_delta:{id}:{index}");
                let (key_val, text_val, ms_val, path_val, args_val, url_val, cmd_val, delta_val) =
                    match step {
                        MacroStep::Tap { key, hold_ms }
                        | MacroStep::Shortcut { key, hold_ms, .. } => (
                            Some(key.clone()),
                            None,
                            Some(hold_ms.to_string()),
                            None,
                            None,
                            None,
                            None,
                            None,
                        ),
                        MacroStep::KeyDown { key } | MacroStep::KeyUp { key } => {
                            (Some(key.clone()), None, None, None, None, None, None, None)
                        }
                        MacroStep::Delay { ms } => {
                            (None, None, Some(ms.to_string()), None, None, None, None, None)
                        }
                        MacroStep::Text { text, hold_ms } => (
                            None,
                            Some(text.clone()),
                            Some(hold_ms.to_string()),
                            None,
                            None,
                            None,
                            None,
                            None,
                        ),
                        MacroStep::LaunchApp { path, args } => (
                            None,
                            None,
                            None,
                            Some(path.clone()),
                            Some(args.clone()),
                            None,
                            None,
                            None,
                        ),
                        MacroStep::OpenUrl { url } => {
                            (None, None, None, None, None, Some(url.clone()), None, None)
                        }
                        MacroStep::RunCommand { command, .. } => (
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            Some(command.clone()),
                            None,
                        ),
                        MacroStep::MouseClick { hold_ms, .. } => (
                            None,
                            None,
                            Some(hold_ms.to_string()),
                            None,
                            None,
                            None,
                            None,
                            None,
                        ),
                        MacroStep::MouseScroll { delta } => (
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            Some(delta.to_string()),
                        ),
                    };
                if resync {
                    if let Some(value) = &key_val {
                        self.set_input_if_changed(
                            &key_key,
                            value.clone(),
                            "ex. F13, A, ESPACE",
                            window,
                            cx,
                        );
                    }
                    if let Some(value) = &text_val {
                        self.set_input_if_changed(
                            &text_key,
                            value.clone(),
                            "texte Unicode (AZERTY & accents)",
                            window,
                            cx,
                        );
                    }
                    if let Some(value) = &ms_val {
                        self.set_input_if_changed(&ms_key, value.clone(), "ms", window, cx);
                    }
                    if let Some(value) = &path_val {
                        self.set_input_if_changed(
                            &path_key,
                            value.clone(),
                            "ex. wt.exe",
                            window,
                            cx,
                        );
                    }
                    if let Some(value) = &args_val {
                        self.set_input_if_changed(
                            &args_key,
                            value.clone(),
                            "arguments",
                            window,
                            cx,
                        );
                    }
                    if let Some(value) = &url_val {
                        self.set_input_if_changed(
                            &url_key,
                            value.clone(),
                            "https://...",
                            window,
                            cx,
                        );
                    }
                    if let Some(value) = &cmd_val {
                        self.set_input_if_changed(
                            &cmd_key,
                            value.clone(),
                            "commande PowerShell",
                            window,
                            cx,
                        );
                    }
                    if let Some(value) = &delta_val {
                        self.set_input_if_changed(
                            &delta_key,
                            value.clone(),
                            "-120",
                            window,
                            cx,
                        );
                    }
                }
                let key_input = key_val.map(|value| {
                    self.input(&key_key, value, "ex. F13, A, ESPACE", window, cx)
                });
                let text_input = text_val.map(|value| {
                    self.input(&text_key, value, "texte Unicode (AZERTY & accents)", window, cx)
                });
                let ms_input = ms_val.map(|value| self.input(&ms_key, value, "ms", window, cx));
                let path_input = path_val.map(|value| {
                    self.input(&path_key, value, "ex. wt.exe", window, cx)
                });
                let args_input = args_val.map(|value| {
                    self.input(&args_key, value, "arguments", window, cx)
                });
                let url_input = url_val.map(|value| {
                    self.input(&url_key, value, "https://...", window, cx)
                });
                let cmd_input = cmd_val.map(|value| {
                    self.input(&cmd_key, value, "commande PowerShell", window, cx)
                });
                let delta_input = delta_val.map(|value| {
                    self.input(&delta_key, value, "-120", window, cx)
                });

                let current_kind = step_kind(step);
                let mut kind_bar = h_flex().flex_1().min_w_0().flex_wrap().items_center().gap(px(3.));
                for (kind, label) in STEP_KINDS.iter().enumerate() {
                    let selected = kind == current_kind;
                    kind_bar = kind_bar.child(
                        chip(
                            format!("step-kind-{id}-{index}-{kind}"),
                            *label,
                            selected,
                            pal,
                        )
                        .h(px(20.))
                        .px(px(6.))
                        .text_size(px(10.5))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.convert_step_kind(index, kind, cx)
                        })),
                    );
                }

                let mut params = h_flex().w_full().flex_wrap().items_center().gap_2();
                match step {
                    MacroStep::Tap { .. } => {
                        if let Some(input) = &key_input {
                            params = params.child(div().w(px(140.)).child(control_input(input)));
                        }
                        params = params.child(muted("pendant", pal));
                        if let Some(input) = &ms_input {
                            params = params
                                .child(div().w(px(64.)).child(control_input(input)))
                                .child(muted("ms", pal));
                        }
                    }
                    MacroStep::KeyDown { .. } | MacroStep::KeyUp { .. } => {
                        if let Some(input) = &key_input {
                            params = params.child(div().w(px(140.)).child(control_input(input)));
                        }
                    }
                    MacroStep::Delay { .. } => {
                        params = params.child(muted("attendre", pal));
                        if let Some(input) = &ms_input {
                            params = params
                                .child(div().w(px(84.)).child(control_input(input)))
                                .child(muted("ms", pal));
                        }
                    }
                    MacroStep::Text { .. } => {
                        if let Some(input) = &text_input {
                            params = params
                                .child(div().flex_1().min_w(px(180.)).child(control_input(input)));
                        }
                        params = params.child(muted("ms/car.", pal));
                        if let Some(input) = &ms_input {
                            params = params.child(div().w(px(58.)).child(control_input(input)));
                        }
                    }
                    MacroStep::Shortcut {
                        ctrl,
                        alt,
                        shift,
                        win,
                        ..
                    } => {
                        for (which, label, checked) in [
                            (0usize, "Ctrl", *ctrl),
                            (1, "Alt", *alt),
                            (2, "Maj", *shift),
                            (3, "Win", *win),
                        ] {
                            params = params.child(
                                chip(
                                    format!("step-mod-{id}-{index}-{which}"),
                                    label,
                                    checked,
                                    pal,
                                )
                                .h(px(22.))
                                .px(px(7.))
                                .text_size(px(11.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_step_modifier(index, which, !checked, cx);
                                })),
                            );
                        }
                        if let Some(input) = &key_input {
                            params = params.child(div().w(px(110.)).child(control_input(input)));
                        }
                        if let Some(input) = &ms_input {
                            params = params
                                .child(div().w(px(56.)).child(control_input(input)))
                                .child(muted("ms", pal));
                        }
                    }
                    MacroStep::LaunchApp { .. } => {
                        params = params.child(muted("App", pal));
                        if let Some(input) = &path_input {
                            params = params
                                .child(div().flex_1().min_w(px(120.)).child(control_input(input)));
                        }
                        if let Some(input) = &args_input {
                            params = params.child(div().w(px(120.)).child(control_input(input)));
                        }
                        params = params.child(
                            control_button(format!("step-browse-{id}-{index}"))
                                .outline()
                                .label("Parcourir…")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.browse_macro_app(index, cx);
                                })),
                        );
                    }
                    MacroStep::OpenUrl { .. } => {
                        params = params.child(muted("URL", pal));
                        if let Some(input) = &url_input {
                            params = params
                                .child(div().flex_1().min_w(px(200.)).child(control_input(input)));
                        }
                    }
                    MacroStep::RunCommand { hidden, .. } => {
                        params = params.child(muted("PS", pal));
                        if let Some(input) = &cmd_input {
                            params = params
                                .child(div().flex_1().min_w(px(180.)).child(control_input(input)));
                        }
                        let hidden_val = *hidden;
                        params = params.child(
                            toggle(format!("step-hidden-{id}-{index}"), hidden_val)
                                .label("Masquée")
                                .accessibility_label("Masquer la console PowerShell")
                                .on_click(Self::on_switch(cx, move |this, val, _, cx| {
                                    this.set_step_hidden(index, val, cx);
                                })),
                        );
                    }
                    MacroStep::MouseClick { button, .. } => {
                        for (b_idx, btn) in MacroMouseButton::ALL.iter().enumerate() {
                            let btn = *btn;
                            params = params.child(
                                chip(
                                    format!("step-btn-{id}-{index}-{b_idx}"),
                                    btn.label(),
                                    *button == btn,
                                    pal,
                                )
                                .h(px(22.))
                                .px(px(7.))
                                .text_size(px(11.))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_step_mouse_button(index, btn, cx);
                                })),
                            );
                        }
                        if let Some(input) = &ms_input {
                            params = params
                                .child(div().w(px(56.)).child(control_input(input)))
                                .child(muted("ms", pal));
                        }
                    }
                    MacroStep::MouseScroll { .. } => {
                        params = params.child(muted("Delta (+haut / −bas)", pal));
                        if let Some(input) = &delta_input {
                            params = params.child(div().w(px(84.)).child(control_input(input)));
                        }
                    }
                }

                let step_card = v_flex()
                    .w_full()
                    .gap(px(6.))
                    .p(px(8.))
                    .rounded(pal.control_radius)
                    .border_1()
                    .border_color(pal.border)
                    .bg(pal.panel)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(22.))
                                    .flex_shrink_0()
                                    .font_family(MONO)
                                    .text_caption()
                                    .text_color(pal.text_muted)
                                    .child(format!("{}.", index + 1)),
                            )
                            .child(kind_bar)
                            .child(
                                control_button(format!("step-remove-{id}-{index}"))
                                    .ghost()
                                    .icon(icon("x"))
                                    .tooltip("Retirer cette étape")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_step(index, cx)
                                    })),
                            ),
                    )
                    .child(params);
                editor = editor.child(step_card);
            }

            let mut add_row = h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(5.))
                .child(muted("Ajouter :", pal));
            for (kind, label) in [
                (0usize, "+ Appui"),
                (5, "+ Raccourci"),
                (4, "+ Texte"),
                (3, "+ Pause"),
                (6, "+ App"),
                (7, "+ URL"),
                (8, "+ Commande"),
                (9, "+ Clic"),
                (10, "+ Molette"),
                (1, "+ Maintenir"),
                (2, "+ Relâcher"),
            ] {
                add_row = add_row.child(
                    control_button(("step-add", kind))
                        .outline()
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.add_step(kind, cx))),
                );
            }
            editor = editor.child(add_row);

            let run_name = macro_def.display_name().to_string();
            let run_steps = macro_def.steps.clone();
            editor = editor.child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        control_button("macro-run")
                            .primary()
                            .icon(icon("play"))
                            .label("Exécuter (départ dans 3 s)")
                            .tooltip("Placez le curseur dans la fenêtre cible : la macro démarre après 3 secondes")
                            .disabled(macro_def.steps.is_empty())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_macro(run_name.clone(), run_steps.clone(), cx)
                            })),
                    )
                    .child(muted(format!("{} étape(s)", macro_def.steps.len()), pal)),
            );

            panel(pal, "Étapes de la macro", "list-restart", editor)
        };

        h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(list_panel)
            .child(div().flex_1().min_w_0().child(editor_panel))
            .into_any_element()
    }
}
