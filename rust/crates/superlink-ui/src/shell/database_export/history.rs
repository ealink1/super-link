use super::*;
use widgets::*;

impl SuperLinkApp {
    pub(super) fn export_history(&self, _cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let ui = &self.database_export;
        let history = ui.last.iter().chain(ui.history.iter());
        let count = history.clone().count();
        let mut body = div().w_full().min_w(px(0.)).flex().flex_col().gap_3();
        if count == 0 {
            body = body.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(36.))
                            .flex_shrink_0()
                            .rounded(px(CONTROL_RADIUS))
                            .bg(theme.canvas)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon("superlink/history.svg", 19., theme.muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(text("还没有导出记录", 13., theme.text))
                            .child(text(
                                "完成导出后，可以在这里查看结果和保存路径。",
                                12.,
                                theme.muted,
                            )),
                    ),
            );
        } else {
            body = body.child(text(
                format!("本次运行 · 最近 {} 条", count),
                12.,
                theme.muted,
            ));
        }
        for record in history {
            let color = match record.outcome {
                Outcome::Success => theme.success,
                Outcome::Failed => theme.danger,
                _ => theme.muted,
            };
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(150.))
                                    .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                                    .child(text(record.database.clone(), 13., theme.text)),
                            )
                            .child(text(record.outcome.label(), 12., color)),
                    )
                    .child(text(
                        format!(
                            "{} · {} · {} · {} · {} 秒",
                            record.connection,
                            if record.format == Format::InsertSql {
                                mode_name(record.mode)
                            } else {
                                "表数据"
                            },
                            format_name(record.format),
                            record.started.format("%m-%d %H:%M"),
                            record.elapsed.as_secs()
                        ),
                        12.,
                        theme.muted,
                    ))
                    .child(text(
                        format!(
                            "{} 个对象 · {} 行",
                            record.progress.completed_tables, record.progress.rows
                        ),
                        12.,
                        theme.muted,
                    ))
                    .child(div().w_full().truncate().child(text(
                        record.path.display().to_string(),
                        12.,
                        theme.muted,
                    )))
                    .children(
                        record.error.as_ref().map(|e| {
                            text(e.chars().take(240).collect::<String>(), 12., theme.danger)
                        }),
                    ),
            );
        }
        body.into_any_element()
    }
}
