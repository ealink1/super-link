use super::*;

fn poll_active(foreground: bool, mode: Mode, paused: bool) -> bool {
    foreground && mode == Mode::Monitor && !paused
}

impl TerminalPage {
    pub(crate) fn set_foreground(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.foreground == visible {
            return;
        }
        self.foreground = visible;
        if self.session.is_some()
            && poll_active(visible, self.auxiliary.mode, self.auxiliary.monitor.paused)
        {
            self.refresh_monitor(cx);
        }
    }

    pub(in crate::terminal_page) fn refresh_monitor(&mut self, cx: &mut Context<Self>) {
        if !self.foreground {
            return;
        }
        if matches!(self.target, Some(Target::Remote { .. })) && self.transport.is_none() {
            self.auxiliary.message = "远程会话尚未连接，无法读取主机监控".into();
            cx.notify();
            return;
        }
        if self.auxiliary.monitor_sampling {
            return;
        }
        self.auxiliary.monitor_sampling = true;
        self.auxiliary.monitor_job += 1;
        let job = self.auxiliary.monitor_job;
        let generation = self.generation;
        let interval = self.auxiliary.monitor.interval;
        let client = self.transport.clone();
        let local = self.auxiliary.local.clone();
        let cancel = self.auxiliary.monitor.cancel.clone();
        let task = cx.background_executor().spawn(async move {
            if let Some(client) = client {
                client.monitor(&cancel).map(|m| (m, None, None))
            } else {
                let monitor =
                    local.unwrap_or_else(|| Arc::new(std::sync::Mutex::new(LocalMonitor::new())));
                let snapshot = monitor.lock().unwrap_or_else(|e| e.into_inner()).snapshot();
                Ok((snapshot.metrics, Some(monitor), Some(snapshot.rates)))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation || this.auxiliary.monitor_job != job {
                    return;
                }
                this.auxiliary.monitor_sampling = false;
                match result {
                    Ok((metrics, local, rates)) => {
                        this.auxiliary.monitor.update(&metrics, rates);
                        this.auxiliary.metrics = Some(metrics);
                        this.auxiliary.local = local;
                    }
                    Err(e) => this.auxiliary.message = e.to_string(),
                }
                cx.notify();
            });
            cx.background_executor()
                .timer(Duration::from_secs(interval))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation
                    && this.auxiliary.monitor_job == job
                    && poll_active(
                        this.foreground,
                        this.auxiliary.mode,
                        this.auxiliary.monitor.paused,
                    )
                {
                    this.refresh_monitor(cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[test]
fn only_the_visible_unpaused_monitor_keeps_polling() {
    for active in 0..8 {
        assert_eq!(
            (0..8)
                .filter(|&tab| poll_active(tab == active, Mode::Monitor, false))
                .count(),
            1
        );
    }
    assert!(!poll_active(true, Mode::Monitor, true));
    assert!(!poll_active(true, Mode::Files, false));
    assert!(!poll_active(false, Mode::Monitor, false));
}
