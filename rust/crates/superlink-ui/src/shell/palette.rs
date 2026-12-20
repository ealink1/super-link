use super::*;
use gpui::Focusable;
mod view;

type Place = (String, Option<(String, String)>);
const RECENT: &str = "sql.recentPlaces";
const STARS: &str = "sql.starredPlaces";

pub(super) struct Palette {
    pub(super) open: bool,
    tasks: bool,
    pub(super) search: Entity<SqlEditor>,
    prior: Option<gpui::FocusHandle>,
    cursor: usize,
    scroll: gpui::ScrollHandle,
    filter: String,
    recent: Vec<Place>,
    stars: Vec<Place>,
    epoch: u64,
}
#[derive(Clone)]
enum Action {
    Command(&'static str),
    Place(Place),
    Query(String, String),
}
struct Item {
    group: &'static str,
    label: String,
    action: Action,
}
fn promote(list: &mut Vec<Place>, place: Place, limit: usize) {
    list.retain(|p| p != &place);
    list.insert(0, place);
    list.truncate(limit);
}
fn matches_terms(label: &str, terms: &str) -> bool {
    let label = label.to_lowercase();
    terms.split_whitespace().all(|term| label.contains(term))
}

impl Palette {
    pub fn new(settings: &SettingsService, cx: &mut Context<SuperLinkApp>) -> Self {
        let search = cx.new(|cx| {
            let mut input = SqlEditor::new(cx);
            input.set_placeholder("搜索命令、连接、查询或已加载的表…", cx);
            input
        });
        cx.observe(&search, |this, search, cx| {
            let p = &mut this.palette;
            if p.filter != search.read(cx).text() {
                p.filter = search.read(cx).text().to_owned();
                p.cursor = 0;
                p.scroll.set_offset(Default::default());
                cx.notify();
            }
        })
        .detach();
        let load = |key| {
            settings
                .get(key)
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default()
        };
        Self {
            open: false,
            tasks: false,
            prior: None,
            scroll: Default::default(),
            filter: String::new(),
            cursor: 0,
            search,
            recent: load(RECENT),
            stars: load(STARS),
            epoch: 0,
        }
    }
}

impl SuperLinkApp {
    pub(super) fn remember(&mut self, index: usize, table: Option<(String, String)>) {
        let Some(profile) = self.profiles.get(index) else {
            return;
        };
        let place = (profile.id.clone(), table);
        if self.palette.recent.first() == Some(&place) {
            return;
        }
        promote(&mut self.palette.recent, place, 24);
        self.settings
            .set(RECENT, serde_json::json!(self.palette.recent));
    }
    fn star(&mut self, place: Place, cx: &mut Context<Self>) {
        let stars = &mut self.palette.stars;
        if let Some(i) = stars.iter().position(|p| p == &place) {
            stars.remove(i);
        } else {
            promote(stars, place, 100);
        }
        self.settings.set(STARS, serde_json::json!(stars));
        self.palette.cursor = 0;
        self.palette.scroll.set_offset(Default::default());
        cx.notify();
    }
    pub(super) fn show_palette(
        &mut self,
        tasks: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.monitor.open
            || self.updates.dialog != update_ui::Dialog::Idle
            || self.database_export.is_open()
        {
            return;
        }
        if self.palette.open && self.palette.tasks == tasks {
            self.dismiss_palette(window, cx);
            return;
        }
        let p = &mut self.palette;
        if !p.open {
            p.prior = window.focused(cx)
        }
        p.open = true;
        p.tasks = tasks;
        p.cursor = 0;
        p.scroll.set_offset(Default::default());
        p.epoch = p.epoch.wrapping_add(1);
        p.search.update(cx, |e, cx| {
            e.set_placeholder(
                if tasks {
                    "筛选任务…"
                } else {
                    "搜索命令、连接、查询或已加载的表…"
                },
                cx,
            );
            e.set_text("", cx)
        });
        window.focus(&p.search.read(cx).focus_handle(cx));
        if tasks {
            let epoch = p.epoch;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if !this
                        .update(cx, |this, cx| {
                            if !this.palette.open || this.palette.epoch != epoch {
                                return false;
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }
    pub(super) fn dismiss_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.open = false;
        if let Some(handle) = self.palette.prior.take() {
            window.focus(&handle)
        }
        cx.notify();
    }
    fn items(&self, cx: &App) -> Vec<Item> {
        let term = self.palette.search.read(cx).text().trim().to_lowercase();
        let mut result = Vec::new();
        let editing = self.workspace == Workspace::Sql
            && !self.settings_open
            && !self.groups_open
            && self.workbench.is_none()
            && self.object_preview.is_none()
            && !self.table_draft_active()
            && self.designer.is_none();
        for label in [
            "新建查询",
            "新建连接",
            "查找与替换",
            "查看执行计划",
            "格式化 SQL",
            "切换行注释",
            "已保存查询",
            "查询历史",
            "后台任务",
            "连接监控",
            "切换连接侧栏",
            "设置",
        ] {
            if !editing && matches!(label, "格式化 SQL" | "切换行注释" | "查看执行计划")
            {
                continue;
            }
            if matches_terms(label, &term) {
                result.push(Item {
                    group: "命令",
                    label: label.into(),
                    action: Action::Command(label),
                })
            }
        }
        for (profile, id, label) in self.query_page.read(cx).all_tabs() {
            let Some(p) = self.profiles.iter().find(|p| p.id == profile) else {
                continue;
            };
            let label = format!("{}  /  {label}", p.name);
            if matches_terms(&label, &term) {
                result.push(Item {
                    group: "查询",
                    label,
                    action: Action::Query(profile, id),
                })
            }
        }
        let mut seen = HashSet::new();
        let mut add = |group, place: Place| {
            let Some(p) = self.profiles.iter().find(|p| p.id == place.0) else {
                return;
            };
            let env = if p.environment == "prod" {
                "[生产] "
            } else {
                ""
            };
            let mut label = format!("{env}{}", p.name);
            if let Some((db, table)) = &place.1 {
                label.push_str(&format!("  /  {db}  /  {table}"))
            }
            if matches_terms(&format!("{group} {label}"), &term) && seen.insert(place.clone()) {
                result.push(Item {
                    group,
                    label,
                    action: Action::Place(place),
                });
            }
        };
        for place in &self.palette.stars {
            add("收藏", place.clone())
        }
        for place in &self.palette.recent {
            add("最近", place.clone())
        }
        for p in &self.profiles {
            add("连接", (p.id.clone(), None))
        }
        if !term.is_empty() {
            let mut found = 0;
            for ((idx, db), tables) in &self.db_tables {
                let (Some(p), Some(tables)) = (self.profiles.get(*idx), tables) else {
                    continue;
                };
                for table in tables {
                    let label = format!("表 {} {db} {}", p.name, table.name);
                    if matches_terms(&label, &term) {
                        add("表", (p.id.clone(), Some((db.clone(), table.name.clone()))));
                        found += 1;
                        if found >= 100 {
                            return result;
                        }
                    }
                }
            }
        } else {
            // Keep the first three commands stable and surface the most useful destinations.
            let mut quick = Vec::new();
            result.retain(|item| {
                if matches!(item.group, "收藏" | "最近") && quick.len() < 5 {
                    quick.push(Item {
                        group: item.group,
                        label: item.label.clone(),
                        action: item.action.clone(),
                    });
                    return false;
                }
                true
            });
            result.splice(3..3, quick);
        }
        result
    }
    pub(super) fn locate_query(
        &mut self,
        profile: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.profiles.iter().position(|p| p.id == profile) else {
            return;
        };
        if self.query_page.read(cx).form_open(cx) || !self.park_workbench(cx) {
            return;
        }
        self.leave_overlays();
        self.workspace = Workspace::Sql;
        self.selected = index;
        self.sync_selection(cx);
        self.remember(index, None);
        self.query_page.update(cx, |page, cx| {
            page.activate_workspace_tab(id, cx);
            page.focus_sql(window, cx);
        });
        cx.notify();
    }
    fn choose(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if let Action::Command("后台任务") = action {
            self.show_palette(true, window, cx);
            return;
        }
        self.dismiss_palette(window, cx);
        if self.query_page.read(cx).form_open(cx) {
            self.notice = Some("请先保存或取消连接配置".into());
            return;
        }
        match action {
            Action::Query(profile, id) => self.locate_query(&profile, &id, window, cx),
            Action::Place((profile, None)) => self.locate_query(&profile, "", window, cx),
            Action::Place((profile, Some((db, table)))) => {
                let Some(index) = self.profiles.iter().position(|p| p.id == profile) else {
                    return;
                };
                if !self.park_workbench(cx) {
                    return;
                }
                self.leave_overlays();
                self.selected = index;
                self.sync_selection(cx);
                self.open_workbench(index, db, table, cx);
            }
            Action::Command(name) => match name {
                "新建查询" => self.new_query_action(window, cx),
                "新建连接" => self.new_connection_action(window, cx),
                "设置" => self.open_settings(window, cx),
                "连接监控" => self.open_monitor(window, cx),
                "切换连接侧栏" => self.toggle_sidebar(window, cx),
                "已保存查询" => {
                    self.leave_overlays();
                    self.saved_queries_action(window, cx)
                }
                "查询历史" => self.history_action(window, cx),
                _ => {
                    if !self.park_workbench(cx) {
                        return;
                    }
                    self.leave_overlays();
                    self.workspace = Workspace::Sql;
                    self.query_page.update(cx, |page, cx| match name {
                        "查找与替换" => page.open_tools(window, cx),
                        "查看执行计划" => page.show_plan(cx),
                        "格式化 SQL" | "切换行注释" => {
                            page.transform(name == "切换行注释", window, cx)
                        }
                        _ => {}
                    })
                }
            },
        }
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_identity_is_scoped_and_bounded() {
        let place = |id: &str| (id.into(), Some(("db".into(), "items".into())));
        let mut list = vec![];
        for id in ["old", "a", "b", "a"] {
            promote(&mut list, place(id), 2)
        }
        assert_eq!(list, [place("a"), place("b")]);
        assert!(matches_terms("生产 DB / Orders", "ord 生产"));
    }
}
