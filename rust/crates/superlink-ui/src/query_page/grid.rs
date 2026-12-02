use super::*;
const COLUMNS: usize = 40;

/// 估算一个单元格在某字体下需要多宽：按字符类别给相对宽度，
/// 中日韩字符按 2 个西文字符计。不做真实排版，避免大结果集逐格测量。
fn estimated_char_width(character: char) -> f32 {
    if character.is_whitespace() {
        0.34
    } else if character.is_ascii() {
        0.62
    } else if character.is_numeric() {
        0.6
    } else {
        1.0
    }
}

/// 一列的建议宽度：表头与该列样本单元格中较宽者，夹在上下限之间。
fn suggested_width(header: &str, values: impl Iterator<Item = String>, font_px: f32) -> f32 {
    let mut widest = header
        .chars()
        .map(estimated_char_width)
        .sum::<f32>()
        .max(1.0);
    for value in values {
        let width: f32 = value.chars().take(120).map(estimated_char_width).sum();
        widest = widest.max(width);
    }
    // 左右各 8px 内边距 + 给表头排序/拖动分隔条留一点余量。
    let width = widest * font_px + 28.0;
    width.clamp(COLUMN_WIDTH_MIN, COLUMN_WIDTH_MAX)
}

impl QueryPage {
    /// 列宽：用户拖动过就用拖动的值，否则按内容自适应并夹在上下限之间。
    fn column_width_for(&self, result: &ResultSet, index: usize) -> f32 {
        if let Some(width) = self.column_widths.get(&index) {
            return *width;
        }
        let header = result
            .columns
            .get(index)
            .map(|column| column.name.as_str())
            .unwrap_or("");
        let values = result
            .rows
            .iter()
            .take(COLUMN_SAMPLE_ROWS)
            .filter_map(|row| row.get(index))
            .map(|value| cell_text(value).to_string());
        suggested_width(header, values, 12.0)
    }
    pub(super) fn result_grid(&self, result: &ResultSet, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let start = self.column_page * COLUMNS;
        let end = (start + COLUMNS).min(result.columns.len());
        let width = ROW_NUMBER_WIDTH
            + (start..end)
                .map(|i| self.column_width_for(result, i))
                .sum::<f32>();
        let header = div()
            .flex()
            .h(px(crate::theme::CONTROL_MIN))
            .bg(theme.button)
            .border_b_1()
            .border_color(theme.border)
            .text_color(theme.muted)
            .child(
                div()
                    .w(px(ROW_NUMBER_WIDTH))
                    .flex_shrink_0()
                    .px_2()
                    .h_full()
                    .flex()
                    .items_center()
                    .border_r_1()
                    .border_color(theme.border)
                    .child("#"),
            )
            .children((start..end).map(|index| {
                let width = self.column_width_for(result, index);
                div()
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .w(px(width))
                    .h_full()
                    .items_center()
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .px_2()
                            .font_weight(FontWeight::BOLD)
                            .child(result.columns[index].name.clone()),
                    )
                    // 右缘拖动区：与单元格竖线重合，悬停时高亮。
                    .child(
                        div()
                            .id(("column-divider", index))
                            .absolute()
                            .right(px(-2.5))
                            .top(px(0.))
                            .w(px(5.))
                            .h_full()
                            .cursor(gpui::CursorStyle::ResizeLeftRight)
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                    this.column_drag = Some((index, event.position.x, width));
                                    cx.notify();
                                }),
                            ),
                    )
            }));
        let rows = result
            .rows
            .iter()
            .enumerate()
            .skip(self.display_page * DISPLAY_ROWS)
            .take(DISPLAY_ROWS)
            .map(|(row, values)| {
                div()
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(theme.border.opacity(0.55))
                    .bg(theme.surface)
                    .child(
                        div()
                            .w(px(ROW_NUMBER_WIDTH))
                            .flex_shrink_0()
                            .px_2()
                            .border_r_1()
                            .border_color(theme.border.opacity(0.55))
                            .text_color(theme.muted)
                            .child((row + 1).to_string()),
                    )
                    .children((start..end).map(|column| {
                        let value = values.get(column).unwrap_or(&Value::Null);
                        div()
                            .id(SharedString::from(format!("result-cell-{row}-{column}")))
                            .flex_shrink_0()
                            .w(px(self.column_width_for(result, column)))
                            .h_full()
                            .px_2()
                            .border_r_1()
                            .border_color(theme.border.opacity(0.55))
                            .overflow_hidden()
                            .cursor_pointer()
                            .text_color(if value.is_null() {
                                theme.muted
                            } else {
                                theme.text
                            })
                            .bg(if self.inspected == Some((row, column)) {
                                theme.accent_soft
                            } else {
                                gpui::transparent_black()
                            })
                            .child(crate::text::shorten(&cell_text(value), 100))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.inspected = Some((row, column));
                                cx.notify();
                            }))
                    }))
            })
            .collect::<Vec<_>>();
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .text_size(px(12.))
            .text_color(theme.text)
            .child(self.result_pager(cx));
        if result.columns.len() > COLUMNS {
            let pages = result.columns.len().div_ceil(COLUMNS);
            panel = panel.child(
                div()
                    .flex()
                    .gap_3()
                    .px_3()
                    .h(px(24.))
                    .child(
                        div()
                            .id("prev-columns")
                            .cursor_pointer()
                            .child("上一组列")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.column_page = this.column_page.saturating_sub(1);
                                cx.notify();
                            })),
                    )
                    .child(format!(
                        "列 {}–{} / {}",
                        start + 1,
                        end,
                        result.columns.len()
                    ))
                    .child(
                        div()
                            .id("next-columns")
                            .cursor_pointer()
                            .child("下一组列")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.column_page = (this.column_page + 1).min(pages - 1);
                                cx.notify();
                            })),
                    ),
            );
        }
        panel = panel.child(
            div()
                .id("result-horizontal")
                .flex_1()
                .min_h(px(0.))
                .overflow_x_scroll()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(width))
                        .h_full()
                        .child(header)
                        .child(
                            div()
                                .id("query-result-scroll")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h(px(0.))
                                .overflow_y_scroll()
                                .children(rows),
                        ),
                ),
        );
        if let Some((row, column)) = self.inspected
            && let Some(value) = result.rows.get(row).and_then(|r| r.get(column))
        {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .max_h(px(140.))
                    .p_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(format!("行 {} · {}", row + 1, result.columns[column].name))
                            .child(
                                div()
                                    .id("copy-inspected-cell")
                                    .cursor_pointer()
                                    .text_color(theme.accent)
                                    .child("复制完整值")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some((row, column)) = this.inspected
                                            && let Some(value) = this
                                                .result
                                                .as_ref()
                                                .and_then(|r| r.rows.get(row))
                                                .and_then(|r| r.get(column))
                                        {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                cell_text(value).to_string(),
                                            ));
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .id("close-inspected-cell")
                                    .cursor_pointer()
                                    .child("关闭")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.inspected = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("cell-inspector-scroll")
                            .overflow_y_scroll()
                            .child(crate::text::shorten(&cell_text(value), 16_384)),
                    ),
            );
        }
        panel.into_any_element()
    }
}

#[cfg(test)]
mod width_tests {
    use super::{COLUMN_WIDTH_MAX, COLUMN_WIDTH_MIN, suggested_width};

    fn width_of(header: &str, values: &[&str]) -> f32 {
        suggested_width(header, values.iter().map(|v| v.to_string()), 12.0)
    }

    #[test]
    fn narrow_values_get_the_minimum_width() {
        assert_eq!(width_of("id", &["7", "12", "9"]), COLUMN_WIDTH_MIN);
    }

    #[test]
    fn long_values_widen_the_column_but_stay_capped() {
        let text = "x".repeat(500);
        let width = width_of("code", &[text.as_str()]);
        assert!(width > COLUMN_WIDTH_MIN);
        assert_eq!(width, COLUMN_WIDTH_MAX);
    }

    #[test]
    fn wide_headers_are_measured_too() {
        assert!(width_of("registered_at_with_a_long_name", &["2026-09-11"]) > COLUMN_WIDTH_MIN);
    }

    #[test]
    fn cjk_characters_count_about_twice_as_wide_as_ascii() {
        assert!(width_of("名称", &["中文中文中文"]) > width_of("name", &["abcdefgh"]));
    }
}
