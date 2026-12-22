//! Preflight and execute an external SQL file on an isolated, pinned session.
use super::*;
use crate::execution::Operation;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use superlink_files::sql_stream::external::{Manifest, read_script};
mod policy;
#[cfg(test)]
mod tests;

#[derive(Clone, Default, Debug)]
pub struct ScriptOptions {
    pub continue_on_error: bool,
    pub use_file_database: bool,
    pub skip_gtid: bool,
    pub reset_gtid: bool,
    pub paused: Arc<AtomicBool>,
}

#[derive(Clone, Default, Debug)]
pub struct ScriptProgress {
    pub bytes: u64,
    pub total_bytes: u64,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub skipped: usize,
    pub affected: i64,
    pub errors: Vec<String>,
}

pub struct ScriptRequest<'a> {
    pub profile: &'a Profile,
    pub scope: &'a str,
    pub path: &'a Path,
    pub options: ScriptOptions,
}

pub struct ScriptPlan {
    manifest: Manifest,
    profile: Profile,
    scope: String,
    path: PathBuf,
    pub count: usize,
    pub destructive: usize,
    pub gtid: usize,
    pub file_database: Option<String>,
    pub requires_file_scope: bool,
    pub options: ScriptOptions,
    bootstrap: bool,
}

impl ScriptPlan {
    pub fn bytes(&self) -> u64 {
        self.manifest.bytes
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
}

fn check_access(profile: &Profile) -> Result<(), String> {
    if !supported(profile) {
        return Err("该数据源不支持运行 SQL 文件".into());
    }
    // Files can contain DDL, DML and session settings, including opaque procedure calls.
    for action in ["import", "structure", "script"] {
        crate::execution_policy::authorize(profile, "INSERT", true, action)?;
    }
    Ok(())
}

impl QueryService {
    pub fn prepare_script(
        &self,
        request: ScriptRequest<'_>,
        cancel: &QueryCancel,
        progress: impl FnMut(u64),
    ) -> Result<ScriptPlan, String> {
        check_access(request.profile)?;
        if request.scope.trim().is_empty() {
            return Err("请选择目标数据库".into());
        }
        let dialect = request.profile.sql_dialect();
        let mut state = policy::Inspection::default();
        let manifest = read_script(
            &Cancel(cancel),
            request.path,
            dialect,
            None,
            progress,
            |sql, _| {
                state.inspect(dialect, sql)?;
                Ok(())
            },
        )
        .map_err(|e| {
            format!(
                "预检第 {} 条语句时失败，未执行 SQL。{e}",
                state.count.max(1)
            )
        })?;
        if state.count == 0 {
            return Err("文件中没有可执行 SQL".into());
        }
        Ok(ScriptPlan {
            manifest,
            profile: request.profile.clone(),
            path: request.path.into(),
            scope: request.scope.into(),
            options: request.options,
            count: state.count,
            destructive: state.destructive,
            gtid: state.gtid,
            file_database: state.database,
            requires_file_scope: state.requires_file_scope,
            bootstrap: state.bootstrap,
        })
    }

    pub fn run_script(
        &self,
        credentials: &Credentials,
        plan: &ScriptPlan,
        confirmed: bool,
        cancel: &QueryCancel,
        mut notify: impl FnMut(&ScriptProgress),
    ) -> Result<ScriptProgress, String> {
        if !confirmed {
            return Err("请确认执行外部 SQL 文件".into());
        }
        check_access(&plan.profile)?;
        if plan.requires_file_scope && !plan.options.use_file_database {
            return Err("脚本会切换多个库或删除数据库，请先确认按文件中的库名运行".into());
        }
        let _operation = Operation::new(cancel, 0);
        let mut profile = plan.profile.clone();
        let dialect = plan.profile.sql_dialect();
        if plan.options.use_file_database && plan.bootstrap {
            profile.config.database.clear();
        } else {
            crate::scope::apply(&mut profile.config, &plan.scope)?;
        }
        if cancel.is_cancelled() {
            return Err("已取消".into());
        }
        let mut session = self
            .open_operation(&profile, credentials, cancel)
            .map_err(|e| e.to_string())?;
        if !session.transactional() {
            return Err("该驱动无法保持同一 SQL 会话，已停止导入".into());
        }
        let reset = if plan.gtid > 0 && !plan.options.skip_gtid {
            let result = session
                .query("SELECT @@GLOBAL.GTID_EXECUTED, VERSION()", &[], 1)
                .map_err(|_| "无法确认目标服务器 GTID 状态")?;
            let row = result.rows.first().ok_or("服务器未返回 GTID 状态")?;
            let executed = row.first().and_then(Value::as_str).ok_or("GTID 状态无效")?;
            if executed.trim().is_empty() {
                None
            } else if plan.options.reset_gtid {
                Some(
                    policy::reset_sql(row.get(1).and_then(Value::as_str).unwrap_or_default())
                        .map_err(|e| e.to_string())?,
                )
            } else {
                return Err("目标服务器已有 GTID 记录，请选择跳过或明确确认重置".into());
            }
        } else {
            None
        };
        if reset.is_some() {
            // A server-wide reset must never be triggered by a stale preflight.
            read_script(
                &Cancel(cancel),
                &plan.path,
                dialect,
                Some(&plan.manifest),
                |_| {},
                |_, _| Ok(()),
            )
            .map_err(|e| e.to_string())?;
        }
        let mut reset = reset;
        let mut p = ScriptProgress {
            total: plan.count,
            total_bytes: plan.bytes(),
            ..Default::default()
        };
        notify(&p);
        let mut last = Instant::now();
        let result = read_script(
            &Cancel(cancel),
            &plan.path,
            dialect,
            Some(&plan.manifest),
            |_| {},
            |sql, end| {
                while plan.options.paused.load(Ordering::Relaxed) {
                    superlink_files::cancel::check(&Cancel(cancel))?;
                    std::thread::sleep(Duration::from_millis(60));
                }
                superlink_files::cancel::check(&Cancel(cancel))?;
                let index = p.succeeded + p.skipped + p.failed + 1;
                p.bytes = end;
                if let Some(command) = reset.take() {
                    session
                        .query(command, &[], 1)
                        .map_err(|_| FileError::invalid("重置 GTID 失败，未继续执行文件"))?;
                }
                if let Some(statement) = policy::prepare(plan, sql)? {
                    match session.query(&statement, &[], 1) {
                        Ok(result) => {
                            p.succeeded += 1;
                            // SQLite reports the previous change count for DDL.
                            if dialect != "sqlite"
                                || statement.split_whitespace().next().is_some_and(|keyword| {
                                    matches!(
                                        keyword.to_ascii_uppercase().as_str(),
                                        "INSERT" | "REPLACE" | "UPDATE" | "DELETE" | "WITH"
                                    )
                                })
                            {
                                p.affected = p.affected.saturating_add(result.rows_affected.max(0));
                            }
                        }
                        Err(error) => {
                            superlink_files::cancel::check(&Cancel(cancel))?;
                            p.failed += 1;
                            let message = format!(
                                "第 {index} 条，字节 {end} · {}",
                                policy::error_kind(&error.to_string())
                            );
                            if p.errors.len() < 20 {
                                p.errors.push(message.clone());
                            }
                            if !plan.options.continue_on_error {
                                return Err(FileError::invalid(message));
                            }
                        }
                    }
                } else {
                    p.skipped += 1;
                }
                if last.elapsed() >= Duration::from_millis(100) {
                    notify(&p);
                    last = Instant::now();
                }
                Ok(())
            },
        );
        if result.is_ok() {
            p.bytes = p.total_bytes;
        }
        notify(&p);
        if cancel.is_cancelled() {
            return Err("运行已取消，已提交的修改仍会保留".into());
        }
        result.map_err(|e| e.to_string())?;
        if let crate::execution::Connection::Sqlite(db) = &session
            && !db.is_autocommit()
        {
            return Err("文件结束时事务未提交，未提交的修改已回滚".into());
        }
        Ok(p)
    }
}
