use super::*;

fn header(ui: &ScriptUi, t: Theme) -> AnyElement {
    transfer_header(
        "运行外部 SQL",
        ui.profile.name.clone(),
        ui.destination().to_string(),
        t,
    )
    .children(ui.plan.as_ref().map(|_| {
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .rounded_full()
            .bg(t.success_soft)
            .child(icons::icon("shell/check.svg", 13., t.success))
            .child(text("预检通过", 12., t.success))
    }))
    .into_any_element()
}

impl SuperLinkApp {
    fn script_file(&self, ui: &ScriptUi, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let idle = !self.database_export.busy();
        let Some(path) = &ui.path else {
            return div()
                .id("script-choose")
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .py_6()
                .gap_2()
                .rounded(px(10.))
                .bg(t.canvas)
                .border_1()
                .border_color(t.border)
                .child(
                    div()
                        .size(px(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .bg(t.accent_soft)
                        .child(icons::icon("shell/file-code.svg", 26., t.accent)),
                )
                .child(bold("选择要运行的 SQL 文件", 15., t))
                .child(text(
                    "支持 .sql 和 .sql.gz，编码为 UTF-8 或带 BOM 的 UTF-16",
                    12.,
                    t.muted,
                ))
                .child(
                    div()
                        .mt_2()
                        .px_4()
                        .h(px(34.))
                        .flex()
                        .gap_2()
                        .items_center()
                        .rounded(px(7.))
                        .bg(t.accent)
                        .child(icons::icon("superlink/folder-open.svg", 16., t.surface))
                        .child(text(
                            if idle {
                                "选择文件"
                            } else {
                                "正在选择…"
                            },
                            13.,
                            t.surface,
                        )),
                )
                .when(idle, |s| {
                    s.cursor_pointer()
                        .tab_index(0)
                        .focus(move |s| s.border_color(t.accent))
                        .hover(move |s| s.border_color(t.accent).bg(t.accent_soft.opacity(0.6)))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_script(cx)))
                        .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, _, cx| {
                            if activation(e) {
                                this.choose_script(cx);
                                cx.stop_propagation();
                            }
                        }))
                })
                .into_any_element();
        };
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut file = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(8.))
            .bg(t.canvas)
            .border_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icons::icon("superlink/sql-doc.svg", 26., t.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(bold(name, 14., t))
                            .child(
                                div()
                                    .id("sql-script-path")
                                    .overflow_x_scroll()
                                    .whitespace_nowrap()
                                    .child(text(path.display().to_string(), 12., t.muted)),
                            ),
                    )
                    .children(ui.cancel.is_none().then(|| {
                        self.export_action(
                            "script-replace",
                            "更换文件",
                            idle,
                            |this, _, cx| this.choose_script(cx),
                            cx,
                        )
                    })),
            );
        if let Some(plan) = &ui.plan {
            file = file.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(t.border)
                    .child(text(format!("共 {} 条 SQL 语句", plan.count), 13., t.text))
                    .child(div().flex_1())
                    .child(text(
                        format!("已读取 {}", size_label(plan.bytes())),
                        12.,
                        t.muted,
                    )),
            );
        }
        file.into_any_element()
    }

    fn script_footer(&self, ui: &ScriptUi, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let idle = !self.database_export.busy();
        let active = ui.cancel.is_some();
        let mut bar = div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(t.border);
        let hint = if ui.path.is_none() {
            "先预检脚本，确认后才会写入数据库。"
        } else if ui.plan.is_some() {
            "仅运行可信脚本，已提交的更改无法通过取消撤销。"
        } else if active {
            "收起后任务会在后台继续。"
        } else {
            ""
        };
        bar = bar
            .child(
                div()
                    .flex_1()
                    .min_w(px(130.))
                    .child(text(hint, 12., t.muted)),
            )
            .child(self.export_action(
                "script-close",
                if active { "收起" } else { "关闭" },
                true,
                |this, w, cx| this.close_export(w, cx),
                cx,
            ));
        if let Some(plan) = &ui.plan {
            bar = bar.child(self.export_action(
                "script-run",
                "运行 SQL",
                idle && (!plan.requires_file_scope || ui.options.use_file_database),
                |this, w, cx| this.confirm_script(w, cx),
                cx,
            ));
        }
        if ui.running {
            bar = bar.child(self.export_action(
                "script-pause",
                if ui.options.paused.load(Ordering::Relaxed) {
                    "继续运行"
                } else {
                    "暂停"
                },
                true,
                |this, _, cx| {
                    if let Some(script) = this.database_export.script.as_ref() {
                        script.options.paused.fetch_xor(true, Ordering::Relaxed);
                        cx.notify();
                    }
                },
                cx,
            ));
        }
        if active {
            bar = bar.child(self.export_action(
                "script-cancel",
                "取消任务",
                true,
                |this, _, cx| {
                    if let Some(cancel) = this.database_export.script_cancel() {
                        cx.background_executor()
                            .spawn(async move { cancel.cancel() })
                            .detach();
                    }
                },
                cx,
            ));
        }
        bar.into_any_element()
    }

    pub(in crate::shell::database_export) fn script_panel(
        &self,
        ui: &ScriptUi,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let p = ui
            .progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .p_5()
            .gap_4()
            .child(self.script_file(ui, cx));
        if let Some(plan) = &ui.plan {
            body = body.child(self.script_settings(ui, plan, cx));
        } else if ui.path.is_some() {
            body = body.child(execution_summary(ui, &p, t));
        }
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
                    .id("sql-script-panel")
                    .w(gpui::relative(0.92))
                    .max_w(px(604.))
                    .max_h(gpui::relative(0.9))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .rounded(px(12.))
                    .bg(t.surface)
                    .shadow_lg()
                    .border_1()
                    .border_color(t.border)
                    .track_focus(self.database_export.focus.as_ref().unwrap())
                    .tab_group()
                    .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, w, cx| {
                        match e.keystroke.key.as_str() {
                            "escape" => this.close_export(w, cx),
                            "tab" if e.keystroke.modifiers.shift => w.focus_prev(),
                            "tab" => w.focus_next(),
                            _ => {}
                        }
                        cx.stop_propagation();
                    }))
                    .child(header(ui, t))
                    .child(
                        div()
                            .id("script-scroll")
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(self.script_footer(ui, cx)),
            )
            .into_any_element()
    }
}

fn execution_summary(ui: &ScriptUi, p: &ScriptProgress, t: Theme) -> AnyElement {
    let color = if ui.error.is_some() || p.failed > 0 {
        t.danger
    } else if ui.cancel.is_some() {
        t.accent
    } else {
        t.success
    };
    let paused = ui.running && ui.options.paused.load(Ordering::Relaxed);
    let status = if paused {
        "已请求暂停，当前语句结束后生效".into()
    } else {
        ui.status.clone()
    };
    let mut body = div().flex().flex_col().gap_3().child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(text(status, 13., color))
            .child(text(
                format!("已读取 {}", size_label(p.bytes)),
                12.,
                t.muted,
            )),
    );
    if p.total > 0 {
        let completed = p.succeeded + p.failed + p.skipped;
        body = body
            .child(
                div().h(px(6.)).rounded_full().bg(t.border).child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(color)
                        .w(gpui::relative(completed as f32 / p.total as f32)),
                ),
            )
            .child(text(
                format!("已处理 {completed} / {} 条", p.total),
                12.,
                t.muted,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(detail("成功", p.succeeded.to_string(), t))
                    .child(detail("失败", p.failed.to_string(), t))
                    .child(detail("跳过", p.skipped.to_string(), t))
                    .child(detail("影响行数", p.affected.to_string(), t)),
            );
    }
    for error in ui
        .error
        .iter()
        .chain(p.errors.iter().filter(|e| Some(*e) != ui.error.as_ref()))
    {
        body = body.child(text(error.clone(), 12., t.danger));
    }
    body.into_any_element()
}
