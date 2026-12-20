use super::*;
use superlink_app::{batch, execution_policy};
use superlink_domain::{Execution, Family, resolve};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum RunMode {
    Current,
    All,
    Selection,
    Plan,
    Commit,
    Rehearse,
    Preview,
}

#[derive(Clone, PartialEq)]
pub(super) struct Review {
    pub profile: String,
    pub mode: RunMode,
    pub request: Execution,
}

fn sql_family(profile: &Profile) -> bool {
    resolve(&profile.config.kind)
        .ok()
        .is_none_or(|d| d.family == Family::Sql)
}

fn source(
    profile: Option<&Profile>,
    text: &str,
    selection: std::ops::Range<usize>,
    mode: RunMode,
) -> Result<String, String> {
    let selected = !selection.is_empty();
    let sql = match mode {
        RunMode::All => text.to_owned(),
        RunMode::Selection if !selected => return Err("请先选中要运行的文本".into()),
        _ if selected => text[selection].to_owned(),
        RunMode::Current | RunMode::Plan if profile.is_some_and(sql_family) => {
            execution_policy::current_statement(
                text,
                profile.unwrap().sql_dialect(),
                selection.start,
            )?
        }
        _ => text.to_owned(),
    };
    if sql.trim().is_empty() {
        return Err("请输入查询或命令".into());
    }
    if sql.len() > 1 << 20 {
        return Err("查询最多 1 MiB".into());
    }
    Ok(sql)
}

fn needs_write(profile: &Profile, sql: &str) -> Result<bool, String> {
    let statements = if sql_family(profile) {
        execution_policy::split_sql(sql, profile.sql_dialect())?
    } else {
        vec![sql.to_owned()]
    };
    let mut write = false;
    for statement in statements {
        execution_policy::authorize(profile, &statement, true, "")?;
        write |= execution_policy::requires_write(profile, &statement)?;
    }
    Ok(write)
}

#[derive(Debug, PartialEq)]
enum Decision {
    Preview,
    Confirm,
    Execute,
}

fn decision(review: &Review, previous: Option<&Review>, guarded: bool) -> Result<Decision, String> {
    if review.mode == RunMode::Preview {
        return Ok(Decision::Preview);
    }
    match previous {
        Some(old) if old != review => Err("执行内容、参数或目标已变化，请重新运行并核对".into()),
        None if guarded => Ok(Decision::Confirm),
        _ => Ok(Decision::Execute),
    }
}

impl QueryPage {
    pub(crate) fn show_plan(&mut self, cx: &mut Context<Self>) {
        self.choose_run(RunMode::Plan, cx);
    }
    pub(super) fn run(&mut self, cx: &mut Context<Self>) {
        self.choose_run(RunMode::Current, cx);
    }

    pub(super) fn choose_run(&mut self, mode: RunMode, cx: &mut Context<Self>) {
        self.review = None;
        self.try_run(mode, None, cx);
    }

    pub(super) fn confirm_execution(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.review.take() {
            self.try_run(previous.mode, Some(previous), cx);
        }
    }

    fn try_run(&mut self, mode: RunMode, previous: Option<Review>, cx: &mut Context<Self>) {
        if self.running {
            cx.notify();
            return;
        }
        if let Err(message) = self.prepare(mode, previous, cx) {
            self.error = Some(message.into());
            self.result_collapsed = false;
            self.result_tab = ResultTab::Result;
        }
        cx.notify();
    }

    fn prepare(
        &mut self,
        mode: RunMode,
        previous: Option<Review>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let editor = self.editor.read(cx);
        let text = source(
            self.profile.as_ref(),
            editor.text(),
            editor.selection(),
            mode,
        )?;
        let mut request = Execution {
            text,
            scope: self.scope.clone(),
            schema: self.schema.clone(),
            max_rows: self.settings.row_limit().max(100),
            ..Default::default()
        };
        self.error = None;
        let profile = self.profile.as_ref();
        if mode != RunMode::Preview {
            let profile = profile.ok_or("请先选择连接")?;
            request.revision = profile.revision;
            let raw = self.parameters.read(cx).text();
            if !raw.trim().is_empty() {
                match serde_json::from_str(raw).map_err(|e| format!("参数 JSON 无效：{e}"))? {
                    Value::Object(map) => request.parameters = map,
                    Value::Array(args) => request.args = args,
                    Value::Null => {}
                    _ => return Err("参数必须是 JSON 对象或数组".into()),
                }
            }
            match mode {
                RunMode::Plan => {
                    request.text = batch::explain(profile.sql_dialect(), &request.text)?;
                    request.action = batch::PLAN.into();
                }
                RunMode::Commit | RunMode::Rehearse => {
                    let dialect = profile.sql_dialect();
                    batch::validate(
                        dialect,
                        &execution_policy::split_sql(&request.text, dialect)?,
                    )?;
                    request.action = if mode == RunMode::Commit {
                        batch::COMMIT
                    } else {
                        batch::REHEARSE
                    }
                    .into();
                }
                _ => {}
            }
            request.write = needs_write(profile, &request.text)?;
            if self.selected_tx().is_some() {
                self.check_tx(profile, &request)?;
                request.action = superlink_app::manual::ACTION.into();
            }
        }
        let guarded = request.write
            || needs_execution_confirmation(
                self.redacted_notice.is_some(),
                placeholder_count(&request.text),
            );
        let review = Review {
            profile: profile.map(|p| p.id.clone()).unwrap_or_default(),
            mode,
            request,
        };
        match decision(&review, previous.as_ref(), guarded)? {
            Decision::Preview | Decision::Confirm => {
                self.review = Some(review);
                return Ok(());
            }
            Decision::Execute => {}
        }
        let profile = profile.cloned().ok_or("请先选择连接")?;
        if self.jobs.len() >= 4 {
            return Err("已有 4 个查询正在执行，请等待或停止其中一个".into());
        }
        self.save_active(cx);
        let mut request = review.request;
        if matches!(mode, RunMode::Commit | RunMode::Rehearse) {
            request.confirmation = request.action.clone();
        }
        self.execute(profile, request, cx);
        Ok(())
    }

    pub(super) fn review_panel(&self, review: &Review, cx: &mut Context<Self>) -> AnyElement {
        let preview = review.mode == RunMode::Preview;
        let req = &review.request;
        let profile = self.profile.as_ref();
        let name = profile.map(|p| p.name.as_str()).unwrap_or("未连接");
        let prod = profile.is_some_and(|p| p.environment == "prod");
        let label = if preview {
            "仅预览 · 未执行"
        } else if review.mode == RunMode::Rehearse {
            "真实执行后回滚 · 序列和外部副作用可能保留"
        } else if review.mode == RunMode::Commit {
            "事务批次 · 全部成功后提交"
        } else if req.write {
            "即将修改数据或结构"
        } else {
            "请核对脱敏占位符"
        };
        let theme = self.theme;
        let target = [name, &req.scope, &req.schema]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        div()
            .flex()
            .flex_col()
            .p_2()
            .gap_1()
            .bg(theme.warning_bg)
            .text_size(crate::ui_typography::size(13.0))
            .text_color(if prod {
                theme.danger
            } else {
                theme.warning_text
            })
            .child(format!(
                "{}{} · {} · {} 个绑定参数",
                if prod { "【生产】" } else { "" },
                label,
                target,
                req.args.len() + req.parameters.len()
            ))
            .child(
                div()
                    .id("review-sql")
                    .max_h(px(140.))
                    .overflow_y_scroll()
                    .text_color(theme.text)
                    .child(req.text.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .id("cancel-run")
                            .cursor_pointer()
                            .px_3()
                            .py_1()
                            .child(if preview { "关闭预览" } else { "取消" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.review = None;
                                cx.notify();
                            })),
                    )
                    .when(!preview, |row| {
                        row.child(
                            div()
                                .id("confirm-run")
                                .rounded_md()
                                .px_3()
                                .py_1()
                                .cursor_pointer()
                                .bg(if prod {
                                    theme.danger
                                } else {
                                    theme.warning_text
                                })
                                .text_color(theme.surface)
                                .child(if review.mode == RunMode::Rehearse {
                                    if prod {
                                        "生产环境执行后回滚"
                                    } else {
                                        "确认执行后回滚"
                                    }
                                } else if review.mode == RunMode::Commit {
                                    if prod {
                                        "确认提交到生产环境"
                                    } else {
                                        "确认整批提交"
                                    }
                                } else if prod {
                                    "确认在生产环境执行"
                                } else {
                                    "确认执行"
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_execution(cx))),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_scopes_never_fall_back_to_whole_script() {
        let p = Profile::default();
        let text = "SELECT 1; DROP TABLE t";
        assert_eq!(source(Some(&p), text, 0..8, RunMode::All).unwrap(), text);
        assert_eq!(
            source(Some(&p), text, 0..8, RunMode::Selection).unwrap(),
            "SELECT 1"
        );
        assert_eq!(
            source(Some(&p), text, 1..1, RunMode::Current).unwrap(),
            "SELECT 1"
        );
        assert!(source(Some(&p), text, 0..0, RunMode::Selection).is_err());
        assert_eq!(
            source(None, text, 0..8, RunMode::Preview).unwrap(),
            "SELECT 1"
        );
    }
    #[test]
    fn transaction_mode_is_bound_to_review() {
        let mut r = Review {
            profile: "p".into(),
            mode: RunMode::Rehearse,
            request: Execution::default(),
        };
        let old = r.clone();
        r.mode = RunMode::Commit;
        assert!(decision(&r, Some(&old), true).is_err());
        assert_eq!(decision(&r, None, true), Ok(Decision::Confirm));
    }
    #[test]
    fn preview_cannot_be_confirmed_into_execution() {
        let r = Review {
            profile: String::new(),
            mode: RunMode::Preview,
            request: Execution::default(),
        };
        for previous in [None, Some(&r)] {
            for guarded in [false, true] {
                assert_eq!(decision(&r, previous, guarded), Ok(Decision::Preview));
            }
        }
    }
    #[test]
    fn confirmation_is_bound_to_request_and_target() {
        let r = Review {
            profile: "one".into(),
            mode: RunMode::All,
            request: Execution {
                text: "DELETE FROM t".into(),
                write: true,
                ..Default::default()
            },
        };
        assert_eq!(decision(&r, None, true), Ok(Decision::Confirm));
        assert_eq!(decision(&r, Some(&r), true), Ok(Decision::Execute));
        for i in 0..7 {
            let mut changed = r.clone();
            match i {
                0 => changed.request.revision += 1,
                1 => changed.request.scope.push('x'),
                2 => changed.request.schema.push('x'),
                3 => changed.request.text.push('x'),
                4 => changed.request.args.push(Value::Null),
                5 => changed.profile.push('x'),
                _ => {
                    changed.request.parameters.insert("n".into(), Value::Null);
                }
            }
            assert!(decision(&changed, Some(&r), false).is_err());
        }
    }
    #[test]
    fn later_writes_require_confirmation_even_after_show() {
        let mut p = Profile::default();
        p.config.kind = "mysql".into();
        let sql = "SHOW TABLES; DROP TABLE t";
        assert!(needs_write(&p, sql).unwrap());
        p.config.read_only = true;
        assert!(needs_write(&p, sql).is_err());
        assert!(!needs_write(&p, "SELECT 'DROP TABLE t'").unwrap());
    }
}
