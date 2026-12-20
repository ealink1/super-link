use super::*;
use superlink_app::{QueryCancel, manual::Manual};

pub(super) struct Transaction {
    pub tab: String,
    pub profile: String,
    revision: i64,
    scope: String,
    schema: String,
    label: String,
    handle: Option<Manual>,
    cancel: QueryCancel,
    busy: bool,
    pub armed: bool,
    pub count: usize,
    nonce: uuid::Uuid,
}

impl QueryPage {
    pub(crate) fn transaction_for(&self, p: Option<&Profile>) -> bool {
        self.transaction
            .as_ref()
            .is_some_and(|tx| p.is_some_and(|p| tx.profile == p.id))
    }
    pub(crate) fn has_transaction(&self) -> bool {
        self.transaction.is_some()
    }
    pub(super) fn owns_tx(&self, id: &str) -> bool {
        self.transaction.as_ref().is_some_and(|t| t.tab == id)
    }
    pub(super) fn selected_tx(&self) -> Option<&Transaction> {
        self.transaction.as_ref().filter(|t| {
            self.tabs
                .get(self.active)
                .is_some_and(|tab| tab.id == t.tab)
        })
    }
    pub(super) fn manual_handle(&self) -> Option<Manual> {
        self.selected_tx()?.handle.clone()
    }
    pub(super) fn check_tx(
        &self,
        p: &Profile,
        req: &superlink_domain::Execution,
    ) -> Result<(), String> {
        let Some(tx) = self.selected_tx() else {
            return Ok(());
        };
        if tx.busy || !tx.handle.as_ref().is_some_and(Manual::live) {
            return Err("事务尚未就绪或已结束".into());
        }
        if p.id != tx.profile
            || p.revision != tx.revision
            || req.scope != tx.scope
            || req.schema != tx.schema
        {
            return Err("连接或库已切换，请恢复事务目标或先回滚".into());
        }
        if !req.action.is_empty() {
            return Err("请先结束手动事务，再使用其他执行模式".into());
        }
        let statements = superlink_app::execution_policy::split_sql(&req.text, p.sql_dialect())?;
        if statements.len() != 1 {
            return Err("手动事务每次仅执行一条语句".into());
        }
        superlink_app::manual::validate(&statements[0])
    }
    pub(crate) fn invalidate_transaction(&mut self, profiles: &[Profile], cx: &mut Context<Self>) {
        if let Some(tx) = &self.transaction
            && !profiles
                .iter()
                .any(|p| p.id == tx.profile && p.revision == tx.revision)
        {
            let cancel = tx.cancel.clone();
            cx.background_executor()
                .spawn(async move { cancel.cancel() })
                .detach();
            self.transaction = None;
            self.review = None;
            self.status = "事务连接已变化，已请求回滚".into();
            cx.notify();
        }
    }
    pub(super) fn manual_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.running
            || self.has_transaction()
            || !self.profile.as_ref().is_some_and(Manual::supports)
        {
            return None;
        }
        let theme = self.theme;
        Some(
            div()
                .id("manual-open")
                .px_2()
                .py_1()
                .cursor_pointer()
                .text_color(theme.accent)
                .hover(move |s| s.bg(theme.hover))
                .child("开启手动事务")
                .on_click(cx.listener(|this, _, _, cx| this.start_manual(cx)))
                .into_any_element(),
        )
    }
    pub(super) fn start_manual(&mut self, cx: &mut Context<Self>) {
        self.run_menu_open = false;
        cx.notify();
        if self.running || self.transaction.is_some() {
            return;
        }
        let (Some(p), Some(tab)) = (self.profile.clone(), self.tabs.get(self.active)) else {
            return;
        };
        let scope = self.scope.clone();
        let schema = self.schema.clone();
        let nonce = uuid::Uuid::new_v4();
        let cancel = QueryCancel::new();
        self.review = None;
        let label = format!(
            "{}{} / {} / {}   {}",
            if p.environment == "prod" {
                "【生产】"
            } else {
                ""
            },
            p.name,
            scope,
            schema,
            tab.title
        );
        self.transaction = Some(Transaction {
            tab: tab.id.clone(),
            profile: p.id.clone(),
            revision: p.revision,
            scope: scope.clone(),
            schema: schema.clone(),
            label,
            handle: None,
            cancel: cancel.clone(),
            busy: true,
            armed: false,
            count: 0,
            nonce,
        });
        let queries = self.queries.clone();
        let profiles = self.profiles.clone();
        let task = cx.background_executor().spawn(async move {
            let current = profiles.get(&p.id).map_err(|e| e.to_string())?;
            if current.revision != p.revision {
                return Err("连接已变更".into());
            }
            let credentials = profiles
                .credentials(&current)
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            Manual::open(queries, current, credentials, scope, schema, cancel)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let Some(tx) = this.transaction.as_mut().filter(|t| t.nonce == nonce) else {
                    return;
                };
                tx.busy = false;
                match result {
                    Ok(handle) => tx.handle = Some(handle),
                    Err(error) => {
                        this.transaction = None;
                        this.status = error.into()
                    }
                }
                cx.notify();
            });
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                if !this
                    .update(cx, |this, cx| {
                        let Some(tx) = this.transaction.as_ref().filter(|t| t.nonce == nonce)
                        else {
                            return false;
                        };
                        if !tx.handle.as_ref().is_some_and(Manual::live) {
                            cx.notify();
                            return false;
                        }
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
    fn finish_manual(&mut self, commit: bool, cx: &mut Context<Self>) {
        let Some(tx) = self.transaction.as_mut() else {
            return;
        };
        if tx.busy
            || self.jobs.contains_key(&tx.tab)
            || (commit
                && !self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| tab.id == tx.tab))
        {
            return;
        }
        let Some(handle) = tx.handle.clone() else {
            return;
        };
        if !handle.live() {
            self.transaction = None;
            self.review = None;
            cx.notify();
            return;
        }
        if commit && !tx.armed {
            tx.armed = true;
            cx.notify();
            return;
        }
        self.review = None;
        tx.busy = true;
        let nonce = tx.nonce;
        let id = tx.profile.clone();
        let revision = tx.revision;
        let profiles = self.profiles.clone();
        let task = cx.background_executor().spawn(async move {
            if commit && !profiles.get(&id).is_ok_and(|p| p.revision == revision) {
                handle.end(false)?;
                return Err("连接已变化，事务已回滚".into());
            }
            handle.end(commit)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.transaction.as_ref().is_some_and(|t| t.nonce == nonce) {
                    this.transaction = None;
                    this.status = match outcome {
                        Ok(()) if commit => "事务已提交".into(),
                        Ok(()) => "事务已回滚".into(),
                        Err(e) => e.into(),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn manual_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let tx = self.transaction.as_ref()?;
        let live = tx.handle.as_ref().is_some_and(Manual::live);
        let theme = self.theme;
        let active = self.selected_tx().is_some();
        let state = if tx.busy {
            "处理中"
        } else if !live {
            "已结束，请核对结果"
        } else if active {
            "当前标签 · 失败即回滚"
        } else {
            "其他标签 · 当前查询独立执行"
        };
        let button = |label: &'static str, commit: bool| {
            div()
                .id(label)
                .px_2()
                .py_1()
                .cursor_pointer()
                .rounded_md()
                .bg(theme.surface)
                .on_click(cx.listener(move |this, _, _, cx| this.finish_manual(commit, cx)))
                .child(label)
        };
        Some(
            div()
                .flex()
                .gap_2()
                .items_center()
                .px_3()
                .py_1()
                .bg(theme.warning_bg)
                .text_color(theme.warning_text)
                .child(div().flex_1().truncate().child(format!(
                    "手动事务 · {} · {state} · 已执行 {} 条 · 空闲 3 分钟或累计 30 分钟回滚",
                    tx.label, tx.count
                )))
                .when(!tx.busy && !self.jobs.contains_key(&tx.tab), |bar| {
                    if live {
                        bar.when(active, |s| {
                            s.child(button(
                                if tx.armed {
                                    "确认提交事务"
                                } else {
                                    "提交"
                                },
                                true,
                            ))
                        })
                        .child(button("回滚", false))
                    } else {
                        bar.child(button("关闭事务提示", false))
                    }
                })
                .into_any_element(),
        )
    }
}
