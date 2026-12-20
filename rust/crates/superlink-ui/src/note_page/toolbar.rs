//! 笔记格式工具栏：图标按钮 + 模式切换。
//!
//! 旧版本把 13 个中文文字按钮和 4 个模式按钮挤在一行，窗口略窄就直接溢出到
//! 右边缘之外。这里改成固定 28px 的图标按钮，悬停显示说明，窄窗口自动换行。
use super::*;

const TOOL: f32 = 28.0;

/// 图标按钮的悬停说明。
struct Hint {
    text: SharedString,
    theme: Theme,
}

impl Hint {
    fn new(text: &'static str, theme: Theme) -> Self {
        Self {
            text: if cfg!(windows) {
                text.replace("⇧⌘", "Ctrl+Shift+")
                    .replace('⌘', "Ctrl+")
                    .into()
            } else {
                text.into()
            },
            theme,
        }
    }
}

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(self.theme.border)
            .bg(self.theme.surface)
            .text_color(self.theme.text)
            .text_size(crate::ui_typography::size(11.))
            .shadow_md()
            .child(self.text.clone())
    }
}

impl NotePage {
    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let formats = self.body_editor.read(cx).formatting_state();
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_6()
            .py_2()
            .flex_shrink_0()
            .border_t_1()
            .border_b_1()
            .border_color(theme.border.opacity(0.7))
            .bg(theme.toolbar);

        if !self.desk.compact || self.desk.panel == Some(Panel::Tools) {
            // 标题没有对应图标，用短文字按钮，仍保持 28px 方块的节奏。
            for (spec, prefix) in [
                (Tool::label("note-h1", "H1", "一级标题"), "# "),
                (Tool::label("note-h2", "H2", "二级标题"), "## "),
                (Tool::label("note-h3", "H3", "三级标题"), "### "),
            ] {
                let active = formats.active(prefix);
                row = row.child(self.label_tool(spec, active, cx, move |this, cx| {
                    this.body_editor
                        .update(cx, |editor, cx| editor.format(prefix, "", cx));
                }));
            }
            row = row.child(divider(theme));

            for (spec, prefix, suffix) in [
                (
                    Tool::icon("note-bold", "shell/bold.svg", "加粗（⌘B）"),
                    "**",
                    "**",
                ),
                (
                    Tool::icon("note-italic", "shell/italic.svg", "斜体（⌘I）"),
                    "*",
                    "*",
                ),
                (
                    Tool::icon("note-strike", "shell/strikethrough.svg", "删除线（⇧⌘X）"),
                    "~~",
                    "~~",
                ),
                (
                    Tool::icon("note-code", "shell/code.svg", "行内代码（⌘E）"),
                    "`",
                    "`",
                ),
            ] {
                let active = formats.active(prefix);
                let spec = spec.disabled(formats.disabled(prefix, suffix));
                row = row.child(self.icon_tool(spec, active, cx, move |this, cx| {
                    this.body_editor
                        .update(cx, |editor, cx| editor.format(prefix, suffix, cx));
                }));
            }
            row = row.child(divider(theme));

            for (spec, prefix) in [
                (Tool::icon("note-list", "shell/list.svg", "无序列表"), "- "),
                (
                    Tool::icon("note-ordered", "shell/list-ordered.svg", "有序列表"),
                    "1. ",
                ),
                (Tool::icon("note-quote", "shell/quote.svg", "引用"), "> "),
            ] {
                let active = formats.active(prefix);
                row = row.child(self.icon_tool(spec, active, cx, move |this, cx| {
                    this.body_editor
                        .update(cx, |editor, cx| editor.format(prefix, "", cx));
                }));
            }
            row = row.child(self.icon_tool(
                Tool::icon("note-link", "superlink/link.svg", "链接（⌘K）"),
                formats.active("["),
                cx,
                |this, cx| {
                    this.body_editor
                        .update(cx, |editor, cx| editor.format("[", "](https://)", cx));
                },
            ));
            row = row.child(self.icon_tool(
                Tool::icon("note-codeblock", "shell/code-xml.svg", "代码块"),
                formats.active("```"),
                cx,
                |this, cx| {
                    this.body_editor
                        .update(cx, |editor, cx| editor.format("\n```\n", "\n```\n", cx));
                },
            ));
            row = row.child(divider(theme));

            row = row.child(self.icon_tool(
                Tool::icon("note-undo", "shell/undo-2.svg", "撤销（⌘Z）"),
                false,
                cx,
                |this, cx| this.body_editor.update(cx, |editor, cx| editor.undo(cx)),
            ));
            row = row.child(self.icon_tool(
                Tool::icon("note-redo", "shell/redo-2.svg", "重做（⇧⌘Z）"),
                false,
                cx,
                |this, cx| this.body_editor.update(cx, |editor, cx| editor.redo(cx)),
            ));
        }
        row = row.child(div().flex_1());

        // 模式切换：四段贴在一起，选中项高亮，和标题栏的分段切换一致。
        let mut modes = div()
            .flex()
            .items_center()
            .gap_1()
            .rounded_lg()
            .border_1()
            .border_color(theme.border.opacity(0.5))
            .bg(theme.button)
            .p(px(2.0));
        for (id, label, mode) in [
            ("note-mode-edit", "编辑", EditorMode::Edit),
            ("note-mode-source", "源码", EditorMode::Source),
            ("note-mode-preview", "预览", EditorMode::Preview),
            ("note-mode-split", "分屏", EditorMode::Split),
        ] {
            let active = self.editor_mode == mode;
            modes = modes.child(
                div()
                    .id(id)
                    .px(px(10.0))
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(if active {
                        theme.border
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .text_size(crate::ui_typography::size(11.0))
                    .bg(if active { theme.surface } else { theme.button })
                    .text_color(if active { theme.accent } else { theme.muted })
                    .when(active, |item| {
                        item.font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            .shadow_sm()
                    })
                    .hover(move |style| style.text_color(theme.text))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
                    .child(label),
            );
        }

        row.child(modes).into_any_element()
    }

    pub(super) fn set_mode(&mut self, mode: EditorMode, cx: &mut Context<Self>) {
        self.editor_mode = mode;
        self.schedule_view(cx);
        self.body_editor.update(cx, |editor, cx| {
            editor.set_rich_markdown(mode == EditorMode::Edit, cx)
        });
        cx.notify();
    }

    /// 图标按钮：激活态用强调色底，禁用时降低不透明度且不响应点击。
    fn icon_tool(
        &self,
        spec: Tool,
        active: bool,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let theme = self.theme;
        let enabled = spec.enabled;
        div()
            .id(spec.id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(TOOL))
            .flex_shrink_0()
            .rounded_md()
            .border_1()
            .border_color(if active {
                theme.accent.opacity(0.18)
            } else {
                gpui::transparent_black()
            })
            .when(enabled, |item| item.cursor_pointer())
            .when(!enabled, |item| item.opacity(0.4))
            .bg(if active {
                theme.accent_soft
            } else {
                gpui::transparent_black()
            })
            .hover(move |style| style.bg(theme.accent_soft))
            .tooltip(move |_, cx| cx.new(|_| Hint::new(spec.tip, theme)).into())
            .on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    handler(this, cx);
                }
            }))
            .child(icons::icon(
                spec.icon,
                15.,
                if active { theme.accent } else { theme.muted },
            ))
            .into_any_element()
    }

    /// 文字图标按钮，目前只有 H1–H3 使用。
    fn label_tool(
        &self,
        spec: Tool,
        active: bool,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(spec.id)
            .flex()
            .items_center()
            .justify_center()
            .size(px(TOOL))
            .flex_shrink_0()
            .rounded_md()
            .border_1()
            .border_color(if active {
                theme.accent.opacity(0.18)
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .bg(if active {
                theme.accent_soft
            } else {
                gpui::transparent_black()
            })
            .text_size(crate::ui_typography::size(12.0))
            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
            .text_color(if active { theme.accent } else { theme.muted })
            .hover(move |style| style.bg(theme.accent_soft))
            .tooltip(move |_, cx| cx.new(|_| Hint::new(spec.tip, theme)).into())
            .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
            .child(spec.label)
            .into_any_element()
    }
}

/// 一个工具栏按钮的静态描述。
#[derive(Clone, Copy)]
struct Tool {
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    tip: &'static str,
    enabled: bool,
}

impl Tool {
    /// 图标按钮；`enabled` 由格式状态决定（代码块里不再允许行内标记）。
    const fn icon(id: &'static str, icon: &'static str, tip: &'static str) -> Self {
        Self {
            id,
            label: "",
            icon,
            tip,
            enabled: true,
        }
    }

    /// 文字按钮，H1–H3 用。
    const fn label(id: &'static str, label: &'static str, tip: &'static str) -> Self {
        Self {
            id,
            label,
            icon: "",
            tip,
            enabled: true,
        }
    }

    const fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }
}

fn divider(theme: Theme) -> AnyElement {
    div()
        .w(px(1.0))
        .h(px(16.0))
        .mx(px(2.0))
        .flex_shrink_0()
        .bg(theme.border.opacity(0.7))
        .into_any_element()
}
