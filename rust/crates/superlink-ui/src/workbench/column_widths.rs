use super::Workbench;
use crate::table_layout::{COLUMN_SAMPLE_ROWS, COLUMN_WIDTH_MAX, text_width};
use serde_json::Value;
use superlink_domain::ResultSet;

pub(crate) const COLUMN_WIDTH_MIN: f32 = 88.;
pub(crate) const COLUMN_DRAG_MAX: f32 = 640.;

impl Workbench {
    /// Manual widths survive paging and refresh; automatic widths come from the current page.
    pub(crate) fn column_width(&self, index: usize) -> f32 {
        self.column_widths
            .get(&index)
            .copied()
            .or_else(|| self.auto_column_widths.get(index).copied())
            .unwrap_or(100.)
    }

    pub(crate) fn fit_columns(&mut self) {
        self.column_widths.clear();
        self.refresh_auto_columns();
        self.horizontal
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    }

    pub(crate) fn refresh_auto_columns(&mut self) {
        if let Some(result) = &self.result {
            self.auto_column_widths = self.measure_columns(result);
        }
    }

    pub(super) fn measure_columns(&self, result: &ResultSet) -> Vec<f32> {
        let metadata = self
            .columns
            .iter()
            .map(|column| (column.name.as_str(), column))
            .collect::<std::collections::HashMap<_, _>>();
        result
            .columns
            .iter()
            .enumerate()
            .map(|(index, column)| {
                // Name, filter, sort and resize targets occupy the first header line.
                let mut width = text_width(&column.name, 12.) + 64.;
                if let Some(column) = metadata.get(column.name.as_str()) {
                    let label = format!(
                        "{}{}",
                        column.data_type,
                        if column.primary_key { " · PK" } else { "" }
                    );
                    width = width.max(text_width(&label, 10.) + 24.);
                }
                for value in result
                    .rows
                    .iter()
                    .take(COLUMN_SAMPLE_ROWS)
                    .filter_map(|row| row.get(index))
                {
                    let content = match value {
                        Value::String(text) => text_width(text, 12.),
                        Value::Null => text_width("NULL", 12.),
                        Value::Bool(flag) => text_width(if *flag { "true" } else { "false" }, 12.),
                        Value::Number(number) => text_width(&number.to_string(), 12.),
                        // Do not serialize arbitrarily large nested JSON just to estimate width.
                        Value::Array(_) | Value::Object(_) => COLUMN_WIDTH_MAX,
                    };
                    width = width.max(content + 24.);
                }
                width.clamp(COLUMN_WIDTH_MIN, COLUMN_WIDTH_MAX)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superlink_domain::Column;

    fn result(name: &str, values: &[Value]) -> ResultSet {
        ResultSet {
            columns: vec![Column {
                name: name.into(),
                ..Default::default()
            }],
            rows: values.iter().map(|value| vec![value.clone()]).collect(),
            ..Default::default()
        }
    }
    fn bench() -> Workbench {
        Workbench::new(0, String::new(), "items".into(), Vec::new())
    }

    #[test]
    fn dates_paths_and_cjk_expand_instead_of_using_a_fixed_width() {
        let mut bench = bench();
        for value in [
            "2026-06-09T08:36:59",
            "/dealer/batch_gen_user/list",
            "查询子经销商列表",
        ] {
            bench.set_data(result("value", &[Value::from(value)]), None);
            assert!(bench.column_width(0) >= text_width(value, 12.) + 24.);
        }
    }

    #[test]
    fn paging_preserves_manual_widths_and_fit_restores_automatic_widths() {
        let mut bench = bench();
        bench.set_data(result("name", &[Value::from("short")]), None);
        bench.column_widths.insert(0, 310.);
        let mut next = result("name", &[Value::from("a much longer value")]);
        next.columns[0].id = "fresh-result-identifier".into();
        bench.set_data(next, None);
        assert_eq!(bench.column_width(0), 310.);
        bench.fit_columns();
        assert!(bench.column_widths.is_empty());
        assert!(bench.column_width(0) < 310.);
        bench.column_widths.insert(0, 310.);
        bench.set_data(result("different_column", &[Value::Null]), None);
        assert!(bench.column_widths.is_empty());
    }

    #[test]
    fn sampling_and_extreme_values_are_bounded() {
        let mut bench = bench();
        let mut values = vec![Value::Null; COLUMN_SAMPLE_ROWS];
        values.push(Value::from("x".repeat(100_000)));
        bench.set_data(result("id", &values), None);
        assert_eq!(bench.column_width(0), COLUMN_WIDTH_MIN);
        bench.set_data(result("value", &[Value::from("汉".repeat(1000))]), None);
        assert_eq!(bench.column_width(0), COLUMN_WIDTH_MAX);
        bench.set_data(result("value", &[]), None);
        assert!(bench.column_width(0).is_finite());
    }

    #[test]
    fn type_and_primary_key_labels_have_room_even_without_rows() {
        let mut bench = bench();
        let data_type = "decimal(38,12)";
        bench.columns.push(superlink_drivers::ColumnEntry {
            name: "id".into(),
            data_type: data_type.into(),
            primary_key: true,
            nullable: false,
            default_value: None,
            comment: None,
            extra: String::new(),
        });
        bench.set_data(result("id", &[]), None);
        assert!(bench.column_width(0) >= text_width(&format!("{data_type} · PK"), 10.) + 24.);
    }

    #[test]
    fn larger_interface_text_reflows_auto_columns_without_discarding_manual_widths() {
        crate::ui_typography::set_preferences(13, 400);
        let mut bench = bench();
        bench.set_data(result("name", &[Value::from("2026-12-10T16:30:59")]), None);
        let original = bench.column_width(0);
        bench.column_widths.insert(0, 310.);
        crate::ui_typography::set_preferences(18, 500);
        bench.refresh_auto_columns();
        assert_eq!(bench.column_width(0), 310.);
        bench.column_widths.clear();
        assert!(bench.column_width(0) > original);
        crate::ui_typography::set_preferences(13, 400);
    }
}
