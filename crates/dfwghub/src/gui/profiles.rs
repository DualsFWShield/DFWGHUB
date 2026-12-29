//! Onglet « Profils & applications » : bascule automatique par application,
//! liste des profils et éditeur du profil sélectionné.

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui::prelude::FluentBuilder as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};

use super::theme::{self, Typography as _};
use super::widgets::{
    self, Tone, badge, chip, control_button, control_input, icon, muted, panel, panel_header,
    toggle,
};
use super::{GHubApp, SliderKind};
use crate::engine::SharedState;

impl GHubApp {
    pub(super) fn profiles_view(
        &mut self,
        shared: &SharedState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = theme::palette(cx);
        let snap = self.current_snapshot(shared);
        let current_dpi = snap.as_ref().and_then(|s| s.dpi.as_ref()).map(|d| d.x);
        let device_count = shared.snapshots.len();

        // ---------- Bascule automatique (bandeau compact) ----------
        let stat_pill = |label: &'static str, value: String, accent: bool| {
            h_flex()
                .flex_shrink_0()
                .h(px(26.))
                .px(px(10.))
                .items_center()
                .gap(px(6.))
                .rounded(pal.control_radius)
                .border_1()
                .border_color(if accent {
                    theme::accent().opacity(0.65)
                } else {
                    pal.border
                })
                .bg(if accent {
                    theme::accent_tint()
                } else {
                    pal.control
                })
                .child(
                    div()
                        .text_caption()
                        .text_color(pal.text_muted)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if accent {
                            theme::accent()
                        } else {
                            pal.text_primary
                        })
                        .child(value),
                )
        };
        let auto_content = v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("auto-switch", self.config.auto_switch)
                            .accessibility_label("Basculer de profil quand une application associée passe au premier plan")
                            .on_click(Self::on_switch(cx, |this, checked, _window, cx| {
                                if this.config.auto_switch != checked {
                                    this.config.auto_switch = checked;
                                    this.commit();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(200.))
                            .text_body()
                            .text_color(pal.text_primary)
                            .child("Basculer de profil selon l'application au premier plan"),
                    )
                    .child(stat_pill(
                        "Fenêtre active",
                        shared
                            .foreground_exe
                            .clone()
                            .unwrap_or_else(|| "—".to_string()),
                        false,
                    ))
                    .child(stat_pill(
                        "Profil actif",
                        shared.active_profile.clone(),
                        true,
                    )),
            )
            .child(muted(
                match &shared.foreground_title {
                    Some(title) if !title.is_empty() => format!(
                        "Titre actif : « {} » — compare l'exécutable et/ou le titre (sous-chaîne).",
                        super::ellipsize(title, 58)
                    ),
                    _ => "Compare la fenêtre active à « Application » et/ou « Titre de fenêtre » ; défaut sinon.".to_string(),
                },
                pal,
            ));

        // ---------- Colonne gauche : liste des profils ----------
        let mut list = v_flex().w_full().gap_1();
        for (index, profile) in self.config.profiles.clone().iter().enumerate() {
            let is_active = shared.active_profile == profile.name;
            let mut tags: Vec<String> = Vec::new();
            if profile.is_default() {
                tags.push("défaut".to_string());
            }
            if profile.app_pattern().is_some() {
                tags.push(format!("app : {}", profile.app_pattern().unwrap()));
            }
            if profile.title_pattern().is_some() {
                tags.push(format!("titre : {}", profile.title_pattern().unwrap()));
            }
            if profile.rgb.is_some() {
                tags.push("RGB".to_string());
            }
            if let Some(dpi) = profile.dpi {
                tags.push(format!("{dpi} DPI"));
            }
            if profile.report_rate_hz.is_some() {
                tags.push("taux".to_string());
            }
            if profile.smart_shift.is_some() {
                tags.push("SmartShift".to_string());
            }
            if let Some(stages) = &profile.dpi_stages {
                if !stages.is_empty() {
                    tags.push(format!("{} palier(s)", stages.len()));
                }
            }
            if !profile.buttons.is_empty() {
                tags.push(format!("{} bouton(s)", profile.buttons.len()));
            }
            if !profile.gshift_buttons.is_empty() {
                tags.push(format!("{} G-Shift", profile.gshift_buttons.len()));
            }
            let selected = self.profile_name == profile.name;
            let name_owned = profile.name.clone();
            let mut row = h_flex()
                .id(SharedString::from(format!("profile-row-{index}")))
                .w_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .overflow_hidden()
                .px(px(10.))
                .py(px(5.))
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
                .cursor_pointer()
                .hover(move |style| {
                    style.bg(if selected {
                        theme::accent_tint_hover()
                    } else {
                        pal.control_hover
                    })
                })
                .active(move |style| {
                    style.bg(if selected {
                        theme::accent_tint_active()
                    } else {
                        pal.control_active
                    })
                })
                .child(
                    div()
                        .text_body()
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(pal.text_primary)
                        .child(profile.name.clone()),
                );
            if !tags.is_empty() {
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_caption()
                        .text_color(pal.text_muted)
                        .truncate()
                        .child(tags.join(" · ")),
                );
            } else {
                row = row.child(div().flex_1());
            }
            if is_active {
                row = row.child(badge(cx, "ACTIF", Tone::Success));
            }
            list = list.child(row.on_click(cx.listener(move |this, _, _, cx| {
                this.switch_active_profile(name_owned.clone(), cx)
            })));
        }

        let new_profile_input = self.input(
            "profile_new",
            self.new_profile_name.clone(),
            "nom du nouveau profil",
            window,
            cx,
        );
        let removable = !self
            .config
            .profile(&self.profile_name)
            .map(|p| p.is_default())
            .unwrap_or(true);
        let list_panel_content = v_flex()
            .w_full()
            .gap_2()
            .child(list)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(140.))
                            .child(control_input(&new_profile_input)),
                    )
                    .child(
                        control_button("profile-create")
                            .outline()
                            .label("Créer")
                            .on_click(cx.listener(|this, _, window, cx| this.create_profile(window, cx))),
                    )
                    .child(
                        control_button("profile-duplicate")
                            .outline()
                            .icon(icon("copy"))
                            .label("Dupliquer")
                            .tooltip("Duplique le profil actif avec tous ses réglages et liaisons")
                            .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected_profile(cx))),
                    )
                    .child(
                        control_button("profile-delete")
                            .danger()
                            .icon(icon("x"))
                            .label("Supprimer")
                            .disabled(!removable)
                            .tooltip("Supprime le profil sélectionné (le profil par défaut est protégé). Ses liaisons et réglages sont perdus.")
                            .on_click(cx.listener(|this, _, _, cx| this.remove_selected_profile(cx))),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        control_button("profile-export")
                            .ghost()
                            .icon(icon("download"))
                            .label("Exporter JSON")
                            .on_click(cx.listener(|this, _, _, cx| this.export_bundle_dialog(cx))),
                    )
                    .child(
                        control_button("profile-import")
                            .ghost()
                            .icon(icon("upload"))
                            .label("Importer JSON")
                            .on_click(cx.listener(|this, _, _, cx| this.import_bundle_dialog(cx))),
                    ),
            );

        // ---------- Colonne droite : éditeur du profil sélectionné ----------
        let editor_content: AnyElement = match self.config.profile(&self.profile_name).cloned() {
            None => div()
                .text_body()
                .text_color(pal.text_muted)
                .child("Sélectionnez ou créez un profil.")
                .into_any_element(),
            Some(existing) => {
                let mut col = v_flex().w_full().gap_2();
                if existing.is_default() {
                    col = col.child(
                        div()
                            .text_subheading()
                            .text_color(pal.text_primary)
                            .child("Profil par défaut — nom non modifiable"),
                    );
                } else {
                    if self.profile_rename_key != existing.name {
                        self.profile_rename_key = existing.name.clone();
                        self.profile_rename = existing.name.clone();
                        self.set_input_if_changed(
                            "profile_rename",
                            existing.name.clone(),
                            "nom du profil",
                            window,
                            cx,
                        );
                    }
                    let name_input = self.input(
                        "profile_rename",
                        existing.name.clone(),
                        "nom du profil",
                        window,
                        cx,
                    );
                    let candidate = self.profile_rename.trim().to_string();
                    let taken = self.config.profiles.iter().any(|p| {
                        p.name.eq_ignore_ascii_case(&candidate) && p.name != existing.name
                    });
                    let can_rename =
                        !candidate.is_empty() && candidate != existing.name && !taken;
                    col = col.child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_body()
                                    .text_color(pal.text_muted)
                                    .child("Nom :"),
                            )
                            .child(div().w(px(190.)).child(control_input(&name_input)))
                            .child(
                                control_button("profile-rename")
                                    .outline()
                                    .label("Renommer")
                                    .disabled(!can_rename)
                                    .tooltip("Renomme le profil dans la configuration")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.rename_selected_profile(window, cx)
                                    })),
                            ),
                    );
                }

                // Changement de profil édité : réaligne les saisies et recrée
                // le curseur de seuil SmartShift.
                if self.profile_edit_key != existing.name {
                    self.profile_edit_key = existing.name.clone();
                    self.profile_app_edit = existing.app.clone().unwrap_or_default();
                    self.profile_title_edit = existing.window_title.clone().unwrap_or_default();
                    self.profile_ss_gen += 1;
                    self.set_input_if_changed(
                        "profile_app",
                        self.profile_app_edit.clone(),
                        "ex. game.exe — vide = manuel",
                        window,
                        cx,
                    );
                    self.set_input_if_changed(
                        "profile_title",
                        self.profile_title_edit.clone(),
                        "ex. YouTube, Blender — vide = ignoré",
                        window,
                        cx,
                    );
                    if let Some(dpi) = existing.dpi {
                        self.set_input_if_changed("profile_dpi", dpi.to_string(), "1600", window, cx);
                    }
                    if let Some(shift) = existing.smart_shift {
                        let threshold = shift.threshold.clamp(1, 100) as f32;
                        let entity = self.slider_entity(
                            SliderKind::ProfileThreshold,
                            format!("{}:{}", existing.name, self.profile_ss_gen),
                            1.0,
                            100.0,
                            1.0,
                            false,
                            threshold,
                            window,
                            cx,
                        );
                        entity.update(cx, |state, cx| state.set_value(threshold, window, cx));
                    }
                }

                let app_input = self.input(
                    "profile_app",
                    self.profile_app_edit.clone(),
                    "ex. game.exe — vide = manuel",
                    window,
                    cx,
                );
                let title_input = self.input(
                    "profile_title",
                    self.profile_title_edit.clone(),
                    "ex. YouTube, Blender — vide = ignoré",
                    window,
                    cx,
                );
                col = col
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
                                    .child("Application associée :"),
                            )
                            .child(div().flex_1().min_w(px(200.)).child(control_input(&app_input))),
                    )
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
                                    .child("Titre de fenêtre (contient) :"),
                            )
                            .child(div().flex_1().min_w(px(220.)).child(control_input(&title_input))),
                    );
                if let Some(app) = existing.app_pattern() {
                    col = col.child(muted(
                        format!(
                            "Profil choisi automatiquement quand l'application au premier plan correspond à « {app} »."
                        ),
                        pal,
                    ));
                }

                col = col.child(
                    div()
                        .pt(px(4.))
                        .text_subheading()
                        .text_color(pal.text_primary)
                        .child("Réglages matériels appliqués quand ce profil devient actif"),
                );

                // --- Forcer le DPI ---
                let mut dpi_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("profile-force-dpi", existing.dpi.is_some())
                            .label("Forcer le DPI")
                            .on_click(Self::on_switch(cx, |this, enabled, window, cx| {
                                this.toggle_profile_dpi(enabled, window, cx)
                            })),
                    );
                if let Some(dpi) = existing.dpi {
                    let dpi_input =
                        self.input("profile_dpi", dpi.to_string(), "1600", window, cx);
                    dpi_row = dpi_row
                        .child(div().w(px(96.)).child(control_input(&dpi_input)))
                        .child(muted("DPI", pal));
                    if let Some(current) = current_dpi {
                        dpi_row = dpi_row.child(
                            control_button("profile-dpi-current")
                                .outline()
                                .label(format!("Utiliser l'actuel ({current})"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_profile_dpi_current(window, cx)
                                })),
                        );
                    }
                }
                col = col.child(dpi_row);

                // --- Forcer le taux de rapport ---
                let mut rate_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("profile-force-rate", existing.report_rate_hz.is_some())
                            .label("Forcer le taux de rapport")
                            .on_click(Self::on_switch(cx, |this, enabled, _window, cx| {
                                this.toggle_profile_rate(enabled, cx)
                            })),
                    );
                if let Some(hz) = existing.report_rate_hz {
                    let mut supported: Vec<u32> = snap
                        .as_ref()
                        .and_then(|s| s.report_rate.as_ref())
                        .map(|r| r.supported_hz.clone())
                        .filter(|v| !v.is_empty())
                        .unwrap_or_else(|| vec![125, 250, 500, 1000]);
                    if !supported.contains(&hz) {
                        supported.push(hz);
                        supported.sort_unstable();
                    }
                    for option in supported {
                        let selected = option == hz;
                        rate_row = rate_row.child(
                            chip(
                                format!("profile-rate-{option}"),
                                format!("{option} Hz"),
                                selected,
                                pal,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_profile_rate(option, cx)
                            })),
                        );
                    }
                }
                col = col.child(rate_row);

                // --- Forcer SmartShift ---
                let mut ss_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("profile-force-ss", existing.smart_shift.is_some())
                            .label("Forcer SmartShift")
                            .on_click(Self::on_switch(cx, |this, enabled, window, cx| {
                                this.toggle_profile_smart_shift(enabled, window, cx)
                            })),
                    );
                if let Some(shift) = existing.smart_shift {
                    for (mode, label) in [
                        (0u8, "SmartShift (auto)"),
                        (1, "Roue libre"),
                        (2, "Roue crantée"),
                    ] {
                        let selected = shift.mode == mode;
                        ss_row = ss_row.child(
                            chip(format!("profile-ss-mode-{mode}"), label, selected, pal)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_profile_smart_shift_mode(mode, cx)
                                })),
                        );
                    }
                }
                col = col.child(ss_row);
                if let Some(shift) = existing.smart_shift {
                    let mut slider_row = h_flex()
                        .w_full()
                        .items_center()
                        .gap_3()
                        .child(muted("Seuil :", pal));
                    if let Some(entity) =
                        self.profile_ss_slider.as_ref().map(|slot| slot.entity.clone())
                    {
                        slider_row = slider_row
                            .child(div().flex_1().min_w_0().child(Slider::new(&entity).horizontal()))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_body()
                                    .text_color(pal.text_primary)
                                    .child(format!("{} %", shift.threshold)),
                            );
                    }
                    col = col.child(slider_row);
                }

                // --- Forcer l'éclairage LIGHTSYNC ---
                let mut rgb_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("profile-force-rgb", existing.rgb.is_some())
                            .label("Forcer LIGHTSYNC")
                            .on_click(Self::on_switch(cx, |this, enabled, _window, cx| {
                                this.toggle_profile_rgb(enabled, cx)
                            })),
                    );
                if existing.rgb.is_some() {
                    rgb_row = rgb_row.child(
                        control_button("profile-rgb-capture")
                            .outline()
                            .label("Capturer l'éclairage actuel")
                            .on_click(cx.listener(|this, _, _, cx| this.capture_profile_rgb(cx))),
                    );
                }
                col = col.child(rgb_row);

                let has_custom_stages = existing.dpi_stages.is_some()
                    || existing.dpi_stage_colors.is_some()
                    || existing.dpi_cycle.is_some()
                    || existing.dpi_flash_enabled.is_some();
                let stages_summary = match &existing.dpi_stages {
                    Some(v) if !v.is_empty() => v
                        .iter()
                        .map(|d| d.to_string())
                        .collect::<Vec<_>>()
                        .join(" / "),
                    _ => "hérités du périphérique".to_string(),
                };
                col = col
                    .child(widgets::divider(pal))
                    .child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(muted(
                                format!("Paliers DPI (G8/G7) : {stages_summary}"),
                                pal,
                            ))
                            .when(has_custom_stages, |this| {
                                this.child(
                                    control_button("profile-stages-reset")
                                        .ghost()
                                        .label("Réinitialiser")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reset_profile_dpi_stages(cx);
                                        })),
                                )
                            }),
                    )
                    .child(muted(
                        format!(
                            "Liaisons : {} primaire(s) · {} G-Shift (onglet Boutons)",
                            existing.buttons.len(),
                            existing.gshift_buttons.len()
                        ),
                        pal,
                    ));

                let mut apply_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        control_button("profile-apply")
                            .primary()
                            .icon(icon("circle-play"))
                            .label("Appliquer au périphérique")
                            .disabled(device_count == 0)
                            .tooltip("Enregistre le profil, le rend actif et envoie ses réglages forcés au périphérique sélectionné en haut de la fenêtre")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.apply_profile(existing.name.clone(), cx)
                            })),
                    );
                if device_count == 0 {
                    apply_row = apply_row.child(muted("Aucun périphérique détecté.", pal));
                }
                col = col.child(apply_row).child(muted(
                    "Tous les réglages modifiés dans Capteurs, Éclairage et Boutons sont enregistrés automatiquement dans le profil actif.",
                    pal,
                ));
                col.into_any_element()
            }
        };

        let columns = h_flex()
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
                        "Profils",
                        "file-text",
                        Some(
                            badge(
                                cx,
                                format!("{} profil(s)", self.config.profiles.len()),
                                Tone::Info,
                            )
                            .into_any_element(),
                        ),
                        list_panel_content,
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(panel(pal, "Éditeur de profil", "square-pen", editor_content)),
            );

        let content = v_flex()
            .w_full()
            .gap_3()
            .child(panel(
                pal,
                "Bascule automatique par application",
                "app-window",
                auto_content,
            ))
            .child(columns);

        v_flex()
            .size_full()
            .gap_3()
            .child(
                v_flex()
                    .flex_shrink_0()
                    .w_full()
                    .child(self.view_title("Profils & applications", pal)),
            )
            .child(Self::scroll_area("scroll-profiles", content))
            .into_any_element()
    }
}
