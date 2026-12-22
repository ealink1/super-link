use super::*;
impl SuperLinkApp {
    pub(super) fn task_count(&self, cx: &App) -> usize {
        self.query_page.read(cx).task_count()
            + usize::from(
                self.database_export.active.is_some()
                    || self.database_export.script_cancel().is_some(),
            )
            + usize::from(
                self.workbench
                    .as_ref()
                    .is_some_and(|b| b.loading || b.ddl_loading),
            )
    }
    pub(super) fn task_rows(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let page = self.query_page.read(cx);
        let mut rows = Vec::new();
        let term = self.palette.search.read(cx).text().to_lowercase();
        let script = self.database_export.script_cancel().is_some();
        if (self.database_export.active.is_some() || script)
            && (if script {
                "运行外部 SQL 导入"
            } else {
                "数据库导出"
            })
            .to_lowercase()
            .contains(&term)
        {
            rows.push(
                div()
                    .id("view-export")
                    .p_3()
                    .cursor_pointer()
                    .text_color(theme.accent)
                    .child(if script {
                        "运行外部 SQL  ·  查看进度与取消"
                    } else {
                        "数据库导出  ·  查看进度与取消"
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dismiss_palette(window, cx);
                        this.focus_export(window, cx)
                    }))
                    .into_any_element(),
            );
        }
        if page.exporting() && "查询结果导出".contains(&term) {
            rows.push(div().p_3().child("查询结果导出中").into_any_element());
        }
        if let Some(b) = &self.workbench
            && (b.loading || b.ddl_loading)
            && b.table.to_lowercase().contains(&term)
        {
            rows.push(
                div()
                    .p_3()
                    .child(format!("表操作中  ·  {} / {}", b.database, b.table))
                    .into_any_element(),
            );
        }
        for (task, active) in page
            .active_tasks()
            .into_iter()
            .map(|t| (t, true))
            .chain(page.completed_tasks().cloned().map(|t| (t, false)))
        {
            let Some(p) = self.profiles.iter().find(|p| p.id == task.profile) else {
                continue;
            };
            let label = format!("{}  /  {}", p.name, task.title);
            if !format!("{label} {}", task.status)
                .to_lowercase()
                .contains(&term)
            {
                continue;
            }
            let generation = task.generation;
            let id = task.id.clone();
            let available = page.has_tab(&id);
            rows.push(
                div()
                    .id(SharedString::from(format!("task-{generation}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .child(div().flex_1().truncate().child(label))
                    .child(
                        div()
                            .text_color(if active { theme.accent } else { theme.muted })
                            .child(task.status),
                    )
                    .when(available, |s| {
                        s.child(
                            div()
                                .id("locate")
                                .cursor_pointer()
                                .text_color(theme.accent)
                                .child("定位")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.dismiss_palette(window, cx);
                                    this.locate_query(&task.profile, &task.id, window, cx);
                                })),
                        )
                    })
                    .when(active && !task.stopping, |s| {
                        s.child(
                            div()
                                .id("stop")
                                .cursor_pointer()
                                .text_color(theme.danger)
                                .child("停止")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.query_page
                                        .update(cx, |page, cx| page.stop_task(&id, generation, cx))
                                })),
                        )
                    })
                    .into_any_element(),
            );
        }
        div()
            .id("tasks-list")
            .overflow_y_scroll()
            .when(rows.is_empty(), |s| {
                s.child(
                    div()
                        .p_4()
                        .text_color(theme.muted)
                        .child(if term.is_empty() {
                            "暂无后台任务"
                        } else {
                            "没有匹配的任务"
                        }),
                )
            })
            .children(rows)
            .into_any_element()
    }
}
