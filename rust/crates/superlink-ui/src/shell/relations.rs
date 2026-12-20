use super::*;
use crate::workbench::Workbench;
use superlink_drivers::TableStructure;

#[derive(Debug, PartialEq)]
struct Edge {
    from: String,
    to: String,
    name: String,
    local: String,
    remote: String,
}

fn edges(
    cache: &HashMap<(usize, String, String), TableStructure>,
    conn: usize,
    db: &str,
    center: &str,
) -> Vec<Edge> {
    let mut out = vec![];
    for ((idx, scope, table), structure) in cache {
        if *idx != conn || scope != db {
            continue;
        }
        for fk in &structure.foreign_keys {
            if table == center || fk.referenced_table == center {
                out.push(Edge {
                    from: table.clone(),
                    to: fk.referenced_table.clone(),
                    name: fk.name.clone(),
                    local: fk.columns.join(", "),
                    remote: fk.referenced_columns.join(", "),
                })
            }
        }
    }
    out.sort_by(|a, b| (&a.from, &a.to, &a.name).cmp(&(&b.from, &b.to, &b.name)));
    out
}

impl SuperLinkApp {
    fn er_node(
        &self,
        name: &str,
        fields: &str,
        center: &str,
        id: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let active = name == center;
        let table = name.to_string();
        div()
            .id(("entity", id))
            .flex_1()
            .min_w(px(0.))
            .rounded_md()
            .border_1()
            .overflow_hidden()
            .border_color(if active { theme.accent } else { theme.border })
            .cursor_pointer()
            .hover(move |s| s.border_color(theme.accent))
            .child(
                div()
                    .bg(if active {
                        theme.accent_soft
                    } else {
                        theme.toolbar
                    })
                    .px_3()
                    .py_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(table.clone()),
            )
            .child(div().px_3().py_2().child(fields.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(b) = this.workbench.as_mut() {
                    b.er_center = Some(table.clone())
                }
                cx.notify();
            }))
            .into_any_element()
    }
    pub(super) fn relations(
        &self,
        b: &Workbench,
        center: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        if let Some(panel) = self.atlas_view(&b.id, cx) {
            return panel;
        }
        let key = (b.conn, b.database.clone(), center.to_owned());
        let structure = self.table_structures.get(&key);
        let links = edges(&self.table_structures, b.conn, &b.database, center);
        let cached = self
            .table_structures
            .keys()
            .filter(|(idx, db, _)| *idx == b.conn && db == &b.database)
            .count();
        let mut panel=div().flex().flex_col().flex_1().min_h(px(0.)).gap_2().p_3()
            .child(div().flex().items_center().gap_2().child(div().flex_1().truncate().font_weight(FontWeight::SEMIBOLD).child(format!("ER 关系   /   {}   /   {center}",b.database)))
                .child(self.edit_button("er-atlas","全库画布",Self::load_atlas,cx))
                .child(self.edit_button("er-origin","回到当前表",|this,cx|{if let Some(b)=this.workbench.as_mut(){b.er_center=Some(b.table.clone())}cx.notify()},cx))
                .child(self.edit_button("er-close","返回数据",|this,cx|{if let Some(b)=this.workbench.as_mut(){b.er_center=None}cx.notify()},cx)))
            .child(div().text_color(theme.muted).child(format!("已缓存 {cached} 张表 · {} 条关联 · 箭头由外键指向被引用字段。点击表切换中心，未加载的表可能缺少关联。",links.len())));
        if let Some(table) = structure {
            let keys = table
                .columns
                .iter()
                .filter(|c| c.primary_key)
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>();
            panel = panel.child(div().bg(theme.toolbar).rounded_md().p_2().child(format!(
                "字段 {}    索引 {}    主键 {}",
                table.columns.len(),
                table.indexes.len(),
                if keys.is_empty() {
                    "未识别".into()
                } else {
                    keys.join(", ")
                }
            )));
        } else {
            panel = panel.child(
                div()
                    .text_color(theme.warning_text)
                    .child("尚未缓存该表结构，请从连接树打开对应表后再查看。"),
            )
        }
        if links.is_empty() {
            return panel
                .child(
                    div()
                        .p_3()
                        .child("已加载的表结构中没有发现与此表相关的外键。"),
                )
                .into_any_element();
        }
        let mut graph = div()
            .id("er-edges")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        for (i, edge) in links.iter().take(200).enumerate() {
            graph = graph.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb_3()
                    .child(self.er_node(
                        &edge.from,
                        &format!("FK   {}", edge.local),
                        center,
                        2 * i,
                        cx,
                    ))
                    .child(
                        div()
                            .w(px(155.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .text_color(theme.muted)
                            .child(div().max_w(px(150.)).truncate().child(edge.name.clone()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .w_full()
                                    .text_color(theme.accent)
                                    .child(div().flex_1().h(px(1.)).bg(theme.accent))
                                    .child("▶"),
                            ),
                    )
                    .child(self.er_node(&edge.to, &edge.remote, center, 2 * i + 1, cx)),
            );
        }
        panel
            .when(links.len() > 200, |s| s.child("当前展示前 200 条关联"))
            .child(graph)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edges_scope_both_ends_and_keep_composite_keys() {
        let relation = TableStructure {
            foreign_keys: vec![superlink_drivers::ForeignKeyEntry {
                name: "fk".into(),
                columns: vec!["a".into(), "b".into()],
                referenced_table: "parent".into(),
                referenced_columns: vec!["x".into(), "y".into()],
            }],
            ..Default::default()
        };
        let cache = HashMap::from([
            ((1, "db".into(), "child".into()), relation.clone()),
            ((2, "db".into(), "other".into()), relation),
        ]);
        let incoming = edges(&cache, 1, "db", "parent");
        assert_eq!(incoming.len(), 1);
        assert_eq!(incoming[0].local, "a, b");
        assert_eq!(incoming, edges(&cache, 1, "db", "child"));
        assert!(edges(&cache, 1, "other", "child").is_empty());
    }
}
