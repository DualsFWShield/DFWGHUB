//! Onglet « Journal » : derniers événements du moteur, du plus récent au plus ancien.

use gpui::{
    AnyElement, Context, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px,
};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use super::theme::{self, Typography as _};
use super::widgets::{self, Tone, badge, chip, panel_header};
use super::{GHubApp, level_tone};
use crate::engine::{LogLevel, SharedState};

impl GHubApp {
    pub(super) fn log_view(
        &mut self,
        shared: &SharedState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = theme::palette(cx);
        let mut filters = h_flex().flex_shrink_0().items_center().gap(px(5.));
        for (idx, (filter, label)) in [
            (None, "Tous"),
            (Some(LogLevel::Ok), "OK"),
            (Some(LogLevel::Info), "Info"),
            (Some(LogLevel::Warn), "Avert."),
            (Some(LogLevel::Error), "Erreur"),
        ]
        .iter()
        .enumerate()
        {
            let selected = self.log_filter == *filter;
            let target = *filter;
            filters = filters.child(
                chip(("log-filter", idx), *label, selected, pal).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.log_filter = target;
                        cx.notify();
                    },
                )),
            );
        }

        let header = h_flex()
            .flex_shrink_0()
            .w_full()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                h_flex()
                    .items_baseline()
                    .gap_3()
                    .child(self.view_title("Journal", pal))
                    .child(widgets::muted(
                        format!("{} / 400 max", shared.logs.len()),
                        pal,
                    )),
            )
            .child(filters);

        let filtered: Vec<_> = shared
            .logs
            .iter()
            .rev()
            .filter(|entry| self.log_filter.is_none_or(|f| f == entry.level))
            .collect();
        let count_badge = badge(cx, format!("{} affichée(s)", filtered.len()), Tone::Info);

        let content: AnyElement = if filtered.is_empty() {
            widgets::muted(
                if shared.logs.is_empty() {
                    "Aucun événement pour le moment."
                } else {
                    "Aucune entrée ne correspond au filtre sélectionné."
                },
                pal,
            )
            .into_any_element()
        } else {
            let mut list = v_flex().w_full().gap(px(2.));
            for (index, entry) in filtered.iter().enumerate() {
                list = list.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_3()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(pal.control_radius)
                        .when(index % 2 == 1, |this| this.bg(pal.muted.opacity(0.6)))
                        .child(
                            div()
                                .flex_shrink_0()
                                .font_family(widgets::MONO)
                                .text_caption()
                                .text_color(pal.text_muted)
                                .child(entry.time.clone()),
                        )
                        .child(
                            h_flex()
                                .w(px(68.))
                                .flex_shrink_0()
                                .justify_start()
                                .child(badge(cx, entry.level.label(), level_tone(entry.level))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_body()
                                .text_color(pal.text_primary)
                                .child(entry.message.clone()),
                        ),
                );
            }
            list.into_any_element()
        };

        v_flex()
            .size_full()
            .gap_3()
            .child(header)
            .child(Self::scroll_area(
                "scroll-log",
                panel_header(
                    pal,
                    "Événements",
                    "scroll-text",
                    Some(count_badge.into_any_element()),
                    content,
                ),
            ))
            .into_any_element()
    }
}
