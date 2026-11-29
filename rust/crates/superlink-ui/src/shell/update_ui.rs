use super::*;
use gpui::px;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// Where the update card is in its lifecycle. The card overlays the whole
/// window, so the shell only needs one flag besides the release itself.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Dialog {
    #[default]
    Idle,
    Confirm,
    Downloading,
    /// A plain information card: check result, failure, or post-update report.
    Message,
}

#[derive(Default)]
pub(super) struct UpdateUi {
    pub(super) cancel: Option<superlink_app::QueryCancel>,
    release: Option<superlink_app::updates::Release>,
    pub(super) prepared: Option<superlink_app::updates::Prepared>,
    pub(super) message: SharedString,
    pub(super) dialog: Dialog,
    /// Title and body of the information card, kept separate so the same
    /// overlay renders check results, errors and update reports.
    pub(super) card_title: SharedString,
    pub(super) card_body: SharedString,
    /// Bytes received and the artifact total, polled by a timer while
    /// downloading; both are plain atomics so the worker thread stays off the
    /// UI thread.
    pub(super) received: Arc<AtomicU64>,
    pub(super) total: u64,
}

impl Drop for UpdateUi {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            std::thread::spawn(move || cancel.cancel());
        }
    }
}

fn megabytes(bytes: u64) -> f32 {
    bytes as f32 / (1 << 20) as f32
}

impl SuperLinkApp {
    /// One quiet check after the window is shown, matching the Go build's
    /// startup behaviour: no card appears unless a newer release exists.
    pub(super) fn check_updates_on_startup(&mut self, cx: &mut Context<Self>) {
        let cancel = superlink_app::QueryCancel::new();
        let report_cancel = cancel.clone();
        let root = superlink_app::data_root();
        let task = cx.background_executor().spawn(async move {
            let report = superlink_app::update_report::failed_report(&root, &report_cancel);
            let release = superlink_app::updates::check(&cancel);
            (report, release)
        });
        cx.spawn(async move |this, cx| {
            let (report, release) = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(outcome) = report {
                    this.show_update_message("更新未成功", outcome.summary(), cx);
                } else if let Ok(Some(release)) = release
                    && superlink_app::updates::is_newer(&release)
                {
                    this.updates.message =
                        format!("发现新版本 {}", release.manifest.version).into();
                    this.updates.release = Some(release);
                    this.updates.dialog = Dialog::Confirm;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the information card that mirrors the Go build's message dialogs.
    pub(super) fn show_update_message(
        &mut self,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.updates.card_title = title.into();
        self.updates.card_body = body.into();
        self.updates.dialog = Dialog::Message;
        cx.notify();
    }

    pub(super) fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.updates.cancel.is_some() {
            return;
        }
        let cancel = superlink_app::QueryCancel::new();
        self.updates.cancel = Some(cancel.clone());
        self.updates.release = None;
        self.updates.message = "正在检测签名发布…".into();
        let task = cx
            .background_executor()
            .spawn(async move { superlink_app::updates::check(&cancel) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                this.updates.cancel = None;
                match outcome {
                    Ok(Some(release)) if superlink_app::updates::is_newer(&release) => {
                        this.updates.message =
                            format!("发现新版本 {}", release.manifest.version).into();
                        this.updates.release = Some(release);
                        this.updates.dialog = Dialog::Confirm;
                    }
                    Ok(Some(_)) => this.show_update_message(
                        "当前已是最新稳定版本",
                        "当前已是最新稳定版本。",
                        cx,
                    ),
                    Ok(None) => this.show_update_message(
                        "暂无可用的公开稳定版本",
                        "目标仓库尚未发布公开稳定版本；Release 草稿和预发布不会用于应用更新。",
                        cx,
                    ),
                    Err(error) => {
                        this.updates.message = "更新检查失败".into();
                        this.show_update_message("更新检查失败", error, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn dismiss_update(&mut self, cx: &mut Context<Self>) {
        self.updates.dialog = Dialog::Idle;
        self.updates.release = None;
        cx.notify();
    }

    pub(super) fn cancel_update_task(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.updates.cancel.clone() {
            cx.background_executor()
                .spawn(async move { cancel.cancel() })
                .detach();
        }
    }

    pub(super) fn download_update(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.updates.release.clone() else {
            return;
        };
        if self.updates.cancel.is_some() {
            return;
        }
        let size = match superlink_app::updates::artifact_size(&release) {
            Ok(size) => size,
            Err(error) => {
                self.updates.dialog = Dialog::Idle;
                self.show_update_message("无法获取更新包", error, cx);
                return;
            }
        };
        let cancel = superlink_app::QueryCancel::new();
        self.updates.cancel = Some(cancel.clone());
        self.updates.dialog = Dialog::Downloading;
        self.updates.total = size;
        self.updates.received.store(0, Ordering::Relaxed);
        self.updates.message = "正在下载并校验更新包…".into();
        let received = self.updates.received.clone();
        let task = cx.background_executor().spawn(async move {
            let directory = superlink_app::data_root().join("updates");
            let path = superlink_app::updates::download_reported(
                &release,
                &directory,
                &cancel,
                |now, _| {
                    received.store(now, Ordering::Relaxed);
                },
            )?;
            match superlink_app::updates::prepare(&path, &release, &directory) {
                Ok(request) => Ok((
                    Some(request),
                    "更新已准备，点击退出并安装后生效".to_string(),
                )),
                Err(error) => {
                    Ok::<_, String>((None, format!("{error}；已下载到 {}", path.display())))
                }
            }
        });
        // The download runs on a worker; this timer only repaints the bar so
        // chunk bookkeeping never touches the UI thread.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(120))
                    .await;
                let keep = this.update(cx, |this, cx| {
                    if this.updates.dialog != Dialog::Downloading {
                        return false;
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                this.updates.cancel = None;
                match outcome {
                    Ok((request, message)) => {
                        this.updates.prepared = request;
                        this.updates.message = message.into();
                        if this.updates.prepared.is_some() {
                            this.updates.dialog = Dialog::Confirm;
                        } else {
                            let text = this.updates.message.clone();
                            this.show_update_message("更新包已下载", text, cx);
                        }
                    }
                    Err(e) => {
                        this.updates.dialog = Dialog::Idle;
                        this.show_update_message("更新下载失败", e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn update_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        primary: bool,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .px_4()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .border_color(if primary { theme.accent } else { theme.border })
            .bg(if primary { theme.accent } else { theme.surface })
            .text_color(if primary { theme.surface } else { theme.text })
            .child(label.into())
            .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
            .into_any_element()
    }

    fn version_chip(&self, value: &str, fresh: bool) -> AnyElement {
        let theme = self.theme;
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(if fresh { theme.accent } else { theme.canvas })
            .border_1()
            .border_color(if fresh { theme.accent } else { theme.border })
            .text_color(if fresh { theme.surface } else { theme.muted })
            .font_weight(FontWeight::BOLD)
            .child(value.to_string())
            .into_any_element()
    }

    pub(super) fn update_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let release = self.updates.release.as_ref();
        let version = release
            .map(|release| release.manifest.version.clone())
            .unwrap_or_default();
        let current = superlink_app::updates::current_version().to_string();
        let mut card = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(460.))
            .max_w(gpui::relative(0.92))
            .p_5()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.canvas)
            .text_color(theme.text)
            .text_size(px(12.));
        match self.updates.dialog {
            Dialog::Message => {
                card = card
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.updates.card_title.clone()),
                    )
                    .child(self.updates.card_body.clone())
                    .child(div().flex().justify_end().child(self.update_button(
                        "dismiss-update-message",
                        "好",
                        true,
                        |this, cx| this.dismiss_update(cx),
                        cx,
                    )));
            }
            Dialog::Downloading => {
                let total = self.updates.total.max(1);
                let now = self.updates.received.load(Ordering::Relaxed).min(total);
                let ratio = now as f32 / total as f32;
                card = card
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child("正在下载更新包"),
                    )
                    .child(
                        div().h(px(6.)).rounded_md().bg(theme.border).child(
                            div()
                                .h(px(6.))
                                .rounded_md()
                                .bg(theme.accent)
                                .w(gpui::relative(ratio.max(0.01))),
                        ),
                    )
                    .child(format!(
                        "正在下载：{:.1} / {:.1} MiB（{:.0}%）",
                        megabytes(now),
                        megabytes(total),
                        ratio * 100.
                    ))
                    .child(div().flex().justify_end().gap_2().child(self.update_button(
                        "cancel-update-download",
                        "取消下载",
                        false,
                        |this, cx| this.cancel_update_task(cx),
                        cx,
                    )));
            }
            _ => {
                let size = release
                    .and_then(|release| superlink_app::updates::artifact_size(release).ok())
                    .map(|size| format!("安装包大小：{:.1} MiB", megabytes(size)))
                    .unwrap_or_else(|| "安装包大小未知".into());
                card = card
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child(if self.updates.prepared.is_some() {
                                "更新已准备"
                            } else {
                                "发现新版本"
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.version_chip(&current, false))
                            .child("→")
                            .child(self.version_chip(&version, true)),
                    )
                    .child(if self.updates.prepared.is_some() {
                        self.updates.message.clone()
                    } else {
                        SharedString::from(
                            "官方签名清单已验证，可安全下载；下载后再次校验大小与 SHA256。",
                        )
                    })
                    .child(size);
                let mut actions = div().flex().justify_end().gap_2();
                if self.updates.prepared.is_some() {
                    actions = actions
                        .child(self.update_button(
                            "dismiss-update",
                            "稍后",
                            false,
                            |this, cx| this.dismiss_update(cx),
                            cx,
                        ))
                        .child(self.update_button(
                            "install-update",
                            "退出并安装更新",
                            true,
                            |this, cx| this.request_quit(cx),
                            cx,
                        ));
                } else if release.is_some() {
                    actions = actions
                        .child(self.update_button(
                            "dismiss-update",
                            "暂不更新",
                            false,
                            |this, cx| this.dismiss_update(cx),
                            cx,
                        ))
                        .child(self.update_button(
                            "download-update",
                            "立即更新",
                            true,
                            |this, cx| this.download_update(cx),
                            cx,
                        ));
                } else {
                    actions = actions.child(self.update_button(
                        "dismiss-update",
                        "关闭",
                        false,
                        |this, cx| this.dismiss_update(cx),
                        cx,
                    ));
                }
                card = card.child(actions);
            }
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000044))
            .occlude()
            .child(card)
            .into_any_element()
    }

    /// Version and update controls for the settings page, mirroring the Go
    /// settings centre's "关于与更新" section.
    pub(super) fn update_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let busy = self.updates.cancel.is_some();
        let mut actions = div().flex().items_center().gap_3();
        actions = actions.child(
            div()
                .id("check-updates")
                .cursor_pointer()
                .text_color(if busy { theme.muted } else { theme.accent })
                .child("检测更新")
                .on_click(cx.listener(|this, _, _, cx| this.check_updates(cx))),
        );
        if busy {
            actions = actions.child(
                div()
                    .id("cancel-update")
                    .cursor_pointer()
                    .child("取消更新任务")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_update_task(cx))),
            );
        }
        if let Some(release) = self.updates.release.as_ref()
            && self.updates.prepared.is_none()
        {
            actions = actions.child(
                div()
                    .id("start-update")
                    .cursor_pointer()
                    .text_color(theme.accent)
                    .child(format!("下载 {}", release.manifest.version))
                    .on_click(cx.listener(|this, _, _, cx| this.download_update(cx))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(12.))
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.version_chip(superlink_app::updates::current_version(), false))
                    .child(
                        div()
                            .text_color(theme.muted)
                            .child("更新仓库 ealink1/super-link"),
                    ),
            )
            .child(self.updates.message.clone())
            .child(actions)
            .into_any_element()
    }
}
