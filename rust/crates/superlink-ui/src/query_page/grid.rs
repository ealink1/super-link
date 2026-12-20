use super::*;
const COLUMNS: usize = 40;

use crate::table_layout::suggested_width;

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
            .map(|value| cell_preview(value, 120));
        suggested_width(header, values, 12.0)
    }
    pub(super) fn result_grid(&self, result: &ResultSet, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let start = self.column_page * COLUMNS;
        let end = (start + COLUMNS).min(result.columns.len());
        let widths = (start..end)
            .map(|index| self.column_width_for(result, index))
            .collect::<Vec<_>>();
        let width = ROW_NUMBER_WIDTH + widths.iter().sum::<f32>();
        let visible = crate::table_layout::ColumnWindow::new(
            &widths,
            -f32::from(self.result_horizontal.offset().x),
            f32::from(self.result_horizontal.bounds().size.width),
            ROW_NUMBER_WIDTH,
        );
        let before = visible.before;
        let after = visible.after;
        let visible_widths = widths[visible.range.clone()].to_vec();
        let page_start = start;
        let visible_start = start + visible.range.start;
        let visible_end = start + visible.range.end;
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
            .child(div().w(px(before)).flex_shrink_0())
            .children((visible_start..visible_end).map(|index| {
                let width = widths[index - page_start];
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
                            .font_weight(crate::ui_typography::weight(FontWeight::BOLD))
                            .child(result.columns[index].name.clone()),
                    )
                    // 右缘拖动区：与单元格竖线重合，悬停时高亮。
                    .child(
                        div()
                            .id(("column-divider", index))
                            .absolute()
                            .right(px(0.))
                            .top(px(0.))
                            .w(px(8.))
                            .hover(move |s| s.bg(theme.accent_soft))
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
            }))
            .child(div().w(px(after)).flex_shrink_0());
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .text_size(crate::ui_typography::size(12.))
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
                .track_scroll(&self.result_horizontal)
                .map(|mut element| {
                    // Do not let the horizontal parent reinterpret wheel Y as X,
                    // including when the nested row list reaches an edge.
                    element.style().restrict_scroll_to_axis = Some(true);
                    element
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(width))
                        .h_full()
                        .child(header)
                        .child(
                            gpui::uniform_list(
                                "query-result-scroll",
                                result
                                    .rows
                                    .len()
                                    .saturating_sub(self.display_page * DISPLAY_ROWS)
                                    .min(DISPLAY_ROWS),
                                cx.processor(move |this, range, _, cx| {
                                    this.result_rows(
                                        range,
                                        visible_start..visible_end,
                                        &visible_widths,
                                        (before, after),
                                        cx,
                                    )
                                }),
                            )
                            .track_scroll(self.result_vertical.clone())
                            .flex_1()
                            .min_h(px(0.))
                            .w_full()
                            .map(|mut element| {
                                // Trackpad horizontal motion belongs to the outer
                                // viewport, never to the vertical row list.
                                element.style().restrict_scroll_to_axis = Some(true);
                                element
                            }),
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
                    .max_h(px(if self.row_details { 200. } else { 140. }))
                    .p_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .child(div().max_w(px(180.)).truncate().child(format!(
                                "行 {} · {}",
                                row + 1,
                                result.columns[column].name
                            )))
                            .child(
                                div()
                                    .id("query-row-details")
                                    .cursor_pointer()
                                    .text_color(theme.accent)
                                    .child(if self.row_details {
                                        "单元格"
                                    } else {
                                        "行详情"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.row_details = !this.row_details;
                                        cx.notify()
                                    })),
                            )
                            .child(self.cell_tools(row, column, cx))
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
                    .child(if self.row_details {
                        crate::row_details::fields(
                            result.columns.len(),
                            row,
                            theme,
                            |page| page.result.as_ref(),
                            |page, r, c| {
                                page.inspected = Some((r, c));
                                page.row_details = false
                            },
                            cx,
                        )
                    } else {
                        div()
                            .id("cell-inspector-scroll")
                            .overflow_y_scroll()
                            .child(crate::query_page::cell_preview(value, 16_384))
                            .into_any_element()
                    }),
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
