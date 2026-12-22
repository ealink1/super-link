//! A desktop batch produces one non-overwriting, atomic backup per database.
use super::*;
use std::{collections::HashSet, path::Path};
use superlink_app::{Credentials, QueryCancel, QueryService, database_export::ExportSummary};

impl SuperLinkApp {
    pub(super) fn toggle_database_batch(&mut self, cx: &mut Context<Self>) {
        let ui = &mut self.database_export;
        if ui.busy() {
            return;
        }
        let draft = ui.draft.as_mut().unwrap();
        if draft.databases.take().is_some() {
            ui.picker = Default::default();
            ui.error = None;
            cx.notify();
            return;
        }
        ui.picker.loading = true;
        let profile = draft.profile.clone();
        let service = self.service.clone();
        let queries = self.queries.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = read_credentials(&service, &profile).map_err(|e| e.to_string())?;
            queries
                .databases(&profile, &credentials)
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let ui = &mut this.database_export;
                ui.picker.loading = false;
                match result {
                    Ok(names) if !names.is_empty() => {
                        let draft = ui.draft.as_mut().unwrap();
                        draft.selection = Default::default();
                        draft.databases = Some(
                            names
                                .iter()
                                .filter(|n| **n == draft.database)
                                .cloned()
                                .collect(),
                        );
                        ui.picker = Default::default();
                        ui.picker.objects = names.into_iter().map(|n| (n, false)).collect();
                        ui.error = None;
                    }
                    Ok(_) => ui.error = Some("未找到可导出的数据库".into()),
                    Err(e) => ui.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn pick_export_directory(&mut self, draft: Draft, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择批量导出目录".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |this, cx| {
                this.database_export.choosing = false;
                if let Ok(Ok(Some(paths))) = result
                    && let Some(path) = paths.into_iter().next()
                {
                    this.start_database_export(draft, path, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

pub(super) fn export_databases(
    queries: &QueryService,
    credentials: &Credentials,
    draft: &Draft,
    dir: &Path,
    cancel: &QueryCancel,
    report: &mut dyn FnMut(&Progress),
) -> Result<ExportSummary, String> {
    let names = draft.databases.as_ref().unwrap();
    let mut filenames = HashSet::new();
    for name in names {
        let file = filename(name, draft.mode);
        if !filenames.insert(file.to_lowercase())
            || dir.join(&file).try_exists().map_err(|e| e.to_string())?
        {
            return Err(format!("文件名冲突或已存在，请更换目录或调整选择：{file}"));
        }
    }
    let mut total = ExportSummary::default();
    let mut bytes = 0;
    for (i, name) in names.iter().enumerate() {
        let path = dir.join(filename(name, draft.mode));
        let mut written = 0;
        let mut progress = |p: &Progress| {
            written = p.bytes;
            let mut state = p.clone();
            state.phase = format!("{name} · {} / {} · {}", i + 1, names.len(), p.phase);
            state.rows += total.rows;
            state.bytes += bytes;
            state.total_steps = names.len() * 1000;
            state.completed_steps = i * 1000 + (p.fraction() * 1000.) as usize;
            state.done = p.done && i + 1 == names.len();
            state.completed_tables += total.tables;
            state.total += total.tables;
            report(&state);
        };
        let summary = queries
            .export_database_configured(
                credentials,
                Request {
                    profile: &draft.profile,
                    scope: name,
                    path: &path,
                    mode: draft.mode,
                },
                Options {
                    overwrite: false,
                    ..draft.options
                },
                cancel,
                Some(&mut progress),
            )
            .map_err(|e| format!("{name} 导出失败，已完成 {i} 个文件。{e}"))?;
        total.tables += summary.tables;
        total.rows += summary.rows;
        bytes += written;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_checks_all_output_names_before_connecting() {
        let dir = tempfile::tempdir().unwrap();
        let mut draft = Draft {
            profile: Profile::default(),
            database: "a".into(),
            table: None,
            mode: Mode::StructureAndData,
            format: Format::InsertSql,
            selection: Default::default(),
            options: Default::default(),
            databases: Some(["a".into(), "b".into()].into()),
        };
        let queries = QueryService::new(dir.path());
        let existing = dir.path().join("b_backup.sql");
        std::fs::write(&existing, "original").unwrap();
        let check = |d: &Draft| {
            export_databases(
                &queries,
                &Credentials::default(),
                d,
                dir.path(),
                &QueryCancel::new(),
                &mut |_| panic!("must not begin exporting"),
            )
            .unwrap_err()
        };
        assert!(check(&draft).contains("已存在"));
        assert!(!dir.path().join("a_backup.sql").exists());
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "original");
        draft.databases = Some(["a/b".into(), "a:b".into()].into());
        assert!(check(&draft).contains("冲突"));
        draft.databases = None;
        draft.selection.objects = Some(["users".into()].into());
        assert_eq!(draft.filename(), "users_backup.sql");
        draft.mode = Mode::Data;
        draft.selection.objects = Some(["users".into(), "items".into()].into());
        assert_eq!(draft.filename(), "a_data_2tables.sql");
    }
}
