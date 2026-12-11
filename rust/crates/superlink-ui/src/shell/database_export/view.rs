use super::*;
use widgets::*;

impl SuperLinkApp {
    pub(in crate::shell) fn database_export_panel(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.database_export.open {
            return None;
        }
        let draft = self.database_export.draft.as_ref()?;
        let theme = self.theme;
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000044))
                .child(
                    div()
                        .id("export-workbench")
                        .w(gpui::relative(0.94))
                        .max_w(px(1080.))
                        .h(gpui::relative(0.90))
                        .max_h(px(780.))
                        .min_h(px(0.))
                        .flex()
                        .flex_col()
                        .rounded(px(FRAME_RADIUS))
                        .overflow_hidden()
                        .shadow_lg()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.canvas)
                        .text_color(theme.text)
                        .tab_group()
                        .track_focus(self.database_export.focus.as_ref().expect("export focus"))
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            match event.keystroke.key.as_str() {
                                "escape" => this.close_export(window, cx),
                                "tab" => {
                                    if event.keystroke.modifiers.shift {
                                        window.focus_prev();
                                    } else {
                                        window.focus_next();
                                    }
                                }
                                _ => {}
                            }
                            cx.stop_propagation();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .px_5()
                                .py_3()
                                .flex_shrink_0()
                                .bg(theme.surface)
                                .rounded_t(px(INNER_FRAME_RADIUS))
                                .border_b_1()
                                .border_color(theme.border)
                                .child(
                                    div()
                                        .size(px(36.))
                                        .rounded(px(CONTROL_RADIUS))
                                        .bg(theme.accent_soft)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icons::icon(
                                            "shell/file-code.svg",
                                            19.,
                                            theme.accent,
                                        )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_weight(crate::ui_typography::weight(
                                                    FontWeight::SEMIBOLD,
                                                ))
                                                .child(text(
                                                    if draft.table.is_some() {
                                                        "表导出工作台"
                                                    } else {
                                                        "数据库导出工作台"
                                                    },
                                                    17.,
                                                    theme.text,
                                                )),
                                        )
                                        .child(text(
                                            "配置导出内容，查看任务进度与最近记录。",
                                            12.,
                                            theme.muted,
                                        )),
                                )
                                .child(self.export_action(
                                    "export-close",
                                    if self.database_export.active.is_some() {
                                        "收起"
                                    } else {
                                        "关闭"
                                    },
                                    true,
                                    |this, window, cx| this.close_export(window, cx),
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_h(px(0.))
                                .child(self.export_config(cx))
                                .child(
                                    div()
                                        .id("export-results-scroll")
                                        .flex_1()
                                        .min_w(px(0.))
                                        .min_h(px(0.))
                                        .overflow_y_scroll()
                                        .p_5()
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w(px(0.))
                                                .flex()
                                                .flex_col()
                                                .gap_4()
                                                .child(self.export_progress(cx))
                                                .child(self.export_history(cx)),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}
