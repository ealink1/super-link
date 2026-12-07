use super::*;
impl TerminalPage {
    pub(crate) fn open_hosts(&mut self, cx: &mut Context<Self>) {
        self.close_host_form(cx);
        self.auxiliary.mode = auxiliary::Mode::Terminal;
        self.refresh_hosts(cx);
        self.start_latency_sweeper(cx);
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
                        this.host_list = hosts;
                        this.host_menu = None;
                        this.selected = this.selected.min(this.host_list.len().saturating_sub(1));
                        // 列表刷新后重新测量延迟；旧主机的结果保留，避免闪烁。
                        this.host_latency
                            .retain(|id, _| this.host_list.iter().any(|host| &host.id == id));
                        this.measure_latencies(cx);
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
    pub(crate) fn open_terminal_settings(&mut self, cx: &mut Context<Self>) {
        self.auxiliary.mode = auxiliary::Mode::Settings;
        cx.notify();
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
                        this.form_open = false;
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
    /// 为已知主机并行测量 TCP 延迟。已经测过或正在测的跳过。
    /// 并发上限：banner 交换很快（通常几百毫秒），但不宜一次打开过多连接
    /// 触发目标服务器限流。测完一批后由回调继续下一批。
    const LATENCY_CONCURRENCY: usize = 6;

    /// 卡在「测速中」超过这个时长就直接判不可达。
    const LATENCY_GIVE_UP: std::time::Duration = std::time::Duration::from_secs(3);

    pub(super) fn measure_latencies(&mut self, cx: &mut Context<Self>) {
        // 先清理卡死的测量：结果回传失败、线程异常等都可能让状态停在
        // Measuring。超过阈值一律按断线处理，卡片不能永远转圈。
        let now = std::time::Instant::now();
        let stale: Vec<String> = self
            .host_latency
            .iter()
            .filter_map(|(id, state)| match state {
                LatencyState::Measuring(since)
                    if now.duration_since(*since) >= Self::LATENCY_GIVE_UP =>
                {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        for id in stale {
            self.host_latency
                .insert(id.clone(), LatencyState::Unreachable);
            self.latency_inflight.remove(&id);
        }
        let inflight = self.latency_inflight.len();
        if inflight >= Self::LATENCY_CONCURRENCY {
            return;
        }
        let mut started = inflight;
        for host in self.host_list.clone() {
            if started >= Self::LATENCY_CONCURRENCY {
                break;
            }
            if self.latency_inflight.contains(&host.id)
                || self.host_latency.get(&host.id).is_some_and(|state| {
                    matches!(
                        state,
                        LatencyState::Measuring(_) | LatencyState::Measured(_)
                    )
                })
            {
                continue;
            }
            started += 1;
            self.latency_inflight.insert(host.id.clone());
            self.host_latency.insert(
                host.id.clone(),
                LatencyState::Measuring(std::time::Instant::now()),
            );
            let id = host.id.clone();
            let cancel = CancelToken::new();
            let watchdog = cancel.clone();
            // 延迟测量内部是同步阻塞调用；放进 executor 会占死线程。
            // 用独立 OS 线程执行，结果经无锁的 oneshot 式通道交回主线程。
            let (tx, rx) = std::sync::mpsc::channel();
            {
                let host = host.clone();
                let cancel = cancel.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(SshClient::latency(&host, &cancel));
                });
            }
            let watcher_id = id.clone();
            cx.spawn(async move |this, cx| {
                // 轮询通道而不是阻塞 recv，避免占住异步执行器。
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
                let result = loop {
                    match rx.try_recv() {
                        Ok(result) => break Some(result),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break None,
                        Err(std::sync::mpsc::TryRecvError::Empty) => {}
                    }
                    if std::time::Instant::now() >= deadline {
                        watchdog.cancel();
                        break None;
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(50))
                        .await;
                };
                let _ = this.update(cx, |this, cx| {
                    if !this.latency_inflight.remove(&watcher_id) {
                        return;
                    }
                    let state = match result {
                        Some(Ok(ms)) => LatencyState::Measured(ms),
                        _ => LatencyState::Unreachable,
                    };
                    this.host_latency.insert(watcher_id, state);
                    this.measure_latencies(cx);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }
}
