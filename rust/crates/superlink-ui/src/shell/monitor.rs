use super::*;
use gpui::Focusable;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use superlink_app::{QueryCancel, inspection::Sample};

#[derive(Default)]
struct History {
    attempts: VecDeque<Option<u64>>,
    last: Option<(Instant, Result<Sample, String>)>,
}
impl History {
    fn push(&mut self, outcome: Result<Sample, String>) {
        self.attempts
            .push_back(outcome.as_ref().ok().map(|s| s.elapsed_ms));
        while self.attempts.len() > 60 {
            self.attempts.pop_front();
        }
        self.last = Some((Instant::now(), outcome));
    }
    fn failed(&self) -> bool {
        self.last.as_ref().is_some_and(|(_, r)| r.is_err())
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    pub open: bool,
    target: usize,
    scroll: gpui::UniformListScrollHandle,
    history: HashMap<String, History>,
    pending: VecDeque<usize>,
    active: Option<usize>,
    pub cancel: Option<QueryCancel>,
    generation: u64,
    repeat: bool,
    failed_only: bool,
    prior: Option<gpui::FocusHandle>,
    filter: Option<Entity<SqlEditor>>,
}
fn selected_row(visible: &[usize], target: usize, step: isize) -> Option<usize> {
    let last = visible.len().checked_sub(1)?;
    let pos = visible
        .iter()
        .position(|i| *i == target)
        .unwrap_or_default();
    Some(pos.saturating_add_signed(step).min(last))
}
impl SuperLinkApp {
    fn sync_monitor_target(&mut self, step: isize, cx: &mut Context<Self>) {
        let visible = self.monitor_visible(cx);
        let row = selected_row(&visible, self.monitor.target, step);
        let target = row.map(|r| visible[r]);
        if self.monitor.repeat && Some(self.monitor.target) != target {
            self.stop_monitor(cx);
        }
        if let Some(row) = row {
            self.monitor.target = visible[row];
            self.monitor
                .scroll
                .scroll_to_item(row, gpui::ScrollStrategy::Top);
        }
    }
    pub(super) fn open_monitor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.profiles.is_empty() {
            self.notice = Some("请先新建数据库连接".into());
            cx.notify();
            return;
        }
        if self.monitor.open || self.quitting {
            return;
        }
        let filter = cx.new(|cx| {
            let mut input = SqlEditor::new(cx);
            input.set_placeholder("筛选连接名或驱动", cx);
            input
        });
        cx.observe(&filter, |this, _, cx| {
            this.sync_monitor_target(0, cx);
            cx.notify();
        })
        .detach();
        self.monitor.prior = window.focused(cx);
        window.focus(&filter.read(cx).focus_handle(cx));
        self.monitor.filter = Some(filter);
        self.monitor.target = self.selected.min(self.profiles.len() - 1);
        self.monitor.failed_only = false;
        self.monitor.open = true;
        self.sync_monitor_target(0, cx);
        cx.notify();
    }
    pub(super) fn stop_monitor(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.monitor;
        m.generation = m.generation.wrapping_add(1);
        m.repeat = false;
        m.active = None;
        m.pending.clear();
        if let Some(c) = m.cancel.take() {
            cx.background_executor()
                .spawn(async move { c.cancel() })
                .detach();
        }
        cx.notify()
    }
    pub(super) fn reset_monitor(&mut self, cx: &mut Context<Self>) {
        self.stop_monitor(cx);
        self.monitor = Monitor {
            generation: self.monitor.generation,
            ..Default::default()
        };
    }
    fn close_monitor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_monitor(cx);
        self.monitor.open = false;
        self.monitor.filter = None;
        if let Some(previous) = self.monitor.prior.take() {
            window.focus(&previous)
        }
    }
    fn sample_next(&mut self, cx: &mut Context<Self>) {
        if self.quitting || !self.monitor.open {
            return;
        }
        let Some(index) = self.monitor.pending.pop_front() else {
            return;
        };
        let Some(profile) = self.profiles.get(index).cloned() else {
            return;
        };
        let service = self.service.clone();
        let queries = self.queries.clone();
        let generation = self.monitor.generation;
        let cancel = QueryCancel::new();
        self.monitor.cancel = Some(cancel.clone());
        self.monitor.active = Some(index);
        let id = profile.id.clone();
        let job = cx.background_executor().spawn(async move {
            let credentials = read_credentials(&service, &profile)
                .map_err(|_| "无法读取当前连接凭据".to_string())?;
            queries
                .sample(&profile, &credentials, &cancel)
                .map_err(|_| "采样失败，请检查连接、驱动与监控权限".to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let m = &mut this.monitor;
                if generation != m.generation {
                    return;
                }
                m.cancel = None;
                m.active = None;
                m.history.entry(id).or_default().push(result);
                if m.failed_only {
                    this.sync_monitor_target(0, cx);
                }
                this.sample_next(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }
    fn monitor_visible(&self, cx: &App) -> Vec<usize> {
        let term = self
            .monitor
            .filter
            .as_ref()
            .map(|f| f.read(cx).text().trim().to_lowercase())
            .unwrap_or_default();
        self.profiles
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let hit = term.is_empty()
                    || p.name.to_lowercase().contains(&term)
                    || p.sql_dialect().contains(&term);
                (hit && (!self.monitor.failed_only
                    || self.monitor.history.get(&p.id).is_some_and(History::failed)))
                .then_some(i)
            })
            .collect()
    }
    fn start_monitor(&mut self, all: bool, repeat: bool, cx: &mut Context<Self>) {
        let visible = self.monitor_visible(cx);
        if !visible.contains(&self.monitor.target) {
            return;
        }
        self.stop_monitor(cx);
        self.monitor.pending = if all {
            visible.into()
        } else {
            VecDeque::from([self.monitor.target])
        };
        self.monitor.repeat = repeat;
        let generation = self.monitor.generation;
        self.sample_next(cx);
        if repeat {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(10))
                        .await;
                    if !this
                        .update(cx, |this, cx| {
                            let m = &mut this.monitor;
                            if m.generation != generation || !m.open {
                                return false;
                            }
                            if m.active.is_none() {
                                m.pending.push_back(m.target);
                                this.sample_next(cx)
                            }
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
    }
    pub(super) fn monitor_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let m = &self.monitor;
        if !m.open {
            return None;
        }
        let p = self.profiles.get(m.target)?;
        let theme = self.theme;
        let visible = self.monitor_visible(cx);
        let busy = m.active.is_some() || m.repeat;
        let matched = visible.contains(&m.target);
        let mut top = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(div().font_weight(FontWeight::SEMIBOLD).child("连接监控"))
            .child(
                div()
                    .w(px(172.))
                    .bg(theme.canvas)
                    .rounded_md()
                    .p_1()
                    .child(m.filter.clone()?),
            )
            .child(self.edit_button(
                "monitor-fail",
                if m.failed_only {
                    "显示全部"
                } else {
                    "仅失败"
                },
                |this, cx| {
                    this.monitor.failed_only = !this.monitor.failed_only;
                    this.sync_monitor_target(0, cx);
                    cx.notify()
                },
                cx,
            ));
        if busy {
            top = top
                .child(format!(
                    "{} · 剩余 {}",
                    if m.repeat {
                        "每 10 秒采样"
                    } else {
                        "检测中"
                    },
                    m.pending.len()
                ))
                .child(self.edit_button("stop-monitor", "停止", Self::stop_monitor, cx));
        } else if matched {
            top = top
                .child(self.edit_button(
                    "sample-once",
                    "检测当前",
                    |this, cx| this.start_monitor(false, false, cx),
                    cx,
                ))
                .child(self.edit_button(
                    "sample-list",
                    "检测筛选列表",
                    |this, cx| this.start_monitor(true, false, cx),
                    cx,
                ))
                .child(self.edit_button(
                    "sample-auto",
                    "每 10 秒采样",
                    |this, cx| this.start_monitor(false, true, cx),
                    cx,
                ));
        }
        top = top.child(div().flex_1()).child(
            div()
                .id("monitor-close")
                .cursor_pointer()
                .child("关闭 Esc")
                .on_click(cx.listener(|this, _, w, cx| this.close_monitor(w, cx))),
        );
        let list = div()
            .id("monitor-connections")
            .w(px(265.))
            .h_full()
            .bg(theme.sidebar)
            .p_2()
            .when(visible.is_empty(), |s| s.child("没有匹配的连接"))
            .when(!visible.is_empty(), |s| {
                s.child(
                    gpui::uniform_list(
                        "monitor-list",
                        visible.len(),
                        cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                            let m = &this.monitor;
                            range
                                .filter_map(|row| {
                                    let i = *visible.get(row)?;
                                    let profile = this.profiles.get(i)?;
                                    let (status, color) = if m.active == Some(i) {
                                        ("检测中".into(), theme.accent)
                                    } else if let Some((_, value)) =
                                        m.history.get(&profile.id).and_then(|h| h.last.as_ref())
                                    {
                                        match value {
                                            Ok(v) => {
                                                (format!("{} ms", v.elapsed_ms), theme.success)
                                            }
                                            Err(_) => ("失败".into(), theme.danger),
                                        }
                                    } else {
                                        ("未检测".into(), theme.muted)
                                    };
                                    Some(
                                        div()
                                            .h(px(36.))
                                            .id(("probe", i))
                                            .flex()
                                            .gap_1()
                                            .items_center()
                                            .cursor_pointer()
                                            .rounded_md()
                                            .p_2()
                                            .when(i == m.target, |s| s.bg(theme.accent_soft))
                                            .hover(move |s| s.bg(theme.hover))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .truncate()
                                                    .child(profile.name.clone()),
                                            )
                                            .child(div().text_color(color).child(status))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.monitor.repeat {
                                                    this.stop_monitor(cx)
                                                }
                                                this.monitor.target = i;
                                                cx.notify();
                                            }))
                                            .into_any_element(),
                                    )
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(m.scroll.clone())
                    .size_full(),
                )
            });
        let detail = if matched {
            self.sample_detail(p, cx)
        } else {
            div()
                .flex_1()
                .p_4()
                .text_color(theme.muted)
                .child("调整筛选条件以查看连接详情")
                .into_any_element()
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .justify_center()
                .items_center()
                .bg(gpui::rgba(0x10182055))
                .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, w, cx| {
                    match e.keystroke.key.as_str() {
                        "escape" => this.close_monitor(w, cx),
                        "up" | "down" => {
                            this.sync_monitor_target(
                                if e.keystroke.key == "up" { -1 } else { 1 },
                                cx,
                            );
                            cx.notify();
                        }
                        "enter" if this.monitor.active.is_none() && !this.monitor.repeat => {
                            this.start_monitor(e.keystroke.modifiers.shift, false, cx)
                        }
                        _ => {}
                    }
                    cx.stop_propagation()
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .rounded_lg()
                        .shadow_lg()
                        .overflow_hidden()
                        .bg(theme.surface)
                        .w(px(850.).min(window.viewport_size().width - px(32.)))
                        .h(px(486.).min(window.viewport_size().height - px(56.)))
                        .child(top)
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_h(px(0.))
                                .child(list)
                                .child(detail),
                        ),
                )
                .into_any_element(),
        )
    }
    fn sample_detail(&self, p: &superlink_domain::Profile, cx: &mut Context<Self>) -> AnyElement {
        let m = &self.monitor;
        let theme = self.theme;
        let mut detail = div()
            .id("monitor-sample")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .overflow_y_scroll()
            .p_4()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                "{}    {}    {}",
                p.name,
                p.sql_dialect(),
                if p.environment == "prod" {
                    "生产"
                } else {
                    &p.environment
                }
            )))
            .child(
                div()
                    .text_color(theme.muted)
                    .py_2()
                    .child("响应时间包括建立连接与采样。仅保留最近 60 次，关闭窗口即停止采样。"),
            );
        if let Some(history) = m.history.get(&p.id)
            && let Some((time, outcome)) = &history.last
        {
            let peak = history
                .attempts
                .iter()
                .flatten()
                .max()
                .copied()
                .unwrap_or(0);
            let failed = history.attempts.iter().filter(|v| v.is_none()).count();
            detail = detail
                .child(format!(
                    "上次采样 {} 秒前    峰值 {peak} ms    失败 {failed} / {}",
                    time.elapsed().as_secs(),
                    history.attempts.len()
                ))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .my_3()
                        .bg(theme.toolbar)
                        .p_2()
                        .h(px(96.))
                        .children(history.attempts.iter().map(|v| {
                            div()
                                .flex_1()
                                .max_w(px(12.))
                                .mx(px(1.))
                                .bg(if v.is_some() {
                                    theme.accent
                                } else {
                                    theme.danger
                                })
                                .h(px(v.map_or(12., |n| {
                                    (n as f32 * 72. / peak.max(1) as f32).max(3.)
                                })))
                        })),
                );
            match outcome {
                Err(e) => detail = detail.child(div().text_color(theme.danger).child(e.clone())),
                Ok(sample) => {
                    for (key, value) in &sample.metrics {
                        detail = detail.child(
                            div()
                                .flex()
                                .justify_between()
                                .py_2()
                                .border_b_1()
                                .border_color(theme.border)
                                .child(key.clone())
                                .child(value.clone()),
                        );
                    }
                }
            }
        } else {
            detail = detail.child("↑ ↓ 选择连接，Enter 检测当前，Shift Enter 检测筛选列表。")
        }
        let index = m.target;
        detail = detail.child(
            div()
                .flex()
                .gap_3()
                .py_3()
                .child(
                    div()
                        .id("monitor-use")
                        .cursor_pointer()
                        .text_color(theme.accent)
                        .child("切换到此连接")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.close_monitor(w, cx);
                            if let Some(p) = this.profiles.get(index) {
                                this.locate_query(&p.id.clone(), "", w, cx)
                            }
                        })),
                )
                .child(
                    div()
                        .id("monitor-drop")
                        .cursor_pointer()
                        .child("断开连接")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.close_monitor(w, cx);
                            this.disconnect_connection(index, cx)
                        })),
                ),
        );

        detail.into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtering_cannot_keep_an_invisible_connection_selected() {
        assert_eq!(selected_row(&[2, 5], 0, 0), Some(0));
        assert_eq!(selected_row(&[2, 5], 2, 1), Some(1));
        assert_eq!(selected_row(&[2, 5], 5, 1), Some(1));
        assert_eq!(selected_row(&[2, 5], 2, -1), Some(0));
        assert_eq!(selected_row(&[], 0, 0), None);
    }
    #[test]
    fn sample_window_is_bounded() {
        let mut history = History::default();
        for i in 0..70 {
            history.push(Ok(Sample {
                elapsed_ms: i,
                metrics: vec![],
            }))
        }
        history.push(Err("failed".into()));
        assert_eq!(history.attempts.len(), 60);
        assert_eq!(history.attempts.front(), Some(&Some(11)));
        assert!(history.failed());
    }
}
