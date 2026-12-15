use super::io::credentials;
use super::*;

impl SchemaDesigner {
    /// 外键页：只读展示，数据来自一次性结构读取。
    pub(super) fn foreign_key_page(&self, _cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let rows: Vec<(String, String, String, String)> = match &self.related {
            Some(Ok(structure)) => structure
                .foreign_keys
                .iter()
                .map(|key| {
                    (
                        key.name.clone(),
                        key.columns.join(", "),
                        key.referenced_table.clone(),
                        key.referenced_columns.join(", "),
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .px_2()
            .py_1()
            .gap_1()
            .child(
                div()
                    .text_color(theme.muted)
                    .child("外键由字段页的主键/引用关系决定，这里只读展示"),
            );
        if let Some(Err(error)) = &self.related {
            return panel
                .child(div().text_color(theme.danger).child(error.clone()))
                .into_any_element();
        }
        if rows.is_empty() {
            panel = panel.child(
                div()
                    .text_color(theme.muted)
                    .child(if self.related.is_some() {
                        "没有外键"
                    } else {
                        "正在读取外键…"
                    }),
            );
            return panel.into_any_element();
        }
        let headers = ["外键名", "字段", "引用表", "引用字段"];
        let widths = [200f32, 240., 200., 240.];
        let mut table = div().flex().flex_col().w(px(widths.iter().sum::<f32>()));
        table = table.child(
            div()
                .flex()
                .h(px(30.))
                .flex_shrink_0()
                .bg(theme.canvas)
                .children(headers.into_iter().enumerate().map(|(i, label)| {
                    div()
                        .w(px(widths[i]))
                        .flex_shrink_0()
                        .px_2()
                        .flex()
                        .items_center()
                        .text_color(theme.muted)
                        .child(label)
                })),
        );
        for (i, row) in rows.into_iter().enumerate() {
            table = table.child(
                div()
                    .flex()
                    .h(px(30.))
                    .flex_shrink_0()
                    .bg(if i % 2 == 0 {
                        theme.surface
                    } else {
                        theme.canvas
                    })
                    .children([row.0, row.1, row.2, row.3].into_iter().enumerate().map(
                        |(column, text)| {
                            div()
                                .w(px(widths[column]))
                                .flex_shrink_0()
                                .px_2()
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(crate::text::shorten(&text, 200))
                        },
                    )),
            );
        }
        panel.child(table).into_any_element()
    }

    /// 触发器页：只读展示表工作区读到的触发器列表。
    pub(super) fn trigger_page(&self, _cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mut panel = div().flex().flex_col().flex_1().min_h(px(0.)).px_2().py_1();
        if self.is_creating() {
            return panel
                .child(div().text_color(theme.muted).child("表创建后可查看触发器"))
                .into_any_element();
        }
        let result = match &self.triggers {
            Some(Ok(result)) => result,
            Some(Err(error)) => {
                return panel
                    .child(div().text_color(theme.danger).child(error.clone()))
                    .into_any_element();
            }
            None => {
                return panel
                    .child(div().text_color(theme.muted).child("正在读取触发器…"))
                    .into_any_element();
            }
        };
        if result.rows.is_empty() {
            return panel
                .child(div().text_color(theme.muted).child("没有触发器"))
                .into_any_element();
        }
        let headers: Vec<String> = result.columns.iter().map(|c| c.name.clone()).collect();
        panel = panel.child(
            div()
                .flex()
                .h(px(30.))
                .flex_shrink_0()
                .bg(theme.canvas)
                .children(headers.iter().map(|name| {
                    div()
                        .w(px(240.))
                        .flex_shrink_0()
                        .px_2()
                        .flex()
                        .items_center()
                        .text_color(theme.muted)
                        .child(crate::text::shorten(name, 200))
                })),
        );
        for (i, row) in result.rows.iter().enumerate() {
            panel = panel.child(
                div()
                    .id(("schema-trigger-row", i))
                    .flex()
                    .h(px(30.))
                    .flex_shrink_0()
                    .bg(if i % 2 == 0 {
                        theme.surface
                    } else {
                        theme.canvas
                    })
                    .children(row.iter().map(|value| {
                        let text = crate::query_page::cell_text(value).to_string();
                        div()
                            .w(px(240.))
                            .flex_shrink_0()
                            .px_2()
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(crate::text::shorten(&text, 200))
                    })),
            );
        }
        div()
            .id("schema-trigger-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .child(panel)
            .into_any_element()
    }

    /// 进入外键/触发器页时按需读取一次。
    pub(super) fn load_related(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.section,
            TableSection::ForeignKeys | TableSection::Triggers
        ) {
            return;
        }
        if self.is_creating() || self.related.is_some() {
            return;
        }
        let profile = self.profile.clone();
        let profiles = self.profiles.clone();
        let queries = self.queries.clone();
        let db = self.database.clone();
        let table = self.table.clone();
        let triggers_sql = if self.section == TableSection::Triggers {
            superlink_sql::table_triggers::table_triggers_query(
                profile.sql_dialect(),
                &superlink_sql::Object {
                    name: self.table.clone(),
                    kind: "table".into(),
                    ..Default::default()
                },
            )
        } else {
            None
        };
        let task = cx.background_executor().spawn(async move {
            let credentials = credentials(&profiles, &profile)?;
            let structure = queries
                .structure(&profile, &credentials, &db, &table)
                .map_err(|e| e.to_string())?;
            let triggers = match triggers_sql {
                Some(sql) => {
                    let cancel = QueryCancel::new();
                    let request = superlink_domain::Execution {
                        text: sql,
                        scope: db.clone(),
                        revision: profile.revision,
                        max_rows: 1000,
                        ..Default::default()
                    };
                    queries
                        .execute_request(&profile, &credentials, &request, &cancel)
                        .map_err(|e| e.to_string())
                        .map(|sets| sets.into_iter().next().unwrap_or_default())
                }
                None => Ok(Default::default()),
            };
            Ok::<_, String>((structure, triggers))
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok((structure, triggers)) => {
                        this.related = Some(Ok(structure));
                        this.triggers = Some(triggers);
                    }
                    Err(error) => {
                        this.related = Some(Err(error.clone()));
                        this.triggers = Some(Err(error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
