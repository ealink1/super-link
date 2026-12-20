use super::*;
mod progress;
use superlink_app::QueryCancel;

pub(super) struct Job {
    pub cancel: QueryCancel,
    profile: String,
    revision: i64,
    pub(super) generation: u64,
    stopping: bool,
    started: std::time::Instant,
}

use superlink_domain::Execution;

fn take_job(jobs: &mut HashMap<String, Job>, id: &str, generation: u64) -> Option<Job> {
    if jobs.get(id)?.generation != generation {
        return None;
    }
    jobs.remove(id)
}

#[derive(Clone)]
pub(crate) struct TaskInfo {
    pub profile: String,
    pub id: String,
    pub title: String,
    pub status: String,
    pub generation: u64,
    pub stopping: bool,
}
impl QueryPage {
    fn task_info(&self, id: &str, job: &Job, status: String) -> TaskInfo {
        let title = self
            .tabs
            .iter()
            .chain(self.tab_cache.values().flat_map(|(tabs, _)| tabs))
            .find(|tab| tab.id == id)
            .map(|tab| tab.title.clone())
            .unwrap_or_else(|| "查询".into());
        TaskInfo {
            profile: job.profile.clone(),
            id: id.into(),
            title,
            status,
            generation: job.generation,
            stopping: job.stopping,
        }
    }
    pub(crate) fn active_tasks(&self) -> Vec<TaskInfo> {
        let mut tasks: Vec<_> = self
            .jobs
            .iter()
            .map(|(id, job)| {
                let state = if job.stopping {
                    "停止中"
                } else {
                    "执行中"
                };
                self.task_info(
                    id,
                    job,
                    format!("{state} · {} s", job.started.elapsed().as_secs()),
                )
            })
            .collect();
        tasks.sort_by_key(|t| t.generation);
        tasks
    }
    pub(crate) fn completed_tasks(&self) -> impl Iterator<Item = &TaskInfo> {
        self.finished.iter()
    }
    pub(crate) fn task_count(&self) -> usize {
        self.jobs.len() + usize::from(self.export_operation.is_some())
    }
    pub(crate) fn exporting(&self) -> bool {
        self.export_operation.is_some()
    }
    pub(crate) fn stop_task(&mut self, id: &str, generation: u64, cx: &mut Context<Self>) {
        let Some(job) = self
            .jobs
            .get_mut(id)
            .filter(|job| job.generation == generation && !job.stopping)
        else {
            return;
        };
        job.stopping = true;
        let cancel = job.cancel.clone();
        cx.background_executor()
            .spawn(async move {
                cancel.cancel();
            })
            .detach();
        if self.tabs.get(self.active).is_some_and(|t| t.id == id) {
            self.status = "已请求停止，等待数据库响应".into();
        }
        cx.notify();
    }

    pub(super) fn store_output(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.text = self.editor.read(cx).text().to_owned();
            tab.view = TabView {
                editor: self.editor.update(cx, |editor, _| editor.take_state()),
                page: self.display_page,
                column: self.column_page,
                widths: std::mem::take(&mut self.column_widths),
                horizontal: std::mem::take(&mut self.result_horizontal),
                vertical: std::mem::take(&mut self.result_vertical),
                row_details: self.row_details,
                inspected: self.inspected,
                panel: self.result_tab,
                collapsed: self.result_collapsed,
                height: Some(self.editor_height),
                status: Some(self.status.clone()),
                redacted: self.redacted_notice,
            };
            tab.output = self.result.take();
            tab.other_results = std::mem::take(&mut self.other_results);
            tab.selected_result = self.selected_result;
            tab.error = self.error.take();
            tab.last_sql = self.last_sql.take();
            tab.last_request = self.last_request.take();
            tab.last_duration = self.last_duration;
            tab.parameters = self.parameters.read(cx).text().to_string();
            tab.scope = self.scope.clone();
            tab.schema = self.schema.clone();
        }
    }

    pub(super) fn restore_output(&mut self, cx: &mut Context<Self>) {
        self.tools.open = false;
        if let (Some(p), Some(tab)) = (&self.profile, self.tabs.get(self.active)) {
            let order_key = format!("sql.tabOrder.{}", p.id);
            let order = Value::Array(
                self.tabs
                    .iter()
                    .map(|t| Value::String(t.id.clone()))
                    .collect(),
            );
            if self.settings.get(&order_key).as_ref() != Some(&order) {
                self.settings.set(&order_key, order);
            }
            let key = format!("sql.activeTab.{}", p.id);
            if self.settings.get(&key).as_ref().and_then(Value::as_str) != Some(&tab.id) {
                self.settings.set(&key, serde_json::json!(tab.id));
            }
        }
        self.review = None;
        self.request_generation = self.request_generation.wrapping_add(1);
        self.scope_open = false;
        self.run_menu_open = false;
        self.column_drag = None;
        self.resizing = None;
        let tab = self.tabs.get_mut(self.active);
        self.running = tab.as_ref().is_some_and(|t| self.jobs.contains_key(&t.id));
        let mut empty = QueryTab::default();
        let tab = tab.unwrap_or(&mut empty);
        self.result = tab.output.take();
        self.other_results = std::mem::take(&mut tab.other_results);
        self.selected_result = tab.selected_result;
        self.error = tab.error.take();
        self.last_sql = tab.last_sql.take();
        self.last_request = tab.last_request.take();
        self.last_duration = tab.last_duration;
        self.scope = tab.scope.clone();
        self.schema = tab.schema.clone();
        self.parameters
            .update(cx, |editor, cx| editor.set_text(tab.parameters.clone(), cx));
        let state = std::mem::take(&mut tab.view);
        self.display_page = state.page;
        self.column_page = state.column;
        self.column_widths = state.widths;
        self.result_horizontal = state.horizontal;
        self.result_vertical = state.vertical;
        self.inspected = state.inspected;
        self.row_details = state.row_details;
        self.result_tab = state.panel;
        self.result_collapsed = state.collapsed;
        self.editor_height = state.height.unwrap_or(260.);
        self.redacted_notice = state.redacted;
        self.status = state.status.unwrap_or_else(|| "就绪".into());
        self.editor.update(cx, |editor, cx| {
            editor.restore(tab.text.clone(), state.editor, !self.running, cx)
        });
        self.sync_scope_input(cx);
    }

    pub(super) fn ensure_blank_tab(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty()
            || self.running
            || !self.editor.read(cx).text().is_empty()
            || self.result.is_some()
        {
            self.add_tab(cx);
        }
        self.review = None;
    }

    pub(crate) fn stop_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let jobs: Vec<_> = self
            .jobs
            .iter()
            .filter(|(_, j)| j.profile == id)
            .map(|(t, j)| (t.clone(), j.generation))
            .collect();
        for (tab, generation) in jobs {
            self.stop_task(&tab, generation, cx)
        }
    }

    pub(super) fn cancel_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let queries = self.queries.clone();
        let owner = id.to_owned();
        cx.background_executor()
            .spawn(async move { queries.release_readers(&owner) })
            .detach();
        for tab in self
            .tabs
            .iter_mut()
            .chain(self.tab_cache.values_mut().flat_map(|(t, _)| t.iter_mut()))
        {
            if self.jobs.get(&tab.id).is_some_and(|job| job.profile == id) {
                tab.output = None;
            }
        }
        if self.profile.as_ref().is_some_and(|p| p.id == id) && self.running {
            self.result = None;
        }
        self.jobs.retain(|_, job| {
            if job.profile != id {
                return true;
            }
            let cancel = job.cancel.clone();
            cx.background_executor()
                .spawn(async move { cancel.cancel() })
                .detach();
            false
        });
    }

    pub(super) fn invalidate_profile(&mut self, p: &Profile, cx: &mut Context<Self>) {
        if self
            .jobs
            .values()
            .any(|j| j.profile == p.id && j.revision != p.revision)
        {
            self.cancel_profile(&p.id, cx);
            if let Some((tabs, _)) = self.tab_cache.get_mut(&p.id) {
                for t in tabs {
                    t.view.status = Some("连接已变更，请重新核对结果".into());
                }
            }
        }
    }

    pub(super) fn trim_results(&mut self) {
        fn bytes(result: &ResultSet) -> usize {
            fn value(v: &Value) -> usize {
                match v {
                    Value::String(s) => s.len() + 32,
                    Value::Array(a) => a.iter().map(value).sum::<usize>() + a.len() * 32,
                    Value::Object(o) => o.iter().map(|(k, v)| k.len() + value(v) + 64).sum(),
                    _ => 32,
                }
            }
            result
                .rows
                .iter()
                .map(|r| r.iter().map(value).sum::<usize>())
                .sum::<usize>()
                + result
                    .columns
                    .iter()
                    .map(|c| c.name.len() + 64)
                    .sum::<usize>()
        }
        let mut remaining = (64usize << 20).saturating_sub(
            self.result.as_ref().map(bytes).unwrap_or(0)
                + self.other_results.iter().map(bytes).sum::<usize>(),
        );
        for tab in self.tabs.iter_mut().chain(
            self.tab_cache
                .values_mut()
                .flat_map(|(tabs, _)| tabs.iter_mut()),
        ) {
            let needed = tab.output.as_ref().map(bytes).unwrap_or(0)
                + tab.other_results.iter().map(bytes).sum::<usize>();
            if needed > remaining && !self.jobs.contains_key(&tab.id) {
                tab.output = None;
                tab.other_results.clear();
                tab.selected_result = 0;
                tab.view.inspected = None;
                tab.view.page = 0;
                tab.view.column = 0;
                tab.view.status = Some("已释放缓存结果，请重新查询".into());
            } else {
                remaining = remaining.saturating_sub(needed);
            }
        }
    }

    pub(super) fn stop_query(&mut self, cx: &mut Context<Self>) {
        self.request_generation = self.request_generation.wrapping_add(1);
        self.review = None;
        if let Some(tab) = self.tabs.get(self.active)
            && let Some(job) = self.jobs.get(&tab.id)
        {
            self.stop_task(&tab.id.clone(), job.generation, cx);
            return;
        }
        self.running = false;
        self.editor
            .update(cx, |editor, cx| editor.set_enabled(true, cx));
        cx.notify();
    }

    pub(super) fn execute(&mut self, profile: Profile, request: Execution, cx: &mut Context<Self>) {
        let Some(tab_id) = self.tabs.get(self.active).map(|t| t.id.clone()) else {
            return;
        };
        let success_label = match request.action.as_str() {
            superlink_app::batch::COMMIT => "已提交",
            superlink_app::batch::REHEARSE => "已回滚",
            _ => "已完成",
        };
        let sql = request.text.clone();
        self.result = None;
        self.other_results.clear();
        self.last_sql = None;
        self.last_duration = None;
        self.inspected = None;
        self.last_request = Some(request.clone());
        let manual = self.manual_handle();
        if let Some(tx) = self.transaction.as_mut().filter(|t| t.tab == tab_id) {
            tx.armed = false;
        }
        let cancel = manual
            .as_ref()
            .map(|h| h.cancel.clone())
            .unwrap_or_default();
        self.request_generation = self.request_generation.wrapping_add(1);
        let generation = self.request_generation;
        self.jobs.insert(
            tab_id.clone(),
            Job {
                cancel: cancel.clone(),
                profile: profile.id.clone(),
                revision: profile.revision,
                generation,
                stopping: false,
                started: std::time::Instant::now(),
            },
        );
        let profiles = self.profiles.clone();
        let queries = self.queries.clone();
        let history = self.history.clone();
        self.running = true;
        self.error = None;
        self.status = "执行中…".into();
        self.editor
            .update(cx, |editor, cx| editor.set_enabled(false, cx));
        self.export_open = false;
        let (tx, rx) = async_channel::bounded(3);
        let task = cx.background_executor().spawn(async move {
            let mut streamed = 0usize;
            let started = std::time::Instant::now();
            let outcome = (|| {
                let current = profiles.get(&profile.id).map_err(|e| e.to_string())?;
                if current.revision != profile.revision {
                    return Err("连接配置已修改，请重新执行".into());
                }
                if let Some(handle) = manual {
                    return handle.execute(request.clone());
                }
                let credentials = profiles
                    .credentials(&current)
                    .map_err(|e| e.to_string())?
                    .unwrap_or_default();
                queries
                    .execute_progress(&current, &credentials, &request, &cancel, |chunk| {
                        let count = chunk.rows.len();
                        if !progress::send(&tx, chunk, &cancel) {
                            return false;
                        }
                        streamed += count;
                        true
                    })
                    .map_err(|e| e.to_string())
            })();
            drop(tx);
            let duration = started.elapsed().as_nanos() as u64;
            let rows = outcome
                .as_ref()
                .map(|r| {
                    r.iter()
                        .map(|r| r.rows.len() as i64 + r.rows_affected)
                        .sum::<i64>()
                        + streamed as i64
                })
                .unwrap_or(0);
            // A replay without the transaction mode would silently change semantics.
            let entry = if matches!(
                request.action.as_str(),
                superlink_app::batch::REHEARSE
                    | superlink_app::batch::COMMIT
                    | superlink_app::manual::ACTION
            ) {
                None
            } else {
                history.record(&profile.id, &sql, outcome.is_ok(), rows, duration)
            };
            let tips = if outcome.is_ok()
                && request.action != superlink_app::batch::PLAN
                && superlink_domain::resolve(&profile.config.kind)
                    .is_ok_and(|d| d.family == superlink_domain::Family::Sql)
            {
                insights::advice(&sql)
            } else {
                vec![]
            };
            (outcome, duration, entry, sql, tips, streamed)
        });
        cx.spawn(async move |this, cx| {
            while let Ok(chunk) = rx.recv().await {
                if !this
                    .update(cx, |page, cx| {
                        page.receive_rows(&tab_id, generation, chunk, cx)
                    })
                    .unwrap_or(false)
                {
                    rx.close();
                    break;
                }
            }
            let (mut outcome, duration, entry, sql, tips, streamed) = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(job) = take_job(&mut this.jobs, &tab_id, generation) else {
                    return;
                };
                if outcome.is_ok()
                    && let Some(tx) = this.transaction.as_mut().filter(|t| t.tab == tab_id)
                {
                    tx.count += 1;
                }
                let stopped = job.stopping;
                let mut success = outcome.is_ok();
                if let Some(id) = entry {
                    if this.recent_sql.len() >= 50
                        && let Some(oldest) = this.recent_sql.keys().min().copied()
                    {
                        this.recent_sql.remove(&oldest);
                    }
                    this.recent_sql.insert(id, sql.clone());
                }
                let active = this.tabs.get(this.active).is_some_and(|t| t.id == tab_id);
                if active {
                    this.store_output(cx);
                }
                if let Some(tab) = this
                    .tabs
                    .iter_mut()
                    .chain(
                        this.tab_cache
                            .values_mut()
                            .flat_map(|(tabs, _)| tabs.iter_mut()),
                    )
                    .find(|t| t.id == tab_id)
                {
                    tab.advice = tips;
                    if streamed > 0 {
                        if stopped {
                            outcome = Err("查询已停止".into());
                        } else if let Ok(results) = &mut outcome
                            && !progress::complete(tab.output.take(), results, streamed)
                        {
                            outcome = Err("增量结果不完整，请重新查询".into());
                        }
                    }
                    success = outcome.is_ok();
                    tab.finish(outcome, duration, sql, streamed > 0);
                    if stopped && tab.error.is_some() {
                        tab.view.status = Some(if streamed > 0 {
                            "已停止接收，部分结果已丢弃".into()
                        } else {
                            "已请求停止，写入结果请刷新确认".into()
                        });
                    }
                }
                let status = match (success, stopped) {
                    (true, _) => success_label,
                    (false, true) => "已请求停止",
                    (false, false) => "失败",
                };
                let info = this.task_info(
                    &tab_id,
                    &job,
                    format!("{status} · {:.1} ms", duration as f64 / 1_000_000.),
                );
                this.finished.push_front(info);
                this.finished.truncate(20);
                if active {
                    this.restore_output(cx);
                }
                this.trim_results();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl QueryTab {
    fn finish(
        &mut self,
        outcome: Result<Vec<ResultSet>, String>,
        duration: u64,
        sql: String,
        streamed: bool,
    ) {
        self.last_duration = Some(duration);
        self.last_sql = Some(sql);
        // The first chunk initialized the grid. Keep any browsing, resizing
        // and scroll position changes made while the query was running.
        if !streamed || outcome.is_err() {
            self.view = TabView {
                editor: std::mem::take(&mut self.view.editor),
                height: self.view.height,
                ..Default::default()
            };
        }
        self.output = None;
        self.other_results.clear();
        self.selected_result = 0;
        self.error = None;
        match outcome {
            Ok(mut results) => {
                let sets = results.len();
                let affected = results
                    .iter()
                    .fold(0i64, |sum, r| sum.saturating_add(r.rows_affected.max(0)));
                let mode = self
                    .last_request
                    .as_ref()
                    .map(|r| r.action.as_str())
                    .unwrap_or_default();
                let summary = match mode {
                    superlink_app::batch::PLAN => {
                        self.view.panel = ResultTab::Insights;
                        "已获取执行计划"
                    }
                    superlink_app::batch::REHEARSE => "已执行并回滚",
                    superlink_app::batch::COMMIT => "事务已提交",
                    superlink_app::manual::ACTION => "事务内执行，尚未提交",
                    _ => "完成",
                };
                self.selected_result = results
                    .iter()
                    .rposition(|r| !r.columns.is_empty())
                    .unwrap_or(0);
                if !results.is_empty() {
                    self.output = Some(results.remove(self.selected_result));
                }
                self.other_results = results;
                self.view.status = Some(
                    format!(
                        "{summary} {sets} 条语句 · 返回 {} 行 · 影响 {affected} 行 · {:.1} ms",
                        self.output.as_ref().map_or(0, |r| r.rows.len()),
                        duration as f64 / 1_000_000.
                    )
                    .into(),
                );
            }
            Err(error) => {
                self.error = Some(error.into());
                self.view.status = Some("执行未完成".into());
            }
        }
    }
}

impl Drop for QueryPage {
    fn drop(&mut self) {
        for cancel in self
            .jobs
            .drain()
            .map(|(_, job)| job.cancel)
            .chain(self.export_operation.take())
        {
            std::thread::spawn(move || cancel.cancel());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_or_out_of_order_completions_do_not_remove_other_jobs() {
        let job = |generation| Job {
            generation,
            cancel: QueryCancel::new(),
            profile: "db".into(),
            revision: 1,
            stopping: false,
            started: std::time::Instant::now(),
        };
        let mut jobs = HashMap::from([("a".into(), job(3)), ("b".into(), job(2))]);
        assert!(take_job(&mut jobs, "a", 1).is_none());
        assert!(take_job(&mut jobs, "b", 2).is_some());
        assert!(take_job(&mut jobs, "b", 2).is_none());
        assert!(take_job(&mut jobs, "a", 3).is_some());
        assert!(jobs.is_empty());
    }
    #[test]
    fn completed_result_resets_only_the_target_result_view() {
        let mut t = QueryTab::default();
        t.view.height = Some(330.);
        t.view.page = 2;
        t.view.inspected = Some((3, 4));
        let result = ResultSet {
            columns: vec![Default::default()],
            duration_ns: 17,
            ..Default::default()
        };
        t.finish(
            Ok(vec![ResultSet::default(), result]),
            50,
            "SELECT 1".into(),
            false,
        );
        assert_eq!(t.view.height, Some(330.));
        assert_eq!(t.view.page, 0);
        assert_eq!(t.view.inspected, None);
        assert_eq!(t.selected_result, 1);
        assert_eq!(t.output.as_ref().unwrap().duration_ns, 17);
        assert_eq!(t.last_duration, Some(50));
        t.view.page = 2;
        t.view.widths.insert(0, 150.);
        t.finish(Ok(vec![ResultSet::default()]), 60, "SELECT 2".into(), true);
        assert_eq!(t.view.page, 2);
        assert_eq!(t.view.widths.get(&0), Some(&150.));
        t.finish(Err("failed".into()), 70, "SELECT bad".into(), true);
        assert_eq!(t.view.page, 0);
        assert!(t.view.widths.is_empty());
        assert!(t.output.is_none() && t.other_results.is_empty() && t.error.is_some());
    }
}
