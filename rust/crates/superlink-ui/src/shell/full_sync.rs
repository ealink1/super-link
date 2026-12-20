use super::*;
use crate::workbench::Workbench;
use std::sync::atomic::{AtomicUsize, Ordering};
use superlink_app::full_sync::{Endpoint, Phase, Report};

#[derive(Debug, Clone)]
pub(crate) struct Preview {
    pub source: String,
    pub title: String,
    pub report: Report,
    pub armed: bool,
}
impl SuperLinkApp {
    pub(super) fn full_button(&self, id: String, index: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        div()
            .id(("full-preview", index))
            .text_color(theme.accent)
            .cursor_pointer()
            .px_2()
            .child("全表预览")
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.full_request(&id, false, cx)
            }))
            .into_any_element()
    }
    pub(super) fn full_panel(&self, b: &Workbench, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(progress) = &b.sync_progress {
            let n = progress.load(Ordering::Relaxed);
            let phase = match n & 3 {
                x if x == Phase::Write as usize => "写入",
                x if x == Phase::Verify as usize => "回读复核",
                _ => "校验",
            };
            return Some(
                div()
                    .p_3()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(format!("全表同步 · {phase} · 已处理 {} 行", n >> 2))
                    .child(self.edit_button(
                        "stop-full",
                        "取消同步",
                        |this, cx| {
                            if let Some(cancel) =
                                this.workbench.as_ref().and_then(|b| b.operation.clone())
                            {
                                cx.background_executor()
                                    .spawn(async move { cancel.cancel() })
                                    .detach();
                            }
                        },
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        let p = b.full_preview.as_ref()?;
        let r = &p.report;
        let theme = self.theme;
        let mut panel =
            div()
                .id("full-confirm")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .p_3()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(p.title.clone()),
                )
                .child(div().text_color(theme.warning_text).py_2().child(
                    "全表范围 · 忽略分页和筛选 · 保留目标独有行 · 在目标库事务中写入并回读复核",
                ))
                .child(div().text_color(theme.muted).py_1().child(
                    "会显式写入主键。请检查目标库触发器及序列，PostgreSQL 序列不会自动调整。",
                ))
                .child(format!(
                    "来源 {} 行    新增 {}    更新 {}    不变 {}",
                    r.scanned,
                    r.inserted,
                    r.updated,
                    r.scanned - r.inserted - r.updated
                ))
                .children(
                    r.examples
                        .iter()
                        .map(|v| div().py_1().text_color(theme.muted).child(v.clone())),
                );
        let id = p.source.clone();
        if r.inserted + r.updated > 0 {
            panel = panel.child(self.edit_button(
                "apply-full",
                if p.armed {
                    "确认写入目标全表"
                } else {
                    "准备同步全部差异"
                },
                move |this, cx| {
                    if let Some(p) = this
                        .workbench
                        .as_mut()
                        .and_then(|b| b.full_preview.as_mut())
                    {
                        if p.armed {
                            this.full_request(&id, true, cx)
                        } else {
                            p.armed = true;
                            cx.notify()
                        }
                    }
                },
                cx,
            ))
        }
        Some(
            panel
                .child(self.edit_button(
                    "close-full",
                    "退出全表预览",
                    |this, cx| {
                        if let Some(b) = this.workbench.as_mut() {
                            b.full_preview = None;
                        }
                        cx.notify()
                    },
                    cx,
                ))
                .into_any_element(),
        )
    }
    fn full_request(&mut self, id: &str, apply: bool, cx: &mut Context<Self>) {
        if self.protect_cell(cx) || !self.data_allowed(cx) {
            if let Some(b) = self.workbench.as_mut() {
                b.full_preview = None;
            }
            return;
        }
        if let Err(error) = self.launch_sync(id, apply, cx) {
            if let Some(b) = self.workbench.as_mut() {
                b.compare_error = Some(error);
                b.full_preview = None;
            }
            cx.notify()
        }
    }
    fn launch_sync(&mut self, id: &str, apply: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let source = self
            .parked_workbenches
            .iter()
            .find(|b| b.id == id)
            .ok_or("来源标签已关闭")?;
        let target = self.workbench.as_ref().ok_or("没有目标表")?;
        let endpoint = |b: &Workbench| -> Result<Endpoint, String> {
            let profile = self.profiles.get(b.conn).ok_or("连接已关闭")?.clone();
            if b.stale
                || b.loading
                || b.cell.is_some()
                || !b.edits.is_empty()
                || b.error.is_some()
                || self.query_page.read(cx).transaction_for(Some(&profile))
            {
                return Err("请先结束手动事务或表编辑，并刷新两张表".into());
            }
            Ok(Endpoint {
                profile,
                credentials: Default::default(),
                object: b.object(),
                info: b.info(),
            })
        };
        let mut src = endpoint(source)?;
        let mut dst = endpoint(target)?;
        let approved = if apply {
            Some(
                target
                    .full_preview
                    .as_ref()
                    .filter(|p| p.armed && p.source == id)
                    .ok_or("请重新预览")?
                    .report
                    .clone(),
            )
        } else {
            None
        };
        let name = |ep: &Endpoint, b: &Workbench| {
            format!(
                "{}{} / {} / {}",
                if ep.profile.environment == "prod" {
                    "【生产】"
                } else {
                    ""
                },
                ep.profile.name,
                b.database,
                b.table
            )
        };
        let title = format!("{}  →  {}", name(&src, source), name(&dst, target));
        let id = id.to_string();
        let b = self.workbench.as_mut().unwrap();
        b.comparison = None;
        b.compare_error = None;
        b.full_preview = None;
        b.loading = true;
        b.request = b.request.wrapping_add(1);
        let key = (b.id.clone(), b.request);
        let cancel = superlink_app::QueryCancel::new();
        b.operation = Some(cancel.clone());
        let progress = Arc::new(AtomicUsize::new(0));
        b.full_source = Some(id.clone());
        b.sync_progress = Some(progress.clone());
        let service = self.service.clone();
        let queries = self.queries.clone();
        let job = cx.background_executor().spawn(async move {
            src.credentials =
                read_credentials(&service, &src.profile).map_err(|e| e.to_string())?;
            dst.credentials =
                read_credentials(&service, &dst.profile).map_err(|e| e.to_string())?;
            queries.full_sync(src, dst, approved.as_ref(), &cancel, |n, phase| {
                progress.store((n << 2) + phase as usize, Ordering::Relaxed)
            })
        });
        let timer = key.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if !this
                    .update(cx, |this, cx| {
                        if this.workbench.as_ref().is_some_and(|b| {
                            b.id == timer.0 && b.request == timer.1 && b.sync_progress.is_some()
                        }) {
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                let Some(b) = this
                    .workbench
                    .as_mut()
                    .filter(|b| b.id == key.0 && b.request == key.1)
                else {
                    return;
                };
                b.full_source = None;
                b.sync_progress = None;
                b.loading = false;
                b.operation = None;
                match result {
                    Err(error) => b.compare_error = Some(error),
                    Ok(report) if apply => {
                        this.notice = Some(
                            format!(
                                "全表同步完成 · 新增 {} 行，更新 {} 行",
                                report.inserted, report.updated
                            )
                            .into(),
                        );
                        b.compare_open = false;
                        this.fetch_workbench_data(cx);
                    }
                    Ok(report) => {
                        b.full_preview = Some(Preview {
                            source: id,
                            title,
                            report,
                            armed: false,
                        })
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        Ok(())
    }
}
