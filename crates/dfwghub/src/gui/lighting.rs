//! Onglet « Éclairage » : couleur de zone via RGB_EFFECTS (0x8071), séquence
//! expérimentale reprise du comportement public de Solaar.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Window, div, px, relative, rgb,
};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{h_flex, v_flex};

use super::theme::{self, Palette, Typography as _};
use super::widgets::{self, Tone, callout, control_button, control_input, muted, panel};
use super::GHubApp;
use crate::engine::SharedState;
use crate::model::{self, RgbSetting};

const PRESETS: [(&str, [u8; 3]); 7] = [
    ("Bleu Logitech", [0, 102, 255]),
    ("Cyan", [0, 229, 255]),
    ("Vert", [0, 255, 70]),
    ("Violet", [160, 60, 255]),
    ("Rouge", [255, 40, 40]),
    ("Blanc", [255, 255, 255]),
    ("Éteint", [0, 0, 0]),
];

fn color_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    color: [u8; 3],
    selected: bool,
    pal: Palette,
) -> Stateful<Div> {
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
    let swatch = rgb(((color[0] as u32) << 16) | ((color[1] as u32) << 8) | color[2] as u32);
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .h(px(26.))
        .px(px(6.))
        .rounded(pal.control_radius)
        .border_1()
        .border_color(if selected {
            theme::accent().opacity(0.65)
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
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(pal.text_primary)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(active))
        .child(
            div()
                .size(px(8.))
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(pal.text_muted.opacity(0.45))
                .bg(swatch),
        )
        .child(label.into())
}

impl GHubApp {
    pub(super) fn lighting_view(
        &mut self,
        shared: &SharedState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(snap) = self.current_snapshot(shared) else {
            return self.no_device_view(shared, cx).into_any_element();
        };
        let pal = theme::palette(cx);

        // Synchronise la couleur éditée avec la configuration enregistrée pour
        // ce périphérique (au changement de périphérique ou après application).
        let snap_key = snap.key.clone();
        let sync_key = format!("{snap_key}:{}", self.device_idx);
        if self.rgb_setting.as_ref().map(|(key, _)| key.as_str()) != Some(sync_key.as_str()) {
            let stored = self.config.devices.get(&snap_key).and_then(|d| d.rgb);
            let setting = stored.unwrap_or(RgbSetting {
                color: [0, 102, 255],
                zone: 0,
            });
            self.rgb_hex_edit = model::format_rgb(setting.color);
            self.set_input_if_changed("rgb_zone", setting.zone.to_string(), "0", window, cx);
            self.set_input_if_changed("rgb_hex", self.rgb_hex_edit.clone(), "#0066FF", window, cx);
            self.rgb_setting = Some((sync_key, setting));
        }
        let max_zone = snap
            .rgb
            .as_ref()
            .map(|info| info.zone_count.saturating_sub(1))
            .unwrap_or(0);
        if let Some((_, setting)) = self.rgb_setting.as_mut() {
            setting.zone = setting.zone.min(max_zone);
        }

        let header = v_flex()
            .flex_shrink_0()
            .w_full()
            .child(self.view_title("Éclairage", pal));

        // ---------- Colonne droite : état de l'éclairage ----------
        let mut info_col = v_flex().w_full().gap_2();
        let mut body = v_flex().w_full().gap_3();
        match &snap.rgb {
            None => {
                info_col = info_col.child(muted(
                    "Non pris en charge (RGB_EFFECTS 0x8071 absente de la table de fonctions).",
                    pal,
                ));
                body = body.child(muted(
                    "Le pilotage de la couleur est indisponible tant que le périphérique n'expose pas RGB_EFFECTS.",
                    pal,
                ));
            }
            Some(info) => {
                info_col = info_col.child(
                    div()
                        .text_body()
                        .text_color(pal.text_primary)
                        .child(format!(
                            "{} zone(s) d'éclairage signalée(s) par le périphérique.",
                            info.zone_count
                        )),
                );
                if info.readable {
                    info_col = info_col.child(muted(
                        format!(
                            "Mode courant : {} · dernière couleur connue : {}",
                            info.mode,
                            info.last_color
                                .map(model::format_rgb)
                                .unwrap_or_else(|| "—".to_string())
                        ),
                        pal,
                    ));
                } else {
                    info_col = info_col.child(muted(
                        "Lecture de l'état RGB indisponible : seules les écritures sont tentées.",
                        pal,
                    ));
                }
                if let Some((_, setting)) = self.rgb_setting.clone() {
                    let zone_input = self.input("rgb_zone", setting.zone.to_string(), "0", window, cx);
                    let hex_input =
                        self.input("rgb_hex", self.rgb_hex_edit.clone(), "#0066FF", window, cx);
                    let swatch = rgb(
                        ((setting.color[0] as u32) << 16)
                            | ((setting.color[1] as u32) << 8)
                            | setting.color[2] as u32,
                    );
                    body = body.child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_body()
                                    .text_color(pal.text_muted)
                                    .child("Zone :"),
                            )
                            .child(div().w(px(64.)).child(control_input(&zone_input)))
                            .child(
                                div()
                                    .text_body()
                                    .text_color(pal.text_muted)
                                    .child("Couleur :"),
                            )
                            .child(div().w(px(124.)).child(control_input(&hex_input)))
                            .child(
                                div()
                                    .size(px(theme::CONTROL_H))
                                    .flex_shrink_0()
                                    .rounded(pal.control_radius)
                                    .border_1()
                                    .border_color(pal.border)
                                    .bg(swatch),
                            )
                            .child(
                                div()
                                    .font_family(widgets::MONO)
                                    .text_body()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_primary)
                                    .child(model::format_rgb(setting.color)),
                            ),
                    );
                    let mut presets = h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap(px(5.));
                    for (index, (name, color)) in PRESETS.iter().enumerate() {
                        let color = *color;
                        let selected = setting.color == color;
                        presets = presets.child(
                            color_chip(("rgb-preset", index), *name, color, selected, pal)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_rgb_preset(color, window, cx)
                                })),
                        );
                    }
                    body = body
                        .child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(muted("Préréglages", pal))
                                .child(presets),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    control_button("rgb-apply")
                                        .primary()
                                        .label("Appliquer la couleur")
                                        .tooltip("Envoie la couleur à la zone choisie via HID++ 2.0")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.apply_rgb(window, cx)
                                        })),
                                )
                                .child(
                                    control_button("rgb-release")
                                        .outline()
                                        .label("Rendre la main au firmware")
                                        .tooltip("Relâche le contrôle logiciel de l'éclairage (SetSWControl 0) : la souris reprend ses effets internes")
                                        .on_click(cx.listener(|this, _, _, cx| this.release_rgb(cx))),
                                ),
                        )
                        .child(muted(
                            "Le résultat de l'application s'affiche dans le journal (onglet Journal ou barre d'état).",
                            pal,
                        ));
                }
            }
        }

        info_col = info_col.child(callout(
            cx,
            Tone::Warning,
            "Séquence d'écriture expérimentale, reprise du comportement public de Solaar (SetSWControl puis effet de zone). Séquence acquittée par la G502 X PLUS réelle (couleur appliquée puis « Rendre la main au firmware » pour revenir à l'éclairage embarqué). Réveillez la souris avant d'appliquer si elle est en veille.",
        ));
        if snap.simulated {
            info_col = info_col.child(callout(
                cx,
                Tone::Warning,
                "Mode démo : la commande est envoyée au simulateur interne, aucune LED réelle n'est pilotée.",
            ));
        }

        let content = h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(panel(pal, "Couleur de zone", "palette", body)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(panel(pal, "État de l'éclairage", "lightbulb", info_col)),
            );

        v_flex()
            .size_full()
            .gap_3()
            .child(header)
            .child(Self::scroll_area("scroll-lighting", content))
            .into_any_element()
    }
}
