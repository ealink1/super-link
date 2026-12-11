use super::*;
mod picker;
mod status;
mod view;
pub(super) struct DriverUi {
    kind: String,
    checksum: Entity<SqlEditor>,
    search: Entity<SqlEditor>,
    filter: String,
    expanded: bool,
    local_open: bool,
    release: Option<superlink_app::updates::Release>,
    pub(super) cancel: Option<superlink_app::QueryCancel>,
    message: SharedString,
}
impl DriverUi {
    pub fn new(cx: &mut Context<SuperLinkApp>) -> Self {
        let checksum = cx.new(SqlEditor::new);
        checksum.update(cx, |editor, cx| {
            editor.set_placeholder("官方发布文件的 SHA256 校验和", cx)
        });
        let shell = cx.entity().downgrade();
        let search = cx.new(|cx| {
            let mut editor = SqlEditor::new(cx);
            editor.set_placeholder("搜索数据源名称…", cx);
            editor.set_on_change(
                move |text, app| {
                    let text = text.to_string();
                    let shell = shell.clone();
                    app.defer(move |app| {
                        let _ = shell.update(app, |this, cx| {
                            this.drivers.filter = text;
                            cx.notify();
                        });
                    });
                },
                cx,
            );
            editor
        });
        Self {
            kind: "postgres".into(),
            checksum,
            search,
            filter: String::new(),
            expanded: false,
            local_open: false,
            release: None,
            cancel: None,
            message: "选择数据源后，从签名发布下载或从本地文件安装驱动。".into(),
        }
    }
}
impl SuperLinkApp {
    fn check_driver_release(&mut self, cx: &mut Context<Self>) {
        if self.drivers.cancel.is_some() {
            return;
        }
        let cancel = superlink_app::QueryCancel::new();
        self.drivers.cancel = Some(cancel.clone());
        self.drivers.message = "正在检查签名驱动发布…".into();
        self.drivers.release = None;
        let task = cx
            .background_executor()
            .spawn(async move { superlink_app::updates::check_drivers(&cancel) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.drivers.cancel = None;
                match result {
                    Ok(Some(release)) => {
                        this.drivers.message =
                            format!("可用驱动发布 {}", release.manifest.version).into();
                        this.drivers.release = Some(release);
                    }
                    Ok(None) => this.drivers.message = "尚无可用的驱动发布".into(),
                    Err(error) => this.drivers.message = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn install_selected_driver(
        &mut self,
        path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.drivers.cancel.is_some() {
            return;
        }
        let kind = self.drivers.kind.clone();
        let checksum = self.drivers.checksum.read(cx).text().trim().to_string();
        let release = self.drivers.release.clone();
        let queries = self.queries.clone();
        let cancel = superlink_app::QueryCancel::new();
        self.drivers.cancel = Some(cancel.clone());
        self.drivers.message = "正在校验并安装驱动…".into();
        let task = cx.background_executor().spawn(async move {
            match path {
                Some(path) => queries.install_local_driver(&path, &kind, &checksum, None, &cancel),
                None => queries.install_release_driver(
                    &release.ok_or("请先检查签名驱动发布")?,
                    &kind,
                    &cancel,
                ),
            }
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                this.drivers.cancel = None;
                this.drivers.message = match outcome {
                    Ok(()) => "驱动安装完成".into(),
                    Err(error) => format!("驱动安装未完成：{error}").into(),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
