mod file_actions;
pub(super) mod file_controls;
mod file_menu;
mod file_rows;
mod file_transfers;
mod file_upload_feedback;
mod file_view;
mod monitor;
mod monitor_polling;
mod part_aux_button;
mod part_files_panel;
use super::*;
use gpui::AnyElement;
use superlink_terminal::{LocalMonitor, Metrics, RemoteFile, SftpClient, TransferOptions};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Terminal,
    Files,
    Monitor,
    Settings,
}
// Only the owning tab can lend this channel to one job at a time. Dropping
// a stale completion also releases the channel without I/O on the GPUI thread.
struct Channel(Option<SftpClient>);
impl Drop for Channel {
    fn drop(&mut self) {
        if let Some(client) = self.0.take() {
            client.close_background();
        }
    }
}

pub(super) struct Auxiliary {
    pub(in crate::terminal_page) monitor: monitor::State,
    pub mode: Mode,
    pub(in crate::terminal_page) collapsed: Option<Mode>,
    pub cancel: CancelToken,
    path: Entity<SqlEditor>,
    name: Entity<SqlEditor>,
    pub(in crate::terminal_page) files: Vec<RemoteFile>,
    pub(in crate::terminal_page) selected: Option<String>,
    pub(in crate::terminal_page) busy: bool,
    message: String,
    pub(in crate::terminal_page) metrics: Option<Metrics>,
    local: Option<Arc<std::sync::Mutex<LocalMonitor>>>,
    progress: Arc<std::sync::atomic::AtomicU64>,
    remove_confirm: bool,
    file_menu: Option<gpui::Point<Pixels>>,
    file_error: Option<String>,
    file_notice: Option<String>,
    file_warning: Option<String>,
    edit: Option<file_actions::Edit>,
    page: usize,
    filter: Entity<SqlEditor>,
    visible: Vec<usize>,
    filter_text: String,
    show_hidden: bool,
    loaded_path: String,
    file_job: u64,
    channel: Option<Channel>,
    channel_expiry: Option<gpui::Task<()>>,
    pub(in crate::terminal_page) monitor_sampling: bool,
    pub(in crate::terminal_page) monitor_job: u64,
}
impl Auxiliary {
    pub(in crate::terminal_page) fn reset_files(&mut self, cx: &mut Context<TerminalPage>) {
        self.channel_expiry = None;
        self.channel = None;
        self.file_job += 1;
        self.busy = false;
        self.files.clear();
        self.visible.clear();
        self.selected = None;
        self.file_menu = None;
        self.loaded_path.clear();
        self.filter_text.clear();
        self.filter.update(cx, |e, cx| e.set_text("", cx));
        self.file_error = None;
        self.file_notice = None;
        self.file_warning = None;
        self.edit = None;
        self.remove_confirm = false;
        self.page = 0;
        self.path.update(cx, |e, cx| e.set_text(".", cx));
        self.progress.store(0, Ordering::Relaxed);
    }
    pub fn new(cx: &mut Context<TerminalPage>) -> Self {
        let path = cx.new(SqlEditor::new);
        path.update(cx, |e, cx| e.set_text(".", cx));
        let name = cx.new(SqlEditor::new);
        name.update(cx, |e, cx| e.set_placeholder("新名称 / 八进制权限", cx));
        let filter = cx.new(SqlEditor::new);
        let weak = cx.entity().downgrade();
        filter.update(cx, |e, cx| {
            e.set_placeholder("搜索当前目录…", cx);
            e.set_on_change(
                move |text, app| {
                    let _ = weak.update(app, |page, cx| {
                        page.auxiliary.filter_text = text.to_string();
                        page.auxiliary.refilter();
                        page.auxiliary.page = 0;
                        page.auxiliary.selected = None;
                        page.auxiliary.file_menu = None;
                        cx.notify();
                    });
                },
                cx,
            );
        });
        Self {
            filter,
            filter_text: String::new(),
            visible: Vec::new(),
            show_hidden: true,
            loaded_path: String::new(),
            file_job: 0,
            channel: None,
            channel_expiry: None,
            monitor_sampling: false,
            monitor_job: 0,
            monitor: monitor::State::new(cx),
            mode: Mode::Terminal,
            collapsed: None,
            cancel: CancelToken::new(),
            path,
            name,
            files: Vec::new(),
            selected: None,
            busy: false,
            message: String::new(),
            metrics: None,
            local: None,
            progress: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            remove_confirm: false,
            file_menu: None,
            file_error: None,
            file_notice: None,
            file_warning: None,
            edit: None,
            page: 0,
        }
    }
}
enum FileResult {
    List(String, Vec<RemoteFile>),
    Done(String),
    Uploaded(superlink_terminal::UploadReport),
}
