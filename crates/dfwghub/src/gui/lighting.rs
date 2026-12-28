//! Onglet « Éclairage » : couleur de zone via RGB_EFFECTS (0x8071), séquence
//! expérimentale reprise du comportement public de Solaar.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window, div, px, rgb,
};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{h_flex, v_flex};

use super::theme::{self, Typography as _};
use super::widgets::{self, Tone, callout, chip, control_button, control_input, muted, panel};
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

        let mut header = v_flex()
            .flex_shrink_0()
            .w_full()
            .gap_2()
            .child(self.view_title("Éclairage", pal));
        if snap.simulated {
            header = header.child(callout(
                cx,
                Tone::Warning,
                "Mode démo : la commande est envoyée au simulateur interne, aucune LED réelle n'est pilotée.",
            ));
        }

        let mut body = v_flex().w_full().gap_2().child(callout(
            cx,
            Tone::Warning,
            "Séquence d'écriture expérimentale, reprise du comportement public de Solaar (SetSWControl puis effet de zone). Séquence acquittée par la G502 X PLUS réelle (couleur appliquée puis « Rendre la main au firmware » pour revenir à l'éclairage embarqué). Réveillez la souris avant d'appliquer si elle est en veille.",
        ));
        match &snap.rgb {
            None => {
                body = body.child(
                    div()
                        .text_body()
                        .text_color(pal.text_muted)
                        .child("Non pris en charge (RGB_EFFECTS 0x8071 absente de la table de fonctions)."),
                );
            }
            Some(info) => {
                body = body.child(
                    div()
                        .text_body()
                        .text_color(pal.text_primary)
                        .child(format!(
                            "{} zone(s) d'éclairage signalée(s) par le périphérique.",
                            info.zone_count
                        )),
                );
                if info.readable {
                    body = body.child(muted(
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
                    body = body.child(muted(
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
                                    .child("Couleur (hexadécimal) :"),
                            )
                            .child(div().w(px(124.)).child(control_input(&hex_input)))
                            .child(
                                div()
                                    .size(px(26.))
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
                        .gap_2()
                        .child(muted("Préréglages :", pal));
                    for (index, (name, color)) in PRESETS.iter().enumerate() {
                        let color = *color;
                        let selected = setting.color == color;
                        presets = presets.child(
                            chip(("rgb-preset", index), *name, selected, pal).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.set_rgb_preset(color, window, cx)
                                }),
                            ),
                        );
                    }
                    body = body
                        .child(presets)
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

        let content = v_flex().w_full().gap_3().child(panel(
            pal,
            "Couleur de zone — fonction HID++ 0x8071 (expérimental)",
            "palette",
            body,
        ));

        v_flex()
            .size_full()
            .gap_3()
            .child(header)
            .child(Self::scroll_area("scroll-lighting", content))
            .into_any_element()
    }
}
