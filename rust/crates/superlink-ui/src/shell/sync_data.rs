use super::*;
use crate::row_details::preview;
use crate::workbench::{Workbench, comparison};

impl SuperLinkApp {
    fn snapshot_label(&self, b: &Workbench) -> String {
        let profile = self.profiles.get(b.conn);
        let name = profile.map_or("未知连接", |p| p.name.as_str());
        let prod = if profile.is_some_and(|p| p.environment == "prod") {
            "【生产】"
        } else {
            ""
        };
        let scope = if b.filters.is_empty() {
            ""
        } else {
            " · 有筛选"
        };
        format!(
            "{prod}{name} / {} / {} · 第 {} 页{scope}",
            b.database, b.table, b.page
        )
    }
    fn compare_source(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.parked_workbenches.iter().find(|b| b.id == id) else {
            return;
        };
        let Some(target) = self.workbench.as_mut() else {
            return;
        };
        target.compare_error = None;
        target.comparison = None;
        target.compare_page = 0;
        match comparison::compare(source, target) {
            Ok(report) => target.comparison = Some(report),
            Err(message) => target.compare_error = Some(message),
        }
        cx.notify();
    }
    fn stage_sync(&mut self, cx: &mut Context<Self>) {
        if self.protect_cell(cx) || !self.data_allowed(cx) {
            return;
        }
        let Some(id) = self
            .workbench
            .as_ref()
            .and_then(|b| b.comparison.as_ref())
            .map(|r| &r.source)
        else {
            return;
        };
        let Some(source) = self.parked_workbenches.iter().find(|b| b.id == *id) else {
            return;
        };
        let label = self.snapshot_label(source);
        let Some(target) = self.workbench.as_mut() else {
            return;
        };
        let Some(report) = target.comparison.take() else {
            return;
        };
        match report.stage(source, target) {
            Ok(_) => {
                target.sync_source = Some(label);
                target.compare_open = false;
                target.compare_error = None;
            }
            Err(message) => target.compare_error = Some(message),
        }
        cx.notify();
    }
    pub(super) fn comparison_panel(
        &self,
        target: &Workbench,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        if let Some(panel) = self.full_panel(target, cx) {
            return panel;
        }
        let explanation =
            "点击来源行对比当前页。全表预览会跨页扫描全部记录，忽略筛选，保留目标独有行。";
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("同步目标   {}", self.snapshot_label(target))),
                    )
                    .child(self.edit_button(
                        "close-sync",
                        "返回数据",
                        |this, cx| {
                            if let Some(b) = &mut this.workbench {
                                b.compare_open = false;
                                b.comparison = None;
                                b.compare_error = None
                            }
                            cx.notify();
                        },
                        cx,
                    )),
            )
            .child(div().text_color(theme.muted).child(explanation))
            .children(
                target
                    .compare_error
                    .as_ref()
                    .map(|s| div().text_color(theme.danger).child(s.clone())),
            );
        let mut sources = div()
            .id("sync-sources")
            .max_h(px(116.))
            .overflow_y_scroll()
            .flex_shrink_0();
        let mut count = 0;
        for (index, b) in self
            .parked_workbenches
            .iter()
            .enumerate()
            .filter(|(_, b)| b.result.is_some())
        {
            count += 1;
            let id = b.id.clone();
            let selected = target.comparison.as_ref().is_some_and(|r| r.source == id);
            sources = sources.child(
                div()
                    .id(("source", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.full_button(id.clone(), index, cx))
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .when(selected, |s| {
                        s.bg(theme.accent_soft).text_color(theme.accent)
                    })
                    .hover(move |s| s.bg(theme.hover))
                    .child(format!(
                        "{}   {}",
                        if selected {
                            "来源 ✓"
                        } else {
                            "当前页对比"
                        },
                        self.snapshot_label(b)
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.compare_source(&id, cx))),
            );
        }
        if count == 0 {
            return panel
                .child("请先在另一个表标签中加载源数据，再回到目标表。")
                .into_any_element();
        }
        panel = panel.child(sources);
        let Some(report) = &target.comparison else {
            return panel.into_any_element();
        };
        let Some(source) = self
            .parked_workbenches
            .iter()
            .find(|b| b.id == report.source)
        else {
            return panel.child("源表已关闭，请重新选择").into_any_element();
        };
        let (Some(src), Some(dst)) = (&source.result, &target.result) else {
            return panel.into_any_element();
        };
        if report.generation != (source.request, target.request)
            || source.stale
            || target.stale
            || target.loading
            || !target.edits.is_empty()
        {
            return panel
                .child("数据已变化，请刷新并重新对比")
                .into_any_element();
        }
        let updates = report.differences.len() - report.source_only;
        let inserts = if report.allow_insert {
            report.source_only
        } else {
            0
        };
        let notice = format!(
            "暂存全部差异 · 更新 {updates} 行，新增 {inserts} 行。仅当目标完整加载且无筛选时才允许新增，请在提交前核对 SQL。"
        );
        let panel = panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_wrap()
                    .child(format!(
                        "相同 {}    修改 {updates}    仅源页 {}    仅目标页 {}",
                        report.equal, report.source_only, report.target_only
                    ))
                    .when(updates + inserts > 0, |s| {
                        s.child(self.edit_button(
                            "stage-sync",
                            "暂存到目标表",
                            Self::stage_sync,
                            cx,
                        ))
                    }),
            )
            .child(div().text_color(theme.warning_text).child(notice));
        const PAGE: usize = 100;
        let count = report
            .differences
            .iter()
            .map(|d| d.fields.len())
            .sum::<usize>();
        if count == 0 {
            return panel.child("当前没有可同步的字段差异").into_any_element();
        }
        let pages = count.div_ceil(PAGE);
        let page = target.compare_page.min(pages - 1);
        let mut rows = div()
            .id(("sync-differences", page))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        let fields = report
            .differences
            .iter()
            .enumerate()
            .flat_map(|(i, d)| d.fields.iter().map(move |&j| (i, j)));
        for (index, j) in fields.skip(page * PAGE).take(PAGE) {
            let diff = &report.differences[index];
            let name = &dst.columns[j].name;
            let new = preview(
                name,
                src.rows
                    .get(diff.from)
                    .and_then(|r| r.get(report.mapping[j])),
            );
            let old = preview(
                name,
                diff.to.and_then(|r| dst.rows.get(r)).and_then(|r| r.get(j)),
            );
            let dest = diff
                .to
                .map(|r| format!("目标 {}", r + 1))
                .unwrap_or_else(|| {
                    if report.allow_insert {
                        "新增"
                    } else {
                        "跳过"
                    }
                    .into()
                });
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .w(px(150.))
                            .child(format!("源 {} → {dest}", diff.from + 1)),
                    )
                    .child(div().w(px(150.)).truncate().child(name.clone()))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(theme.danger)
                            .child(old),
                    )
                    .child("→")
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(theme.success)
                            .child(new),
                    ),
            );
        }
        let go = |next| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                if let Some(b) = &mut this.workbench {
                    b.compare_page = next
                }
                cx.notify();
            }
        };
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(format!(
                        "目标原值 → 来源新值 · 共 {count} 个差异字段 · 第 {} / {pages} 页",
                        page + 1
                    ))
                    .when(page > 0, |s| {
                        s.child(self.edit_button("compare-prev", "上一页", go(page - 1), cx))
                    })
                    .when(page + 1 < pages, |s| {
                        s.child(self.edit_button("compare-next", "下一页", go(page + 1), cx))
                    }),
            )
            .child(rows)
            .into_any_element()
    }
}
