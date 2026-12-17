use super::*;

impl TerminalPage {
    pub(super) fn send(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if bytes.len() > 1 << 20 {
            self.error = Some("单次粘贴不能超过 1 MiB".into());
            cx.notify();
            return;
        }
        // 任何用户输入都意味着要看最新输出：先回到底部，否则停在历史区时
        // 敲命令看不到结果（回车后尤其明显）。全屏程序没有主屏历史可滚动，
        // 滚轮转发的方向键不应触发这里。
        if self.scroll_offset != 0 {
            self.scroll_offset = 0;
            cx.notify();
        }
        if let Some(queue) = &self.write_queue
            && queue.try_send(bytes.to_vec()).is_err()
        {
            self.error = Some("终端输入队列已满，请稍后重试".into());
            cx.notify();
        }
    }

    pub(super) fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        // While an IME owns the composition, its keys belong to the candidate
        // window: forwarding Enter or arrows here would corrupt the input.
        if self.composing.is_active() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if cfg!(windows)
            && modifiers.control
            && !modifiers.alt
            && ((modifiers.shift && key == "w")
                || matches!(key, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"))
        {
            return; // ShellWorkspace handles tab shortcuts.
        }
        if clipboard_shortcut(modifiers, cfg!(windows)) {
            if key == "v" {
                cx.stop_propagation();
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    && text.len() <= (1 << 20) - 12
                {
                    let bytes = self.screen.paste(&text);
                    self.send(&bytes, cx);
                }
                return;
            }
            if key == "c" {
                cx.stop_propagation();
                self.copy_selection(cx);
                return;
            }
        }
        if modifiers.shift && key == "pageup" {
            self.scroll_offset = (self.scroll_offset + 5).min(self.screen.scrollback_len());
            cx.notify();
            return;
        }
        if modifiers.shift && key == "pagedown" {
            self.scroll_offset = self.scroll_offset.saturating_sub(5);
            cx.notify();
            return;
        }
        if modifiers.control && key == "tab" {
            return;
        }
        if let Some(bytes) = super::input::encode(
            key,
            modifiers.control,
            modifiers.shift,
            modifiers.alt,
            self.screen.application_cursor(),
        ) {
            self.send(&bytes, cx);
            cx.stop_propagation();
        }
    }
}

fn clipboard_shortcut(m: gpui::Modifiers, windows: bool) -> bool {
    if windows {
        m.control && m.shift && !m.alt
    } else {
        m.platform
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_keeps_plain_ctrl_c_for_interrupt() {
        let ctrl = gpui::Modifiers {
            control: true,
            ..Default::default()
        };
        assert!(!clipboard_shortcut(ctrl, true));
        assert!(clipboard_shortcut(
            gpui::Modifiers {
                shift: true,
                ..ctrl
            },
            true
        ));
        assert!(clipboard_shortcut(
            gpui::Modifiers {
                platform: true,
                ..Default::default()
            },
            false
        ));
    }
}
