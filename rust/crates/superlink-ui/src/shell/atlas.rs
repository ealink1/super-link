use super::*;
use superlink_app::{QueryCancel, inspection::Diagram};

const PAGE: usize = 12;
pub(super) struct Atlas {
    pub(super) owner: String,
    key: uuid::Uuid,
    pub cancel: Option<QueryCancel>,
    tables: Arc<Diagram>,
    order: Vec<String>,
    search: Entity<SqlEditor>,
    page: usize,
    focus: Option<String>,
    zoom: f32,
    error: Option<String>,
}
// Recompute only on filter/focus changes. Repaints need at most PAGE lookups.
fn ordered_tables(tables: &Diagram, term: &str, focus: Option<&str>) -> Vec<String> {
    let term = term.trim().to_lowercase();
    let mut names = tables
        .keys()
        .filter(|name| term.is_empty() || name.to_lowercase().contains(&term))
        .cloned()
        .collect::<Vec<_>>();
    if let Some(name) = focus
        && let Some(center) = tables.get(name)
    {
        let mut related = center.inbound.iter().collect::<HashSet<_>>();
        related.extend(center.outbound.iter().map(|(name, _)| name));
        names.sort_by_key(|n| (n != name, !related.contains(n)));
    }
    names
}
impl Atlas {
    fn reorder(&mut self, cx: &App) {
        self.page = 0;
        self.order = ordered_tables(
            &self.tables,
            self.search.read(cx).text(),
            self.focus.as_deref(),
        );
    }
}
impl SuperLinkApp {
    pub(super) fn clear_atlas(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.atlas.take().and_then(|a| a.cancel) {
            cx.background_executor()
                .spawn(async move { cancel.cancel() })
                .detach();
        }
        cx.notify();
    }
    pub(super) fn load_atlas(&mut self, cx: &mut Context<Self>) {
        self.clear_atlas(cx);
        let Some(b) = self.workbench.as_ref().filter(|b| !b.stale) else {
            return;
        };
        if self.profiles.get(b.conn).is_none() {
            return;
        }
        let key = uuid::Uuid::new_v4();
        let search = cx.new(|cx| {
            let mut e = SqlEditor::new(cx);
            e.set_placeholder("查找表名…", cx);
            e
        });
        let mut filter = String::new();
        cx.observe(&search, move |this, e, cx| {
            if let Some(a) = this.atlas.as_mut().filter(|a| a.key == key)
                && e.read(cx).text() != filter
            {
                filter = e.read(cx).text().into();
                if !filter.is_empty() {
                    a.focus = None;
                }
                a.reorder(cx);
                cx.notify();
            }
        })
        .detach();
        self.atlas = Some(Atlas {
            owner: b.id.clone(),
            key,
            cancel: None,
            search,
            tables: Default::default(),
            order: vec![],
            error: None,
            page: 0,
            focus: None,
            zoom: 1.,
        });
        self.refresh_atlas(cx);
    }
    fn refresh_atlas(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.workbench.as_ref().filter(|b| !b.stale) else {
            return;
        };
        let Some(profile) = self.profiles.get(b.conn).cloned() else {
            return;
        };
        let Some(atlas) = self
            .atlas
            .as_mut()
            .filter(|a| a.owner == b.id && a.cancel.is_none())
        else {
            return;
        };
        let scope = b.database.clone();
        let key = atlas.key;
        let cancel = QueryCancel::new();
        atlas.cancel = Some(cancel.clone());
        atlas.error = None;
        cx.notify();
        let service = self.service.clone();
        let queries = self.queries.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = read_credentials(&service, &profile).map_err(|e| e.to_string())?;
            queries.diagram(&profile, &credentials, &scope, &cancel)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(a) = this.atlas.as_mut().filter(|a| a.key == key) {
                    a.cancel = None;
                    match result {
                        Ok(tables) => {
                            if !Arc::ptr_eq(&tables, &a.tables) {
                                let page = a.page;
                                a.tables = tables;
                                if a.focus.as_ref().is_some_and(|f| !a.tables.contains_key(f)) {
                                    a.focus = None
                                }
                                a.reorder(cx);
                                a.page = page.min(a.order.len().div_ceil(PAGE).saturating_sub(1));
                            }
                        }
                        Err(error) => a.error = Some(error),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn atlas_view(&self, owner: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = self.atlas.as_ref().filter(|a| a.owner == owner)?;
        let theme = self.theme;
        let pages = a.order.len().div_ceil(PAGE).max(1);
        let page = a.page.min(pages - 1);
        let controls = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .child(format!("全库 ER · {} 张表", a.tables.len()))
            .when(a.cancel.is_some() && !a.tables.is_empty(), |view| {
                view.child("刷新中…")
            })
            .child(
                div()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .bg(theme.toolbar)
                    .w(px(143.))
                    .child(a.search.clone()),
            )
            .child(format!("{} / {pages}", page + 1))
            .children(
                ["上一页", "下一页", "−", "＋", "全部", "刷新", "返回"]
                    .into_iter()
                    .map(|label| {
                        self.edit_button(
                            label,
                            label,
                            move |this, cx| {
                                let Some(a) = this.atlas.as_mut() else { return };
                                match label {
                                    "上一页" => a.page = page.saturating_sub(1),
                                    "下一页" => a.page = (page + 1).min(pages - 1),
                                    "−" => a.zoom = (a.zoom - 0.15).max(0.7),
                                    "＋" => a.zoom = (a.zoom + 0.15).min(1.6),
                                    "全部" => {
                                        a.focus = None;
                                        a.search.update(cx, |e, cx| e.set_text("", cx));
                                        a.reorder(cx);
                                    }
                                    "刷新" => this.refresh_atlas(cx),
                                    _ => this.clear_atlas(cx),
                                }
                                cx.notify();
                            },
                            cx,
                        )
                    }),
            );
        let wrap = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .gap_2()
            .p_2()
            .child(controls);
        if let Some(error) = &a.error {
            return Some(wrap.child(error.clone()).into_any_element());
        }
        if a.cancel.is_some() && a.tables.is_empty() {
            return Some(
                wrap.child("正在读取全库元数据，返回可取消…")
                    .into_any_element(),
            );
        }
        if a.order.is_empty() {
            return Some(wrap.child("没有匹配的表").into_any_element());
        }
        let z = a.zoom;
        let (dx, dy, w, h) = (270. * z, 186. * z, 222. * z, 148. * z);
        let pos = move |i: usize| ((i % 3) as f32 * dx + 20., (i / 3) as f32 * dy + 20.);
        let visible = a
            .order
            .iter()
            .skip(page * PAGE)
            .take(PAGE)
            .map(|n| (n, &a.tables[n]))
            .collect::<Vec<_>>();
        let mut lines = HashSet::new();
        for (i, (_, t)) in visible.iter().enumerate() {
            for (target, _) in &t.outbound {
                if let Some(j) = visible.iter().position(|(n, _)| *n == target)
                    && i != j
                {
                    lines.insert((i, j));
                }
            }
        }
        let mut graph = div()
            .relative()
            .w(px(3. * dx + 40.))
            .h(px(visible.len().div_ceil(3) as f32 * dy + 40.))
            .flex_shrink_0()
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        for &(i, j) in &lines {
                            let (x, y) = pos(i);
                            let (u, v) = pos(j);
                            let p = |x, y| bounds.origin + point(px(x), px(y));
                            let mut path = gpui::PathBuilder::stroke(px(1.5));
                            let mid = y + h + dy * 0.09;
                            let end = v + h * 0.35;
                            path.move_to(p(x + w, y + h * 0.65));
                            for at in [
                                p(x + w + 12., y + h * 0.65),
                                p(x + w + 12., mid),
                                p(u - 12., mid),
                                p(u - 12., end),
                                p(u, end),
                                p(u - 6., end - 4.),
                                p(u, end),
                                p(u - 6., end + 4.),
                            ] {
                                path.line_to(at)
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, theme.accent)
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        for (i, (name, table)) in visible.into_iter().enumerate() {
            let (x, y) = pos(i);
            let selected = Some(name) == a.focus.as_ref();
            let target = name.clone();
            graph =
                graph.child(
                    div()
                        .id(("atlas-card", i))
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .h(px(h))
                        .rounded_md()
                        .bg(theme.surface)
                        .border_1()
                        .border_color(if selected { theme.accent } else { theme.border })
                        .overflow_hidden()
                        .child(
                            div()
                                .id("center")
                                .bg(theme.accent_soft)
                                .text_color(theme.accent)
                                .px_2()
                                .py_1()
                                .truncate()
                                .cursor_pointer()
                                .child(target.clone())
                                .tooltip(theme.hint(format!(
                                    "聚焦 {target} · {} 个引用表",
                                    table.inbound.len()
                                )))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(a) = this.atlas.as_mut() {
                                        a.search.update(cx, |e, cx| e.set_text("", cx));
                                        a.focus = Some(target.clone());
                                        a.reorder(cx);
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            div()
                                .id("fields")
                                .overflow_y_scroll()
                                .max_h(px(h - 30.))
                                .px_2()
                                .text_size(px(12. * z))
                                .children(
                                    table.outbound.iter().map(|(_, f)| {
                                        div().text_color(theme.accent).child(f.clone())
                                    }),
                                )
                                .children(table.fields.iter().map(|f| div().child(f.clone()))),
                        ),
                );
        }
        Some(
            wrap.child(
                div()
                    .text_color(theme.muted)
                    .child("点击表头聚焦关联表 · 箭头指向被引用表 · 滚动画布或字段列表查看更多"),
            )
            .child(
                div()
                    .id(("atlas-scroll", page))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_scroll()
                    .bg(theme.canvas)
                    .child(graph),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focus_prioritizes_both_directions_and_preserves_filter() {
        let mut diagram = Diagram::new();
        for name in ["A", "B", "C", "D", "E"] {
            diagram.entry(name.to_string()).or_default();
        }
        let t = diagram.get_mut("D").unwrap();
        t.inbound.insert("C".into());
        t.outbound.insert(("E".into(), "x".into()));
        assert_eq!(
            ordered_tables(&diagram, "", Some("D")),
            ["D", "C", "E", "A", "B"]
        );
        assert_eq!(ordered_tables(&diagram, " c ", None), ["C"]);
    }
}
