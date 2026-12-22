//! External SQL workbench. The preflight plan owns the confirmed file identity.
use super::*;
use std::{
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use superlink_app::{
    QueryCancel,
    database_export::{ScriptOptions, ScriptPlan, ScriptProgress, ScriptRequest},
};
use widgets::*;

pub(super) struct ScriptUi {
    profile: Profile,
    scope: String,
    target: String,
    path: Option<PathBuf>,
    plan: Option<ScriptPlan>,
    pub cancel: Option<QueryCancel>,
    progress: Arc<Mutex<ScriptProgress>>,
    running: bool,
    start: Instant,
    status: String,
    error: Option<String>,
    options: ScriptOptions,
}

impl SuperLinkApp {
    pub(in crate::shell) fn open_script(
        &mut self,
        conn: usize,
        scope: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quitting {
            return;
        }
        let Some(profile) = self.profiles.get(conn).cloned() else {
            return;
        };
        self.focus_export(window, cx);
        if !self.database_export.busy() {
            self.database_export.script = Some(ScriptUi {
                profile,
                target: scope.clone(),
                scope,
                path: None,
                plan: None,
                cancel: None,
                progress: Default::default(),
                running: false,
                start: Instant::now(),
                status: "选择文件后将先检查脚本，不会立即写入数据库。".into(),
                error: None,
                options: Default::default(),
            });
        }
        cx.notify();
    }

    fn choose_script(&mut self, cx: &mut Context<Self>) {
        if self.database_export.busy() {
            return;
        }
        self.database_export.choosing = true;
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 SQL 文件或 gzip 备份".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picker.await;
            let _ = this.update(cx, |this, cx| {
                this.database_export.choosing = false;
                if let Ok(Ok(Some(paths))) = picked
                    && let Some(path) = paths.into_iter().next()
                    && !this.quitting
                {
                    this.preflight_script(path, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn preflight_script(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(ui) = self.database_export.script.as_mut() else {
            return;
        };
        let cancel = QueryCancel::new();
        ui.cancel = Some(cancel.clone());
        ui.status = "正在预检文件…".into();
        ui.error = None;
        ui.plan = None;
        ui.target.clone_from(&ui.scope);
        ui.options = Default::default();
        ui.path = Some(path.clone());
        ui.progress = Default::default();
        let progress = ui.progress.clone();
        let profile = ui.profile.clone();
        let scope = ui.scope.clone();
        let queries = self.queries.clone();
        let task = cx.background_executor().spawn(async move {
            queries.prepare_script(
                ScriptRequest {
                    profile: &profile,
                    scope: &scope,
                    path: &path,
                    options: Default::default(),
                },
                &cancel,
                |bytes| {
                    progress.lock().unwrap_or_else(|e| e.into_inner()).bytes = bytes;
                },
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(ui) = this.database_export.script.as_mut() else {
                    return;
                };
                ui.cancel = None;
                match result {
                    Ok(plan) => {
                        ui.status = "预检通过".into();
                        ui.plan = Some(plan);
                    }
                    Err(error) => {
                        ui.status = "未执行 SQL".into();
                        ui.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        self.watch_script(cx);
    }

    fn watch_script(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.database_export.script_cancel().is_some()
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn confirm_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.database_export.busy() {
            return;
        }
        let Some(ui) = self.database_export.script.as_ref() else {
            return;
        };
        let Some(plan) = ui.plan.as_ref() else { return };
        let target = ui.destination();
        let reset = ui.options.reset_gtid && plan.gtid > 0;
        let mut warning = String::from("请仅运行可信文件。取消或失败不会撤销已经提交的操作。");
        if plan.requires_file_scope {
            warning.push_str("此文件会切换多个数据库或删除数据库。");
        }
        if reset {
            warning.push_str("警告！目标已有 GTID 时，将清除整个 MySQL 实例的二进制日志和 GTID 历史，影响所有数据库及复制，且无法撤销。");
        }
        let action = if reset {
            "清除日志、重置 GTID 并运行"
        } else {
            "确认运行"
        };
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &format!(
                "确认在 {} / {} 运行 {} 条 SQL？",
                ui.profile.name, target, plan.count
            ),
            Some(&warning),
            &["取消", action],
            cx,
        );
        self.database_export.choosing = true;
        cx.spawn(async move |this, cx| {
            let confirmed = answer.await == Ok(1);
            let _ = this.update(cx, |this, cx| {
                this.database_export.choosing = false;
                if confirmed && !this.quitting {
                    this.execute_script(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn execute_script(&mut self, cx: &mut Context<Self>) {
        let Some(ui) = self.database_export.script.as_mut() else {
            return;
        };
        ui.target = ui.destination().to_owned();
        let Some(mut plan) = ui.plan.take() else {
            return;
        };
        plan.options = ui.options.clone();
        let cancel = QueryCancel::new();
        ui.cancel = Some(cancel.clone());
        ui.running = true;
        ui.status = "正在运行外部 SQL".into();
        ui.start = Instant::now();
        let progress = ui.progress.clone();
        let service = self.service.clone();
        let queries = self.queries.clone();
        let task = cx.background_executor().spawn(async move {
            let current = service.get(&plan.profile().id).map_err(|e| e.to_string())?;
            if current.revision != plan.profile().revision {
                return Err("连接已修改，请重新选择文件".into());
            }
            let credentials = read_credentials(&service, &current).map_err(|e| e.to_string())?;
            queries.run_script(&credentials, &plan, true, &cancel, |p| {
                *progress.lock().unwrap_or_else(|e| e.into_inner()) = p.clone()
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(ui) = this.database_export.script.as_mut() else {
                    return;
                };
                ui.cancel = None;
                ui.running = false;
                let summary = match result {
                    Ok(p) if p.failed > 0 => "运行结束，部分语句失败",
                    Ok(_) => "运行完成",
                    Err(e) => {
                        ui.error = Some(e);
                        "运行已停止"
                    }
                };
                ui.status = format!("{} · {:.1} 秒", summary, ui.start.elapsed().as_secs_f32());
                this.notice = Some(format!("外部 SQL {summary}").into());
                if !this.quitting
                    && let Some(conn) = this.profiles.iter().position(|p| p.id == ui.profile.id)
                {
                    this.reload_connection(conn, cx);
                }
                cx.notify();
            });
        })
        .detach();
        self.watch_script(cx);
    }
}
mod view;

impl ScriptUi {
    fn destination(&self) -> &str {
        match &self.plan {
            Some(plan) if self.options.use_file_database && plan.requires_file_scope => {
                "文件指定的数据库"
            }
            Some(plan) if self.options.use_file_database => {
                plan.file_database.as_deref().unwrap_or(&self.scope)
            }
            _ => &self.target,
        }
    }
}
mod options;
