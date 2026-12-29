//! Onglet « Capteurs & molette » : DPI, paliers de cyclage, taux de rapport et
//! SmartShift / crantage de la molette.

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{h_flex, v_flex};

use super::theme::{self, Typography as _};
use super::widgets::{
    self, Tone, badge, callout, chip, control_button, control_input, icon, muted, panel_header,
    toggle,
};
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
        let dpi_range_badge = snap
            .dpi
            .as_ref()
            .map(|dpi| format!("{}–{} DPI", dpi.min(), dpi.max()));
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
                                .gap(px(5.))
                                .child(
                                    div()
                                        .text_size(px(26.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(pal.text_primary)
                                        .child(dpi.x.to_string()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme::accent())
                                        .child("DPI"),
                                ),
                        )
                        .child(muted(
                            format!(
                                "Défaut {}",
                                dpi.default_x
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| "?".to_string()),
                            ),
                            pal,
                        )),
                );
                if let Some(lod) = dpi.lod {
                    col = col.child(muted(format!("Lift-off distance (LOD) : {lod}"), pal));
                }
                if let Some(entity) = self.dpi_slider.as_ref().map(|slot| slot.entity.clone()) {
                    col = col.child(Slider::new(&entity).horizontal());
                }
                let dpi_input = self.input("dpi", self.dpi_edit.to_string(), "ex. 1600", window, cx);
                let mut row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(muted("Valeur exacte :", pal))
                    .child(div().w(px(108.)).child(control_input(&dpi_input)))
                    .child(
                        control_button("dpi-apply")
                            .primary()
                            .label("Appliquer")
                            .on_click(cx.listener(|this, _, window, cx| this.apply_dpi_edit(window, cx))),
                    );
                if self.dpi_edit != dpi.x {
                    row = row.child(muted(format!("(actif : {} DPI)", dpi.x), pal));
                }
                col = col.child(row);
                let mut presets_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.));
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
                        format!("{} pas matériels pris en charge par le capteur.", dpi.supported.len()),
                        pal,
                    ));
                col.into_any_element()
            }
        };

        // ---------- Paliers DPI (G8 / G7) ----------
        let (stages, dpi_cycle, dpi_flash, stage_colors) = self
            .config
            .devices
            .get(&snap.key)
            .map(|settings| {
                let colors: Vec<[u8; 3]> = (0..settings.dpi_stages.len())
                    .map(|i| settings.stage_color(i))
                    .collect();
                (
                    settings.dpi_stages.clone(),
                    settings.dpi_cycle,
                    settings.dpi_flash_enabled,
                    colors,
                )
            })
            .unwrap_or_else(|| (Vec::new(), true, false, Vec::new()));
        let current_dpi = snap.dpi.as_ref().map(|d| d.x);
        let stages_content: AnyElement = if stages.is_empty() {
            muted(
                "Aucun palier défini. Ajoutez par exemple 800, 1600 et 3200 DPI pour G8 / G7.",
                pal,
            )
            .into_any_element()
        } else {
            let mut row = h_flex().w_full().flex_wrap().items_center().gap(px(6.));
            for (index, stage) in stages.iter().enumerate() {
                let stage_val = *stage;
                let active = current_dpi == Some(stage_val);
                let dot = stage_colors
                    .get(index)
                    .copied()
                    .unwrap_or(crate::model::DEFAULT_DPI_STAGE_COLORS[index % 6]);
                let dot_u32 = ((dot[0] as u32) << 16) | ((dot[1] as u32) << 8) | dot[2] as u32;
                let hover_bg = if active {
                    theme::accent_tint_hover()
                } else {
                    pal.control_hover
                };
                row = row.child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .h(px(26.))
                        .rounded(pal.control_radius)
                        .border_1()
                        .border_color(if active {
                            theme::accent().opacity(0.75)
                        } else {
                            pal.border
                        })
                        .bg(if active {
                            theme::accent_tint()
                        } else {
                            pal.control
                        })
                        .overflow_hidden()
                        .child(
                            div()
                                .id(("dpi-stage-color", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(22.))
                                .h_full()
                                .cursor_pointer()
                                .hover(move |s| s.bg(pal.control_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.cycle_stage_color(index, cx)
                                }))
                                .child(
                                    div()
                                        .size(px(10.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(gpui::Hsla::white().opacity(0.45))
                                        .bg(rgb(dot_u32)),
                                ),
                        )
                        .child(
                            div()
                                .id(("dpi-stage-apply", index))
                                .flex()
                                .items_center()
                                .h_full()
                                .px(px(7.))
                                .text_size(px(12.5))
                                .font_weight(if active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    theme::accent()
                                } else {
                                    pal.text_primary
                                })
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_dpi_preset(stage_val, window, cx)
                                }))
                                .child(format!("{stage_val} DPI")),
                        )
                        .child(div().w(px(1.)).h(px(14.)).bg(pal.border))
                        .child(
                            div()
                                .id(("dpi-stage-rm", index))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(22.))
                                .h_full()
                                .cursor_pointer()
                                .hover(move |s| s.bg(pal.control_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_stage(index, cx)
                                }))
                                .child(icon("x").size(px(11.)).text_color(pal.text_muted)),
                        ),
                );
            }
            row.into_any_element()
        };
        let stage_input = self.input("new_stage", self.new_stage.clone(), "ex. 1600", window, cx);
        let cycle_row = h_flex()
            .w_full()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(if dpi_cycle {
                pal.border
            } else {
                theme::accent().opacity(0.35)
            })
            .bg(theme::surface_inset())
            .child(
                toggle("dpi-cycle-toggle", dpi_cycle)
                    .accessibility_label("Cyclage en boucle des paliers DPI")
                    .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                        this.set_dpi_cycle(checked, cx)
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_body()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_primary)
                            .child("Cyclage en boucle"),
                    )
                    .child(muted(
                        if dpi_cycle {
                            "G8 et G7 bouclent entre le max et le min"
                        } else {
                            "G8 s'arrête au palier max, G7 au palier min"
                        },
                        pal,
                    )),
            )
            .child(div().w(px(1.)).h(px(22.)).bg(pal.border))
            .child(
                toggle("dpi-flash-toggle", dpi_flash)
                    .label("Flash LED")
                    .accessibility_label("Flasher la couleur du palier DPI sur les LEDs")
                    .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                        this.set_dpi_flash_enabled(checked, cx)
                    })),
            );
        let stages_panel_content = v_flex()
            .w_full()
            .gap_2()
            .child(cycle_row)
            .child(stages_content)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(muted("Ajouter :", pal))
                    .child(div().w(px(96.)).child(control_input(&stage_input)))
                    .child(
                        control_button("stage-add")
                            .outline()
                            .label("Ajouter")
                            .on_click(cx.listener(|this, _, window, cx| this.add_stage(window, cx))),
                    ),
            );
        let stages_badge = if dpi_cycle {
            badge(cx, "En boucle", Tone::Info)
        } else {
            badge(cx, "Butée min/max", Tone::Accent)
        };

        // ---------- Taux de rapport ----------
        let rate_badge = snap
            .report_rate
            .as_ref()
            .map(|r| format!("{} Hz", r.current_hz));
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
                            cx.listener(move |this, _, _, cx| this.set_report_rate(hz, cx)),
                        ),
                    );
                }
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_baseline()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_baseline()
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .text_size(px(26.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(pal.text_primary)
                                            .child(rate.current_hz.to_string()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme::accent())
                                            .child("Hz"),
                                    ),
                            )
                            .child(muted("Appliqué en direct", pal)),
                    )
                    .child(row)
                    .child(muted(
                        "Fréquence d'envoi USB / LIGHTSPEED (plus élevée = latence moindre).",
                        pal,
                    ))
                    .into_any_element()
            }
        };

        // ---------- SmartShift / crantage ----------
        let ss_badge = snap.smart_shift.as_ref().map(|s| s.mode_label());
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
                            .child(muted(format!("Seuil : {} %", shift.threshold), pal)),
                    );
                if let Some(torque) = shift.torque {
                    col = col.child(muted(format!("Couple (lecture seule) : {torque}"), pal));
                }
                if read_only {
                    col = col.child(callout(
                        cx,
                        Tone::Info,
                        "Crantage piloté par le commutateur physique de la souris (lecture seule sur ce modèle).",
                    ));
                } else {
                    let mut modes = h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(muted("Mode :", pal));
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
                                    let device = this.device_idx;
                                    let threshold = this.ss_threshold;
                                    this.engine.send(Command::SetSmartShift {
                                        device,
                                        mode,
                                        threshold,
                                    });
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
                                        .font_family(widgets::MONO)
                                        .text_caption()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.text_primary)
                                        .child(format!("{} %", self.ss_threshold)),
                                ),
                        );
                    }
                    col = col.child(muted(
                        "Les modes et le seuil de déclenchement s'appliquent immédiatement.",
                        pal,
                    ));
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
                    .child(panel_header(
                        pal,
                        "Sensibilité DPI",
                        "gauge",
                        dpi_range_badge.map(|lbl| badge(cx, lbl, Tone::Info).into_any_element()),
                        dpi_content,
                    ))
                    .child(panel_header(
                        pal,
                        "Paliers DPI (G8 / G7)",
                        "list-restart",
                        Some(stages_badge.into_any_element()),
                        stages_panel_content,
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(panel_header(
                        pal,
                        "Taux de rapport",
                        "timer",
                        rate_badge.map(|lbl| badge(cx, lbl, Tone::Accent).into_any_element()),
                        rate_content,
                    ))
                    .child(panel_header(
                        pal,
                        "SmartShift (molette)",
                        "settings-2",
                        ss_badge.map(|lbl| badge(cx, lbl, Tone::Info).into_any_element()),
                        ss_content,
                    )),
            );

        let tester_panel = self.sensors_tester_panel(pal, cx);

        v_flex()
            .size_full()
            .gap_3()
            .child(
                v_flex()
                    .flex_shrink_0()
                    .w_full()
                    .child(self.view_title("Capteurs & molette", pal)),
            )
            .child(Self::scroll_area(
                "scroll-sensors",
                v_flex().w_full().gap_3().child(content).child(tester_panel),
            ))
            .into_any_element()
    }

    #[inline(never)]
    fn sensors_tester_panel(&self, pal: super::theme::Palette, cx: &mut Context<Self>) -> Div {
        let active = self.tester_active;
        let min_click = self
            .tester_min_click_ms
            .map(|ms| format!("{ms} ms"))
            .unwrap_or_else(|| "—".to_string());
        let pad = div()
            .id("hz-tester-pad")
            .flex()
            .flex_1()
            .min_w(px(220.))
            .h(px(62.))
            .items_center()
            .justify_center()
            .rounded(pal.control_radius)
            .border_1()
            .border_color(if active {
                theme::accent().opacity(0.75)
            } else {
                pal.border
            })
            .bg(if active {
                theme::accent_tint()
            } else {
                theme::surface_inset()
            })
            .when(active, |this| {
                this.cursor_crosshair()
                    .on_mouse_move(cx.listener(|this, _, _, cx| this.tester_record_move(cx)))
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.tester_record_click(cx)
                    }))
            })
            .child(muted(
                if active {
                    "Bougez la souris et cliquez ici pour mesurer…"
                } else {
                    "Inactif (0 % CPU) — cliquez Démarrer pour mesurer Hz et clics"
                },
                pal,
            ));

        let body = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                control_button("hz-tester-toggle")
                    .outline()
                    .label(if active { "Arrêter" } else { "Démarrer" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tester_active = !this.tester_active;
                        cx.notify();
                    })),
            )
            .child(
                control_button("hz-tester-reset")
                    .ghost()
                    .label("RAZ")
                    .on_click(cx.listener(|this, _, _, cx| this.tester_reset(cx))),
            )
            .child(pad)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_3()
                    .child(
                        v_flex().items_center().child(muted("Actuel", pal)).child(
                            div()
                                .font_family(widgets::MONO)
                                .text_body()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::accent())
                                .child(format!("{} Hz", self.tester_last_hz)),
                        ),
                    )
                    .child(
                        v_flex().items_center().child(muted("Pic", pal)).child(
                            div()
                                .font_family(widgets::MONO)
                                .text_body()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_primary)
                                .child(format!("{} Hz", self.tester_peak_hz)),
                        ),
                    )
                    .child(
                        v_flex().items_center().child(muted("Clics", pal)).child(
                            div()
                                .font_family(widgets::MONO)
                                .text_body()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_primary)
                                .child(self.tester_clicks.to_string()),
                        ),
                    )
                    .child(
                        v_flex().items_center().child(muted("Écart min", pal)).child(
                            div()
                                .font_family(widgets::MONO)
                                .text_body()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_primary)
                                .child(min_click),
                        ),
                    ),
            );

        panel_header(
            pal,
            "Testeur Hz & clics en direct",
            "activity",
            Some(
                badge(
                    cx,
                    if active { "Mesure active" } else { "En veille" },
                    if active { Tone::Accent } else { Tone::Info },
                )
                .into_any_element(),
            ),
            body,
        )
    }
}
