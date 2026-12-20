use super::*;

fn shortcut(name: &str) -> String {
    let key = match name {
        "新建查询" => "N",
        "新建连接" => "Shift N",
        "查找与替换" => "F",
        "格式化 SQL" => "Shift F",
        "切换行注释" => "/",
        "后台任务" => "Shift J",
        "切换连接侧栏" => "Shift B",
        "设置" => ",",
        _ => return String::new(),
    };
    if cfg!(target_os = "macos") {
        format!("⌘ {}", key.replace("Shift", "⇧"))
    } else {
        format!("Ctrl {key}")
    }
}
impl SuperLinkApp {
    pub(in crate::shell) fn palette_buttons(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let count = self.task_count(cx);
        let compact = window.viewport_size().width < px(800.);
        let key = if cfg!(target_os = "macos") {
            "⌘ K"
        } else {
            "Ctrl K"
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .children([false, true].map(|tasks| {
                let label = if tasks {
                    if count > 0 {
                        format!("任务 {count}")
                    } else {
                        "任务".into()
                    }
                } else if compact {
                    "命令".into()
                } else {
                    format!("命令   {key}")
                };
                div()
                    .id(if tasks {
                        "task-center"
                    } else {
                        "command-palette"
                    })
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .text_color(if tasks && count > 0 {
                        theme.accent
                    } else {
                        theme.muted
                    })
                    .hover(move |s| s.bg(theme.hover))
                    .tooltip(theme.hint(if tasks {
                        format!("后台任务   {}", shortcut("后台任务"))
                    } else {
                        format!("命令、收藏与最近访问   {key}")
                    }))
                    .on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.show_palette(tasks, window, cx)
                        }),
                    )
                    .child(label)
            }))
            .into_any_element()
    }
    fn palette_key(&mut self, e: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let key = e.keystroke.key.as_str();
        if key == "escape" {
            self.dismiss_palette(window, cx);
            return;
        }
        if self.palette.tasks || !matches!(key, "up" | "down" | "enter") {
            return;
        }
        let items = self.items(cx);
        let Some(last) = items.len().checked_sub(1) else {
            return;
        };
        let cursor = self.palette.cursor.min(last);
        self.palette.cursor = match key {
            "up" => cursor.checked_sub(1).unwrap_or(last),
            "down" => (cursor + 1) % items.len(),
            _ => {
                let action = items[cursor].action.clone();
                if e.keystroke.modifiers.shift
                    && let Action::Place(place) = action
                {
                    self.star(place, cx)
                } else {
                    self.choose(action, window, cx)
                }
                return;
            }
        };
        self.palette.scroll.scroll_to_item(self.palette.cursor);
        cx.notify();
    }
    fn item_row(&self, i: usize, item: Item, current: bool, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme;
        let action = item.action;
        let side = match &action {
            Action::Place(place) => {
                let starred = self.palette.stars.contains(place);
                let place = place.clone();
                div()
                    .id(("star", i))
                    .px_2()
                    .text_color(if starred { theme.accent } else { theme.muted })
                    .tooltip(theme.hint(if starred { "取消收藏" } else { "收藏" }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.star(place.clone(), cx)
                    }))
                    .child(if starred { "★" } else { "☆" })
                    .into_any_element()
            }
            Action::Command(label) => div()
                .text_color(theme.muted)
                .child(shortcut(label))
                .into_any_element(),
            _ => div().into_any_element(),
        };
        div()
            .id(("command", i))
            .h(px(35.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .cursor_pointer()
            .rounded_md()
            .when(current, |s| s.bg(theme.accent_soft))
            .hover(move |s| s.bg(theme.hover))
            .child(div().w(px(42.)).text_color(theme.muted).child(item.group))
            .child(div().flex_1().truncate().child(item.label))
            .child(side)
            .on_click(
                cx.listener(move |this, _, window, cx| this.choose(action.clone(), window, cx)),
            )
            .into_any_element()
    }
    pub(in crate::shell) fn palette_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.palette.open {
            return None;
        }
        let theme = self.theme;
        let tasks = self.palette.tasks;
        let items = if tasks { vec![] } else { self.items(cx) };
        let current = self.palette.cursor.min(items.len().saturating_sub(1));
        let body = if tasks {
            self.task_rows(cx)
        } else {
            div()
                .id("commands-list")
                .track_scroll(&self.palette.scroll)
                .overflow_y_scroll()
                .p_1()
                .when(items.is_empty(), |s| {
                    s.child(div().p_3().child("没有匹配项，试试连接名或表名"))
                })
                .children(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(i, item)| self.item_row(i, item, i == current, cx)),
                )
                .into_any_element()
        };
        let help = if tasks {
            "当前任务与本次会话最近 20 次查询"
        } else {
            "↑ ↓ 选择     Enter 打开     Shift Enter 收藏连接或表     输入表名搜索已加载对象"
        };
        let panel = div()
            .id("commands-panel")
            .flex()
            .flex_col()
            .w(px(580.).min(window.viewport_size().width - px(32.)))
            .max_h(px(498.).min(window.viewport_size().height - px(100.)))
            .bg(theme.surface)
            .rounded_lg()
            .shadow_lg()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(Self::palette_key))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if tasks {
                        "后台任务"
                    } else {
                        "命令面板"
                    }))
                    .child(
                        div()
                            .flex_1()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.canvas)
                            .border_1()
                            .border_color(theme.border)
                            .child(self.palette.search.clone()),
                    )
                    .child(
                        div()
                            .id("close-commands")
                            .cursor_pointer()
                            .text_color(theme.muted)
                            .child("Esc")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.dismiss_palette(window, cx)),
                            ),
                    ),
            )
            .child(body)
            .child(
                div()
                    .flex_shrink_0()
                    .bg(theme.toolbar)
                    .text_color(theme.muted)
                    .px_3()
                    .py_2()
                    .child(help),
            );
        Some(
            div()
                .id("commands-mask")
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui::rgba(0x11182655))
                .flex()
                .justify_center()
                .items_start()
                .pt(px(68.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.dismiss_palette(window, cx)),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}
