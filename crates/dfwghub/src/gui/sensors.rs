//! Onglet « Capteurs & molette » : DPI, paliers de cyclage, taux de rapport et
//! SmartShift / crantage de la molette.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{h_flex, v_flex};

use super::theme::{self, Typography as _};
use super::widgets::{Tone, callout, chip, control_button, control_input, muted, panel};
use super::{GHubApp, SliderKind};
use crate::engine::{Command, SharedState};

impl GHubApp {
    pub(super) fn sensors_view(
        &mut self,
        shared: &SharedState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(snap) = self.current_snapshot(shared) else {
            return self.no_device_view(shared, cx).into_any_element();
        };
        let pal = theme::palette(cx);

        // ---------- Sensibilité DPI ----------
        let dpi_content: AnyElement = match &snap.dpi {
            None => div()
                .text_body()
                .text_color(pal.text_muted)
                .child("Non pris en charge (ADJUSTABLE_DPI et EXTENDED_ADJUSTABLE_DPI absentes).")
                .into_any_element(),
            Some(dpi) => {
                let sync_key = format!("{}:{}", snap.key, dpi.x);
                let slider_key = format!("dpi:{}:{}:{}", snap.key, dpi.min(), dpi.max());
                if self.dpi_edit_key != sync_key {
                    self.dpi_edit_key = sync_key;
                    self.dpi_edit = dpi.x;
                    self.set_input_if_changed("dpi", dpi.x.to_string(), "ex. 1600", window, cx);
                    let entity = self.slider_entity(
                        SliderKind::Dpi,
                        slider_key,
                        dpi.min() as f32,
                        dpi.max() as f32,
                        1.0,
                        true,
                        dpi.x as f32,
                        window,
                        cx,
                    );
                    entity.update(cx, |state, cx| state.set_value(dpi.x as f32, window, cx));
                }
                let mut col = v_flex().w_full().gap_2().child(
                    h_flex()
                        .w_full()
                        .items_baseline()
                        .justify_between()
                        .gap_2()
                        .child(
                            h_flex()
                                .items_baseline()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(pal.text_primary)
                                        .child(dpi.x.to_string()),
                                )
                                .child(muted("DPI", pal)),
                        )
                        .child(muted(
                            format!(
                                "Défaut {} · {}–{} DPI",
                                dpi.default_x
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| "?".to_string()),
                                dpi.min(),
                                dpi.max()
                            ),
                            pal,
                        )),
                );
                if let Some(lod) = dpi.lod {
                    col = col.child(muted(format!("Lift-off distance (LOD) : {lod}"), pal));
                }
                let dpi_input = self.input("dpi", self.dpi_edit.to_string(), "ex. 1600", window, cx);
                let mut row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_body()
                            .text_color(pal.text_muted)
                            .child("Nouvelle valeur :"),
                    )
                    .child(div().w(px(120.)).child(control_input(&dpi_input)))
                    .child(
                        control_button("dpi-apply")
                            .primary()
                            .label("Appliquer")
                            .on_click(cx.listener(|this, _, window, cx| this.apply_dpi_edit(window, cx))),
                    );
                if self.dpi_edit != dpi.x {
                    row = row.child(muted(format!("(appliqué : {} DPI)", dpi.x), pal));
                }
                col = col.child(row);
                if let Some(entity) = self.dpi_slider.as_ref().map(|slot| slot.entity.clone()) {
                    col = col.child(Slider::new(&entity).horizontal());
                }
                let mut presets_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.));
                for preset in [400u16, 800, 1600, 3200, 6400, 12800, 25600] {
                    if (dpi.min()..=dpi.max()).contains(&preset) {
                        presets_row = presets_row.child(
                            chip(
                                ("dpi-preset", preset as usize),
                                preset.to_string(),
                                preset == dpi.x,
                                pal,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_dpi_preset(preset, window, cx)
                            })),
                        );
                    }
                }
                col = col
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1()
                            .child(muted("Raccourcis", pal))
                            .child(presets_row),
                    )
                    .child(muted(
                        format!(
                            "{} valeurs prises en charge entre {} et {} DPI. La valeur est envoyée telle quelle : utilisez un pas accepté par le capteur.",
                            dpi.supported.len(),
                            dpi.min(),
                            dpi.max()
                        ),
                        pal,
                    ));
                col.into_any_element()
            }
        };

        // ---------- Paliers de cyclage ----------
        let stages = self
            .config
            .devices
            .get(&snap.key)
            .map(|settings| settings.dpi_stages.clone())
            .unwrap_or_default();
        let stages_content: AnyElement = if stages.is_empty() {
            div()
                .text_body()
                .text_color(pal.text_muted)
                .child("Aucun palier défini. Ajoutez par exemple 800, 1600 et 3200 DPI, puis affectez l'action « Palier DPI suivant » à un bouton dans l'onglet Boutons & macros.")
                .into_any_element()
        } else {
            let mut row = h_flex().w_full().flex_wrap().items_center().gap_2();
            for (index, stage) in stages.iter().enumerate() {
                row = row.child(
                    chip(("dpi-stage", index), format!("{stage} DPI  ✕"), false, pal).on_click(
                        cx.listener(move |this, _, _, cx| this.remove_stage(index, cx)),
                    ),
                );
            }
            row.into_any_element()
        };
        let stage_input = self.input("new_stage", self.new_stage.clone(), "ex. 1600", window, cx);
        let stages_panel_content = v_flex()
            .w_full()
            .gap_2()
            .child(muted(
                "Paliers parcourus par l'action « Palier DPI suivant ».",
                pal,
            ))
            .child(stages_content)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_body()
                            .text_color(pal.text_muted)
                            .child("Ajouter :"),
                    )
                    .child(div().w(px(96.)).child(control_input(&stage_input)))
                    .child(
                        control_button("stage-add")
                            .outline()
                            .label("Ajouter le palier")
                            .on_click(cx.listener(|this, _, window, cx| this.add_stage(window, cx))),
                    ),
            );

        // ---------- Taux de rapport ----------
        let rate_content: AnyElement = match &snap.report_rate {
            None => div()
                .text_body()
                .text_color(pal.text_muted)
                .child("Non pris en charge (REPORT_RATE et EXTENDED_REPORT_RATE absentes).")
                .into_any_element(),
            Some(rate) => {
                let mut row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.));
                for (index, hz) in rate.supported_hz.iter().enumerate() {
                    let hz = *hz;
                    let selected = hz == rate.current_hz;
                    row = row.child(
                        chip(("rate-chip", index), format!("{hz} Hz"), selected, pal).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let device = this.device_idx;
                                this.engine.send(Command::SetReportRate { device, hz });
                                cx.notify();
                            }),
                        ),
                    );
                }
                let supported: Vec<String> =
                    rate.supported_hz.iter().map(|hz| hz.to_string()).collect();
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_baseline()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.text_primary)
                                    .child(format!("{} Hz", rate.current_hz)),
                            )
                            .child(muted("Actuel", pal)),
                    )
                    .child(row)
                    .child(muted(
                        format!(
                            "Pris en charge : {} Hz. Appliqué immédiatement (la souris repasse en mode logiciel si un profil embarqué était actif).",
                            supported.join(", ")
                        ),
                        pal,
                    ))
                    .into_any_element()
            }
        };

        // ---------- SmartShift / crantage ----------
        let ss_content: AnyElement = match &snap.smart_shift {
            None => div()
                .text_body()
                .text_color(pal.text_muted)
                .child("Non pris en charge (SMART_SHIFT, SMART_SHIFT_ENHANCED et crantage HIRES_WHEEL absents).")
                .into_any_element(),
            Some(shift) => {
                let sync_key = format!("{}:{}:{}", snap.key, shift.mode, shift.threshold);
                let read_only =
                    shift.feature == logi_hid::protocol::feature_id::HIRES_WHEEL;
                if self.ss_edit_key != sync_key {
                    self.ss_edit_key = sync_key;
                    self.ss_mode = shift.mode;
                    self.ss_threshold = shift.threshold;
                }
                if !read_only {
                    // La clé ne dépend que des valeurs confirmées par la souris :
                    // le curseur n'est pas recréé pendant qu'on le fait glisser.
                    self.slider_entity(
                        SliderKind::SmartShift,
                        format!("ss:{}:{}:{}", snap.key, shift.mode, shift.threshold),
                        1.0,
                        100.0,
                        1.0,
                        false,
                        shift.threshold.clamp(1, 100) as f32,
                        window,
                        cx,
                    );
                }
                let mut col = v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_baseline()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_subheading()
                                    .text_color(pal.text_primary)
                                    .child(shift.mode_label()),
                            )
                            .child(muted(format!("Seuil : {}", shift.threshold), pal)),
                    );
                if let Some(torque) = shift.torque {
                    col = col.child(muted(format!("Couple (lecture seule) : {torque}"), pal));
                }
                if read_only {
                    col = col.child(callout(
                        cx,
                        Tone::Info,
                        "Crantage piloté par le commutateur physique de la souris : état en lecture seule sur ce modèle (aucun réglage logiciel).",
                    ));
                } else {
                    let mut modes = h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_body()
                                .text_color(pal.text_muted)
                                .child("Mode :"),
                        );
                    for (mode, label) in [
                        (0u8, "SmartShift (auto)"),
                        (1, "Roue libre"),
                        (2, "Roue crantée"),
                    ] {
                        let selected = self.ss_mode == mode;
                        modes = modes.child(
                            chip(("ss-mode", mode as usize), label, selected, pal).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.ss_mode = mode;
                                    cx.notify();
                                }),
                            ),
                        );
                    }
                    col = col.child(modes);
                    if let Some(entity) = self.ss_slider.as_ref().map(|slot| slot.entity.clone()) {
                        col = col.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Slider::new(&entity).horizontal()),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_body()
                                        .text_color(pal.text_primary)
                                        .child(format!("Seuil : {} %", self.ss_threshold)),
                                ),
                        );
                    }
                    let mut apply_row = h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            control_button("ss-apply")
                                .primary()
                                .label("Appliquer")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let device = this.device_idx;
                                    let mode = this.ss_mode;
                                    let threshold = this.ss_threshold;
                                    this.engine.send(Command::SetSmartShift {
                                        device,
                                        mode,
                                        threshold,
                                    });
                                    cx.notify();
                                })),
                        );
                    if self.ss_mode != shift.mode || self.ss_threshold != shift.threshold {
                        apply_row = apply_row.child(muted("Modifications non appliquées", pal));
                    }
                    col = col.child(apply_row);
                }
                col.into_any_element()
            }
        };

        // Deux colonnes : DPI + paliers à gauche, taux + SmartShift à droite.
        let content = h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(panel(pal, "Sensibilité DPI", "gauge", dpi_content))
                    .child(panel(
                        pal,
                        "Paliers de cyclage",
                        "list-restart",
                        stages_panel_content,
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(panel(
                        pal,
                        "Taux de rapport",
                        "timer",
                        rate_content,
                    ))
                    .child(panel(
                        pal,
                        "SmartShift (molette)",
                        "settings-2",
                        ss_content,
                    )),
            );

        v_flex()
            .size_full()
            .gap_3()
            .child(
                v_flex()
                    .flex_shrink_0()
                    .w_full()
                    .child(self.view_title("Capteurs & molette", pal)),
            )
            .child(Self::scroll_area("scroll-sensors", content))
            .into_any_element()
    }
}
