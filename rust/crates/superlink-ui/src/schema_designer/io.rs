use super::*;
use superlink_app::table_design::design_object;

impl SchemaDesigner {
    fn start(&mut self, cx: &mut Context<Self>) -> (u64, QueryCancel) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(old) = self.operation.take() {
            cx.background_executor()
                .spawn(async move {
                    old.cancel();
                })
                .detach();
        }
        let cancel = QueryCancel::new();
        self.operation = Some(cancel.clone());
        self.busy = true;
        self.enable_inputs(cx);
        cx.emit(DesignEvent::Changed);
        cx.notify();
        (self.generation, cancel)
    }
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.reload_with_lengths(false, cx);
    }

    fn reload_with_lengths(&mut self, preserve_lengths: bool, cx: &mut Context<Self>) {
        if self.busy || self.stale {
            return;
        }
        if self.dirty && !self.discard_confirm {
            self.discard_confirm = true;
            self.note = Some("有未保存草稿；点击「放弃草稿并刷新」才会重新读取".into());
            cx.notify();
            return;
        }
        if self.is_creating() {
            self.reset_create(cx);
            cx.emit(DesignEvent::Changed);
            cx.notify();
            return;
        }
        let (generation, cancel) = self.start(cx);
        let profile = self.profile.clone();
        let profiles = self.profiles.clone();
        let queries = self.queries.clone();
        let db = self.database.clone();
        let table = self.table.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = credentials(&profiles, &profile)?;
            queries
                .design_snapshot(&profile, &credentials, &db, &table, &cancel)
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                this.operation = None;
                match result {
                    Ok(snapshot) => {
                        this.install(snapshot, preserve_lengths, cx);
                        this.note = Some("结构已读取".into());
                        this.load_related(cx);
                    }
                    Err(error) => this.note = Some(error.into()),
                }
                this.enable_inputs(cx);
                cx.emit(DesignEvent::Changed);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn reset_create(&mut self, cx: &mut Context<Self>) {
        self.install(DesignSnapshot::default(), false, cx);
        if let Some(name) = &self.create_name {
            name.update(cx, |editor, cx| editor.set_text("", cx));
        }
        self.foreign_keys.clear();
        self.selected_foreign_key = None;
        self.add_field(false, cx);
        self.dirty = false;
        self.note = None;
    }

    fn create_plan(&self, cx: &Context<Self>) -> Result<Plan, String> {
        let target = self
            .create_name
            .as_ref()
            .unwrap()
            .read(cx)
            .text()
            .trim()
            .to_string();
        let draft = self.draft(cx);
        let foreign_keys = self
            .foreign_keys
            .iter()
            .map(|key| key.definition(cx))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?;
        let kind = self.profile.sql_dialect();
        let sql = superlink_sql::create_table::build_create_design(
            kind,
            &design_object(kind, &self.database, &target),
            &draft,
            &foreign_keys,
        )
        .map_err(|error| error.to_string())?;
        Ok(Plan {
            target,
            before: None,
            draft,
            statements: vec![sql.trim_end_matches(';').to_string()],
            copy: false,
        })
    }

    fn install(
        &mut self,
        snapshot: DesignSnapshot,
        preserve_lengths: bool,
        cx: &mut Context<Self>,
    ) {
        let manual_lengths: std::collections::HashMap<_, _> = if preserve_lengths {
            self.rows
                .iter()
                .filter_map(|row| {
                    row.field_length
                        .manual
                        .clone()
                        .map(|length| (row.name.read(cx).text().trim().to_string(), length))
                })
                .collect()
        } else {
            Default::default()
        };
        let draft = DesignDraft::from(&snapshot);
        let dialect = self.profile.sql_dialect();
        self.rows = draft
            .fields
            .into_iter()
            .map(|field| {
                let manual = manual_lengths.get(&field.column.name);
                let mut row = Self::row(field, dialect, cx);
                if let Some(length) = manual {
                    row.field_length.manual = Some(length.clone());
                    let base = row.data_type.read(cx).text().to_string();
                    row.sync_length(dialect, &base, cx);
                }
                row
            })
            .collect();
        self.indexes = draft
            .indexes
            .into_iter()
            .map(|index| Self::index_row(index, cx))
            .collect();
        self.checks = draft
            .checks
            .into_iter()
            .map(|check| Self::check_row(check, cx))
            .collect();
        self.options = snapshot.options.clone();
        for (editor, value) in [
            (&self.engine, &self.options.engine),
            (&self.charset, &self.options.charset),
            (&self.collation, &self.options.collation),
        ] {
            editor.update(cx, |e, cx| e.set_text(value.clone(), cx));
        }
        self.table_comment
            .update(cx, |e, cx| e.set_text(snapshot.comment.clone(), cx));
        self.baseline = Some(snapshot);
        self.selected.clear();
        self.field_page = 0;
        self.index_picker = None;
        self.plan = None;
        self.dirty = false;
        self.discard_confirm = false;
        self.type_picker = None;
        self.related = None;
        self.triggers = None;
    }
    /// 当前草稿生成的 DDL；只读预览，不进入保存流程。
    pub(super) fn preview_statements(&self, cx: &Context<Self>) -> Result<Vec<String>, String> {
        if self.is_creating() {
            return self.create_plan(cx).map(|plan| plan.statements);
        }
        let Some(before) = self.baseline.clone() else {
            return Err("结构尚未读取完成".into());
        };
        superlink_sql::design::design_sql(
            self.profile.sql_dialect(),
            &design_object(self.profile.sql_dialect(), &self.database, &self.table),
            &before,
            &self.draft(cx),
        )
        .map_err(|e| e.to_string())
    }
    pub(super) fn prepare(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        if self.is_creating() {
            match self.create_plan(cx) {
                Ok(plan) => {
                    self.plan = Some(plan);
                    self.note = Some("核对 SQL 后点击「确认执行」创建表".into());
                }
                Err(error) => {
                    self.plan = None;
                    self.note = Some(error.into());
                }
            }
            cx.notify();
            return;
        }
        let draft = self.draft(cx);
        let before = self.baseline.clone().unwrap();
        match superlink_sql::design::design_sql(
            self.profile.sql_dialect(),
            &design_object(self.profile.sql_dialect(), &self.database, &self.table),
            &before,
            &draft,
        ) {
            Ok(statements) if statements.is_empty() => {
                self.dirty = false;
                self.note = Some("没有结构变更".into());
                cx.emit(DesignEvent::Changed);
            }
            Ok(statements) => {
                self.plan = Some(Plan {
                    target: self.table.clone(),
                    before: Some(before),
                    draft,
                    statements,
                    copy: false,
                });
                self.note = Some("请核对下面的 SQL；确认执行后才会保存到数据库".into());
            }
            Err(error) => self.note = Some(error.to_string().into()),
        }
        cx.notify();
    }
    pub(super) fn prepare_copy(&mut self, cx: &mut Context<Self>) {
        let fields = self.selected_fields(cx);
        let target = self.target.read(cx).text().trim().to_string();
        if target.is_empty() || fields.is_empty() {
            self.note = Some("请选择字段并填写目标表名".into());
            cx.notify();
            return;
        }
        if target == self.table {
            self.note = Some("目标表必须与来源表不同".into());
            cx.notify();
            return;
        }
        if self.copy_new {
            let object = design_object(self.profile.sql_dialect(), &self.database, &target);
            match superlink_sql::build_create_table(self.profile.sql_dialect(), &object, &fields) {
                Ok(sql) => {
                    self.plan = Some(Plan {
                        target,
                        before: None,
                        draft: DesignDraft::default(),
                        statements: vec![sql],
                        copy: true,
                    });
                    self.note = Some("请核对新表字段 SQL，再确认执行".into());
                }
                Err(error) => self.note = Some(error.to_string().into()),
            }
            cx.notify();
            return;
        }
        let (generation, cancel) = self.start(cx);
        let profile = self.profile.clone();
        let profiles = self.profiles.clone();
        let queries = self.queries.clone();
        let db = self.database.clone();
        let destination = target.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = credentials(&profiles, &profile)?;
            let before = queries
                .design_snapshot(&profile, &credentials, &db, &destination, &cancel)
                .map_err(|e| e.to_string())?;
            let mut draft = DesignDraft::from(&before);
            for mut column in fields {
                column.key.clear();
                column.extra = column
                    .extra
                    .split_whitespace()
                    .filter(|s| !s.eq_ignore_ascii_case("auto_increment"))
                    .collect::<Vec<_>>()
                    .join(" ");
                draft.fields.push(DesignField {
                    original: None,
                    column,
                });
            }
            let statements = superlink_sql::design::design_sql(
                profile.sql_dialect(),
                &design_object(profile.sql_dialect(), &db, &destination),
                &before,
                &draft,
            )
            .map_err(|e| e.to_string())?;
            Ok::<_, String>(Plan {
                target: destination,
                before: Some(before),
                draft,
                statements,
                copy: true,
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                this.operation = None;
                match result {
                    Ok(plan) => {
                        this.plan = Some(plan);
                        this.note = Some("请核对目标表追加字段的 SQL，再确认执行".into());
                    }
                    Err(error) => this.note = Some(error.into()),
                }
                this.enable_inputs(cx);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn apply(&mut self, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let Some(plan) = self.plan.take() else {
            return;
        };
        let (generation, cancel) = self.start(cx);
        let profile = self.profile.clone();
        let profiles = self.profiles.clone();
        let queries = self.queries.clone();
        let db = self.database.clone();
        let target = plan.target.clone();
        let copied = plan.copy;
        let creating = self.is_creating() && !copied;
        let task = cx.background_executor().spawn(async move {
            let credentials = credentials(&profiles, &profile)?;
            if let Some(before) = plan.before {
                queries
                    .save_design(
                        &profile,
                        &credentials,
                        &db,
                        superlink_app::table_design::DesignEdit {
                            table: &plan.target,
                            before: &before,
                            draft: &plan.draft,
                        },
                        &cancel,
                    )
                    .map(Some)
                    .map_err(|e| e.to_string())
            } else {
                queries
                    .execute_design_sql(&profile, &credentials, &db, &plan.statements, &cancel)
                    .map(|_| None)
                    .map_err(|e| e.to_string())
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.busy = false;
                this.operation = None;
                match result {
                    Ok(snapshot) => {
                        if creating {
                            this.table = target.clone();
                            this.create_name = None;
                            this.foreign_keys.clear();
                            this.selected_foreign_key = None;
                            this.baseline = None;
                            this.dirty = false;
                            this.note = Some(format!("已创建 {target}；正在读取表结构").into());
                            cx.emit(DesignEvent::Saved(target));
                            this.reload_with_lengths(true, cx);
                            return;
                        }
                        if !copied {
                            if let Some(snapshot) = snapshot {
                                this.install(snapshot, true, cx);
                            }
                        } else {
                            this.copy_open = false;
                        }
                        this.note = Some(format!("已保存 {target}；结构已刷新").into());
                        cx.emit(DesignEvent::Saved(target));
                    }
                    Err(error) => {
                        this.note = Some(
                            format!("保存失败：{error}；草稿已保留，请刷新确认数据库状态").into(),
                        )
                    }
                }
                this.enable_inputs(cx);
                cx.emit(DesignEvent::Changed);
                cx.notify();
            });
        })
        .detach();
    }
}
pub(super) fn credentials(
    profiles: &ProfileService,
    profile: &Profile,
) -> Result<superlink_app::Credentials, String> {
    let current = profiles.get(&profile.id).map_err(|e| e.to_string())?;
    if current.revision != profile.revision {
        return Err("连接配置已变化，请重新打开设计器".into());
    }
    profiles
        .credentials(&current)
        .map(|v| v.unwrap_or_default())
        .map_err(|e| e.to_string())
}
