use super::*;
use superlink_app::database_export::{supports_database_context, supports_drop_existing};
use widgets::*;

impl SuperLinkApp {
    pub(super) fn export_config(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let draft = self.database_export.draft.as_ref().expect("export draft");
        let busy = self.database_export.busy();
        let target = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pb_1()
                    .child(
                        div()
                            .size(px(34.))
                            .flex_shrink_0()
                            .rounded(px(CONTROL_RADIUS))
                            .bg(theme.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon("superlink/database.svg", 17., theme.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                    .child(text(
                                        draft
                                            .table
                                            .as_deref()
                                            .unwrap_or(&draft.database)
                                            .to_owned(),
                                        15.,
                                        theme.text,
                                    )),
                            )
                            .child(text(
                                if draft.table.is_some() {
                                    "数据表"
                                } else {
                                    "数据库"
                                },
                                11.,
                                theme.muted,
                            )),
                    ),
            )
            .child(config_row("连接", draft.profile.name.clone(), theme))
            .children(
                draft
                    .table
                    .as_ref()
                    .map(|_| config_row("数据库", draft.database.clone(), theme)),
            )
            .child(config_row(
                "Host",
                if draft.profile.config.host.is_empty() {
                    "本地文件".into()
                } else {
                    draft.profile.config.host.clone()
                },
                theme,
            ));
        let mut body = div()
            .w_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_4()
            .child(config_section("导出目标", target.into_any_element(), theme));
        let mut modes = div().w_full().flex().flex_wrap().gap_2();
        for (index, mode) in [Mode::Structure, Mode::StructureAndData]
            .into_iter()
            .enumerate()
        {
            let active = mode == draft.mode;
            let label = if mode == Mode::StructureAndData && draft.table.is_some() {
                "表数据"
            } else {
                mode_name(mode)
            };
            modes = modes.child(
                div()
                    .id(("export-mode", index))
                    .w(gpui::relative(0.48))
                    .min_w(px(110.))
                    .flex_grow()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(CONTROL_RADIUS))
                    .border_1()
                    .border_color(if active { theme.accent } else { theme.border })
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        theme.surface
                    })
                    .opacity(if busy { 0.5 } else { 1. })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(if active { theme.accent } else { theme.border })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .children(active.then(|| {
                                        div().size(px(6.)).rounded_full().bg(theme.accent)
                                    })),
                            )
                            .child(text(
                                label,
                                12.,
                                if active { theme.accent } else { theme.text },
                            )),
                    )
                    .child(text(
                        if mode == Mode::Structure {
                            "不包含表数据"
                        } else {
                            "包含完整数据"
                        },
                        11.,
                        theme.muted,
                    ))
                    .when(!busy, |s| {
                        s.cursor_pointer()
                            .tab_index(0)
                            .focus(move |s| s.border_color(theme.accent))
                            .hover(move |s| s.border_color(theme.accent))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.select_export_mode(mode, cx)))
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                        if activation(event) {
                            this.select_export_mode(mode, cx);
                            cx.stop_propagation();
                        }
                    })),
            );
        }
        let mut content = div().w_full().flex().flex_col().gap_3().child(modes);
        if draft.table.is_some() && draft.mode == Mode::StructureAndData {
            let mut formats = div().w_full().flex().flex_wrap().gap_2();
            for (index, format) in Format::ALL.into_iter().enumerate() {
                let active = format == draft.format;
                formats =
                    formats.child(
                        div()
                            .id(("table-export-format", index))
                            .w(gpui::relative(0.48))
                            .flex_grow()
                            .px_3()
                            .py_2()
                            .rounded(px(CONTROL_RADIUS))
                            .border_1()
                            .border_color(if active { theme.accent } else { theme.border })
                            .bg(if active {
                                theme.accent_soft
                            } else {
                                theme.surface
                            })
                            .opacity(if busy { 0.5 } else { 1. })
                            .child(text(
                                format_name(format),
                                12.,
                                if active { theme.accent } else { theme.text },
                            ))
                            .when(!busy, |s| {
                                s.cursor_pointer()
                                    .tab_index(0)
                                    .focus(move |s| s.border_color(theme.accent))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_export_format(format, cx)
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, _, cx| {
                                    if activation(event) {
                                        this.select_export_format(format, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                    );
            }
            content = content
                .child(text("文件格式", 12., theme.muted))
                .child(formats)
                .child(text(
                    if draft.format == Format::InsertSql {
                        "SQL 文件包含结构和完整数据。"
                    } else {
                        "导出完整表数据，不受查询行数上限限制。"
                    },
                    12.,
                    theme.muted,
                ));
        } else {
            content = content.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(theme.canvas)
                    .child(icons::icon("shell/file-code.svg", 15., theme.muted))
                    .child(text("SQL 文件", 12., theme.text))
                    .child(div().flex_1())
                    .child(text("固定格式", 11., theme.muted)),
            );
        }
        body = body.child(config_section(
            "导出内容",
            content.into_any_element(),
            theme,
        ));
        if draft.format == Format::InsertSql {
            let context = supports_database_context(draft.profile.sql_dialect());
            let drop = supports_drop_existing(draft.profile.sql_dialect());
            let options = div()
                .w_full()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(self.export_toggle(
                            true,
                            draft.options.include_database_context,
                            context && !busy,
                            "包含数据库上下文",
                            cx,
                        ))
                        .child(text(
                            if !context {
                                "此数据库不支持创建并切换数据库。"
                            } else if draft.options.include_database_context {
                                "写入 CREATE DATABASE 和 USE，导入时切换到原数据库。"
                            } else {
                                "导入前先选择目标数据库。"
                            },
                            12.,
                            theme.muted,
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(self.export_toggle(
                            false,
                            draft.options.drop_existing,
                            drop && !busy,
                            "建表前添加 DROP IF EXISTS",
                            cx,
                        ))
                        .child(text(
                            if !drop {
                                "此数据库暂不提供条件删表语句。"
                            } else if draft.options.drop_existing {
                                "导入时会删除同名表及其数据。"
                            } else {
                                "遇到同名表时保留原表。"
                            },
                            12.,
                            if draft.options.drop_existing {
                                theme.warning_text
                            } else {
                                theme.muted
                            },
                        )),
                );
            body = body.child(config_section(
                "SQL 选项",
                options.into_any_element(),
                theme,
            ));
        }
        if let Some(error) = &self.database_export.error {
            body = body.child(text(error.clone(), 13., theme.danger));
        }
        div()
            .w(px(320.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .min_h(px(0.))
            .bg(theme.surface)
            .rounded_bl(px(INNER_FRAME_RADIUS))
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("export-config-scroll")
                    .w_full()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p_5()
                    .child(body),
            )
            .child(
                div()
                    .w_full()
                    .p_4()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .rounded_bl(px(INNER_FRAME_RADIUS))
                    .child(self.export_action(
                        "export-start",
                        if self.database_export.choosing {
                            "正在选择文件…"
                        } else {
                            "开始导出"
                        },
                        !busy,
                        |this, _, cx| this.begin_database_export(cx),
                        cx,
                    )),
            )
            .into_any_element()
    }
}
