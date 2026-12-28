//! Onglet « Journal » : derniers événements du moteur, du plus récent au plus ancien.

use gpui::{AnyElement, Context, IntoElement, ParentElement as _, Styled as _, div, px};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;

use super::theme::{self, Typography as _};
use super::widgets;
use super::{GHubApp, level_color};
use crate::engine::SharedState;

impl GHubApp {
    pub(super) fn log_view(
        &mut self,
        shared: &SharedState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pal = theme::palette(cx);
        let header = h_flex()
            .flex_shrink_0()
            .w_full()
            .items_baseline()
            .gap_3()
            .child(self.view_title("Journal", pal))
            .child(widgets::muted(
                format!(
                    "{} entrée(s) — les 400 dernières, de la plus récente à la plus ancienne",
                    shared.logs.len()
                ),
                pal,
            ));

        let content: AnyElement = if shared.logs.is_empty() {
            widgets::muted("Aucun événement pour le moment.", pal).into_any_element()
        } else {
            let mut list = v_flex().w_full().gap(px(2.));
            for (index, entry) in shared.logs.iter().rev().enumerate() {
                list = list.child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap_3()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(pal.control_radius)
                        .when(index % 2 == 1, |this| this.bg(pal.muted))
                        .child(
                            div()
                                .flex_shrink_0()
                                .font_family(widgets::MONO)
                                .text_caption()
                                .text_color(pal.text_muted)
                                .child(entry.time.clone()),
                        )
                        .child(
                            div()
                                .w(px(56.))
                                .flex_shrink_0()
                                .font_family(widgets::MONO)
                                .text_caption()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(level_color(cx, entry.level))
                                .child(entry.level.label()),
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
                widgets::panel(pal, "Événements", "scroll-text", content),
            ))
            .into_any_element()
    }
}
