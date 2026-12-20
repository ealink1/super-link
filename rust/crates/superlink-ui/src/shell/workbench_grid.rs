use super::workbench_rows::selection_box;
use super::*;
use superlink_domain::ResultSet;

impl SuperLinkApp {
    pub(super) fn workbench_grid(&self, result: &ResultSet, cx: &mut Context<Self>) -> AnyElement {
        let b = self.workbench.as_ref().unwrap();
        let theme = self.theme;
        if b.text_view {
            return div()
                .id("wb-json-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .p_3()
                .text_size(crate::ui_typography::size(12.))
                .text_color(theme.text)
                .child(crate::workbench::json_preview(result))
                .into_any_element();
        }
        let width = |i: usize| b.column_width(i);
        let start = (b.column_page * super::workbench_find::COLUMN_PAGE_SIZE)
            .min(result.columns.len().saturating_sub(1));
        let end = (start + super::workbench_find::COLUMN_PAGE_SIZE).min(result.columns.len());
        let total_width =
            super::workbench_find::INDEX_COLUMN_WIDTH + (start..end).map(width).sum::<f32>();
        let widths = (start..end).map(width).collect::<Vec<_>>();
        let visible = crate::table_layout::ColumnWindow::new(
            &widths,
            -f32::from(b.horizontal.offset().x),
            f32::from(b.horizontal.bounds().size.width),
            super::workbench_find::INDEX_COLUMN_WIDTH,
        );
        let before = visible.before;
        let after = visible.after;
        let end = start + visible.range.end;
        let start = start + visible.range.start;
        let header = div()
            .flex()
            .h(px(46.))
            .flex_shrink_0()
            .bg(theme.button)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("wb-select-all")
                    .flex()
                    .items_center()
                    .gap_2()
                    .w(px(super::workbench_find::INDEX_COLUMN_WIDTH))
                    .flex_shrink_0()
                    .px_2()
                    .cursor_pointer()
                    .h_full()
                    .border_r_1()
                    .border_color(theme.border)
                    .text_color(theme.muted)
                    .child(selection_box(
                        !result.rows.is_empty() && b.selected.len() == result.rows.len(),
                        theme,
                    ))
                    .child("#")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(b) = this.workbench.as_mut() {
                            let len = b.result.as_ref().map(|r| r.rows.len()).unwrap_or(0);
                            if b.selected.len() == len {
                                b.selected.clear();
                            } else {
                                b.selected = (0..len).collect();
                            }
                        }
                        cx.notify();
                    })),
            )
            .child(div().w(px(before)).flex_shrink_0())
            .children(
                result
                    .columns
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(end - start)
                    .map(|(i, column)| {
                        let name = column.name.clone();
                        let tooltip_name = name.clone();
                        let tooltip_column = b.columns.iter().find(|c| c.name == name).cloned();
                        let data_type = b
                            .columns
                            .iter()
                            .find(|c| c.name == name)
                            .map(|c| {
                                format!(
                                    "{}{}",
                                    c.data_type,
                                    if c.primary_key { " · PK" } else { "" }
                                )
                            })
                            .unwrap_or_default();
                        div()
                            .flex()
                            .w(px(width(i)))
                            .flex_shrink_0()
                            .h_full()
                            .border_r_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .id(("wb-column", i))
                                    .flex()
                                    .flex_col()
                                    .justify_center()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .px_2()
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| {
                                            workbench_tooltip::ColumnTooltip::new(
                                                &tooltip_name,
                                                tooltip_column.as_ref(),
                                                theme,
                                            )
                                        })
                                        .into()
                                    })
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(crate::ui_typography::weight(
                                                FontWeight::SEMIBOLD,
                                            ))
                                            .child(column.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_size(crate::ui_typography::size(10.))
                                            .text_color(theme.muted)
                                            .child(data_type),
                                    ),
                            )
                            .child(self.workbench_header_actions(i, &column.name, cx))
                            .child(
                                div()
                                    .id(("wb-column-resize", i))
                                    .w(px(5.))
                                    .h_full()
                                    .cursor(gpui::CursorStyle::ResizeLeftRight)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this, event: &gpui::MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                if event.click_count == 2 {
                                                    if let Some(b) = this.workbench.as_mut() {
                                                        b.column_widths.remove(&i);
                                                    }
                                                    this.wb_column_drag = None;
                                                    cx.notify();
                                                    return;
                                                }
                                                let w = this
                                                    .workbench
                                                    .as_ref()
                                                    .map(|b| b.column_width(i))
                                                    .unwrap_or(100.);
                                                this.wb_column_drag =
                                                    Some((i, event.position.x, w));
                                                cx.notify();
                                            },
                                        ),
                                    ),
                            )
                    }),
            )
            .child(div().w(px(after)).flex_shrink_0());
        let active_cell = b.find.matches(result).get(b.find.current).copied();
        let find_bar = self
            .workbench
            .as_ref()
            .is_some_and(|b| b.find.open)
            .then(|| self.workbench_find_bar(cx));
        let mut panel = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .text_size(crate::ui_typography::size(12.))
            .text_color(theme.text)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                use gpui::Focusable as _;
                if let Some(bench) = this.workbench.as_ref()
                    && bench.find.open
                    && this.wb_find.read(cx).focus_handle(cx).is_focused(window)
                {
                    match event.keystroke.key.as_str() {
                        "escape" => {
                            cx.stop_propagation();
                            this.close_workbench_find(cx);
                            return;
                        }
                        "enter" => {
                            cx.stop_propagation();
                            let delta = if event.keystroke.modifiers.shift {
                                -1
                            } else {
                                1
                            };
                            this.step_workbench_find(delta, cx);
                            return;
                        }
                        _ => {}
                    }
                }
                if event.keystroke.key == "f" && event.keystroke.modifiers.secondary() {
                    cx.stop_propagation();
                    this.open_workbench_find(window, cx);
                }
            }))
            .children(find_bar)
            .child(
                div()
                    .id("wb-horizontal")
                    .w_full()
                    .min_w(px(0.))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_x_scroll()
                    .track_scroll(&b.horizontal)
                    .map(|mut element| {
                        element.style().restrict_scroll_to_axis = Some(true);
                        element
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(total_width))
                            .h_full()
                            .child(header)
                            .child(
                                gpui::uniform_list(
                                    "wb-vertical",
                                    result.rows.len(),
                                    cx.processor(move |this, range, _, cx| {
                                        this.workbench_rows(
                                            range,
                                            start..end,
                                            (before, after),
                                            active_cell,
                                            cx,
                                        )
                                    }),
                                )
                                .flex_1()
                                .min_h(px(0.))
                                .w_full()
                                .track_scroll(b.vertical.clone()),
                            ),
                    ),
            );
        panel = panel.child(self.workbench_scrollbar(cx));
        if let Some((row, column)) = b.inspected
            && let Some(value) = result.rows.get(row).and_then(|r| r.get(column))
        {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .max_h(px(if b.row_details { 200. } else { 100. }))
                    .border_t_1()
                    .border_color(theme.border)
                    .p_2()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(div().max_w(px(230.)).truncate().child(format!(
                                "行 {} · {}",
                                row + 1,
                                result.columns[column].name
                            )))
                            .child(self.edit_button(
                                "wb-details",
                                if b.row_details {
                                    "单元格"
                                } else {
                                    "行详情"
                                },
                                |this, cx| {
                                    if let Some(b) = this.workbench.as_mut() {
                                        b.row_details = !b.row_details;
                                    }
                                    cx.notify()
                                },
                                cx,
                            ))
                            .child(self.edit_button(
                                "wb-close-cell",
                                "关闭",
                                |this, cx| {
                                    if let Some(b) = this.workbench.as_mut() {
                                        b.inspected = None;
                                    }
                                    cx.notify()
                                },
                                cx,
                            ))
                            .child(self.edit_button(
                                "wb-copy-cell",
                                "复制完整值",
                                |this, cx| {
                                    if let Some(b) = this.workbench.as_ref()
                                        && let Some((row, col)) = b.inspected
                                        && let Some(v) = b
                                            .result
                                            .as_ref()
                                            .and_then(|r| r.rows.get(row))
                                            .and_then(|r| r.get(col))
                                    {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            crate::query_page::cell_text(v).to_string(),
                                        ));
                                    }
                                },
                                cx,
                            )),
                    )
                    .child(if b.row_details {
                        crate::row_details::fields(
                            result.columns.len(),
                            row,
                            theme,
                            |app| app.workbench.as_ref()?.result.as_ref(),
                            |app, r, c| {
                                if let Some(b) = app.workbench.as_mut() {
                                    b.inspected = Some((r, c));
                                    b.row_details = false
                                }
                            },
                            cx,
                        )
                    } else {
                        div()
                            .id("wb-inspected-value")
                            .overflow_y_scroll()
                            .child(crate::query_page::cell_preview(value, 16_384))
                            .into_any_element()
                    }),
            );
        }
        panel.into_any_element()
    }
}
