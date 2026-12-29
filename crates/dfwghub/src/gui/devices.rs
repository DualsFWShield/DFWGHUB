//! Onglet « Périphériques » : identité, fonctions HID++ 2.0, batterie et
//! profils embarqués.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use super::theme::{self, Typography as _};
use super::widgets::{
    self, Tone, badge, callout, chip, kv_row, muted, panel, panel_header, progress_bar, stat_tile,
};
use super::{GHubApp, device_title};
use crate::engine::{Command, SharedState};

impl GHubApp {
    pub(super) fn devices_view(
        &mut self,
        shared: &SharedState,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(snap) = self.current_snapshot(shared) else {
            return self.no_device_view(shared, cx).into_any_element();
        };
        let pal = theme::palette(cx);
        let (success_color, warning_color, danger_color) = {
            let t = cx.theme();
            (t.success, t.warning, t.danger)
        };

        // ---------- Bandeau de télémétrie héro ----------
        let battery_tile = match &snap.battery {
            Some(battery) => {
                if let Some(percent) = battery.percentage {
                    let bar_color = if percent <= 15 {
                        danger_color
                    } else if percent <= 35 {
                        warning_color
                    } else {
                        success_color
                    };
                    let sub = if battery.charging {
                        "En charge".to_string()
                    } else if let Some(hours) = shared.battery_estimate_hours {
                        format!("~{hours:.1} h rest.")
                    } else {
                        battery.status_label.clone()
                    };
                    stat_tile(
                        pal,
                        "BATTERIE",
                        format!("{percent} %"),
                        Some(SharedString::from(sub)),
                        false,
                    )
                    .child(progress_bar(pal, percent as f32 / 100.0, bar_color))
                } else {
                    stat_tile(
                        pal,
                        "BATTERIE",
                        battery.level_label.clone(),
                        Some(SharedString::from(battery.status_label.clone())),
                        false,
                    )
                }
            }
            None => stat_tile(pal, "ALIMENTATION", "Filaire", None, false),
        };
        let dpi_tile = stat_tile(
            pal,
            "SENSIBILITÉ",
            snap.dpi
                .as_ref()
                .map(|d| format!("{} DPI", d.x))
                .unwrap_or_else(|| "—".to_string()),
            snap.dpi
                .as_ref()
                .and_then(|d| d.default_x)
                .map(|def| SharedString::from(format!("Déf. {def}"))),
            true,
        );
        let rate_tile = stat_tile(
            pal,
            "TAUX DE RAPPORT",
            snap.report_rate
                .as_ref()
                .map(|r| format!("{} Hz", r.current_hz))
                .unwrap_or_else(|| "—".to_string()),
            None,
            false,
        );
        let mode_tile = stat_tile(
            pal,
            "MODE MÉMOIRE",
            match &snap.onboard {
                Some(o) if o.onboard_mode => "Embarqué".to_string(),
                Some(_) => "Hôte".to_string(),
                None => "—".to_string(),
            },
            snap.onboard.as_ref().and_then(|o| {
                if o.onboard_mode {
                    o.active_profile.map(|p| SharedString::from(format!("Profil {p}")))
                } else {
                    Some(SharedString::from("Logiciel"))
                }
            }),
            false,
        );
        let telemetry_strip = h_flex()
            .flex_shrink_0()
            .w_full()
            .gap(px(10.))
            .child(battery_tile)
            .child(dpi_tile)
            .child(rate_tile)
            .child(mode_tile);

        // ---------- Colonne gauche : identité, firmware & alimentation ----------
        let hid_name = if snap.name.trim().is_empty() {
            "—".to_string()
        } else {
            snap.name.clone()
        };
        let mut identity = v_flex()
            .w_full()
            .gap_1()
            .child(kv_row(
                pal,
                "Nom HID++",
                div().font_weight(FontWeight::SEMIBOLD).child(hid_name),
            ))
            .child(kv_row(pal, "Produit", SharedString::from(snap.product_name.clone())))
            .child(kv_row(pal, "Liaison", SharedString::from(snap.connection.clone())))
            .child(kv_row(
                pal,
                "Clé",
                div()
                    .font_family(widgets::MONO)
                    .text_caption()
                    .child(snap.key.clone()),
            ))
            .child(kv_row(
                pal,
                "PID / slot",
                SharedString::from(format!(
                    "{:04X} / {}",
                    snap.product_id,
                    if snap.device_index == 0xFF {
                        "direct".to_string()
                    } else {
                        snap.device_index.to_string()
                    }
                )),
            ))
            .child(kv_row(
                pal,
                "Origine",
                SharedString::from(if snap.simulated {
                    "Simulateur (démo)"
                } else {
                    "HID++ 2.0 sur HID"
                }),
            ));
        if let Some(battery) = &snap.battery {
            identity = identity.child(widgets::divider(pal)).child(
                div()
                    .text_subheading()
                    .text_color(pal.text_primary)
                    .child("Alimentation"),
            );
            if battery.charging {
                identity = identity.child(h_flex().child(badge(cx, "Branché / en charge", Tone::Success)));
            }
            if let Some(mv) = battery.voltage_mv {
                identity = identity.child(kv_row(pal, "Tension", SharedString::from(format!("{mv} mV"))));
            }
            identity = identity.child(kv_row(pal, "Source", SharedString::from(battery.source.clone())));
            if shared.battery_history.len() >= 2 {
                let mut spark = h_flex()
                    .w_full()
                    .h(px(28.))
                    .items_end()
                    .gap(px(2.))
                    .px(px(4.))
                    .py(px(3.))
                    .rounded(pal.control_radius)
                    .border_1()
                    .border_color(pal.border)
                    .bg(theme::surface_inset());
                let slice: Vec<_> = shared
                    .battery_history
                    .iter()
                    .rev()
                    .take(28)
                    .rev()
                    .copied()
                    .collect();
                for sample in slice {
                    let h_px = ((sample.pct as f32 / 100.0) * 20.0).max(2.0);
                    let bar_color = if sample.charging {
                        success_color
                    } else if sample.pct <= 15 {
                        danger_color
                    } else if sample.pct <= 35 {
                        warning_color
                    } else {
                        theme::accent()
                    };
                    spark = spark.child(
                        div()
                            .flex_1()
                            .h(px(h_px))
                            .rounded(px(2.))
                            .bg(bar_color),
                    );
                }
                let est_label = shared
                    .battery_estimate_hours
                    .map(|h| format!("Historique ({} relevés · ~{h:.1} h)", shared.battery_history.len()))
                    .unwrap_or_else(|| format!("Historique ({} relevés)", shared.battery_history.len()));
                identity = identity
                    .child(muted(est_label, pal))
                    .child(spark);
            }
        }
        if !snap.firmware.is_empty() {
            identity = identity.child(widgets::divider(pal)).child(
                div()
                    .text_subheading()
                    .text_color(pal.text_primary)
                    .child("Firmware"),
            );
            for entity in &snap.firmware {
                let extras = entity
                    .extras
                    .as_ref()
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default();
                identity = identity.child(
                    div()
                        .text_body()
                        .text_color(pal.text_primary)
                        .child(format!("{} : {}{extras}", entity.name, entity.version)),
                );
            }
        }

        let features_content: AnyElement = if snap.features.is_empty() {
            muted("Table des fonctions indisponible.", pal).into_any_element()
        } else {
            let col_header = |label: &'static str| {
                div()
                    .text_caption()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pal.text_muted)
                    .child(label)
            };
            let mut table = v_flex().w_full().gap(px(1.)).child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .px(px(6.))
                    .child(div().w(px(52.)).flex_shrink_0().child(col_header("ID")))
                    .child(div().flex_1().min_w_0().child(col_header("FONCTION")))
                    .child(
                        h_flex()
                            .w(px(62.))
                            .flex_shrink_0()
                            .justify_end()
                            .child(col_header("INDEX")),
                    ),
            );
            for (index, feature) in snap.features.iter().enumerate() {
                table = table.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(pal.control_radius)
                        .when(index % 2 == 1, |this| this.bg(pal.muted))
                        .child(
                            div()
                                .w(px(52.))
                                .flex_shrink_0()
                                .font_family(widgets::MONO)
                                .text_caption()
                                .text_color(pal.text_primary)
                                .child(format!("{:04X}", feature.id)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_body()
                                .text_color(pal.text_primary)
                                .truncate()
                                .child(feature.name.clone()),
                        )
                        .child(
                            h_flex()
                                .w(px(62.))
                                .flex_shrink_0()
                                .justify_end()
                                .font_family(widgets::MONO)
                                .text_caption()
                                .text_color(pal.text_muted)
                                .child(format!("{} (v{})", feature.index, feature.version)),
                        ),
                );
            }
            table.into_any_element()
        };

        // ---------- Colonne droite : profils embarqués ----------
        let onboard_content: AnyElement = match &snap.onboard {
            None => div()
                .text_body()
                .text_color(pal.text_muted)
                .child("Non pris en charge (ONBOARD_PROFILES absente).")
                .into_any_element(),
            Some(onboard) => {
                let mut col = v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .text_body()
                            .text_color(pal.text_primary)
                            .child(format!(
                                "{} profil(s) · {} bouton(s) · {} secteur(s) de {} octets",
                                onboard.profile_count,
                                onboard.buttons,
                                onboard.sectors,
                                onboard.sector_size
                            )),
                    )
                    .child(
                        div()
                            .text_body()
                            .text_color(pal.text_primary)
                            .child(format!(
                                "Format profil {} / macro {}, modèle mémoire {}",
                                onboard.profile_format, onboard.macro_format, onboard.memory_model
                            )),
                    );
                if onboard.onboard_mode {
                    col = col.child(
                        div().child(badge(
                            cx,
                            format!(
                                "Mode embarqué actif — profil {:?}, secteur {}",
                                onboard.active_profile, onboard.active_sector
                            ),
                            Tone::Success,
                        )),
                    );
                } else {
                    col = col.child(muted(
                        "Mode logiciel (hôte) : les réglages viennent de cet ordinateur.",
                        pal,
                    ));
                }
                let mut buttons_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .pt(px(2.))
                    .child(
                        chip(
                            "onboard-host",
                            "Mode logiciel (hôte)",
                            !onboard.onboard_mode,
                            pal,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let device = this.device_idx;
                            this.engine.send(Command::SetOnboard {
                                device,
                                profile: None,
                            });
                            cx.notify();
                        })),
                    );
                for header in &onboard.headers {
                    if header.sector <= 255 {
                        let sector = header.sector as u8;
                        let selected =
                            onboard.onboard_mode && onboard.active_profile == Some(sector);
                        let label = format!(
                            "Embarqué {} ({})",
                            header.sector,
                            if header.enabled { "actif" } else { "inactif" }
                        );
                        buttons_row = buttons_row.child(
                            chip(("onboard-sector", header.sector as usize), label, selected, pal)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let device = this.device_idx;
                                    this.engine.send(Command::SetOnboard {
                                        device,
                                        profile: Some(sector),
                                    });
                                    cx.notify();
                                })),
                        );
                    }
                }
                col = col.child(buttons_row).child(muted(
                    "Lecture et bascule hôte / embarqué uniquement (pas d'écriture flash).",
                    pal,
                ));
                col.into_any_element()
            }
        };

        // Trois colonnes : identité & alimentation, fonctions HID++, mémoire
        // embarquée. Tout tient dans la fenêtre dès l'ouverture.
        let mut right_col = v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .child(panel(pal, "Profils embarqués", "hard-drive", onboard_content));
        if !snap.errors.is_empty() {
            let mut list = v_flex().w_full().gap_1();
            for error in &snap.errors {
                list = list.child(
                    div()
                        .text_body()
                        .text_color(warning_color)
                        .child(format!("• {error}")),
                );
            }
            right_col = right_col.child(panel(
                pal,
                "Avertissements de lecture",
                "triangle-alert",
                list,
            ));
        }
        let columns = h_flex()
            .w_full()
            .items_start()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(panel(pal, "Identité & alimentation", "info", identity)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(panel_header(
                        pal,
                        "Fonctions HID++ 2.0",
                        "list-restart",
                        Some(
                            badge(
                                cx,
                                format!("{} fonctions", snap.features.len()),
                                Tone::Info,
                            )
                            .into_any_element(),
                        ),
                        features_content,
                    )),
            )
            .child(right_col);

        let mut header = v_flex()
            .flex_shrink_0()
            .gap_2()
            .w_full()
            .child(self.view_title(device_title(&snap), pal));
        if snap.simulated {
            header = header.child(callout(
                cx,
                Tone::Warning,
                "Simulateur : les valeurs et réponses HID++ proviennent du périphérique simulé, pas d'un matériel Logitech.",
            ));
        }

        v_flex()
            .size_full()
            .gap_3()
            .child(header)
            .child(telemetry_strip)
            .child(Self::scroll_area("scroll-devices", columns))
            .into_any_element()
    }
}
