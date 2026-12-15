use super::*;
use gpui::{MouseButton, SharedString};
const WIDTHS: [f32; 11] = [34., 24., 150., 72., 166., 62., 52., 52., 76., 150., 220.];

impl SchemaDesigner {
    pub(super) fn grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let editable = self.editable();
        let mysql = superlink_sql::structure_dialect(self.profile.sql_dialect()) == "mysql";
        let headers = [
            "",
            "",
            "名",
            "长度",
            "类型",
            "无符号",
            "主键",
            "自增",
            "不是 NULL",
            "默认",
            "注释",
        ];
        let mut panel = div().flex().flex_col().flex_1().min_h(px(0.)).min_w(px(0.));
        if self.rows.len() > 100 {
            let pages = self.rows.len().div_ceil(100);
            panel = panel.child(
                div()
                    .flex()
                    .gap_2()
                    .px_3()
                    .flex_shrink_0()
                    .child(format!(
                        "字段 {}–{} / {}",
                        self.field_page * 100 + 1,
                        ((self.field_page + 1) * 100).min(self.rows.len()),
                        self.rows.len()
                    ))
                    .child(self.button(
                        "schema-prev-fields",
                        "上一组",
                        self.field_page > 0,
                        |this, cx| {
                            this.type_picker = None;
                            this.field_page = this.field_page.saturating_sub(1);
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(self.button(
                        "schema-next-fields",
                        "下一组",
                        self.field_page + 1 < pages,
                        move |this, cx| {
                            this.type_picker = None;
                            this.field_page = (this.field_page + 1).min(pages - 1);
                            cx.notify();
                        },
                        cx,
                    )),
            );
        }
        let header = div()
            .flex()
            .h(px(32.))
            .flex_shrink_0()
            .bg(theme.canvas)
            .border_b_1()
            .border_color(theme.border)
            .children(headers.into_iter().enumerate().map(|(i, label)| {
                let mut cell = div()
                    .id(("schema-header", i))
                    .w(px(WIDTHS[i]))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px_2()
                    .text_color(theme.muted)
                    .child(label);
                if i == 0 {
                    let all = !self.rows.is_empty() && self.selected.len() == self.rows.len();
                    cell = cell
                        .justify_center()
                        .px_0()
                        .cursor_pointer()
                        .child(checkbox(all, theme.muted))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.editable() {
                                return;
                            }
                            if this.selected.len() == this.rows.len() {
                                this.selected.clear();
                            } else {
                                this.selected = this.rows.iter().map(|r| r.id.clone()).collect();
                            }
                            this.plan = None;
                            cx.notify();
                        }));
                }
                cell
            }));
        let rows = self
            .rows
            .iter()
            .skip(self.field_page * 100)
            .take(100)
            .enumerate()
            .map(|(i, row)| {
                let select = row.id.clone();
                let drag = row.id.clone();
                let drop = row.id.clone();
                div()
                    .id(SharedString::from(format!("schema-row-{}", row.id)))
                    .flex()
                    .h(px(36.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(if self.selected.contains(&row.id) {
                        gpui::Hsla::from(gpui::rgb(0x17823b)).opacity(0.1)
                    } else if i % 2 == 0 {
                        theme.surface
                    } else {
                        theme.canvas
                    })
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| this.drop_field(&drop, cx)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("schema-select-{}", row.id)))
                            .w(px(WIDTHS[0]))
                            .h_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(checkbox(self.selected.contains(&row.id), theme.muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.editable() {
                                    return;
                                }
                                if !this.selected.remove(&select) {
                                    this.selected.insert(select.clone());
                                }
                                this.plan = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("schema-drag-{}", row.id)))
                            .w(px(WIDTHS[1]))
                            .h_full()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .text_color(theme.muted)
                            .cursor(gpui::CursorStyle::OpenHand)
                            .child("≡")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if this.editable() {
                                        this.dragging = Some(drag.clone());
                                        cx.notify();
                                    }
                                }),
                            ),
                    )
                    .child(self.editor_cell(&row.name, WIDTHS[2]))
                    .child(self.length_cell(row, WIDTHS[3], cx))
                    .child(self.type_cell(row, WIDTHS[4], cx))
                    .children(
                        [row.unsigned, row.primary, row.auto, row.not_null]
                            .into_iter()
                            .enumerate()
                            .map(|(flag, value)| {
                                let id = row.id.clone();
                                let enabled = editable
                                    && row.base.writable()
                                    && match flag {
                                        0 => mysql,
                                        1 | 2 => mysql || self.is_creating(),
                                        _ => !row.primary,
                                    };
                                div()
                                    .id(SharedString::from(format!(
                                        "schema-flag-{flag}-{}",
                                        row.id
                                    )))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h_full()
                                    .w(px(WIDTHS[flag + 5]))
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .child(checkbox(value, theme.muted))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if enabled {
                                            this.toggle_flag(&id, flag, cx);
                                        }
                                    }))
                            }),
                    )
                    .child(self.editor_cell(&row.default, WIDTHS[9]))
                    .child(self.editor_cell(&row.comment, WIDTHS[10]))
            });
        panel
            .child(
                div()
                    .id("schema-grid-horizontal")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_x_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(WIDTHS.iter().sum()))
                            .h_full()
                            .child(header)
                            .child(
                                div()
                                    .id("schema-grid-vertical")
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .overflow_y_scroll()
                                    .children(rows),
                            ),
                    ),
            )
            .into_any_element()
    }
    pub(super) fn editor_cell(&self, editor: &Entity<SqlEditor>, width: f32) -> AnyElement {
        div()
            .flex()
            .items_center()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .px_2()
            .child(div().flex_1().min_w(px(0.)).child(editor.clone()))
            .into_any_element()
    }
}

/// 固定 14px 方框的自绘复选框，勾选与未勾选尺寸一致。
fn checkbox(checked: bool, border: gpui::Hsla) -> AnyElement {
    let accent = gpui::Hsla::from(gpui::rgb(0x17823b));
    let border_color = if checked { accent } else { border };
    let mut box_element = div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(14.))
        .h(px(14.))
        .flex_shrink_0()
        .rounded_sm()
        .border_1()
        .border_color(border_color)
        .bg(if checked {
            accent
        } else {
            gpui::transparent_black()
        });
    if checked {
        box_element = box_element.child(crate::icons::icon("shell/check.svg", 10., gpui::white()));
    }
    box_element.into_any_element()
}
