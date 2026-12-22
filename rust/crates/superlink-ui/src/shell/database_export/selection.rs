use super::*;
use widgets::*;
const PAGE: usize = 8;

#[derive(Default)]
pub(super) struct Picker {
    pub loading: bool,
    pub(super) objects: Vec<(String, bool)>,
    fields: Option<(String, Vec<String>)>,
    page: usize,
    collapsed: bool,
}

impl Picker {
    pub(super) fn return_to_objects(&mut self) {
        self.fields = None;
        self.page = 0;
    }
}

impl SuperLinkApp {
    fn load_selection(&mut self, table: Option<String>, cx: &mut Context<Self>) {
        if self.database_export.busy() {
            return;
        }
        let draft = self.database_export.draft.as_ref().unwrap();
        let profile = draft.profile.clone();
        let database = draft.database.clone();
        self.database_export.picker.loading = true;
        self.database_export.error = None;
        let service = self.service.clone();
        let queries = self.queries.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = read_credentials(&service, &profile).map_err(|e| e.to_string())?;
            if let Some(table) = table {
                let info = queries
                    .structure(&profile, &credentials, &database, &table)
                    .map_err(|e| e.to_string())?;
                Ok::<_, String>((
                    vec![],
                    Some((table, info.columns.into_iter().map(|c| c.name).collect())),
                ))
            } else {
                let objects = queries
                    .tables(&profile, &credentials, &database)
                    .map_err(|e| e.to_string())?;
                Ok((
                    objects
                        .into_iter()
                        .filter(|o| matches!(o.kind.as_str(), "table" | "view"))
                        .map(|o| (o.name, o.kind == "view"))
                        .collect(),
                    None,
                ))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let ui = &mut this.database_export;
                let picker = &mut ui.picker;
                picker.loading = false;
                match result {
                    Ok((objects, fields)) => {
                        if fields.is_none() {
                            picker.objects = objects;
                        }
                        picker.fields = fields;
                        picker.collapsed = false;
                        picker.page = 0;
                    }
                    Err(e) => ui.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select_items(&mut self, item: Option<&str>, all: bool, cx: &mut Context<Self>) {
        if self.database_export.busy() {
            return;
        }
        let ui = &mut self.database_export;
        let draft = ui.draft.as_mut().unwrap();
        if let Some(names) = &mut draft.databases {
            if let Some(name) = item {
                if !names.remove(name) {
                    names.insert(name.into());
                }
            } else if all {
                names.extend(ui.picker.objects.iter().map(|o| o.0.clone()));
            } else {
                names.clear();
            }
            ui.error = None;
            cx.notify();
            return;
        }
        let selection = &mut draft.selection;
        let picker = &ui.picker;
        let set = if let Some((name, fields)) = &picker.fields {
            selection
                .columns
                .entry(name.clone())
                .or_insert_with(|| fields.iter().cloned().collect())
        } else {
            selection
                .objects
                .get_or_insert_with(|| picker.objects.iter().map(|o| o.0.clone()).collect())
        };
        if let Some(name) = item {
            if !set.remove(name) {
                set.insert(name.into());
            }
        } else if all {
            if let Some((name, _)) = &picker.fields {
                selection.columns.remove(name);
            } else {
                selection.objects = None;
            }
        } else {
            set.clear();
        }
        ui.error = None;
        cx.notify();
    }

    pub(super) fn selection_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let ui = &self.database_export;
        let draft = ui.draft.as_ref().unwrap();
        let picker = &ui.picker;
        let theme = self.theme;
        let mut body = div()
            .w_full()
            .pt_4()
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .gap_2();
        let enabled = !ui.busy();
        let title = if draft.databases.is_some() {
            "批量导出数据库"
        } else if picker.fields.is_some() || draft.table.is_some() {
            "数据字段"
        } else {
            "表和视图"
        };
        let mut controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(text(title, 13., theme.text))
            .child(div().flex_1());
        if draft.table.is_none()
            && picker.fields.is_none()
            && !picker.loading
            && !matches!(draft.profile.sql_dialect(), "sqlite" | "duckdb")
        {
            controls = controls.child(self.export_action(
                "multi-db",
                if draft.databases.is_some() {
                    "返回当前数据库"
                } else {
                    "批量选择数据库"
                },
                enabled,
                |this, _, cx| this.toggle_database_batch(cx),
                cx,
            ));
        }
        if picker.loading {
            controls = controls.child(text("正在读取目录…", 13., theme.muted));
        } else if picker.fields.is_none() && picker.objects.is_empty() {
            let table = draft.table.clone();
            controls = controls.child(self.export_action(
                "load-objects",
                if table.is_some() {
                    "选择字段"
                } else {
                    "选择对象"
                },
                enabled,
                move |this, _, cx| this.load_selection(table.clone(), cx),
                cx,
            ));
        } else {
            controls = controls.child(self.export_action(
                "toggle-selection",
                if picker.collapsed {
                    "展开列表"
                } else {
                    "收起列表"
                },
                enabled,
                |this, _, cx| {
                    let picker = &mut this.database_export.picker;
                    picker.collapsed = !picker.collapsed;
                    cx.notify();
                },
                cx,
            ));
        }
        body = body.child(controls);
        if !picker.loading
            && !picker.collapsed
            && (picker.fields.is_some() || !picker.objects.is_empty())
        {
            let (total, selected) = if let Some((name, fields)) = &picker.fields {
                body = body.child(text(name.clone(), 13., theme.text));
                (fields.len(), draft.selection.columns.get(name))
            } else {
                (picker.objects.len(), draft.selection.objects.as_ref())
            };
            let mut bar = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(text(
                    format!(
                        "已选 {} / {total}",
                        draft
                            .databases
                            .as_ref()
                            .map_or_else(|| selected.map_or(total, |s| s.len()), |s| s.len())
                    ),
                    13.,
                    theme.muted,
                ))
                .child(self.export_action(
                    "pick-all",
                    "全选",
                    enabled,
                    |this, _, cx| this.select_items(None, true, cx),
                    cx,
                ))
                .child(self.export_action(
                    "pick-none",
                    "清空",
                    enabled,
                    |this, _, cx| this.select_items(None, false, cx),
                    cx,
                ));
            if draft.table.is_none() && picker.fields.is_some() {
                bar = bar.child(self.export_action(
                    "pick-back",
                    "返回对象",
                    enabled,
                    |this, _, cx| {
                        this.database_export.picker.return_to_objects();
                        cx.notify();
                    },
                    cx,
                ));
            }
            body = body.child(bar);
            let start = picker.page * PAGE;
            for i in start..total.min(start + PAGE) {
                let (name, view) = if let Some((_, fields)) = &picker.fields {
                    (&fields[i], false)
                } else {
                    (&picker.objects[i].0, picker.objects[i].1)
                };
                let checked = draft.databases.as_ref().map_or_else(
                    || selected.is_none_or(|s| s.contains(name)),
                    |s| s.contains(name),
                );
                let label = if view {
                    format!("{name}  ·  视图")
                } else {
                    name.clone()
                };
                let key = name.clone();
                let mut row = div().flex().items_center().gap_2().child(
                    div()
                        .id(("pick-item", i))
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |s| s.bg(theme.accent_soft))
                        .child(
                            div()
                                .size(px(15.))
                                .flex_shrink_0()
                                .rounded_sm()
                                .flex()
                                .items_center()
                                .justify_center()
                                .border_1()
                                .border_color(if checked { theme.accent } else { theme.muted })
                                .when(checked, |s| {
                                    s.bg(theme.accent).child(icons::icon(
                                        "shell/check.svg",
                                        12.,
                                        theme.surface,
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(crate::ui_typography::size(13.))
                                .child(label),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_items(Some(&key), false, cx)
                        })),
                );
                if draft.databases.is_none()
                    && !view
                    && picker.fields.is_none()
                    && draft.mode != Mode::Structure
                {
                    let key = name.clone();
                    let count = draft
                        .selection
                        .columns
                        .get(name)
                        .map_or("全部字段".into(), |set| format!("{} 个字段", set.len()));
                    row = row.child(
                        div()
                            .id(("pick-columns", i))
                            .cursor_pointer()
                            .child(text(count, 12., theme.accent))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.load_selection(Some(key.clone()), cx)
                            })),
                    );
                }
                body = body.child(row);
            }
            if total > PAGE {
                body = body.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(self.export_action(
                            "previous-page",
                            "上一页",
                            enabled && start > 0,
                            |this, _, cx| {
                                this.database_export.picker.page -= 1;
                                cx.notify()
                            },
                            cx,
                        ))
                        .child(text(
                            format!("{} / {}", picker.page + 1, total.div_ceil(PAGE)),
                            12.,
                            theme.muted,
                        ))
                        .child(self.export_action(
                            "next-page",
                            "下一页",
                            enabled && start + PAGE < total,
                            |this, _, cx| {
                                this.database_export.picker.page += 1;
                                cx.notify()
                            },
                            cx,
                        )),
                );
            }
        }
        body.into_any_element()
    }
}
