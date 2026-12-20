use super::*;
impl TerminalPage {
    pub(crate) fn open_hosts(&mut self, cx: &mut Context<Self>) {
        self.close_host_form(cx);
        self.auxiliary.mode = auxiliary::Mode::Terminal;
        self.refresh_hosts(cx);
    }
    pub(crate) fn request_focus(&mut self, cx: &mut Context<Self>) {
        self.needs_focus = true;
        cx.notify();
    }
    pub(crate) fn set_open_handler(
        &mut self,
        handler: impl Fn(Option<ShellHost>, &mut App) + 'static,
    ) {
        self.open_handler = Some(Box::new(handler));
    }
    pub(crate) fn set_back_handler(&mut self, handler: impl Fn(&mut App) + 'static) {
        self.back_handler = Some(Box::new(handler));
    }
    pub(crate) fn refresh_hosts(&mut self, cx: &mut Context<Self>) {
        let hosts = self.hosts.clone();
        let task = cx.background_executor().spawn(async move { hosts.list() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(hosts) => {
                        for old in &this.host_list {
                            if !hosts.iter().any(|new| {
                                new.id == old.id && new.host == old.host && new.port == old.port
                            }) {
                                this.host_latency.remove(&old.id);
                                if let Some(cancel) = this.latency_inflight.get(&old.id) {
                                    cancel.cancel();
                                }
                            }
                        }
                        this.host_list = hosts;
                        this.host_menu = None;
                        this.selected = this.selected.min(this.host_list.len().saturating_sub(1));
                        // 列表刷新后重新测量延迟；旧主机的结果保留，避免闪烁。
                        this.host_latency
                            .retain(|id, _| this.host_list.iter().any(|host| &host.id == id));
                    }
                    Err(e) => this.error = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn start_session(&mut self, host: Option<ShellHost>, cx: &mut Context<Self>) {
        self.auto_reconnect = true;
        let target = match host {
            None => Target::Local(None),
            Some(host) => {
                let policy = if host.fingerprint.is_empty() {
                    HostKeyPolicy::Ask
                } else {
                    HostKeyPolicy::Pinned(host.fingerprint.clone())
                };
                Target::Remote {
                    host: Box::new(host),
                    policy,
                }
            }
        };
        self.begin(target, true, cx);
    }
    pub(crate) fn start_local_program(&mut self, program: String, cx: &mut Context<Self>) {
        self.begin(Target::Local(Some(program)), true, cx);
    }
    pub(crate) fn close_session(&mut self, cx: &mut Context<Self>) {
        self.disconnect(cx);
    }
    pub(super) fn edit_host(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(host) = self.host_list.get(index).cloned() else {
            return;
        };
        self.open_host_form(cx);
        self.editing_host = Some(host.clone());
        self.form_remember = host.remember;
        self.form_key_mode = !host.key_path.is_empty();
        self.form_system = if host.operating_system.is_empty() {
            "Linux".into()
        } else {
            host.operating_system.clone()
        };
        self.load_host_secrets(host.clone(), cx);
        for (editor, value) in [
            (&self.form_name, host.name),
            (&self.form_host, host.host),
            (&self.form_port, host.port.to_string()),
            (&self.form_user, host.user),
            (&self.form_notes, host.notes),
            (&self.form_group, host.group),
            (&self.form_tags, host.tags),
            (&self.form_key_path, host.key_path),
        ] {
            editor.update(cx, |e, cx| e.set_text(value, cx));
        }
        cx.notify();
    }
}

impl TerminalPage {
    pub(super) fn delete_edited_host(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.editing_host.clone() else {
            return;
        };
        if !self.confirm_host_delete {
            self.confirm_host_delete = true;
            cx.notify();
            return;
        }
        let hosts = self.hosts.clone();
        let id = host.id.clone();
        let task = cx
            .background_executor()
            .spawn(async move { hosts.delete(&host.id, host.revision) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.editing_host.as_ref().map(|h| &h.id) != Some(&id) {
                    return;
                }
                match outcome {
                    Ok(()) => {
                        this.close_host_form(cx);
                        this.editing_host = None;
                        this.confirm_host_delete = false;
                        this.refresh_hosts(cx);
                    }
                    Err(error) => this.form_error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl TerminalPage {
    pub(crate) fn take_session_for_quit(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<SessionHandle> {
        let handle = self.session.take();
        self.disconnect(cx);
        handle
    }
}
impl Drop for TerminalPage {
    fn drop(&mut self) {
        for cancel in self.latency_inflight.values() {
            cancel.cancel();
        }
        self.connect_cancel.cancel();
        self.form_cancel.cancel();
        self.auxiliary.cancel.cancel();
        self.auxiliary.monitor.reset();
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.session.take() {
            std::thread::spawn(move || {
                let _ = handle.close();
            });
        }
    }
}

impl TerminalPage {
    // Schedule only from the visible picker. Completion requests a redraw,
    // so hidden workspaces never chain another batch of network operations.
    pub(super) fn measure_latencies(&mut self, cx: &mut Context<Self>) {
        let free = 6usize.saturating_sub(self.latency_inflight.len());
        if free == 0 || self.host_list.is_empty() {
            return;
        }
        let batch = self
            .host_list
            .iter()
            .filter(|host| {
                self.host_matches(host)
                    && !self.host_latency.contains_key(&host.id)
                    && !self.latency_inflight.contains_key(&host.id)
            })
            .take(free)
            .cloned()
            .collect::<Vec<_>>();
        if batch.is_empty() && self.latency_inflight.is_empty() && !self.latency_sweeper_running {
            self.latency_sweeper_running = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                let _ = this.update(cx, |page, cx| {
                    page.latency_sweeper_running = false;
                    page.host_latency
                        .retain(|_, state| matches!(state, LatencyState::Measuring));
                    cx.notify();
                });
            })
            .detach();
        }
        for host in batch {
            let id = host.id.clone();
            let cancel = CancelToken::new();
            self.latency_inflight.insert(id.clone(), cancel.clone());
            self.host_latency
                .insert(id.clone(), LatencyState::Measuring);
            cx.spawn(async move |this, cx| {
                let result = SshClient::latency_async(host, cancel).await;
                let _ = this.update(cx, |page, cx| {
                    page.latency_inflight.remove(&id);
                    if page.host_latency.get(&id) == Some(&LatencyState::Measuring) {
                        let state =
                            result.map_or(LatencyState::Unreachable, LatencyState::Measured);
                        page.host_latency.insert(id, state);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
