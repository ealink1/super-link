use super::*;
use crate::{icons, workbench::TableSection};

const TOOL: f32 = 28.;

/// 图标按钮的色调。
#[derive(Clone, Copy)]
enum Tone {
    Primary,
    Add,
    Delete,
    Plain,
}

/// 一个图标按钮的静态描述。
#[derive(Clone, Copy)]
struct Tool {
    id: &'static str,
    icon: &'static str,
    tip: &'static str,
    tone: Tone,
}

/// 简单文字提示，用于图标按钮。
pub(super) struct TextTooltip {
    text: SharedString,
    theme: Theme,
}

impl TextTooltip {
    pub(super) fn new(text: impl Into<SharedString>, theme: Theme) -> Self {
        Self {
            text: text.into(),
            theme,
        }
    }
}

impl Render for TextTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(self.theme.border)
            .bg(self.theme.surface)
            .text_color(self.theme.text)
            .text_size(px(11.))
            .shadow_md()
            .child(self.text.clone())
    }
}

impl SchemaDesigner {
    /// 圆形图标操作行，放进顶栏与分页同一行。
    pub(super) fn tool_row(&self, cx: &mut Context<Self>) -> AnyElement {
        self.toolbar_inner(cx).0
    }

    /// 宽版新增按钮，位于图标行下方。
    pub(super) fn wide_add_row(&self, cx: &mut Context<Self>) -> AnyElement {
        self.toolbar_inner(cx).1
    }

    fn toolbar_inner(&self, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let theme = self.theme;
        let editable = self.editable();
        let columns = self.section == TableSection::Columns;
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .child(self.tool(
                Tool {
                    id: "schema-save",
                    icon: "superlink/save.svg",
                    tip: "保存",
                    tone: Tone::Primary,
                },
                editable,
                |this, cx| this.prepare(cx),
                cx,
            ))
            .child(div().w(px(1.)).h(px(18.)).bg(theme.border))
            .child(self.tool(
                Tool {
                    id: "schema-add",
                    icon: "shell/plus.svg",
                    tip: self.add_label(),
                    tone: Tone::Add,
                },
                self.can_add(),
                |this, cx| this.toolbar_add(cx),
                cx,
            ))
            .child(self.tool(
                Tool {
                    id: "schema-delete",
                    icon: "shell/x.svg",
                    tip: self.delete_label(),
                    tone: Tone::Delete,
                },
                self.can_delete(),
                |this, cx| this.toolbar_delete(cx),
                cx,
            ))
            .child(self.tool(
                Tool {
                    id: "schema-refresh",
                    icon: "superlink/refresh.svg",
                    tip: "刷新",
                    tone: Tone::Plain,
                },
                !self.busy && !self.stale,
                |this, cx| this.reload(cx),
                cx,
            ));
        if columns {
            bar = bar
                .child(self.tool(
                    Tool {
                        id: "schema-table-comment",
                        icon: "superlink/text-view.svg",
                        tip: "表备注",
                        tone: Tone::Plain,
                    },
                    editable,
                    |this, cx| {
                        this.comment_open = !this.comment_open;
                        cx.notify();
                    },
                    cx,
                ))
                .child(self.tool(
                    Tool {
                        id: "schema-copy-table",
                        icon: "superlink/export.svg",
                        tip: "复制到另一张表",
                        tone: Tone::Plain,
                    },
                    editable && !self.selected.is_empty(),
                    |this, cx| {
                        this.copy_open = !this.copy_open;
                        this.plan = None;
                        cx.notify();
                    },
                    cx,
                ))
                .child(self.tool(
                    Tool {
                        id: "schema-copy",
                        icon: "superlink/copy.svg",
                        tip: "复制字段",
                        tone: Tone::Plain,
                    },
                    editable && !self.selected.is_empty(),
                    |this, cx| this.copy_fields(cx),
                    cx,
                ))
                .child(self.tool(
                    Tool {
                        id: "schema-paste",
                        icon: "superlink/clipboard.svg",
                        tip: "粘贴字段",
                        tone: Tone::Plain,
                    },
                    editable,
                    |this, cx| this.paste_fields(cx),
                    cx,
                ));
        }
        (bar.into_any_element(), self.wide_add(cx))
    }

    /// 图标按钮：禁用时降低对比度，悬停高亮，带文字提示。
    fn tool(
        &self,
        spec: Tool,
        enabled: bool,
        handler: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let color = match spec.tone {
            Tone::Primary => theme.accent,
            Tone::Add => gpui::Hsla::from(gpui::rgb(0x1f9d4d)),
            Tone::Delete => theme.danger,
            Tone::Plain => theme.text,
        };
        let Tool { id, icon, tip, .. } = spec;
        let tint = if enabled {
            color
        } else {
            theme.muted.opacity(0.5)
        };
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(TOOL))
            .h(px(TOOL))
            .flex_shrink_0()
            .rounded_full()
            .when(enabled, |s| s.cursor_pointer())
            .hover(move |s| s.bg(theme.border.opacity(0.28)))
            .tooltip(move |_, cx| cx.new(|_| TextTooltip::new(tip, theme)).into())
            .child(icons::icon(icon, 15., tint))
            .on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    handler(this, cx);
                }
            }))
            .into_any_element()
    }

    /// 宽版新增按钮：字段/索引/检查依分区变化。
    fn wide_add(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let enabled = self.can_add();
        div()
            .id("schema-add-wide")
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .h(px(26.))
            .flex_shrink_0()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.canvas)
            .text_size(px(12.))
            .text_color(if enabled {
                theme.text
            } else {
                theme.muted.opacity(0.6)
            })
            .when(enabled, |s| s.cursor_pointer())
            .child(format!("＋ {}", self.add_label()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.can_add() {
                    this.toolbar_add(cx);
                }
            }))
            .into_any_element()
    }

    fn add_label(&self) -> &'static str {
        match self.section {
            TableSection::Indexes => "添加索引",
            TableSection::Checks => "添加检查",
            _ => "添加字段",
        }
    }

    fn delete_label(&self) -> &'static str {
        match self.section {
            TableSection::Indexes => "删除索引",
            TableSection::Checks => "删除检查",
            _ => "删除字段",
        }
    }

    fn can_add(&self) -> bool {
        if !self.editable() {
            return false;
        }
        match self.section {
            TableSection::Columns => self.rows.len() < 4096,
            TableSection::Indexes => self.indexes.len() < 256,
            TableSection::Checks => self.checks_editable() && self.checks.len() < 256,
            _ => false,
        }
    }

    fn can_delete(&self) -> bool {
        if !self.editable() {
            return false;
        }
        match self.section {
            TableSection::Columns => !self.selected.is_empty(),
            TableSection::Indexes => self.selected_index.is_some(),
            TableSection::Checks => self.checks_editable() && self.selected_check.is_some(),
            _ => false,
        }
    }

    fn toolbar_add(&mut self, cx: &mut Context<Self>) {
        match self.section {
            TableSection::Columns => self.add_field(false, cx),
            TableSection::Indexes => self.add_index(cx),
            TableSection::Checks => self.add_check(cx),
            _ => {}
        }
    }

    fn toolbar_delete(&mut self, cx: &mut Context<Self>) {
        match self.section {
            TableSection::Columns => self.delete_fields(cx),
            TableSection::Indexes => {
                if let Some(row) = self.selected_index.clone() {
                    self.drop_index(&row, cx);
                    self.selected_index = None;
                }
            }
            TableSection::Checks => {
                if let Some(row) = self.selected_check.clone() {
                    self.drop_check(&row, cx);
                    self.selected_check = None;
                }
            }
            _ => {}
        }
    }
}
