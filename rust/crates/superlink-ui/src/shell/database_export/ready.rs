use super::*;
use widgets::*;

impl SuperLinkApp {
    pub(super) fn export_ready(&self) -> AnyElement {
        let theme = self.theme;
        let draft = self.database_export.draft.as_ref().expect("export draft");
        let choosing = self.database_export.choosing;
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(48.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(CONTROL_RADIUS))
                            .bg(theme.accent_soft)
                            .child(icons::icon("shell/file-code.svg", 24., theme.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                    .child(text(draft.target(), 20., theme.text)),
                            )
                            .child(text(
                                if draft.table.is_some() {
                                    "仅导出当前选中的数据表"
                                } else {
                                    "导出当前数据库中的全部数据表"
                                },
                                12.,
                                theme.muted,
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .p_4()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(theme.canvas)
                    .child(detail(
                        "导出内容",
                        if draft.format == Format::InsertSql {
                            mode_name(draft.mode)
                        } else {
                            "表数据"
                        },
                        theme,
                    ))
                    .child(detail("输出格式", format_name(draft.format), theme)),
            );
        if draft.format == Format::InsertSql && draft.options.drop_existing {
            body = body.child(text(
                "已启用 DROP：导入时会删除目标端的同名表。",
                12.,
                theme.warning_text,
            ));
        }
        body = body.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(icons::icon("shell/folder.svg", 15., theme.muted))
                .child(text(
                    if choosing {
                        "正在选择输出文件…"
                    } else {
                        "点击左下方「开始导出」，选择文件保存位置。"
                    },
                    12.,
                    theme.muted,
                )),
        );
        div()
            .w_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_5()
            .p_5()
            .rounded(px(FRAME_RADIUS))
            .border_1()
            .border_color(theme.border.opacity(0.65))
            .bg(theme.surface)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .child(text("导出预览", 14., theme.text)),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(theme.accent_soft)
                            .child(text(
                                if choosing {
                                    "选择文件"
                                } else {
                                    "待开始"
                                },
                                11.,
                                theme.accent,
                            )),
                    ),
            )
            .child(body)
            .into_any_element()
    }
}
