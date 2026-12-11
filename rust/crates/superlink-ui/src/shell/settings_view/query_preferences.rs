use super::appearance::selection_mark;
use super::*;

impl SuperLinkApp {
    pub(super) fn query_preferences(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let current = self.settings.row_limit();
        let limits = [
            (1_000, "1,000", "轻量浏览"),
            (5_000, "5,000", "日常查询"),
            (20_000, "20,000", "更多结果"),
        ];
        let limit_choices =
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(limits.into_iter().enumerate().map(
                    |(index, (limit, label, description))| {
                        let active = current == limit;
                        div()
                            .id(SharedString::from(format!("row-limit-{limit}")))
                            .tab_index(index as isize)
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(160.))
                            .gap_2()
                            .p_4()
                            .rounded_lg()
                            .border_2()
                            .border_color(if active {
                                theme.accent
                            } else {
                                theme.border.opacity(0.65)
                            })
                            .bg(if active {
                                theme.accent_soft
                            } else {
                                theme.surface
                            })
                            .cursor_pointer()
                            .hover(move |style| style.border_color(theme.accent.opacity(0.65)))
                            .focus(move |style| style.border_color(theme.accent).bg(theme.button))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(crate::ui_typography::size(20.))
                                            .font_weight(crate::ui_typography::weight(
                                                FontWeight::SEMIBOLD,
                                            ))
                                            .text_color(theme.text)
                                            .child(label),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(crate::ui_typography::size(12.))
                                            .text_color(theme.muted)
                                            .child("行"),
                                    )
                                    .child(selection_mark(active, theme)),
                            )
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(12.))
                                    .text_color(theme.muted)
                                    .child(description),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings.set_row_limit(limit);
                                this.query_page.update(cx, |_, cx| cx.notify());
                                cx.notify();
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, _, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                        this.settings.set_row_limit(limit);
                                        this.query_page.update(cx, |_, cx| cx.notify());
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                },
                            ))
                    },
                ));
        div()
            .id("sql-query-preferences")
            .w_full()
            .max_w(px(880.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_4()
            .tab_group()
            .child(
                self.settings_panel(
                    "查询结果",
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(crate::ui_typography::size(13.))
                                        .text_color(theme.text)
                                        .child("结果行数上限"),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .rounded_md()
                                        .bg(theme.button)
                                        .text_size(crate::ui_typography::size(11.))
                                        .text_color(theme.muted)
                                        .child(format!("当前 {current} 行")),
                                ),
                        )
                        .child(limit_choices)
                        .child(self.settings_label(
                            "限制每次查询加载的结果数量，可在查询工具栏调整。完整导出不受此限制。",
                        ))
                        .into_any_element(),
                ),
            )
            .into_any_element()
    }
}
