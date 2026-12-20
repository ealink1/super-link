use super::*;
use gpui::Focusable;

pub(super) struct Tools {
    pub open: bool,
    find: Entity<SqlEditor>,
    replace: Entity<SqlEditor>,
    message: String,
}
impl Tools {
    pub fn new(cx: &mut Context<QueryPage>) -> Self {
        let mut field = |placeholder: &'static str| {
            cx.new(|cx| {
                let mut input = SqlEditor::new(cx);
                input.set_placeholder(placeholder, cx);
                input
            })
        };
        Self {
            open: false,
            find: field("查找 · 区分大小写"),
            replace: field("替换为"),
            message: String::new(),
        }
    }
}
impl QueryPage {
    pub(crate) fn focus_sql(&self, window: &mut Window, cx: &App) {
        window.focus(&self.editor.read(cx).focus_handle(cx));
    }
    pub(crate) fn open_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let term = self.editor.read(cx).selected_text();
        if !term.is_empty() && term.len() < 1024 && !term.contains('\n') {
            let term = term.to_string();
            self.tools.find.update(cx, |e, cx| e.set_text(term, cx));
        }
        self.tools.message.clear();
        self.tools.open = true;
        self.tools.find.update(cx, |e, cx| e.select_all_text(cx));
        window.focus(&self.tools.find.read(cx).focus_handle(cx));
        cx.notify();
    }
    fn close_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tools.open = false;
        self.focus_sql(window, cx);
        cx.notify();
    }
    fn search(&mut self, action: &str, cx: &mut Context<Self>) {
        let term = self.tools.find.read(cx).text().to_owned();
        let value = matches!(action, "替换" | "全部替换")
            .then(|| self.tools.replace.read(cx).text().to_owned());
        self.tools.message = self.editor.update(cx, |e, cx| {
            e.search_sql(
                &term,
                value.as_deref(),
                action == "全部替换",
                action == "上一处",
                cx,
            )
        });
        cx.notify();
    }
    pub(crate) fn transform(
        &mut self,
        comments: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor
            .update(cx, |e, cx| e.transform_sql(comments, cx));
        self.focus_sql(window, cx);
    }
    pub(super) fn tool_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.form_open(cx) {
            return false;
        }
        let key = &event.keystroke;
        let find = self.tools.open
            && [&self.tools.find, &self.tools.replace]
                .iter()
                .any(|f| f.read(cx).focus_handle(cx).is_focused(window));
        let editing = find || self.editor.read(cx).focus_handle(cx).is_focused(window);
        match key.key.as_str() {
            "o" if key.modifiers.secondary() && key.modifiers.shift && self.result.is_some() => {
                self.detach_result(window, cx)
            }
            "f" if editing && key.modifiers.secondary() && key.modifiers.shift => {
                self.transform(false, window, cx)
            }
            "f" if key.modifiers.secondary() => self.open_tools(window, cx),
            "/" if editing && key.modifiers.secondary() => self.transform(true, window, cx),
            "escape" if self.tools.open => self.close_tools(window, cx),
            "enter" if find => self.search(
                if key.modifiers.shift {
                    "上一处"
                } else {
                    "下一处"
                },
                cx,
            ),
            _ => return false,
        }
        true
    }
    pub(super) fn tool_toggle(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        div()
            .id("sql-tools")
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_color(if self.tools.open {
                theme.accent
            } else {
                theme.muted
            })
            .hover(move |s| s.bg(theme.hover))
            .tooltip(theme.hint("查找替换 · 格式化 · 行注释"))
            .child("编辑")
            .on_click(cx.listener(|this, _, window, cx| {
                if this.tools.open {
                    this.close_tools(window, cx)
                } else {
                    this.open_tools(window, cx)
                }
            }))
            .into_any_element()
    }
    pub(super) fn tools_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.tools.open {
            return None;
        }
        let theme = self.theme;
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .px_3()
                .py_1()
                .bg(theme.toolbar)
                .border_b_1()
                .border_color(theme.border)
                .children(
                    [&self.tools.find, &self.tools.replace]
                        .into_iter()
                        .map(|e| {
                            div()
                                .w(px(160.))
                                .px_2()
                                .py_1()
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.border)
                                .rounded_md()
                                .child(e.clone())
                        }),
                )
                .children(
                    [
                        "上一处",
                        "下一处",
                        "替换",
                        "全部替换",
                        "格式化",
                        "行注释",
                        "关闭",
                    ]
                    .into_iter()
                    .map(|label| {
                        div()
                            .id(label)
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .hover(move |s| s.bg(theme.accent_soft))
                            .on_click(cx.listener(move |this, _, window, cx| match label {
                                "关闭" => this.close_tools(window, cx),
                                "格式化" | "行注释" => {
                                    this.transform(label == "行注释", window, cx)
                                }
                                _ => this.search(label, cx),
                            }))
                            .child(label)
                    }),
                )
                .child(
                    div()
                        .text_color(theme.muted)
                        .child(self.tools.message.clone()),
                )
                .into_any_element(),
        )
    }
}
