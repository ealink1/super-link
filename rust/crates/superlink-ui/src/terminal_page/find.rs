use super::auxiliary::file_controls::{button, input};
use super::*;

pub(super) struct Finder {
    editor: Entity<SqlEditor>,
    focus: bool,
    message: &'static str,
}

impl TerminalPage {
    pub(super) fn open_find(&mut self, cx: &mut Context<Self>) {
        let finder = self.finder.get_or_insert_with(|| {
            let page = cx.entity().downgrade();
            let editor = cx.new(SqlEditor::new);
            editor.update(cx, |e, cx| {
                e.set_placeholder("查找终端输出（区分大小写）", cx);
                e.set_on_change(
                    move |_, cx| {
                        let _ = page.update(cx, |page, cx| {
                            if let Some(f) = &mut page.finder {
                                f.message = "";
                                page.selection = None;
                                cx.notify();
                            }
                        });
                    },
                    cx,
                );
            });
            Finder {
                editor,
                focus: false,
                message: "",
            }
        });
        finder.focus = true;
        self.needs_focus = false;
        cx.notify();
    }

    pub(super) fn focus_find(&mut self, window: &mut Window, cx: &Context<Self>) {
        if let Some(f) = &mut self.finder
            && std::mem::take(&mut f.focus)
        {
            f.editor.read(cx).focus_handle(cx).focus(window);
        }
    }

    fn close_find(&mut self, cx: &mut Context<Self>) {
        self.finder = None;
        self.needs_focus = true;
        cx.notify();
    }

    fn find_next(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let Some(f) = &mut self.finder else { return };
        let needle = f.editor.read(cx).text();
        let anchor = self.selection.map(|(a, b)| a.min(b));
        if let Some(hit) = self.screen.find_text(needle, anchor, reverse) {
            self.selecting_text = false;
            self.selection = Some(hit);
            let top = self.screen.absolute_row(0, self.scroll_offset);
            if hit.0.0 < top || hit.1.0 >= top + self.screen.rows() {
                self.scroll_offset = self
                    .screen
                    .absolute_row(0, 0)
                    .saturating_sub(hit.0.0)
                    .min(self.screen.scrollback_len());
            }
            f.message = "";
        } else {
            f.message = if needle.is_empty() {
                "请输入内容"
            } else {
                "未找到"
            };
        }
        f.focus = true;
        cx.notify();
    }

    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(f) = &self.finder else {
            return div().into_any_element();
        };
        let theme = self.theme;
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .bg(theme.canvas)
            .text_size(crate::ui_typography::size(12.))
            .text_color(theme.text)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "enter" => this.find_next(event.keystroke.modifiers.shift, cx),
                    "escape" => this.close_find(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(input(f.editor.clone(), theme))
            .child(f.message)
            .child(
                button(theme, "find-prev", true, false)
                    .child("上一处")
                    .on_click(cx.listener(|this, _, _, cx| this.find_next(true, cx))),
            )
            .child(
                button(theme, "find-next", true, false)
                    .child("下一处")
                    .on_click(cx.listener(|this, _, _, cx| this.find_next(false, cx))),
            )
            .child(
                button(theme, "find-close", true, false)
                    .child("关闭")
                    .on_click(cx.listener(|this, _, _, cx| this.close_find(cx))),
            )
            .into_any_element()
    }
}
