use super::*;
use superlink_app::batch;

struct Step {
    text: String,
    depth: usize,
    warning: Option<&'static str>,
}

fn describe_plan(set: &ResultSet) -> Vec<Step> {
    let index = |name: &str| {
        set.columns
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name))
    };
    let mut levels = HashMap::new();
    let mut steps = vec![];
    for row in set.rows.iter().take(256) {
        let field = |name: &str| index(name).and_then(|i| row.get(i));
        let val = |name: &str| {
            field(name)
                .filter(|v| !v.is_null())
                .map(|v| cell_preview(v, 200))
                .unwrap_or_default()
        };
        let (text, depth) = if let Some(detail) = field("detail") {
            let depth = levels.get(&val("parent")).copied().unwrap_or(0);
            levels.insert(val("id"), depth + 1);
            (cell_preview(detail, 500), depth)
        } else if index("type").is_some() {
            let key = val("key");
            (
                format!(
                    "{}   ·   访问 {}   ·   索引 {}   ·   预计 {} 行   {}",
                    val("table"),
                    val("type"),
                    if key.is_empty() { "无" } else { &key },
                    val("rows"),
                    val("extra")
                ),
                0,
            )
        } else {
            let line = row
                .first()
                .map(|v| cell_preview(v, 500))
                .unwrap_or_default();
            let depth = (line.len() - line.trim_start().len()).div_ceil(6);
            (line.trim().to_string(), depth)
        };
        let upper = text.to_ascii_uppercase();
        let warning = if upper.contains("TEMP B-TREE")
            || upper.contains("FILESORT")
            || upper.contains("USING TEMPORARY")
        {
            Some("临时排序 · 检查排序或分组列与索引顺序")
        } else if val("type").eq_ignore_ascii_case("all")
            || upper.contains("SEQ SCAN")
            || (upper.starts_with("SCAN ") && !upper.contains("INDEX"))
        {
            Some("全扫描 · 结合表大小与过滤比例评估索引")
        } else {
            None
        };
        steps.push(Step {
            text,
            depth,
            warning,
        });
    }
    steps
}

pub(super) fn advice(sql: &str) -> Vec<&'static str> {
    let mut notes = vec![];
    let words = superlink_sql::tokenize(sql)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                superlink_sql::TokenKind::Comment | superlink_sql::TokenKind::String
            ) && !t.text.trim().is_empty()
        })
        .map(|t| t.text.to_ascii_uppercase())
        .collect::<Vec<_>>();
    if words.windows(2).any(|p| p[0] == "SELECT" && p[1] == "*") {
        notes.push("SELECT * 可能传输多余字段，可改为只取所需列。")
    }
    if words.iter().any(|s| s == "OFFSET") {
        notes.push("大偏移量分页可能重复扫描，深分页可按稳定唯一键续查。")
    }
    if words.iter().any(|s| s == "DISTINCT") {
        notes.push("DISTINCT 可能引入排序或哈希去重，检查连接条件是否导致重复行。")
    }
    notes
}

fn timing(ns: u64) -> String {
    format!("{:.2} ms", ns as f64 / 1_000_000.)
}

impl QueryPage {
    pub(super) fn insights(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let Some(set) = &self.result else {
            return div()
                .p_3()
                .child("执行查询后可查看耗时与诊断。运行菜单可生成执行计划。")
                .into_any_element();
        };
        let plan = self
            .last_request
            .as_ref()
            .is_some_and(|r| r.action == batch::PLAN);
        let mut body = div()
            .id("insights")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p_3()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .pb_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if plan {
                        "执行计划 · 未启用 ANALYZE"
                    } else {
                        "性能分析"
                    }))
                    .child(format!(
                        "总耗时 {}    当前语句 {}    返回 {} 行    影响 {} 行",
                        timing(self.last_duration.unwrap_or_default()),
                        timing(set.duration_ns),
                        set.rows.len(),
                        set.rows_affected
                    )),
            );
        if set.truncated {
            body = body.child(
                div()
                    .text_color(theme.warning_text)
                    .child("结果已截断，统计仅覆盖已加载数据。"),
            )
        }
        if plan {
            let steps = describe_plan(set);
            body = body.child(div().pb_2().text_color(theme.muted).child(format!(
                "展示 {} / {} 行计划 · 缩进表示层级，原始数据见「结果」",
                steps.len(),
                set.rows.len()
            )));
            for (i, step) in steps.into_iter().enumerate() {
                body = body.child(
                    div()
                        .ml(px(step.depth.min(10) as f32 * 17.))
                        .mb_1()
                        .border_l_2()
                        .border_color(if step.warning.is_some() {
                            theme.warning_text
                        } else {
                            theme.accent
                        })
                        .bg(theme.toolbar)
                        .py_1()
                        .px_2()
                        .child(format!("{:02}    {}", i + 1, step.text))
                        .children(
                            step.warning
                                .map(|s| div().text_color(theme.warning_text).child(s)),
                        ),
                );
            }
        } else {
            if let Some(tab) = self.tabs.get(self.active) {
                for &note in &tab.advice {
                    body = body.child(div().py_1().text_color(theme.warning_text).child(note))
                }
            }
            body = body.child(
                div()
                    .py_2()
                    .text_color(theme.muted)
                    .child("语句耗时 · 含结果读取，点击切换结果。总耗时还包含建立连接等开销。"),
            );
            let max = self
                .other_results
                .iter()
                .chain([set])
                .map(|s| s.duration_ns)
                .max()
                .unwrap_or(1)
                .max(1);
            for i in 0..=self.other_results.len() {
                let r = if i == self.selected_result {
                    set
                } else {
                    &self.other_results[i - usize::from(i > self.selected_result)]
                };
                body = body.child(
                    div()
                        .id(("timing", i))
                        .flex()
                        .items_center()
                        .py_1()
                        .gap_3()
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.hover))
                        .child(div().w(px(85.)).child(format!("语句 {}", i + 1)))
                        .child(
                            div().flex_1().bg(theme.toolbar).rounded_md().child(
                                div()
                                    .h(px(7.))
                                    .rounded_md()
                                    .bg(theme.accent)
                                    .w(gpui::relative(r.duration_ns as f32 / max as f32)),
                            ),
                        )
                        .child(div().w(px(110.)).child(timing(r.duration_ns)))
                        .child(div().w(px(144.)).child(format!(
                            "返回 {} · 影响 {}",
                            r.rows.len(),
                            r.rows_affected
                        )))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_result(i);
                            this.result_tab = ResultTab::Result;
                            cx.notify()
                        })),
                );
            }
        }
        body.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn nested_sqlite_and_postgres_scan() {
        let mut set = ResultSet {
            columns: ["id", "parent", "detail"]
                .map(|s| superlink_domain::Column {
                    name: s.into(),
                    ..Default::default()
                })
                .to_vec(),
            rows: vec![
                vec![json!(2), json!(0), json!("SCAN t")],
                vec![json!(3), json!(2), json!("SEARCH u USING INDEX i")],
            ],
            ..Default::default()
        };
        let plan = describe_plan(&set);
        assert!(plan[0].warning.is_some());
        assert_eq!(plan[1].depth, 1);
        assert!(plan[1].warning.is_none());
        set.columns.truncate(1);
        set.rows = vec![vec![json!("  -> Seq Scan on t")]];
        assert!(describe_plan(&set)[0].warning.is_some());
    }
    #[test]
    fn mysql_plan_reports_index_and_sort() {
        let set = ResultSet {
            columns: ["table", "type", "key", "rows", "Extra"]
                .map(|s| superlink_domain::Column {
                    name: s.into(),
                    ..Default::default()
                })
                .to_vec(),
            rows: vec![vec![
                json!("t"),
                json!("range"),
                json!("idx_id"),
                json!(120),
                json!("Using filesort"),
            ]],
            ..Default::default()
        };
        let steps = describe_plan(&set);
        assert!(steps[0].text.contains("idx_id"));
        assert!(steps[0].warning.is_some());
    }
    #[test]
    fn advice_ignores_comments() {
        assert!(advice("select 'select *' -- offset").is_empty());
        assert_eq!(advice("select * from t offset 10").len(), 2);
    }
}
