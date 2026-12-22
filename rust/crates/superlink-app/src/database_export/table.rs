use super::*;
pub use superlink_files::export::Format;

pub struct TableRequest<'a> {
    pub profile: &'a Profile,
    pub scope: &'a str,
    pub table: &'a str,
    pub path: &'a Path,
    pub mode: Mode,
    pub format: Format,
    pub options: Options,
}
impl QueryService {
    pub fn export_table_configured(
        &self,
        credentials: &Credentials,
        request: TableRequest<'_>,
        cancel: &QueryCancel,
        notify: Option<&mut dyn FnMut(&Progress)>,
    ) -> Result<ExportSummary, String> {
        self.export_table_selected(credentials, request, &Selection::default(), cancel, notify)
    }
    pub fn export_table_selected(
        &self,
        credentials: &Credentials,
        request: TableRequest<'_>,
        selection: &Selection,
        cancel: &QueryCancel,
        notify: Option<&mut dyn FnMut(&Progress)>,
    ) -> Result<ExportSummary, String> {
        if !supported(request.profile)
            || request.scope.trim().is_empty()
            || request.table.trim().is_empty()
        {
            return Err("请选择 SQL 数据库中的数据表".into());
        }
        if request.mode == Mode::Structure && request.format != Format::InsertSql {
            return Err("表结构导出固定使用 SQL 文件".into());
        }
        if request
            .path
            .extension()
            .and_then(|s| s.to_str())
            .is_none_or(|s| {
                !s.eq_ignore_ascii_case(request.format.extension().trim_start_matches('.'))
            })
        {
            return Err("输出文件扩展名与导出格式不一致".into());
        }
        if request.format == Format::InsertSql {
            request
                .options
                .validate(request.profile.sql_dialect())
                .map_err(|e| e.to_string())?;
        } else if request.options.include_database_context || request.options.drop_existing {
            return Err("SQL 上下文与 DROP 选项仅适用于 SQL 文件".into());
        }
        let result = (|| {
            superlink_files::cancel::check(&Cancel(cancel))?;
            let _operation = crate::execution::Operation::new(cancel, 0);
            let session = connection::Connection::open(
                self,
                request.profile,
                credentials,
                request.scope,
                cancel,
            )?;
            let source = Source {
                session: RefCell::new(session),
                profile: request.profile,
                scope: request.scope,
                binary: RefCell::new(HashSet::new()),
                temporal: Default::default(),
                only_table: Some(request.table),
                selection,
                mode: request.mode,
            };
            if request.format == Format::InsertSql {
                let options = Options {
                    include_data: request.mode != Mode::Structure,
                    ..request.options
                };
                database_export::save_configured(
                    &Cancel(cancel),
                    &source,
                    request.profile,
                    request.scope,
                    request.path,
                    options,
                    notify,
                )
            } else {
                if request.options.include_database_context || request.options.drop_existing {
                    return Err(FileError::invalid(
                        "SQL 上下文与 DROP 选项仅适用于 SQL 文件",
                    ));
                }
                let object = source
                    .objects(&Cancel(cancel), &request.profile.id, request.scope)?
                    .into_iter()
                    .next()
                    .ok_or_else(|| FileError::invalid("数据表不存在"))?;
                database_export::save_table(
                    &Cancel(cancel),
                    &source,
                    request.profile,
                    &object,
                    request.path,
                    database_export::TableOutput {
                        format: request.format,
                        overwrite: request.options.overwrite,
                    },
                    notify,
                )
            }
        })();
        result.map_err(|error| {
            if cancel.is_cancelled() {
                "表导出已取消".into()
            } else if matches!(error, FileError::AlreadyExists) {
                "目标文件已存在，请使用新的文件名".into()
            } else {
                error.to_string()
            }
        })
    }
}
