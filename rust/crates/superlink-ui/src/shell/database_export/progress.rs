use super::*;
use widgets::*;

impl SuperLinkApp {
    pub(super) fn export_progress(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let ui = &self.database_export;
        if ui.active.is_none() && ui.last.is_none() {
            return self.export_ready();
        }
        let draft = ui.draft.as_ref().expect("export draft");
        let active = ui.active.as_ref();
        let last = ui.last.as_ref();
        let state = active
            .map(|t| t.progress.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .or_else(|| last.map(|r| r.progress.clone()))
            .unwrap_or_default();
        let status = if let Some(task) = active {
            if task.cancelling {
                "正在取消"
            } else {
                "导出中"
            }
        } else if let Some(record) = last {
            record.outcome.label()
        } else if ui.choosing {
            "选择文件"
        } else {
            "待开始"
        };
        let color = match last.map(|r| r.outcome) {
            Some(Outcome::Failed) if active.is_none() => theme.danger,
            Some(Outcome::Success) if active.is_none() => theme.success,
            _ => theme.accent,
        };
        let elapsed = active
            .map(|t| t.clock.elapsed())
            .or_else(|| last.map(|r| r.elapsed));
        let started = active
            .map(|t| t.started)
            .or_else(|| last.map(|r| r.started));
        let path = active
            .map(|t| t.path.clone())
            .or_else(|| last.map(|r| r.path.clone()));
        let target = active
            .map(|t| t.draft.target())
            .or_else(|| last.map(|r| r.database.clone()))
            .unwrap_or_else(|| draft.target());
        let phase = if let Some(task) = active {
            if task.cancelling {
                "正在取消并清理临时文件…".to_string()
            } else {
                state.phase.clone()
            }
        } else if let Some(record) = last {
            record.error.clone().unwrap_or_else(|| {
                if record.outcome == Outcome::Success {
                    "文件已完整写入。".into()
                } else {
                    "任务已取消，未发布不完整文件。".into()
                }
            })
        } else {
            "点击开始导出，选择输出文件后执行。".into()
        };
        let mut body = div()
            .w_full()
            .min_w(px(0.))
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
                            .min_w(px(160.))
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .child(text(format!("导出 {target}"), 17., theme.text)),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(theme.button)
                            .child(text(status, 12., color)),
                    ),
            )
            .child(text(
                phase,
                13.,
                if last.is_some_and(|r| r.outcome == Outcome::Failed) && active.is_none() {
                    theme.danger
                } else {
                    theme.muted
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_4()
                    .child(detail(
                        "导出耗时",
                        elapsed
                            .map(|d| duration(d.as_secs()))
                            .unwrap_or_else(|| "—".into()),
                        theme,
                    ))
                    .child(detail(
                        "开始时间",
                        started
                            .map(|t| t.format("%m-%d %H:%M:%S").to_string())
                            .unwrap_or_else(|| "—".into()),
                        theme,
                    ))
                    .child(detail(
                        "导出范围",
                        if state.total > 0 || state.done {
                            format!("{} 张表", state.total)
                        } else {
                            "尚未读取表统计".into()
                        },
                        theme,
                    )),
            )
            .child(
                div().h(px(7.)).rounded_full().bg(theme.button).child(
                    div()
                        .h(px(7.))
                        .rounded_full()
                        .bg(color)
                        .w(gpui::relative(state.fraction() as f32)),
                ),
            )
            .child(text(
                if active.is_some() || last.is_some() {
                    format!(
                        "已完成 {}/{} 张表 · {} 行 · {:.1} MiB",
                        state.completed_tables,
                        state.total,
                        state.rows,
                        state.bytes as f64 / 1048576.
                    )
                } else {
                    "尚未开始导出".into()
                },
                12.,
                theme.muted,
            ));
        if !state.table.is_empty() && active.is_some() {
            body = body.child(text(
                format!("当前表：{} · {} 行", state.table, state.table_rows),
                12.,
                theme.muted,
            ));
        }
        let task_format = active
            .map(|t| t.draft.format)
            .or_else(|| last.map(|r| r.format))
            .unwrap_or(draft.format);
        let task_mode = active
            .map(|t| t.draft.mode)
            .or_else(|| last.map(|r| r.mode))
            .unwrap_or(draft.mode);
        body = body.child(detail(
            "导出内容",
            format!(
                "{} · {}",
                if task_format == Format::InsertSql {
                    mode_name(task_mode)
                } else {
                    "表数据"
                },
                format_name(task_format)
            ),
            theme,
        ));
        if let Some(path) = path {
            let value = path.display().to_string();
            let copy = value.clone();
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded(px(CONTROL_RADIUS))
                    .bg(theme.canvas)
                    .child(text("输出路径", 11., theme.muted))
                    .child(
                        div()
                            .id("export-output-path")
                            .overflow_x_scroll()
                            .child(text(value, 12., theme.text)),
                    )
                    .child(div().flex().child(self.export_action(
                        "export-copy-path",
                        "复制路径",
                        true,
                        move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                        },
                        cx,
                    ))),
            );
        }
        if let Some(task) = active {
            body = body.child(div().flex().justify_end().child(self.export_action(
                "export-cancel",
                if task.cancelling {
                    "正在取消…"
                } else {
                    "取消导出"
                },
                !task.cancelling,
                |this, _, cx| this.cancel_database_export(cx),
                cx,
            )));
        }
        section("当前任务", body.into_any_element(), theme)
    }
}
fn duration(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}
