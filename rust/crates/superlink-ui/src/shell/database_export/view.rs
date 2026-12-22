use super::*;
use widgets::*;

impl SuperLinkApp {
    pub(in crate::shell) fn database_export_panel(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ui = &self.database_export;
        if !ui.open {
            return None;
        }
        if let Some(script) = &ui.script {
            return Some(self.script_panel(script, cx));
        }
        let draft = ui.draft.as_ref()?;
        let t = self.theme;
        let title = if ui.show_history {
            "最近导出"
        } else if draft.table.is_some() {
            "表导出工作台"
        } else {
            "数据库导出工作台"
        };
        let mut header = transfer_header(title, draft.profile.name.clone(), draft.target(), t);
        let mut body = div().flex().flex_col().w_full().p_5().gap_4();
        let scroll_id = if ui.show_history {
            body = body.child(self.export_history(cx));
            "export-history-scroll"
        } else if ui.active.is_some() || ui.last.is_some() {
            body = body.child(self.export_progress(cx));
            "export-task-scroll"
        } else {
            header = header.child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(t.accent_soft)
                    .child(text(format_name(draft.format), 12., t.accent)),
            );
            body = body
                .child(self.export_ready())
                .child(self.export_config(cx));
            if draft.table.is_none() || draft.mode != Mode::Structure {
                body = body.child(self.selection_panel(cx));
            }
            if let Some(error) = &ui.error {
                body = body.child(text(error.clone(), 13., t.danger));
            }
            "export-settings-scroll"
        };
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
                        .w(gpui::relative(0.92))
                        .max_w(px(652.))
                        .max_h(gpui::relative(0.90))
                        .flex()
                        .flex_col()
                        .rounded(px(12.))
                        .overflow_hidden()
                        .shadow_lg()
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .text_color(t.text)
                        .tab_group()
                        .track_focus(ui.focus.as_ref().expect("export focus"))
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, w, cx| {
                            match event.keystroke.key.as_str() {
                                "escape" if this.database_export.show_history => {
                                    this.database_export.show_history = false;
                                    cx.notify();
                                }
                                "escape" => this.close_export(w, cx),
                                "tab" if event.keystroke.modifiers.shift => w.focus_prev(),
                                "tab" => w.focus_next(),
                                _ => {}
                            }
                            cx.stop_propagation();
                        }))
                        .child(header)
                        .child(
                            div()
                                .id(scroll_id)
                                .min_h(px(0.))
                                .overflow_y_scroll()
                                .child(body),
                        )
                        .child(self.export_footer(cx)),
                )
                .into_any_element(),
        )
    }

    fn export_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.database_export;
        let t = self.theme;
        let mut row = div()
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
        if ui.active.is_none() {
            row = row.child(self.export_action(
                "export-history",
                if ui.show_history {
                    "返回工作台"
                } else {
                    "最近导出"
                },
                !ui.busy(),
                |this, _, cx| {
                    this.database_export.show_history = !this.database_export.show_history;
                    cx.notify();
                },
                cx,
            ));
        } else {
            row = row.child(text("收起后任务会在后台继续。", 12., t.muted));
        }
        row = row.child(div().flex_1()).child(self.export_action(
            "export-close",
            if ui.active.is_some() {
                "收起"
            } else {
                "关闭"
            },
            true,
            |this, w, cx| this.close_export(w, cx),
            cx,
        ));
        if let Some(task) = &ui.active {
            row = row.child(self.export_action(
                "export-cancel",
                if task.cancelling {
                    "正在取消…"
                } else {
                    "取消导出"
                },
                !task.cancelling,
                |this, _, cx| this.cancel_database_export(cx),
                cx,
            ));
        } else if !ui.show_history {
            let label = if ui.choosing {
                "正在选择…"
            } else if ui.last.is_some() {
                "返回导出设置"
            } else {
                "开始导出"
            };
            row = row.child(self.export_action(
                "export-start",
                label,
                !ui.busy(),
                |this, _, cx| {
                    if this.database_export.last.is_some() {
                        this.database_export.archive();
                        cx.notify();
                    } else {
                        this.begin_database_export(cx);
                    }
                },
                cx,
            ));
        }
        row.into_any_element()
    }
}
