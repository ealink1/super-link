use super::*;
use gpui::MouseButton;

const INDEX_WIDTHS: [f32; 5] = [200., 280., 140., 130., 200.];
const INDEX_HEADERS: [&str; 5] = ["名称", "字段", "索引类型", "索引方法", "注释"];

impl SchemaDesigner {
    /// 索引页：名称/字段/注释内联编辑，类型和方法用下拉。
    pub(super) fn index_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let panel = div().flex().flex_col().flex_1().min_h(px(0.)).min_w(px(0.));
        // 主键由字段页的「主键」勾选决定，这里只做只读展示。
        let primary: Vec<String> = self
            .rows
            .iter()
            .filter(|row| row.primary)
            .map(|row| row.name.read(cx).text().trim().to_string())
            .filter(|name| !name.is_empty())
            .collect();
        let primary_row: Option<AnyElement> = (!primary.is_empty()).then(|| {
            let muted = theme.muted;
            div()
                .flex()
                .h(px(36.))
                .flex_shrink_0()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .text_color(muted)
                .child(plain_cell("PRIMARY", INDEX_WIDTHS[0], muted))
                .child(plain_cell(&primary.join(", "), INDEX_WIDTHS[1], muted))
                .child(plain_cell("PRIMARY", INDEX_WIDTHS[2], muted))
                .child(plain_cell("BTREE", INDEX_WIDTHS[3], muted))
                .child(plain_cell(
                    "主键在「字段」页勾选调整",
                    INDEX_WIDTHS[4],
                    muted,
                ))
                .into_any_element()
        });
        let header = div()
            .flex()
            .h(px(32.))
            .flex_shrink_0()
            .bg(theme.canvas)
            .border_b_1()
            .border_color(theme.border)
            .children(INDEX_HEADERS.into_iter().enumerate().map(|(i, label)| {
                div()
                    .w(px(INDEX_WIDTHS[i]))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px_2()
                    .border_r_1()
                    .border_color(theme.border.opacity(0.5))
                    .text_color(theme.muted)
                    .child(label)
            }));
        panel
            .child(
                div()
                    .id("schema-index-horizontal")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_x_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(INDEX_WIDTHS.iter().sum()))
                            .h_full()
                            .child(header)
                            .child(
                                div()
                                    .id("schema-index-vertical")
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .overflow_y_scroll()
                                    .children(primary_row.into_iter().chain(self.index_rows(cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn index_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let visible: Vec<(usize, &IndexRow)> = self
            .indexes
            .iter()
            .filter(|row| {
                !row.name
                    .read(cx)
                    .text()
                    .trim()
                    .eq_ignore_ascii_case("PRIMARY")
            })
            .enumerate()
            .collect();
        visible
            .into_iter()
            .map(|(i, row)| {
                let type_id = row.id.clone();
                let method_id = row.id.clone();
                let select_id = row.id.clone();
                let selected = self.selected_index.as_deref() == Some(row.id.as_str());
                div()
                    .id(SharedString::from(format!("schema-index-row-{}", row.id)))
                    .flex()
                    .h(px(36.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(theme.border)
                    .cursor_pointer()
                    .bg(if selected {
                        gpui::Hsla::from(gpui::rgb(0x17823b)).opacity(0.12)
                    } else if i % 2 == 0 {
                        theme.surface
                    } else {
                        theme.canvas
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.selected_index = Some(select_id.clone());
                            cx.notify();
                        }),
                    )
                    .child(index_cell(&row.name, INDEX_WIDTHS[0]))
                    .child(index_cell(&row.columns, INDEX_WIDTHS[1]))
                    .child(self.index_dropdown(
                        ("schema-index-type", row.id.as_str()),
                        if row.index_type.is_empty() {
                            "NORMAL"
                        } else {
                            row.index_type.as_str()
                        },
                        INDEX_WIDTHS[2],
                        move |this, anchor, cx| {
                            this.index_picker = Some((type_id.clone(), IndexPicker::Type, anchor));
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(self.index_dropdown(
                        ("schema-index-method", row.id.as_str()),
                        if row.method.is_empty() {
                            "BTREE"
                        } else {
                            row.method.as_str()
                        },
                        INDEX_WIDTHS[3],
                        move |this, anchor, cx| {
                            this.index_picker =
                                Some((method_id.clone(), IndexPicker::Method, anchor));
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(index_cell(&row.comment, INDEX_WIDTHS[4]))
                    .into_any_element()
            })
            .collect()
    }

    fn index_dropdown(
        &self,
        id: (&'static str, &str),
        value: &str,
        width: f32,
        open: impl Fn(&mut Self, gpui::Point<gpui::Pixels>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let label = value.to_string();
        div()
            .id(SharedString::from(format!("{}-{}", id.0, id.1)))
            .flex()
            .items_center()
            .justify_between()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .px_2()
            .border_r_1()
            .border_color(theme.border.opacity(0.5))
            .cursor_pointer()
            .child(div().min_w(px(0.)).truncate().child(label))
            .child(div().text_color(theme.muted).child("⌄"))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if !this.editable() {
                    return;
                }
                open(this, event.position(), cx);
            }))
            .into_any_element()
    }

    pub(super) fn index_picker_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((row_id, picker, anchor)) = self.index_picker.clone() else {
            return div().into_any_element();
        };
        let theme = self.theme;
        let mysql = superlink_sql::structure_dialect(self.profile.sql_dialect()) == "mysql";
        let choices: Vec<&str> = match picker {
            IndexPicker::Type => {
                if mysql {
                    vec!["NORMAL", "UNIQUE", "FULLTEXT", "SPATIAL"]
                } else {
                    vec!["NORMAL", "UNIQUE"]
                }
            }
            IndexPicker::Method => vec!["BTREE", "HASH"],
        };
        gpui::deferred(
            gpui::anchored().position(anchor).child(
                div()
                    .id("schema-index-menu")
                    .flex()
                    .flex_col()
                    .w(px(150.))
                    .bg(theme.surface)
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.index_picker = None;
                        cx.notify();
                    }))
                    .children(choices.into_iter().enumerate().map(|(i, value)| {
                        let row_id = row_id.clone();
                        div()
                            .id(("schema-index-option", i))
                            .h(px(28.))
                            .flex_shrink_0()
                            .px_3()
                            .py_1()
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.accent_soft))
                            .child(value)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_index_option(&row_id, picker, value, cx);
                            }))
                    })),
            ),
        )
        .with_priority(2)
        .into_any_element()
    }
}

fn index_cell(editor: &Entity<SqlEditor>, width: f32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .border_r_1()
        .border_color(gpui::transparent_black())
        .child(div().flex_1().min_w(px(0.)).child(editor.clone()))
        .into_any_element()
}

/// 只读信息格，用于展示不可编辑的主键索引行。
fn plain_cell(text: &str, width: f32, color: gpui::Hsla) -> AnyElement {
    div()
        .flex()
        .items_center()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .px_2()
        .overflow_hidden()
        .text_color(color)
        .whitespace_nowrap()
        .child(text.to_owned())
        .into_any_element()
}

impl SchemaDesigner {
    pub(super) fn add_index(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.indexes.len() >= 256 {
            return;
        }
        let mut n = 1;
        while self
            .indexes
            .iter()
            .any(|row| row.name.read(cx).text().trim() == format!("idx_{n}"))
        {
            n += 1;
        }
        let row = Self::index_row(
            DesignIndex {
                original: None,
                name: format!("idx_{n}"),
                columns: Vec::new(),
                index_type: "NORMAL".into(),
                method: "BTREE".into(),
                comment: String::new(),
            },
            cx,
        );
        self.indexes.push(row);
        self.changed(cx);
    }

    pub(super) fn drop_index(&mut self, row_id: &str, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let before = self.indexes.len();
        self.indexes.retain(|row| row.id != row_id);
        if self.indexes.len() != before {
            self.changed(cx);
        }
    }

    fn choose_index_option(
        &mut self,
        row_id: &str,
        picker: IndexPicker,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.editable() {
            return;
        }
        if let Some(row) = self.indexes.iter_mut().find(|row| row.id == row_id) {
            match picker {
                IndexPicker::Type => row.index_type = value.to_string(),
                IndexPicker::Method => row.method = value.to_string(),
            }
            self.index_picker = None;
            self.changed(cx);
        }
    }
}
