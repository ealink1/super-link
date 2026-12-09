use super::*;

impl TerminalPage {
    pub(in crate::terminal_page) fn refresh_monitor(&mut self, cx: &mut Context<Self>) {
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
                    && this.auxiliary.mode == Mode::Monitor
                    && !this.auxiliary.monitor.paused
                {
                    this.refresh_monitor(cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
}
