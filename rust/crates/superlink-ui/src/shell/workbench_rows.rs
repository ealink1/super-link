use super::*;

impl SuperLinkApp {
    pub(super) fn workbench_rows(
        &self,
        range: std::ops::Range<usize>,
        columns: std::ops::Range<usize>,
        padding: (f32, f32),
        active_cell: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(b) = self.workbench.as_ref() else {
            return Vec::new();
        };
        let Some(result) = b.result.as_ref() else {
            return Vec::new();
        };
        let theme = self.theme;
        let start = columns.start;
        let end = columns.end;
        let width = |i: usize| b.column_width(i);
        range
            .filter_map(|row| {
                let values = result.rows.get(row)?;
                Some(
                    div()
                        .id(("wb-row", row))
                        .flex()
                        .w_full()
                        .h(px(super::workbench_find::ROW_HEIGHT))
                        .flex_shrink_0()
                        .bg(if b.selected.contains(&row) {
                            theme.accent_soft
                        } else if row % 2 == 0 {
                            theme.surface
                        } else {
                            theme.canvas
                        })
                        .border_b_1()
                        .border_color(theme.border.opacity(0.45))
                        .hover(move |style| style.bg(theme.button))
                        .child(
                            div()
                                .id(("wb-select-row", row))
                                .flex()
                                .items_center()
                                .gap_2()
                                .w(px(super::workbench_find::INDEX_COLUMN_WIDTH))
                                .h_full()
                                .flex_shrink_0()
                                .px_2()
                                .cursor_pointer()
                                .text_color(theme.muted)
                                .border_r_1()
                                .border_color(theme.border.opacity(0.45))
                                .child(selection_box(b.selected.contains(&row), theme))
                                .child(((b.page - 1) * b.page_size + row as u32 + 1).to_string())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(b) = this.workbench.as_mut()
                                        && !b.selected.remove(&row)
                                    {
                                        b.selected.insert(row);
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(div().w(px(padding.0)).flex_shrink_0())
                        .children(
                            result
                                .columns
                                .iter()
                                .enumerate()
                                .skip(start)
                                .take(end - start)
                                .map(|(column, _)| {
                                    let value =
                                        values.get(column).unwrap_or(&serde_json::Value::Null);
                                    let selected = b.inspected == Some((row, column));
                                    let hit = b.find.hits(value);
                                    let active = b.find.open && active_cell == Some((row, column));
                                    div()
                                        .id(SharedString::from(format!("wb-cell-{row}-{column}")))
                                        .flex()
                                        .items_center()
                                        .w(px(width(column)))
                                        .h_full()
                                        .flex_shrink_0()
                                        .px_2()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .cursor_pointer()
                                        .map(|cell| {
                                            if selected {
                                                cell.border_1().border_color(theme.accent)
                                            } else {
                                                cell.border_r_1()
                                                    .border_color(theme.border.opacity(0.4))
                                            }
                                        })
                                        .bg(if active {
                                            theme.warning_bg
                                        } else if hit {
                                            theme.warning_bg.opacity(0.65)
                                        } else if selected {
                                            theme.accent_soft
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .text_color(if value.is_null() {
                                            theme.muted
                                        } else {
                                            theme.text
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .truncate()
                                                .child(crate::query_page::cell_preview(value, 180)),
                                        )
                                        .on_click(cx.listener(
                                            move |this, event: &gpui::ClickEvent, _, cx| {
                                                if let Some(b) = this.workbench.as_mut() {
                                                    b.inspected = Some((row, column));
                                                }
                                                if event.click_count() == 2 {
                                                    this.open_data_cell(row, column, cx);
                                                }
                                                cx.notify();
                                            },
                                        ))
                                }),
                        )
                        .child(div().w(px(padding.1)).flex_shrink_0())
                        .into_any_element(),
                )
            })
            .collect()
    }
}

pub(super) fn selection_box(checked: bool, theme: Theme) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(12.))
        .h(px(12.))
        .flex_shrink_0()
        .rounded(px(3.))
        .border_1()
        .border_color(if checked { theme.accent } else { theme.muted })
        .bg(if checked { theme.accent } else { theme.surface })
        .children(checked.then(|| icons::icon("shell/check.svg", 10., gpui::rgb(0xffffff).into())))
        .into_any_element()
}
