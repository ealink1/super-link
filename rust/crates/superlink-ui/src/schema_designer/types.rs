use super::*;
use gpui::{Focusable, KeyDownEvent, ScrollHandle};

const MYSQL: &[&str] = &[
    "tinyint",
    "tinyint(1)",
    "smallint",
    "mediumint",
    "int",
    "bigint",
    "float",
    "double",
    "decimal(10,2)",
    "char(1)",
    "varchar(255)",
    "binary(16)",
    "varbinary(255)",
    "bit(1)",
    "text",
    "mediumtext",
    "longtext",
    "date",
    "time",
    "datetime",
    "timestamp",
    "json",
    "blob",
    "boolean",
];
const POSTGRES: &[&str] = &[
    "smallint",
    "integer",
    "bigint",
    "numeric(10,2)",
    "real",
    "double precision",
    "char(1)",
    "varchar(255)",
    "bit(1)",
    "varbit(16)",
    "text",
    "date",
    "time",
    "timestamp",
    "timestamptz",
    "interval",
    "boolean",
    "json",
    "jsonb",
    "uuid",
    "bytea",
];
const SQLITE: &[&str] = &["INTEGER", "TEXT", "REAL", "BLOB", "NUMERIC"];

pub(super) struct TypePicker {
    row: String,
    choices: Vec<&'static str>,
    selected: Option<usize>,
    scroll: ScrollHandle,
}

impl TypePicker {
    fn new(row: &str, choices: Vec<&'static str>) -> Option<Self> {
        (!choices.is_empty()).then(|| Self {
            row: row.into(),
            choices,
            selected: None,
            scroll: ScrollHandle::new(),
        })
    }

    fn step(&mut self, prefix: &str) {
        let next = match (prefix, self.selected) {
            ("up", Some(index)) => index.saturating_sub(1),
            ("up", None) => self.choices.len() - 1,
            (_, Some(index)) => (index + 1).min(self.choices.len() - 1),
            (_, None) => 0,
        };
        self.selected = Some(next);
        self.scroll.scroll_to_item(next);
    }
}

pub(super) fn type_key(data_type: &str) -> String {
    data_type
        .trim()
        .trim_end_matches("[]")
        .trim()
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The length column models declared limits and precision, not legacy integer
/// display widths or SQLite's unenforced type annotations.
pub(super) fn supports_length(dialect: &str, data_type: &str) -> bool {
    let key = type_key(data_type);
    match superlink_sql::structure_dialect(dialect) {
        "mysql" => matches!(
            key.as_str(),
            "char"
                | "character"
                | "varchar"
                | "character varying"
                | "binary"
                | "varbinary"
                | "bit"
                | "decimal"
                | "dec"
                | "numeric"
                | "fixed"
                | "float"
                | "double"
                | "double precision"
                | "time"
                | "datetime"
                | "timestamp"
        ),
        "postgres" => matches!(
            key.as_str(),
            "char"
                | "character"
                | "varchar"
                | "character varying"
                | "bpchar"
                | "bit"
                | "bit varying"
                | "varbit"
                | "numeric"
                | "decimal"
                | "float"
                | "time"
                | "timetz"
                | "timestamp"
                | "timestamptz"
                | "interval"
                | "time with time zone"
                | "time without time zone"
                | "timestamp with time zone"
                | "timestamp without time zone"
        ),
        _ => false,
    }
}

fn suffix_index(data_type: &str) -> usize {
    let lowered = data_type.to_ascii_lowercase();
    let without_array = lowered.strip_suffix("[]").unwrap_or(&lowered);
    for suffix in [" with time zone", " without time zone"] {
        if let Some(base) = without_array.strip_suffix(suffix) {
            return base.len();
        }
    }
    without_array.len()
}

/// Split numeric modifiers only. Named or quoted arguments remain intact.
pub(super) fn split_type(data_type: &str) -> (String, String) {
    let data_type = data_type.trim();
    let head = &data_type[..suffix_index(data_type)];
    if let Some(end) = head.strip_suffix(')')
        && let Some((base, length)) = end.split_once('(')
        && !length.is_empty()
        && length.split(',').all(|part| {
            let digits = part.trim().strip_prefix('-').unwrap_or(part.trim());
            !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return (
            format!("{}{}", base.trim_end(), &data_type[head.len()..]),
            length.trim().into(),
        );
    }
    (data_type.into(), String::new())
}

pub(super) fn join_type(data_type: &str, length: &str) -> String {
    let data_type = data_type.trim();
    let length = length.trim();
    if length.is_empty() || data_type.contains('(') {
        return data_type.into();
    }
    let offset = suffix_index(data_type);
    format!("{}({length}){}", &data_type[..offset], &data_type[offset..])
}

fn types_for(dialect: &str) -> &'static [&'static str] {
    match superlink_sql::structure_dialect(dialect) {
        "sqlite" => SQLITE,
        "postgres" => POSTGRES,
        _ => MYSQL,
    }
}

fn default_length(dialect: &str, base: &str) -> String {
    let key = type_key(base);
    if !supports_length(dialect, base) {
        return String::new();
    }
    types_for(dialect)
        .iter()
        .find_map(|option| {
            let (name, length) = split_type(option);
            (!length.is_empty() && type_key(&name) == key).then_some(length)
        })
        .unwrap_or_default()
}

#[derive(Default)]
pub(super) struct FieldLength {
    pub(super) manual: Option<String>,
    legacy: Option<(String, String)>,
}

impl FieldLength {
    pub(super) fn declared(dialect: &str, base: &str, length: String) -> Self {
        if supports_length(dialect, base) {
            // A stored non-default declaration (including explicitly no length)
            // is user data. Only the standard preset starts as automatic.
            Self {
                manual: (length != default_length(dialect, base)).then_some(length),
                legacy: None,
            }
        } else {
            Self {
                manual: None,
                legacy: (!length.is_empty()).then(|| (type_key(base), length)),
            }
        }
    }

    fn legacy_for(&self, base: &str) -> Option<&str> {
        self.legacy
            .as_ref()
            .filter(|(owner, _)| owner == &type_key(base))
            .map(|(_, length)| length.as_str())
    }

    pub(super) fn effective(&self, dialect: &str, base: &str) -> String {
        if supports_length(dialect, base) {
            self.manual
                .clone()
                .unwrap_or_else(|| default_length(dialect, base))
        } else {
            self.legacy_for(base).unwrap_or_default().into()
        }
    }

    pub(super) fn displayed(&self, dialect: &str, base: &str) -> String {
        if !supports_length(dialect, base) && self.legacy_for(base).is_none() {
            return self.manual.clone().unwrap_or_default();
        }
        self.effective(dialect, base)
    }

    fn change_type(&mut self, dialect: &str, base: &str, inline: &str, picked: bool) -> bool {
        let key = type_key(base);
        if picked || self.legacy.as_ref().is_some_and(|(owner, _)| *owner != key) {
            self.legacy = None;
        }
        if inline.is_empty() {
            return true;
        }
        if supports_length(dialect, base) {
            if !picked {
                self.manual = Some(inline.into());
            }
            return true;
        }
        if superlink_sql::structure_dialect(dialect) == "mysql" && key == "tinyint" && inline == "1"
        {
            self.legacy = Some((key, inline.into()));
            return true;
        }
        false
    }
}

fn matches_for(dialect: &str, typed: &str) -> Vec<&'static str> {
    let list = types_for(dialect);
    let typed = typed.trim().to_ascii_lowercase();
    let mut result: Vec<_> = list
        .iter()
        .copied()
        .filter(|value| value.to_ascii_lowercase().contains(&typed))
        .collect();
    result.sort_by_key(|value| {
        let lower = value.to_ascii_lowercase();
        if lower == typed {
            0
        } else if lower.starts_with(&typed) {
            1
        } else {
            2
        }
    });
    result
}

impl FieldRow {
    pub(super) fn sync_length(&self, dialect: &str, base: &str, cx: &mut Context<SchemaDesigner>) {
        let value = self.field_length.displayed(dialect, base);
        self.length.update(cx, |editor, cx| {
            if editor.text() != value {
                editor.set_text(value, cx);
            }
            editor.set_enabled(supports_length(dialect, base), cx);
        });
    }
}

impl SchemaDesigner {
    pub(super) fn type_changed(&mut self, id: &str, text: &str, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let dialect = self.profile.sql_dialect();
        let Some(row) = self
            .rows
            .iter_mut()
            .find(|row| row.id == id && row.base.writable())
        else {
            return;
        };
        if row.data_type.read(cx).text() != text {
            return; // A later edit or selection has already won.
        }
        let (base, length) = split_type(text);
        let inline = !length.is_empty();
        let accepted = row.field_length.change_type(dialect, &base, &length, false);
        if inline {
            row.data_type
                .update(cx, |editor, cx| editor.set_text(base.clone(), cx));
        }
        row.sync_length(dialect, &base, cx);
        self.type_picker = if inline {
            None
        } else {
            TypePicker::new(id, matches_for(dialect, text))
        };
        self.changed(cx);
        if !accepted {
            self.note = Some("该字段类型不支持自定义长度。".into());
        }
    }

    fn choose_type(&mut self, id: &str, value: &str, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let dialect = self.profile.sql_dialect();
        if let Some(row) = self
            .rows
            .iter_mut()
            .find(|row| row.id == id && row.base.writable())
        {
            let (base, length) = split_type(value);
            row.field_length.change_type(dialect, &base, &length, true);
            row.data_type
                .update(cx, |editor, cx| editor.set_text(base.clone(), cx));
            row.sync_length(dialect, &base, cx);
            self.type_picker = None;
            self.changed(cx);
        }
    }

    pub(super) fn length_cell(&self, row: &FieldRow, width: f32, cx: &Context<Self>) -> AnyElement {
        div()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .flex()
            .text_color(
                if supports_length(self.profile.sql_dialect(), row.data_type.read(cx).text()) {
                    self.theme.text
                } else {
                    self.theme.muted
                },
            )
            .child(self.editor_cell(&row.length, width))
            .into_any_element()
    }

    pub(super) fn type_cell(
        &self,
        row: &FieldRow,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id.clone();
        let menu_id = id.clone();
        let input = row.data_type.clone();
        let theme = self.theme;
        let enabled = self.editable() && row.base.writable();
        div()
            .id(SharedString::from(format!("schema-type-{}", row.id)))
            .relative()
            .flex()
            .items_center()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let Some(picker) = this.type_picker.as_mut().filter(|picker| picker.row == id)
                else {
                    return;
                };
                if event.keystroke.modifiers.platform || event.keystroke.modifiers.control {
                    return;
                }
                match event.keystroke.key.as_str() {
                    key @ ("up" | "down") => picker.step(key),
                    "enter" => {
                        let value = picker.choices[picker.selected.unwrap_or(0)];
                        this.choose_type(&id, value, cx);
                    }
                    "escape" => this.type_picker = None,
                    "tab" => {
                        this.type_picker = None;
                        cx.notify();
                        return;
                    }
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .child(div().flex_1().min_w(px(0.)).child(row.data_type.clone()))
            .child(
                div()
                    .id("schema-type-menu-button")
                    .w(px(18.))
                    .text_color(if enabled { theme.text } else { theme.muted })
                    .when(enabled, |button| button.cursor_pointer())
                    .child("⌄")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !enabled || !this.editable() {
                            return;
                        }
                        input.read(cx).focus_handle(cx).focus(window);
                        this.type_picker =
                            TypePicker::new(&menu_id, matches_for(this.profile.sql_dialect(), ""));
                        cx.notify();
                    })),
            )
            .children(
                self.type_picker
                    .as_ref()
                    .filter(|picker| picker.row == row.id)
                    .map(|picker| self.type_popup(picker, cx)),
            )
            .into_any_element()
    }

    pub(super) fn dismiss_unfocused_type_picker(&mut self, window: &Window, cx: &Context<Self>) {
        if self.type_picker.as_ref().is_some_and(|picker| {
            !self.rows.iter().any(|row| {
                row.id == picker.row && row.data_type.read(cx).focus_handle(cx).is_focused(window)
            })
        }) {
            self.type_picker = None;
        }
    }

    fn type_popup(&self, picker: &TypePicker, cx: &mut Context<Self>) -> gpui::Div {
        let theme = self.theme;
        let menu = div()
            .id("schema-type-menu")
            .flex()
            .flex_col()
            .w(px(190.))
            .max_h(px(260.))
            .overflow_y_scroll()
            .track_scroll(&picker.scroll)
            .bg(theme.surface)
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.type_picker = None;
                cx.notify();
            }))
            .children(picker.choices.iter().enumerate().map(|(i, &value)| {
                let id = picker.row.clone();
                let (base, length) = split_type(value);
                div()
                    .id(("schema-type-option", i))
                    .flex()
                    .items_center()
                    .h(px(28.))
                    .flex_shrink_0()
                    .px_3()
                    .cursor_pointer()
                    .when(picker.selected == Some(i), |row| row.bg(theme.accent_soft))
                    .hover(move |row| row.bg(theme.accent_soft))
                    .justify_between()
                    .gap_2()
                    .child(base)
                    .children(
                        (!length.is_empty()).then(|| div().text_color(theme.muted).child(length)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_type(&id, value, cx)))
            }));
        div()
            .absolute()
            .left_0()
            .top(px(36.))
            .child(gpui::deferred(gpui::anchored().child(menu)).with_priority(2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_prioritize_exact_and_prefix_matches() {
        assert_eq!(matches_for("mysql", "IN").first(), Some(&"int"));
        assert!(matches_for("mysql", "in").contains(&"bigint"));
        assert_eq!(matches_for("postgres", "JSo"), ["json", "jsonb"]);
        assert_eq!(matches_for("sqlite", "in"), ["INTEGER"]);
        assert!(matches_for("postgres", "varchar(64)").is_empty());
    }

    #[test]
    fn length_is_dialect_specific() {
        assert!(supports_length("mysql", "VARCHAR"));
        assert!(supports_length("mariadb", "decimal"));
        assert!(supports_length("postgres", "timestamp with time zone"));
        assert!(supports_length("postgres", "character varying[]"));
        for name in ["int", "bigint", "tinyint", "text", "json", "boolean"] {
            assert!(!supports_length("mysql", name));
        }
        assert!(!supports_length("postgres", "integer"));
        assert!(!supports_length("sqlite", "varchar"));
    }

    #[test]
    fn manual_length_survives_preset_selection_and_disabled_types() {
        let mut length = FieldLength::declared("mysql", "varchar", "64".into());
        assert!(length.change_type("mysql", "decimal", "10,2", true));
        assert_eq!(length.effective("mysql", "decimal"), "64");
        assert!(length.change_type("mysql", "text", "", true));
        assert_eq!(length.displayed("mysql", "text"), "64");
        assert_eq!(
            join_type("text", &length.effective("mysql", "text")),
            "text"
        );
        assert!(length.change_type("mysql", "varchar", "255", true));
        assert_eq!(
            join_type("varchar", &length.effective("mysql", "varchar")),
            "varchar(64)"
        );
    }

    #[test]
    fn default_lengths_follow_type_but_manual_clear_or_inline_entry_do_not() {
        let mut length = FieldLength::declared("mysql", "varchar", "255".into());
        assert!(length.manual.is_none());
        assert!(length.change_type("mysql", "decimal", "10,2", true));
        assert_eq!(length.effective("mysql", "decimal"), "10,2");
        length.manual = Some(String::new());
        assert!(length.change_type("mysql", "varchar", "255", true));
        assert_eq!(length.effective("mysql", "varchar"), "");
        assert!(length.change_type("mysql", "varchar", "128", false));
        assert_eq!(length.effective("mysql", "varchar"), "128");
    }

    #[test]
    fn legacy_preset_does_not_overwrite_manual_length() {
        let mut length = FieldLength::declared("mysql", "varchar", "64".into());
        assert!(length.change_type("mysql", "tinyint", "1", true));
        assert_eq!(length.effective("mysql", "tinyint"), "1");
        assert!(length.change_type("mysql", "varchar", "255", true));
        assert_eq!(length.effective("mysql", "varchar"), "64");
    }

    #[test]
    fn lengths_round_trip_without_rewriting_other_type_arguments() {
        for (inline, base, length) in [
            ("tinyint(1)", "tinyint", "1"),
            ("numeric(10, 2)", "numeric", "10, 2"),
            ("varchar(64)[]", "varchar[]", "64"),
            (
                "timestamp(3) with time zone",
                "timestamp with time zone",
                "3",
            ),
            ("enum('a','b')", "enum('a','b')", ""),
        ] {
            assert_eq!(split_type(inline), (base.into(), length.into()));
            assert_eq!(join_type(base, length), inline);
        }
    }
}
