use super::*;
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(super) struct Draft {
    pub profile: Profile,
    pub database: String,
    pub table: Option<String>,
    pub format: Format,
    pub mode: Mode,
    pub options: Options,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Success,
    Failed,
    Cancelled,
}
impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Success => "已完成",
            Self::Failed => "失败",
            Self::Cancelled => "已取消",
        }
    }
}

pub(super) struct Record {
    pub format: Format,
    pub database: String,
    pub connection: String,
    pub mode: Mode,
    pub path: PathBuf,
    pub started: chrono::DateTime<chrono::Local>,
    pub elapsed: Duration,
    pub outcome: Outcome,
    pub progress: Progress,
    pub error: Option<String>,
}

pub(in crate::shell) struct Task {
    pub(super) id: uuid::Uuid,
    pub(in crate::shell) cancel: superlink_app::QueryCancel,
    pub(super) progress: Arc<Mutex<Progress>>,
    pub(super) draft: Draft,
    pub(super) path: PathBuf,
    pub(super) started: chrono::DateTime<chrono::Local>,
    pub(super) clock: Instant,
    pub(super) cancelling: bool,
}

#[derive(Default)]
pub(in crate::shell) struct ExportUi {
    pub(super) open: bool,
    pub(super) focus: Option<gpui::FocusHandle>,
    pub(super) return_focus: Option<gpui::FocusHandle>,
    pub(super) choosing: bool,
    pub(super) draft: Option<Draft>,
    pub(in crate::shell) active: Option<Task>,
    pub(super) last: Option<Record>,
    pub(super) history: VecDeque<Record>,
    pub(super) error: Option<String>,
}
impl ExportUi {
    pub(in crate::shell) fn is_open(&self) -> bool {
        self.open
    }
    pub(in crate::shell) fn busy(&self) -> bool {
        self.choosing || self.active.is_some()
    }
    pub(super) fn archive(&mut self) {
        if let Some(record) = self.last.take() {
            self.history.push_front(record);
        }
        self.history.truncate(12);
    }
}
impl Drop for ExportUi {
    fn drop(&mut self) {
        if let Some(task) = self.active.take() {
            std::thread::spawn(move || task.cancel.cancel());
        }
    }
}

impl Draft {
    pub fn filename(&self) -> String {
        let mut path = std::path::PathBuf::from(filename(
            self.table.as_deref().unwrap_or(&self.database),
            self.mode,
        ));
        path.set_extension(self.format.extension().trim_start_matches('.'));
        path.to_string_lossy().into_owned()
    }
    pub fn output_path(&self, mut path: PathBuf) -> PathBuf {
        if self.format == Format::InsertSql {
            return sql_path(path);
        }
        let extension = self.format.extension().trim_start_matches('.');
        if !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(extension))
        {
            path.set_extension(extension);
        }
        path
    }
    pub fn target(&self) -> String {
        self.table
            .as_ref()
            .map(|t| format!("{}.{}", self.database, t))
            .unwrap_or_else(|| self.database.clone())
    }
}

pub(super) fn default_sql_options(profile: &Profile) -> Options {
    Options {
        include_database_context: superlink_app::database_export::supports_database_context(
            profile.sql_dialect(),
        ),
        ..Default::default()
    }
}
