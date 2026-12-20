use crate::{query_page::cell_preview, theme::Theme};
use gpui::{AnyElement, Context, div, prelude::*, px};
use serde_json::Value;
use superlink_domain::ResultSet;

pub(crate) fn sensitive(name: &str) -> bool {
    let key = name.to_lowercase().replace(['-', '_'], "");
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "apikey",
        "privatekey",
        "credential",
        "密码",
        "密钥",
    ]
    .iter()
    .any(|s| key.contains(s))
}

pub(crate) fn preview(name: &str, value: Option<&Value>) -> String {
    match value {
        None => "—".into(),
        Some(Value::Null) => "NULL".into(),
        Some(_) if sensitive(name) => "••••••".into(),
        Some(Value::String(text)) => format!("“{}”", crate::text::shorten(text, 256)),
        Some(v) => cell_preview(v, 256),
    }
}

pub(crate) fn fields<T: 'static>(
    count: usize,
    row: usize,
    theme: Theme,
    result: fn(&T) -> Option<&ResultSet>,
    select: fn(&mut T, usize, usize),
    cx: &mut Context<T>,
) -> AnyElement {
    gpui::uniform_list(
        ("row-fields", row),
        count,
        cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
            let Some(data) = result(this) else {
                return Vec::new();
            };
            let Some(values) = data.rows.get(row) else {
                return Vec::new();
            };
            range
                .filter_map(|column| {
                    let name = &data.columns.get(column)?.name;
                    let value = preview(name, values.get(column));
                    Some(
                        div()
                            .id(("field", column))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_2()
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.accent_soft))
                            .child(
                                div()
                                    .w(px(180.))
                                    .truncate()
                                    .text_color(theme.muted)
                                    .child(name.clone()),
                            )
                            .child(div().flex_1().truncate().child(value))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                select(this, row, column);
                                cx.notify()
                            }))
                            .into_any_element(),
                    )
                })
                .collect()
        }),
    )
    .h(px(140.))
    .w_full()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserve_null_empty_missing_and_mask() {
        assert_eq!(preview("a", None), "—");
        assert_eq!(preview("a", Some(&Value::Null)), "NULL");
        assert_eq!(preview("a", Some(&Value::String(String::new()))), "“”");
        assert_eq!(
            preview("api_key", Some(&Value::String("test".into()))),
            "••••••"
        );
    }
}
