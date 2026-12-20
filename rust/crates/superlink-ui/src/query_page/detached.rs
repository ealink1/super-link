//! A result snapshot owns no connection, drafts, or database session.
use super::*;
use gpui::{FocusHandle, WindowBounds, WindowOptions};

struct Snapshot {
    data: ResultSet,
    theme: Theme,
    focus: FocusHandle,
    selected: Option<(usize, usize)>,
    first: usize,
}

impl QueryPage {
    pub(super) fn detach_result(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running {
            self.status = "请等待查询完成".into();
            cx.notify();
            return;
        }

        let Some(result) = self.result.as_ref().filter(|r| !r.columns.is_empty()) else {
            return;
        };
        let count = cx
            .windows()
            .iter()
            .filter(|w| w.downcast::<Snapshot>().is_some())
            .count();
        if count >= 2 {
            self.status = "最多同时打开两个结果快照，请先关闭一个窗口".into();
            cx.notify();
            return;
        }
        let display = window.display(cx);
        let (bounds, minimum) =
            crate::window_layout::fit(display.as_ref().map(|d| d.bounds()), true);
        let title = format!(
            "SuperLink · {} · 结果快照",
            self.tabs
                .get(self.active)
                .map(|t| t.title.as_str())
                .unwrap_or("查询")
        );
        let theme = self.theme;
        let data = result.clone();
        let opened = cx.open_window(
            WindowOptions {
                display_id: display.map(|d| d.id()),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(minimum),
                ..Default::default()
            },
            move |win, cx| {
                win.set_window_title(&title);
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    win.focus(&focus);
                    Snapshot {
                        data,
                        theme,
                        focus,
                        selected: None,
                        first: 0,
                    }
                })
            },
        );
        if opened.is_err() {
            self.status = "无法打开结果窗口".into();
            cx.notify();
        }
    }
}

impl Snapshot {
    fn value(&self) -> Option<&Value> {
        let (r, c) = self.selected?;
        self.data.rows.get(r)?.get(c)
    }
    fn copy(&self, cx: &mut App) {
        if let Some(value) = self.value() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                cell_text(value).to_string(),
            ));
        }
    }
}

impl Render for Snapshot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let n = self.data.columns.len();
        let width = f32::from(window.viewport_size().width);
        let visible = (((width - 72.) / 145.).floor() as usize)
            .clamp(1, 16)
            .min(n);
        let first = self.first.min(n - visible);
        let last = first + visible;
        let w = px(((width - 72.) / visible as f32).max(1.));
        let label = if self.data.truncated {
            "仅部分结果"
        } else {
            "只读快照"
        };
        let header = div()
            .flex()
            .w_full()
            .bg(t.toolbar)
            .h(px(30.))
            .items_center()
            .child(div().w(px(64.)).px_2().child("行号"))
            .children((first..last).map(|c| {
                div()
                    .w(w)
                    .px_2()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.data.columns[c].name.clone())
            }));
        let list = gpui::uniform_list(
            "snapshot",
            self.data.rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|r| {
                        let row = &this.data.rows[r];
                        div()
                            .flex()
                            .items_center()
                            .h(px(28.))
                            .w_full()
                            .border_b_1()
                            .border_color(t.border)
                            .child(
                                div()
                                    .w(px(64.))
                                    .px_2()
                                    .text_color(t.muted)
                                    .child((r + 1).to_string()),
                            )
                            .children((first..last).map(|c| {
                                let value = row.get(c).unwrap_or(&Value::Null);
                                div()
                                    .id(("snapshot-cell", r * visible + c - first))
                                    .w(w)
                                    .px_2()
                                    .truncate()
                                    .border_l_1()
                                    .border_color(t.border)
                                    .hover(|s| s.bg(t.hover))
                                    .when(this.selected == Some((r, c)), |s| s.bg(t.accent_soft))
                                    .when(value.is_null(), |s| s.text_color(t.muted))
                                    .child(cell_preview(value, 120))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected = Some((r, c));
                                        cx.notify()
                                    }))
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h(px(0.));
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(t.surface)
            .text_color(t.text)
            .text_size(crate::ui_typography::size(12.))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                match key.key.as_str() {
                    "w" if key.modifiers.secondary() => window.remove_window(),
                    "c" if key.modifiers.secondary() => this.copy(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .h(px(38.))
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .text_color(if self.data.truncated {
                                t.warning_text
                            } else {
                                t.accent
                            })
                            .child(label),
                    )
                    .child(format!(
                        "{} 行 · 第 {}–{} 列 / {n}",
                        self.data.rows.len(),
                        first + 1,
                        last
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("prev")
                            .cursor_pointer()
                            .text_color(if first == 0 { t.muted } else { t.accent })
                            .child("上一组列")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.first = first.saturating_sub(visible);
                                cx.notify()
                            })),
                    )
                    .child(
                        div()
                            .id("next")
                            .cursor_pointer()
                            .text_color(if last == n { t.muted } else { t.accent })
                            .child("下一组列")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.first = last.min(n - visible);
                                cx.notify()
                            })),
                    ),
            )
            .child(header)
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .h(px(34.))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div().flex_1().min_w(px(0.)).truncate().child(
                            self.value()
                                .map(|v| cell_preview(v, 512))
                                .unwrap_or_else(|| {
                                    "选择单元格查看内容，快照不会随主窗口刷新".into()
                                }),
                        ),
                    )
                    .when(self.value().is_some(), |s| {
                        s.child(
                            div()
                                .id("copy")
                                .cursor_pointer()
                                .text_color(t.accent)
                                .child("复制单元格")
                                .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                        )
                    }),
            )
    }
}
