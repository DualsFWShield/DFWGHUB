//! Onglet « Éclairage » : contrôle LIGHTSYNC complet (0x8071 + 0x8081).
//!
//! Reprend les trois modes de G HUB : Préréglages (8 effets), Freestyle
//! (8 LEDs individuelles sur le visuel G502 X PLUS avec Sélection / Pinceau)
//! et Animations logicielles multi-LEDs, plus le contrôle d'Éclairage
//! dynamique Windows.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Window, div, img, px, relative, rgb,
};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use super::buttons::mouse_image;
use super::theme::{self, Palette, Typography as _};
use super::widgets::{
    self, Tone, badge, callout, chip, control_button, control_input, divider, icon, muted, panel,
    panel_header, toggle,
};
use super::{GHubApp, SliderKind};
use crate::engine::SharedState;
use crate::model::{self, RgbAnimationKind, RgbMode, RgbPresetEffect, RgbSetting};
use crate::rgb_live;

const PRESETS: [(&str, [u8; 3]); 7] = [
    ("Bleu", [0, 102, 255]),
    ("Cyan", [0, 229, 255]),
    ("Vert", [0, 255, 70]),
    ("Violet", [160, 60, 255]),
    ("Rouge", [255, 40, 40]),
    ("Blanc", [255, 255, 255]),
    ("Éteint", [0, 0, 0]),
];

const DIRECTIONS: [(u8, &str); 5] = [
    (1, "Droite"),
    (6, "Gauche"),
    (3, "Centre → Ext"),
    (8, "Ext → Centre"),
    (0, "Cycle"),
];

/// Dimensions logiques de la scène « souris » de l'onglet Éclairage.
const STAGE_W: f32 = 366.;
const STAGE_H: f32 = 356.;
const MOUSE_W: f32 = 205.;
const MOUSE_H: f32 = 340.;
const MOUSE_X: f32 = (STAGE_W - MOUSE_W) / 2.;
const MOUSE_Y: f32 = (STAGE_H - MOUSE_H) / 2.;

/// Positions des 8 LEDs le long de la barre lumineuse en Y du G502 X PLUS
/// (coordonnées logiques dans `STAGE_W × STAGE_H`).
const LED_POSITIONS: [(f32, f32); 8] = [
    (128., 237.),
    (148., 254.),
    (173., 266.),
    (197., 270.),
    (221., 268.),
    (242., 264.),
    (255., 242.),
    (245., 294.),
];

fn color_u32(color: [u8; 3]) -> u32 {
    ((color[0] as u32) << 16) | ((color[1] as u32) << 8) | color[2] as u32
}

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
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .h(px(26.))
        .px(px(7.))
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
        .text_size(px(12.))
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
                .bg(rgb(color_u32(color))),
        )
        .child(label.into())
}

fn dot_swatch(
    id: impl Into<ElementId>,
    color: [u8; 3],
    selected: bool,
    pal: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(22.))
        .rounded_full()
        .border_1()
        .border_color(if selected {
            theme::accent()
        } else {
            pal.border
        })
        .bg(if selected {
            theme::accent_tint()
        } else {
            pal.control
        })
        .cursor_pointer()
        .child(
            div()
                .size(px(12.))
                .rounded_full()
                .border_1()
                .border_color(pal.text_muted.opacity(0.35))
                .bg(rgb(color_u32(color))),
        )
}

fn preview_leds_for_setting(
    setting: &RgbSetting,
    live_leds: Option<[[u8; 3]; 8]>,
) -> [[u8; 3]; 8] {
    if let Some(live) = live_leds {
        return live;
    }
    match setting.mode {
        RgbMode::Freestyle => setting
            .freestyle_leds
            .map(|c| rgb_live::apply_brightness(c, setting.brightness)),
        RgbMode::Animations => rgb_live::render_animation_frame(
            setting.animation,
            0.0,
            setting.period_ms,
            setting.color,
            setting.secondary_color,
            setting.brightness,
        ),
        RgbMode::Presets => match setting.preset {
            RgbPresetEffect::Off => [[0, 0, 0]; 8],
            RgbPresetEffect::Fixed | RgbPresetEffect::Breathing | RgbPresetEffect::Pulsar => {
                [rgb_live::apply_brightness(setting.color, setting.brightness); 8]
            }
            RgbPresetEffect::Cycle => {
                let mut out = [[0u8; 3]; 8];
                for (i, slot) in out.iter_mut().enumerate() {
                    *slot = rgb_live::apply_brightness(
                        rgb_live::hsv_to_rgb(i as f32 / 8.0, 1.0, 1.0),
                        setting.brightness,
                    );
                }
                out
            }
            RgbPresetEffect::Wave => {
                let mut out = [[0u8; 3]; 8];
                for (i, slot) in out.iter_mut().enumerate() {
                    let pos = if setting.direction == 6 {
                        (7 - i) as f32 / 8.0
                    } else if setting.direction == 3 || setting.direction == 8 {
                        ((i as f32 - 3.5).abs()) / 4.0
                    } else {
                        i as f32 / 8.0
                    };
                    *slot = rgb_live::apply_brightness(
                        rgb_live::hsv_to_rgb(pos, 1.0, 1.0),
                        setting.brightness,
                    );
                }
                out
            }
            RgbPresetEffect::ScreenSampler => {
                [[0, 180, 220], [0, 200, 255], [40, 160, 255], [90, 120, 255], [140, 90, 255], [90, 120, 255], [40, 160, 255], [0, 200, 255]]
                    .map(|c| rgb_live::apply_brightness(c, setting.brightness))
            }
            RgbPresetEffect::AudioVisualizer => rgb_live::render_audio_frame(
                0.7,
                0.65,
                0.8,
                setting.color,
                setting.secondary_color,
                setting.brightness,
            ),
        },
    }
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

        // Synchronise la config éditée avec celle du périphérique courant.
        let snap_key = snap.key.clone();
        let sync_key = format!("{}:{snap_key}:{}", self.profile_name, self.device_idx);
        if self.rgb_setting.as_ref().map(|(key, _)| key.as_str()) != Some(sync_key.as_str()) {
            let setting = self
                .config
                .effective_rgb(&self.profile_name, &snap_key)
                .unwrap_or_default()
                .normalized();
            self.rgb_hex_edit = model::format_rgb(setting.color);
            self.rgb_hex2_edit = model::format_rgb(setting.secondary_color);
            self.set_input_if_changed("rgb_hex", self.rgb_hex_edit.clone(), "#0066FF", window, cx);
            self.set_input_if_changed(
                "rgb_hex2",
                self.rgb_hex2_edit.clone(),
                "#A03CFF",
                window,
                cx,
            );
            let bright_entity = self.slider_entity(
                SliderKind::RgbBrightness,
                format!("rgb-bright:{sync_key}"),
                0.0,
                100.0,
                1.0,
                false,
                setting.brightness as f32,
                window,
                cx,
            );
            bright_entity.update(cx, |s, cx| s.set_value(setting.brightness as f32, window, cx));
            let speed_pct = rgb_live::speed_pct_from_period(setting.period_ms) as f32;
            let speed_entity = self.slider_entity(
                SliderKind::RgbSpeed,
                format!("rgb-speed:{sync_key}"),
                1.0,
                100.0,
                1.0,
                false,
                speed_pct,
                window,
                cx,
            );
            speed_entity.update(cx, |s, cx| s.set_value(speed_pct, window, cx));
            self.rgb_setting = Some((sync_key.clone(), setting));
        }
        let Some((_, setting)) = self.rgb_setting.clone() else {
            return div().into_any_element();
        };

        // ---------- En-tête : titre + modes Préréglages | Freestyle | Animations | API & Signaux ----------
        let mut mode_tabs = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .p(px(3.))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.panel);
        for (idx, (mode, label)) in [
            (Some(RgbMode::Presets), "Préréglages"),
            (Some(RgbMode::Freestyle), "Freestyle"),
            (Some(RgbMode::Animations), "Animations"),
            (None, "API & Signaux"),
        ]
        .iter()
        .enumerate()
        {
            let selected = match mode {
                Some(m) => !self.rgb_tab_api && setting.mode == *m,
                None => self.rgb_tab_api,
            };
            let mode = *mode;
            let hover = if selected {
                theme::accent_tint_hover()
            } else {
                pal.control_hover
            };
            mode_tabs = mode_tabs.child(
                div()
                    .id(("rgb-mode-tab", idx))
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(26.))
                    .px(px(11.))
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
                    .on_click(cx.listener(move |this, _, _, cx| match mode {
                        Some(m) => this.set_rgb_mode(m, cx),
                        None => {
                            this.rgb_tab_api = true;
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
            .child(self.view_title("Éclairage LIGHTSYNC", pal))
            .child(mode_tabs);

        // ---------- Barre d'outils compacte : Paramètres Windows + conflits + matériel ----------
        if !snap.simulated && self.rgb_conflicts_checked.elapsed() >= std::time::Duration::from_secs(3)
        {
            self.rgb_conflicts = rgb_live::detect_rgb_conflicts();
            let fresh_win = rgb_live::windows_dynamic_lighting_enabled();
            if fresh_win == Some(true) && self.rgb_win_lighting != Some(true) {
                self.rgb_win_lighting = Some(true);
                if setting.enabled {
                    self.release_rgb(cx);
                }
            } else if fresh_win.is_some() {
                self.rgb_win_lighting = fresh_win;
            }
            self.rgb_conflicts_checked = std::time::Instant::now();
        }
        let show_conflict = !snap.simulated && !self.rgb_conflicts.is_empty();
        let conflict_tooltip = format!(
            "{} actif(s) en arrière-plan : peut reprendre le contrôle de l'éclairage LIGHTSYNC. Fermez G HUB pour un pilotage exclusif.",
            self.rgb_conflicts.join(", ")
        );
        let win_on = self.rgb_win_lighting.unwrap_or(false);
        let hw_label = match &snap.rgb {
            Some(info) => {
                let leds = if info.led_ids.is_empty() {
                    8
                } else {
                    info.led_ids.len()
                };
                format!("{} zone · {} LEDs", info.zone_count, leds)
            }
            None => "RGB absent".to_string(),
        };
        let toolbar = div()
            .w_full()
            .flex_shrink_0()
            .px(px(12.))
            .py(px(7.))
            .rounded(pal.card_radius)
            .border_1()
            .border_color(pal.border)
            .bg(pal.panel)
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        toggle("rgb-win-lighting", win_on)
                            .accessibility_label("Éclairage dynamique Windows")
                            .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                                this.toggle_windows_lighting(checked, cx)
                            })),
                    )
                    .child(
                        div()
                            .text_body()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pal.text_primary)
                            .child("Paramètres Windows"),
                    )
                    .child(
                        control_button("rgb-open-win")
                            .ghost()
                            .icon(icon("external-link"))
                            .label("Ouvrir")
                            .tooltip("Ouvrir les paramètres d'éclairage dynamique Windows")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_windows_lighting(cx)
                            })),
                    )
                    .when(show_conflict, |this| {
                        this.child(
                            div()
                                .id("rgb-conflict-badge")
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(
                                        conflict_tooltip.clone(),
                                    )
                                    .build(window, cx)
                                })
                                .child(badge(cx, "G HUB actif", Tone::Warning)),
                        )
                    })
                    .child(div().w(px(1.)).h(px(18.)).bg(pal.border).mx(px(2.)))
                    .child(
                        control_button("rgb-toolbar-release")
                            .ghost()
                            .icon(icon("rotate-ccw"))
                            .label("Firmware")
                            .tooltip("Rend le contrôle de l'éclairage au firmware de la souris")
                            .on_click(cx.listener(|this, _, _, cx| this.release_rgb(cx))),
                    )
                    .child(div().flex_1().min_w(px(8.)))
                    .when(snap.simulated, |this| {
                        this.child(badge(cx, "SIMULATEUR", Tone::Warning))
                    })
                    .child(badge(cx, hw_label, Tone::Info)),
            );

        // Sans support RGB matériel.
        if snap.rgb.is_none() {
            let unsupported = panel(
                pal,
                "Éclairage non pris en charge",
                "lightbulb-off",
                muted(
                    "Ce périphérique n'expose ni RGB_EFFECTS (0x8071) ni PER_KEY_LIGHTING_V2 (0x8081).",
                    pal,
                ),
            );
            return v_flex()
                .size_full()
                .gap(px(10.))
                .child(header)
                .child(toolbar)
                .child(unsupported)
                .into_any_element();
        }

        // ---------- Colonne gauche : réglages du mode actif ----------
        let hex_input = self.input("rgb_hex", self.rgb_hex_edit.clone(), "#0066FF", window, cx);
        let hex2_input = self.input("rgb_hex2", self.rgb_hex2_edit.clone(), "#A03CFF", window, cx);

        let brightness_slider_el = self
            .rgb_brightness_slider
            .as_ref()
            .map(|slot| slot.entity.clone())
            .map(|entity| {
                v_flex()
                    .w_full()
                    .gap(px(3.))
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .child(muted("Luminosité", pal))
                            .child(
                                div()
                                    .font_family(widgets::MONO)
                                    .text_caption()
                                    .text_color(pal.text_primary)
                                    .child(format!("{} %", setting.brightness)),
                            ),
                    )
                    .child(Slider::new(&entity).horizontal())
            });

        let speed_pct = rgb_live::speed_pct_from_period(setting.period_ms);
        let speed_slider_el = self
            .rgb_speed_slider
            .as_ref()
            .map(|slot| slot.entity.clone())
            .map(|entity| {
                v_flex()
                    .w_full()
                    .gap(px(3.))
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .child(muted("Vitesse", pal))
                            .child(
                                div()
                                    .font_family(widgets::MONO)
                                    .text_caption()
                                    .text_color(pal.text_primary)
                                    .child(format!(
                                        "{} % · {:.1} s",
                                        speed_pct,
                                        setting.period_ms as f32 / 1000.0
                                    )),
                            ),
                    )
                    .child(Slider::new(&entity).horizontal())
            });

        let primary_color_block = |cx: &mut Context<Self>| {
            let mut preset_row = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
            for (index, (name, color)) in PRESETS.iter().enumerate() {
                let color = *color;
                preset_row = preset_row.child(
                    color_chip(
                        ("rgb-preset", index),
                        *name,
                        color,
                        setting.color == color,
                        pal,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_rgb_preset(color, window, cx)
                    })),
                );
            }
            v_flex()
                .w_full()
                .gap(px(6.))
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(muted("Couleur", pal))
                        .child(div().w(px(110.)).child(control_input(&hex_input)))
                        .child(
                            div()
                                .size(px(theme::CONTROL_H))
                                .flex_shrink_0()
                                .rounded(pal.control_radius)
                                .border_1()
                                .border_color(pal.border)
                                .bg(rgb(color_u32(setting.color))),
                        )
                        .child(
                            div()
                                .font_family(widgets::MONO)
                                .text_caption()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_primary)
                                .child(model::format_rgb(setting.color)),
                        ),
                )
                .child(preset_row)
        };

        let secondary_color_block = |cx: &mut Context<Self>| {
            let mut dots = h_flex().flex_wrap().items_center().gap(px(5.));
            for (index, (_name, color)) in PRESETS.iter().enumerate() {
                let color = *color;
                dots = dots.child(
                    dot_swatch(("rgb-preset2", index), color, setting.secondary_color == color, pal)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_rgb_secondary_preset(color, window, cx)
                        })),
                );
            }
            h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(muted("Secondaire", pal))
                .child(div().w(px(102.)).child(control_input(&hex2_input)))
                .child(
                    div()
                        .size(px(theme::CONTROL_H))
                        .flex_shrink_0()
                        .rounded(pal.control_radius)
                        .border_1()
                        .border_color(pal.border)
                        .bg(rgb(color_u32(setting.secondary_color))),
                )
                .child(dots)
        };

        let state_badge = if win_on {
            badge(cx, "Contrôlé par Windows", Tone::Warning)
        } else if setting.enabled {
            badge(cx, "En direct", Tone::Accent)
        } else {
            badge(cx, "Firmware", Tone::Info)
        };

        let win_callout = win_on.then(|| {
            callout(
                cx,
                Tone::Warning,
                "Éclairage dynamique Windows actif — désactivez le commutateur ou touchez un réglage pour reprendre la main sur LIGHTSYNC.",
            )
        });
        let wrap_controls = |controls: Div| -> Div {
            v_flex()
                .w_full()
                .gap(px(9.))
                .when_some(win_callout, |this, el| this.child(el))
                .child(div().w_full().when(win_on, |this| this.opacity(0.50)).child(controls))
        };

        let left_card: Div = if self.rgb_tab_api {
            self.lighting_api_card(shared, pal, window, cx)
        } else {
        match setting.mode {
            RgbMode::Presets => {
                let mut effect_chips = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
                for (index, effect) in RgbPresetEffect::ALL.iter().enumerate() {
                    let effect = *effect;
                    let selected = setting.preset == effect;
                    effect_chips = effect_chips.child(
                        chip(("rgb-effect", index), effect.label(), selected, pal).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.set_rgb_preset_effect(effect, cx)
                            }),
                        ),
                    );
                }

                let mut body = v_flex()
                    .w_full()
                    .gap(px(9.))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(4.))
                            .child(muted("Effet", pal))
                            .child(effect_chips),
                    )
                    .child(divider(pal));

                let needs_color = matches!(
                    setting.preset,
                    RgbPresetEffect::Fixed
                        | RgbPresetEffect::Breathing
                        | RgbPresetEffect::Pulsar
                        | RgbPresetEffect::AudioVisualizer
                );
                let needs_secondary = setting.preset == RgbPresetEffect::AudioVisualizer;
                let needs_brightness = setting.preset != RgbPresetEffect::Off;
                let needs_speed = matches!(
                    setting.preset,
                    RgbPresetEffect::Cycle
                        | RgbPresetEffect::Breathing
                        | RgbPresetEffect::Wave
                        | RgbPresetEffect::Pulsar
                );
                let needs_direction = setting.preset == RgbPresetEffect::Wave;

                if needs_color {
                    body = body.child(primary_color_block(cx));
                }
                if needs_secondary {
                    body = body.child(secondary_color_block(cx));
                }
                if needs_brightness {
                    if let Some(el) = brightness_slider_el {
                        body = body.child(el);
                    }
                }
                if needs_speed {
                    if let Some(el) = speed_slider_el {
                        body = body.child(el);
                    }
                }
                if needs_direction {
                    let mut dirs = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
                    for (code, label) in DIRECTIONS {
                        dirs = dirs.child(
                            chip(
                                ("rgb-dir", code as usize),
                                label,
                                setting.direction == code,
                                pal,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_rgb_direction(code, cx)
                            })),
                        );
                    }
                    body = body.child(
                        v_flex()
                            .w_full()
                            .gap(px(4.))
                            .child(muted("Direction", pal))
                            .child(dirs),
                    );
                }
                match setting.preset {
                    RgbPresetEffect::Off => {
                        body = body.child(muted(
                            "Éteint toutes les zones lumineuses de la souris (mode logiciel).",
                            pal,
                        ));
                    }
                    RgbPresetEffect::ScreenSampler => {
                        body = body.child(muted(
                            "Échantillonne 8 bandes de l'écran principal en temps réel (~20 FPS).",
                            pal,
                        ));
                    }
                    RgbPresetEffect::AudioVisualizer => {
                        body = body.child(muted(
                            "Anime les 8 LEDs selon le niveau audio stéréo de Windows (WASAPI).",
                            pal,
                        ));
                    }
                    _ => {}
                }

                panel_header(
                    pal,
                    "Préréglages",
                    "sparkles",
                    Some(state_badge.into_any_element()),
                    wrap_controls(body),
                )
            }
            RgbMode::Freestyle => {
                // Bascule Sélection | Pinceau
                let mut tool_toggle = h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(pal.control_radius)
                    .border_1()
                    .border_color(pal.border)
                    .bg(theme::surface_inset());
                for (is_brush, label, icon_name) in [
                    (false, "Sélection", "mouse-pointer"),
                    (true, "Pinceau", "paintbrush"),
                ] {
                    let active = self.rgb_freestyle_brush == is_brush;
                    tool_toggle = tool_toggle.child(
                        div()
                            .id(("rgb-tool", is_brush as usize))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .h(px(24.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .text_size(px(12.))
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
                            .child(icon(icon_name).size_3().text_color(if active {
                                theme::accent()
                            } else {
                                pal.text_muted
                            }))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_rgb_freestyle_tool(is_brush, cx);
                            })),
                    );
                }

                let quick_row = h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.))
                    .child(tool_toggle)
                    .child(
                        chip("fs-all", "Toutes", false, pal)
                            .on_click(cx.listener(|this, _, _, cx| this.freestyle_select_all(cx))),
                    )
                    .child(
                        chip("fs-paint", "Peindre", false, pal).on_click(
                            cx.listener(|this, _, _, cx| this.freestyle_paint_selected(cx)),
                        ),
                    )
                    .child(
                        chip("fs-grad", "Dégradé", false, pal).on_click(
                            cx.listener(|this, _, _, cx| this.freestyle_apply_gradient(cx)),
                        ),
                    )
                    .child(
                        chip("fs-rainbow", "Arc-en-ciel", false, pal).on_click(
                            cx.listener(|this, _, _, cx| this.freestyle_apply_rainbow(cx)),
                        ),
                    )
                    .child(
                        chip("fs-off", "Éteindre", false, pal)
                            .on_click(cx.listener(|this, _, _, cx| this.freestyle_clear_all(cx))),
                    );

                let mut led_chips = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
                for idx in 0..8usize {
                    let selected = self.rgb_selected_leds[idx];
                    let color = setting.freestyle_leds[idx];
                    led_chips = led_chips.child(
                        color_chip(("fs-led-chip", idx), format!("{}", idx + 1), color, selected, pal)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.freestyle_click_led(idx, cx)
                            })),
                    );
                }

                let mut body = v_flex()
                    .w_full()
                    .gap(px(9.))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(4.))
                            .child(muted("Outil & actions rapides", pal))
                            .child(quick_row),
                    )
                    .child(divider(pal))
                    .child(primary_color_block(cx));

                if let Some(el) = brightness_slider_el {
                    body = body.child(el);
                }
                body = body.child(
                    v_flex()
                        .w_full()
                        .gap(px(4.))
                        .child(muted("LEDs (1 à 8 — cliquez sur la souris ou ici)", pal))
                        .child(led_chips),
                );

                panel_header(
                    pal,
                    "Freestyle — 8 LEDs",
                    "paintbrush",
                    Some(state_badge.into_any_element()),
                    wrap_controls(body),
                )
            }
            RgbMode::Animations => {
                let mut anim_chips = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
                for (index, anim) in RgbAnimationKind::ALL.iter().enumerate() {
                    let anim = *anim;
                    anim_chips = anim_chips.child(
                        chip(
                            ("rgb-anim", index),
                            anim.label(),
                            setting.animation == anim,
                            pal,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_rgb_animation(anim, cx)),
                        ),
                    );
                }

                let uses_colors = matches!(
                    setting.animation,
                    RgbAnimationKind::PulsarComet
                        | RgbAnimationKind::DualBreathing
                        | RgbAnimationKind::CyberSweep
                );
                let mut body = v_flex()
                    .w_full()
                    .gap(px(9.))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(4.))
                            .child(muted("Animation logicielle (~20 FPS)", pal))
                            .child(anim_chips),
                    )
                    .child(divider(pal));

                if uses_colors {
                    body = body
                        .child(primary_color_block(cx))
                        .child(secondary_color_block(cx));
                }
                if let Some(el) = speed_slider_el {
                    body = body.child(el);
                }
                if let Some(el) = brightness_slider_el {
                    body = body.child(el);
                }

                panel_header(
                    pal,
                    "Animations",
                    "wand-sparkles",
                    Some(state_badge.into_any_element()),
                    wrap_controls(body),
                )
            }
        }
        };

        // ---------- Colonne droite : aperçu interactif G502 X PLUS ----------
        let right_card = self.lighting_preview_card(shared, &snap, &setting, pal, cx);
        let signal_banner = self.lighting_signal_banner(shared, pal, cx);

        let content = h_flex()
            .w_full()
            .items_start()
            .gap(px(10.))
            .child(div().flex_1().min_w_0().child(left_card))
            .child(right_card);

        v_flex()
            .size_full()
            .gap(px(10.))
            .child(header)
            .child(toolbar)
            .when_some(signal_banner, |this, el| this.child(el))
            .child(Self::scroll_area("scroll-lighting", content))
            .into_any_element()
    }

    #[inline(never)]
    fn lighting_api_card(
        &mut self,
        shared: &SharedState,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let api_status = &shared.rgb_api_status;
        let status_badge = if !self.config.rgb_api_enabled {
            badge(cx, "Désactivée", Tone::Info)
        } else if let Some(err) = &api_status.error {
            badge(cx, format!("Erreur : {err}"), Tone::Danger)
        } else if api_status.listening {
            badge(
                cx,
                format!("Écoute · 127.0.0.1:{}", api_status.port),
                Tone::Success,
            )
        } else {
            badge(cx, "Démarrage…", Tone::Warning)
        };

        let port_input = self.input(
            "rgb_api_port",
            self.rgb_api_port_edit.clone(),
            "27150",
            window,
            cx,
        );
        let active_port = if api_status.listening {
            api_status.port
        } else {
            self.config.rgb_api_port
        };

        let mut test_chips = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
        for (idx, (preset, label, color)) in [
            ("attention", "Attention", [255, 28, 28]),
            ("done", "Terminé", [0, 235, 85]),
            ("working", "En cours", [0, 210, 255]),
            ("build_ok", "Build OK", [0, 230, 80]),
            ("build_fail", "Build échoué", [255, 24, 24]),
            ("warning", "Avertissement", [255, 165, 0]),
            ("notify", "Notification", [160, 70, 255]),
        ]
        .iter()
        .enumerate()
        {
            let preset = *preset;
            let selected = shared
                .active_signal
                .as_ref()
                .is_some_and(|sig| sig.id == preset);
            test_chips = test_chips.child(
                color_chip(("sig-test", idx), *label, *color, selected, pal).on_click(
                    cx.listener(move |this, _, _, cx| this.trigger_test_signal(preset, cx)),
                ),
            );
        }
        test_chips = test_chips
            .child(
                color_chip(
                    "sig-test-progress",
                    "Progression 65 %",
                    [0, 229, 255],
                    shared
                        .active_signal
                        .as_ref()
                        .is_some_and(|sig| sig.id == "test_progress"),
                    pal,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.trigger_test_progress_signal(cx);
                })),
            )
            .child(
                control_button("sig-clear-btn")
                    .outline()
                    .icon(icon("x"))
                    .label("Effacer")
                    .on_click(cx.listener(|this, _, _, cx| this.clear_rgb_signal(cx))),
            );

        let cli_snippet = "DFWGHub signal attention --label \"Agent bloqué\"".to_string();
        let ps_snippet = format!(
            "Invoke-RestMethod -Method Post -Uri http://127.0.0.1:{active_port}/api/v1/rgb/signal -ContentType 'application/json' -Body '{{\"color\":\"red\",\"effect\":\"blink\",\"label\":\"Action requise\"}}'"
        );
        let build_snippet =
            "cargo build; if ($LASTEXITCODE -eq 0) { DFWGHub signal build_ok } else { DFWGHub signal build_fail }"
                .to_string();
        let claude_snippet =
            r#"{"hooks":{"Notification":[{"command":"DFWGHub signal attention --label \"Claude attend\""}],"Stop":[{"command":"DFWGHub signal done --label \"Claude terminé\""}]}}"#
                .to_string();

        let automations = self.lighting_automations_box(shared, pal, window, cx);
        let custom_presets = self.lighting_custom_presets_box(shared, pal, window, cx);

        let body = v_flex()
            .w_full()
            .gap(px(9.))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("rgb-api-toggle", self.config.rgb_api_enabled)
                            .label("API locale active")
                            .accessibility_label("Activer l'API locale RGB")
                            .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                                this.set_rgb_api_enabled(checked, cx);
                            })),
                    )
                    .child(div().w(px(1.)).h(px(18.)).bg(pal.border))
                    .child(muted("Port", pal))
                    .child(div().w(px(82.)).child(control_input(&port_input)))
                    .child(
                        control_button("rgb-api-port-apply")
                            .outline()
                            .label("Appliquer")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.apply_rgb_api_port(window, cx);
                            })),
                    ),
            )
            .child(divider(pal))
            .child(automations)
            .child(divider(pal))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(5.))
                    .child(muted("Tester un signal en direct", pal))
                    .child(test_chips),
            )
            .child(divider(pal))
            .child(custom_presets)
            .child(divider(pal))
            .child(self.lighting_snippet_box("copy-cli", "CLI — agent IA", cli_snippet, pal, cx))
            .child(self.lighting_snippet_box("copy-ps", "HTTP — PowerShell", ps_snippet, pal, cx))
            .child(self.lighting_snippet_box(
                "copy-build",
                "Build — succès / échec",
                build_snippet,
                pal,
                cx,
            ))
            .child(self.lighting_snippet_box(
                "copy-claude",
                "Hook Claude Code (settings.json)",
                claude_snippet,
                pal,
                cx,
            ));

        panel_header(
            pal,
            "API locale & Signaux RGB",
            "radio",
            Some(status_badge.into_any_element()),
            body,
        )
    }

    #[inline(never)]
    fn lighting_custom_presets_box(
        &mut self,
        shared: &SharedState,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let name_input = self.input(
            "custom_preset_name",
            self.custom_preset_name_edit.clone(),
            "ex. deploy",
            window,
            cx,
        );
        let color_input = self.input(
            "custom_preset_color",
            self.custom_preset_color_edit.clone(),
            "#FF6600",
            window,
            cx,
        );
        let desc_input = self.input(
            "custom_preset_desc",
            self.custom_preset_desc_edit.clone(),
            "Quand (ex. Déploiement en cours)",
            window,
            cx,
        );

        let mut list_row = h_flex().w_full().flex_wrap().items_center().gap(px(5.));
        for (idx, preset) in self.config.rgb_custom_presets.iter().enumerate() {
            let trigger_name = preset.name.clone();
            let delete_name = preset.name.clone();
            let selected = shared
                .active_signal
                .as_ref()
                .is_some_and(|sig| sig.id == preset.name);
            list_row = list_row.child(
                h_flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        color_chip(
                            ("custom-sig-test", idx),
                            preset.display_label(),
                            preset.color,
                            selected,
                            pal,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.trigger_test_signal(&trigger_name, cx);
                        })),
                    )
                    .child(
                        control_button(("custom-sig-del", idx))
                            .ghost()
                            .icon(icon("x"))
                            .tooltip(format!("Supprimer « {} »", preset.name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_custom_preset(delete_name.clone(), cx);
                            })),
                    ),
            );
        }

        let mut effect_row = h_flex().w_full().flex_wrap().items_center().gap(px(4.));
        for (idx, (eff, label)) in [
            (crate::model::SignalEffect::Solid, "Fixe"),
            (crate::model::SignalEffect::Blink, "Clignote"),
            (crate::model::SignalEffect::Flash, "Flash"),
            (crate::model::SignalEffect::Pulse, "Pulse"),
            (crate::model::SignalEffect::Wave, "Vague"),
        ]
        .iter()
        .enumerate()
        {
            let eff = *eff;
            effect_row = effect_row.child(
                chip(
                    ("custom-sig-eff", idx),
                    *label,
                    self.custom_preset_effect == eff,
                    pal,
                )
                .h(px(22.))
                .px(px(7.))
                .text_size(px(11.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_custom_preset_effect(eff, cx);
                })),
            );
        }

        let mut box_col = v_flex()
            .w_full()
            .gap(px(6.))
            .child(muted(
                "Préréglages personnalisés (exposés dans GET /api/v1/rgb/capabilities)",
                pal,
            ));
        if self.config.rgb_custom_presets.is_empty() {
            box_col = box_col.child(muted(
                "Aucun préréglage personnalisé. Ajoutez-en ici ou via POST /api/v1/rgb/presets.",
                pal,
            ));
        } else {
            box_col = box_col.child(list_row);
        }
        box_col
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(div().w(px(120.)).child(control_input(&name_input)))
                    .child(div().w(px(96.)).child(control_input(&color_input)))
                    .child(div().flex_1().min_w(px(160.)).child(control_input(&desc_input)))
                    .child(
                        control_button("custom-sig-add")
                            .outline()
                            .icon(icon("plus"))
                            .label("Ajouter")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_custom_preset(window, cx);
                            })),
                    ),
            )
            .child(effect_row)
    }

    #[inline(never)]
    fn lighting_automations_box(
        &mut self,
        shared: &SharedState,
        pal: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let hk_clear_input = self.input(
            "hotkey_clear",
            self.hotkey_clear_edit.clone(),
            "Ctrl+Alt+Backspace",
            window,
            cx,
        );
        let pomo_row = match shared.pomodoro {
            Some(pomo) => {
                let phase_lbl = match pomo.phase {
                    crate::engine::PomodoroPhase::Work => "Travail",
                    crate::engine::PomodoroPhase::Break => "Pause",
                };
                let mins = pomo.remaining_secs / 60;
                let secs = pomo.remaining_secs % 60;
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(badge(
                        cx,
                        format!("{phase_lbl} · {mins:02}:{secs:02}"),
                        Tone::Accent,
                    ))
                    .child(
                        control_button("pomo-stop")
                            .outline()
                            .label("Stop")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.engine.send(crate::engine::Command::StopPomodoro);
                                cx.notify();
                            })),
                    )
            }
            None => h_flex()
                .items_center()
                .gap(px(4.))
                .child(muted("Pomodoro :", pal))
                .child(
                    chip("pomo-25", "25/5", false, pal).on_click(cx.listener(|this, _, _, cx| {
                        this.engine.send(crate::engine::Command::StartPomodoro {
                            work_mins: 25,
                            break_mins: 5,
                        });
                        cx.notify();
                    })),
                )
                .child(
                    chip("pomo-50", "50/10", false, pal).on_click(cx.listener(|this, _, _, cx| {
                        this.engine.send(crate::engine::Command::StartPomodoro {
                            work_mins: 50,
                            break_mins: 10,
                        });
                        cx.notify();
                    })),
                ),
        };
        v_flex()
            .w_full()
            .gap(px(6.))
            .child(muted("Automatisations intelligentes & raccourcis", pal))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(
                        toggle("rgb-mic-mute", self.config.rgb_mic_mute_enabled)
                            .label("Micro muté (Windows / WASAPI)")
                            .accessibility_label("Afficher la souris en rouge quand le micro est coupé")
                            .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                                this.set_rgb_mic_mute_enabled(checked, cx);
                            })),
                    )
                    .when(shared.mic_muted == Some(true), |this| {
                        this.child(badge(cx, "MICRO COUPÉ", Tone::Danger))
                    })
                    .child(
                        toggle("rgb-bat-alerts", self.config.rgb_battery_alerts)
                            .label("Alertes batterie LED")
                            .accessibility_label("Flasher les LEDs à batterie faible ou 100 pour cent")
                            .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                                this.set_rgb_battery_alerts(checked, cx);
                            })),
                    )
                    .child(pomo_row),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        toggle("hk-enabled", self.config.global_hotkeys_enabled)
                            .label("Raccourci effacer signal")
                            .accessibility_label("Activer le raccourci global pour effacer un signal")
                            .on_click(Self::on_switch(cx, |this, checked, _, cx| {
                                this.set_global_hotkeys_enabled(checked, cx);
                            })),
                    )
                    .child(div().w(px(165.)).child(control_input(&hk_clear_input)))
                    .child(
                        control_button("hk-apply")
                            .outline()
                            .label("Appliquer")
                            .on_click(cx.listener(|this, _, _, cx| this.apply_hotkeys(cx))),
                    ),
            )
    }

    #[inline(never)]
    fn lighting_snippet_box(
        &self,
        id_str: &'static str,
        title: &'static str,
        code: String,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let to_copy = code.clone();
        v_flex()
            .w_full()
            .gap(px(4.))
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
                    .child(muted(title, pal))
                    .child(
                        control_button(id_str)
                            .ghost()
                            .icon(icon("copy"))
                            .label("Copier")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_snippet(title, to_copy.clone(), cx);
                            })),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .font_family(widgets::MONO)
                    .text_size(px(11.))
                    .text_color(pal.text_primary)
                    .child(code),
            )
    }

    #[inline(never)]
    fn lighting_signal_banner(
        &self,
        shared: &SharedState,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let sig = shared.active_signal.as_ref()?;
        let rem = sig
            .remaining_ms
            .map(|ms| format!(" · {:.1} s", ms as f32 / 1000.0))
            .unwrap_or_default();
        Some(
            div()
                .w_full()
                .flex_shrink_0()
                .px(px(12.))
                .py(px(6.))
                .rounded(pal.control_radius)
                .border_1()
                .border_color(rgb(color_u32(sig.color)).opacity(0.65))
                .bg(rgb(color_u32(sig.color)).opacity(0.14))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .size(px(9.))
                                .rounded_full()
                                .bg(rgb(color_u32(sig.color))),
                        )
                        .child(
                            div()
                                .text_body()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pal.text_primary)
                                .child(format!("Signal actif : {}", sig.label)),
                        )
                        .child(muted(
                            format!("source {} · {}{}", sig.source, sig.effect.label(), rem),
                            pal,
                        ))
                        .child(div().flex_1())
                        .child(
                            control_button("sig-banner-clear")
                                .outline()
                                .icon(icon("x"))
                                .label("Effacer le signal")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_rgb_signal(cx);
                                })),
                        ),
                ),
        )
    }

    #[inline(never)]
    fn lighting_preview_card(
        &self,
        shared: &SharedState,
        snap: &logi_hid::DeviceSnapshot,
        setting: &RgbSetting,
        pal: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let preview_leds =
            preview_leds_for_setting(setting, snap.rgb.as_ref().and_then(|r| r.live_leds));
        let is_freestyle = !self.rgb_tab_api && setting.mode == RgbMode::Freestyle;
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
            .bg(theme::surface_inset())
            .overflow_hidden()
            .child(mouse);

        for (idx, (lx, ly)) in LED_POSITIONS.iter().enumerate() {
            let color = preview_leds[idx];
            let selected = is_freestyle && self.rgb_selected_leds[idx];
            let lit_hex = color_u32(color);
            let outer_size = if selected { 22. } else { 18. };
            let dot = div()
                .id(("rgb-led-pin", idx))
                .absolute()
                .left(px(lx - outer_size / 2.))
                .top(px(ly - outer_size / 2.))
                .flex()
                .items_center()
                .justify_center()
                .size(px(outer_size))
                .rounded_full()
                .border_2()
                .border_color(if selected {
                    gpui::Hsla::white()
                } else {
                    gpui::Hsla::white().opacity(0.65)
                })
                .bg(rgb(lit_hex))
                .when(is_freestyle, |this| {
                    this.cursor_pointer().on_click(
                        cx.listener(move |this, _, _, cx| this.freestyle_click_led(idx, cx)),
                    )
                });
            stage = stage.child(dot);
        }

        let mode_summary = if let Some(sig) = &shared.active_signal {
            format!("Signal externe · {} ({})", sig.label, sig.effect.label())
        } else if self.rgb_tab_api {
            "API locale · signaux externes".to_string()
        } else {
            match setting.mode {
                RgbMode::Presets => format!("Préréglages · {}", setting.preset.label()),
                RgbMode::Freestyle => {
                    if self.rgb_freestyle_brush {
                        "Freestyle · mode pinceau".to_string()
                    } else {
                        "Freestyle · mode sélection".to_string()
                    }
                }
                RgbMode::Animations => format!("Animation · {}", setting.animation.label()),
            }
        };
        let status_line = if shared.active_signal.is_some() {
            format!("{mode_summary} · prioritaire")
        } else if setting.enabled {
            format!("{mode_summary} · actif")
        } else {
            format!("{mode_summary} · firmware")
        };

        let mode_badge_label = if shared.active_signal.is_some() {
            "Signal actif"
        } else if self.rgb_tab_api {
            "API"
        } else {
            match setting.mode {
                RgbMode::Presets => "Préréglages",
                RgbMode::Freestyle => "Freestyle",
                RgbMode::Animations => "Animations",
            }
        };
        let mode_badge_tone = if shared.active_signal.is_some() {
            Tone::Warning
        } else {
            Tone::Info
        };
        let mut led_strip = h_flex()
            .w(px(STAGE_W))
            .h(px(20.))
            .px(px(5.))
            .py(px(4.))
            .gap(px(4.))
            .rounded(pal.control_radius)
            .border_1()
            .border_color(pal.border)
            .bg(theme::surface_inset());
        for (idx, color) in preview_leds.iter().enumerate() {
            let selected = is_freestyle && self.rgb_selected_leds[idx];
            led_strip = led_strip.child(
                div()
                    .id(("rgb-strip-seg", idx))
                    .flex_1()
                    .h_full()
                    .rounded(px(3.))
                    .border_1()
                    .border_color(if selected {
                        gpui::Hsla::white()
                    } else {
                        gpui::Hsla::white().opacity(0.18)
                    })
                    .bg(rgb(color_u32(*color)))
                    .when(is_freestyle, |this| {
                        this.cursor_pointer().on_click(
                            cx.listener(move |this, _, _, cx| this.freestyle_click_led(idx, cx)),
                        )
                    }),
            );
        }

        v_flex()
            .w(px(STAGE_W + 24.))
            .flex_shrink_0()
            .child(panel_header(
                pal,
                "Aperçu G502 X PLUS",
                "mouse",
                Some(badge(cx, mode_badge_label, mode_badge_tone).into_any_element()),
                v_flex()
                    .w_full()
                    .items_center()
                    .gap(px(7.))
                    .child(stage)
                    .child(led_strip)
                    .child(muted(status_line, pal)),
            ))
    }
}
