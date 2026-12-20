use super::*;

impl QueryPage {
    pub(super) fn result_rows(
        &self,
        range: std::ops::Range<usize>,
        columns: std::ops::Range<usize>,
        widths: &[f32],
        padding: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(result) = self.result.as_ref() else {
            return Vec::new();
        };
        let theme = self.theme;
        let start = columns.start;
        let end = columns.end;
        range
            .filter_map(|index| {
                let row = self.display_page * DISPLAY_ROWS + index;
                let values = result.rows.get(row)?;
                Some(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .h(px(crate::ui_typography::row_height(30.)))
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
                        .child(div().w(px(padding.0)).flex_shrink_0())
                        .children((start..end).map(|column| {
                            let value = values.get(column).unwrap_or(&Value::Null);
                            div()
                                .id(SharedString::from(format!("result-cell-{row}-{column}")))
                                .flex_shrink_0()
                                .w(px(widths[column - start]))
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
                                .child(cell_preview(value, 100))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.inspected = Some((row, column));
                                    cx.notify();
                                }))
                        }))
                        .child(div().w(px(padding.1)).flex_shrink_0())
                        .into_any_element(),
                )
            })
            .collect()
    }
}
