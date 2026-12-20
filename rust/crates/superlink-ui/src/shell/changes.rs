use super::*;
use crate::row_details::preview;
use superlink_sql::RowChange;

fn diff(change: &RowChange, name: &str) -> (String, String) {
    (
        preview(name, change.original.get(name)),
        preview(name, change.values.get(name)),
    )
}

impl SuperLinkApp {
    pub(super) fn changes_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bench = self.workbench.as_ref()?;
        let last = bench.edits.len().checked_sub(1)?;
        let index = bench.diff_index?.min(last);
        let (&row, change) = bench.edits.iter().nth(index)?;
        let theme = self.theme;
        let (kind, fields) = match change.kind.as_str() {
            "delete" => ("删除", &change.original),
            "insert" => ("新增", &change.values),
            _ => ("更新", &change.values),
        };
        let number = (bench.page.saturating_sub(1) as usize) * bench.page_size as usize + row + 1;
        let move_to = |target| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                if let Some(b) = this.workbench.as_mut() {
                    b.diff_index = target;
                }
                cx.notify();
            }
        };
        let list = gpui::uniform_list(
            ("diff-fields", row),
            fields.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, _| {
                let Some(change) = this.workbench.as_ref().and_then(|b| b.edits.get(&row)) else {
                    return Vec::new();
                };
                let fields = if change.kind == "delete" {
                    &change.original
                } else {
                    &change.values
                };
                fields
                    .keys()
                    .skip(range.start)
                    .take(range.len())
                    .map(|name| {
                        let (old, new) = diff(change, name);
                        div()
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(160.)).truncate().child(name.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(theme.danger)
                                    .child(old),
                            )
                            .child("→")
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(theme.success)
                                    .child(new),
                            )
                            .into_any_element()
                    })
                    .collect()
            }),
        )
        .w_full()
        .h(px(28. * fields.len().min(4) as f32));
        Some(
            div()
                .bg(theme.canvas)
                .rounded_md()
                .px_3()
                .py_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(format!(
                            "{} / {}   ·   {kind}第 {number} 行   ·   原值 → 新值",
                            index + 1,
                            last + 1
                        ))
                        .child(self.edit_button(
                            "prev-diff",
                            "上一行",
                            move_to(Some(index.checked_sub(1).unwrap_or(last))),
                            cx,
                        ))
                        .child(self.edit_button(
                            "next-diff",
                            "下一行",
                            move_to(Some((index + 1) % (last + 1))),
                            cx,
                        ))
                        .child(self.edit_button("hide-diff", "收起", move_to(None), cx)),
                )
                .when(fields.is_empty(), |s| s.child("尚未设置字段"))
                .when(!fields.is_empty(), |s| s.child(list))
                .into_any_element(),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diff_distinguishes_delete_from_setting_null() {
        let mut change = RowChange::default();
        change.original.insert("n".into(), 1.into());
        assert_eq!(diff(&change, "n"), ("1".into(), "—".into()));
        change.values.insert("n".into(), serde_json::Value::Null);
        assert_eq!(diff(&change, "n"), ("1".into(), "NULL".into()));
    }
}
