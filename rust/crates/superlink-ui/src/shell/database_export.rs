use super::*;
use std::sync::Mutex;
use superlink_app::database_export::{Format, Mode, Options, Progress, Request, TableRequest};
mod actions;
mod config;
mod config_controls;
mod history;
mod model;
mod progress;
mod ready;
mod view;
mod widgets;
pub(super) use model::ExportUi;
use model::{Draft, Outcome, Record, Task, default_sql_options};

fn filename(database: &str, mode: Mode) -> String {
    let stem: String = database
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
        .take(80)
        .collect();
    let stem = if stem.trim_matches([' ', '.']).is_empty() {
        "数据库"
    } else {
        stem.trim_matches([' ', '.'])
    };
    format!("{stem}-{}.sql", mode.label())
}
fn sql_path(mut path: std::path::PathBuf) -> std::path::PathBuf {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("sql"))
    {
        path.set_extension("sql");
    }
    path
}

impl SuperLinkApp {
    pub(super) fn choose_database_export(
        &mut self,
        conn: usize,
        database: String,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quitting {
            return;
        }
        self.focus_export(window, cx);
        if !self.database_export.busy() {
            let Some(profile) = self.profiles.get(conn).cloned() else {
                return;
            };
            self.database_export.archive();
            self.database_export.draft = Some(Draft {
                options: default_sql_options(&profile),
                profile,
                database,
                table: None,
                format: Format::InsertSql,
                mode,
            });
            self.database_export.error = None;
        }
        cx.notify();
    }

    pub(super) fn choose_table_export(
        &mut self,
        conn: usize,
        database: String,
        table: String,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quitting {
            return;
        }
        self.focus_export(window, cx);
        if !self.database_export.busy() {
            let Some(profile) = self.profiles.get(conn).cloned() else {
                return;
            };
            self.database_export.archive();
            let format = if mode == Mode::Structure {
                Format::InsertSql
            } else {
                Format::Xlsx
            };
            self.database_export.draft = Some(Draft {
                options: if format == Format::InsertSql {
                    default_sql_options(&profile)
                } else {
                    Options::default()
                },
                profile,
                database,
                table: Some(table),
                format,
                mode,
            });
            self.database_export.error = None;
        }
        cx.notify();
    }

    pub(super) fn focus_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.database_export.open {
            self.database_export.return_focus = window.focused(cx);
        }
        let focus = self
            .database_export
            .focus
            .get_or_insert_with(|| cx.focus_handle());
        window.focus(focus);
        self.database_export.open = true;
    }
    pub(super) fn close_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.database_export.open = false;
        if let Some(focus) = self.database_export.return_focus.take() {
            window.focus(&focus);
        }
        cx.notify();
    }

    fn begin_database_export(&mut self, cx: &mut Context<Self>) {
        if self.database_export.busy() || self.quitting {
            return;
        }
        let Some(draft) = self.database_export.draft.clone() else {
            return;
        };
        self.database_export.choosing = true;
        self.database_export.error = None;
        let suggestion = superlink_app::data_root().join(draft.filename());
        self.prompt_export_path(draft, suggestion, cx);
        cx.notify();
    }

    fn prompt_export_path(
        &mut self,
        mut draft: Draft,
        suggestion: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        let directory = suggestion.parent().expect("export directory");
        let name = suggestion
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let picker = cx.prompt_for_new_path(directory, name.as_deref());
        cx.spawn(async move |this, cx| {
            let picked = picker.await;
            let _ = this.update(cx, |this, cx| {
                if this.quitting {
                    this.database_export.choosing = false;
                    return;
                }
                match picked {
                    Ok(Ok(Some(path))) => {
                        let output = draft.output_path(path.clone());
                        // A replacement confirmation applies to the exact path shown by
                        // the native panel. Reconfirm if fixing the extension changes it.
                        if output != path {
                            this.prompt_export_path(draft, output, cx);
                            return;
                        }
                        this.database_export.choosing = false;
                        draft.options.overwrite = true;
                        this.start_database_export(draft, path, cx);
                    }
                    Ok(Ok(None)) => this.database_export.choosing = false,
                    _ => {
                        this.database_export.choosing = false;
                        this.database_export.error = Some("无法打开保存窗口，请重试".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dump_names_are_sql_files_without_path_components() {
        assert_eq!(filename("goh", Mode::Structure), "goh-仅结构.sql");
        assert_eq!(
            filename("goh", Mode::StructureAndData),
            "goh-数据和结构.sql"
        );
        let name = filename("../../db\\name\n", Mode::Structure);
        assert!(!name.contains(['/', '\\', '\n']));
        assert_eq!(std::path::Path::new(&name).components().count(), 1);
    }
    #[test]
    fn database_output_always_has_sql_extension() {
        assert_eq!(
            sql_path("/tmp/export.csv".into()),
            std::path::PathBuf::from("/tmp/export.sql")
        );
        assert_eq!(
            sql_path("/tmp/export".into()),
            std::path::PathBuf::from("/tmp/export.sql")
        );
        assert_eq!(
            sql_path("/tmp/export.SQL".into()),
            std::path::PathBuf::from("/tmp/export.SQL")
        );
    }
    #[test]
    fn recent_tasks_are_bounded_and_current_is_archived_once() {
        let mut ui = ExportUi::default();
        for _ in 0..15 {
            ui.last = Some(Record {
                format: Format::InsertSql,
                database: "db".into(),
                connection: "connection".into(),
                mode: Mode::Structure,
                path: "dump.sql".into(),
                started: chrono::Local::now(),
                elapsed: std::time::Duration::ZERO,
                outcome: Outcome::Success,
                progress: Progress::default(),
                error: None,
            });
            ui.archive();
        }
        ui.archive();
        assert_eq!(ui.history.len(), 12);
        assert!(ui.last.is_none());
    }
}
