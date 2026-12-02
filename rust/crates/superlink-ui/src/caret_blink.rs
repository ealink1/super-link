//! Blinking caret state shared by the SQL editor, single-line inputs and the
//! terminal.
//!
//! Each owner keeps one `CaretBlink` and drives it from a background timer, so
//! the caret is repainted on a fixed cadence regardless of typing. Typing
//! resets the phase so the caret stays solid while the user is active.

use std::time::Duration;

/// 闪烁半周期：0.5s 亮 / 0.5s 灭，与终端和系统输入框的习惯一致。
pub(crate) const BLINK_INTERVAL: Duration = Duration::from_millis(530);

#[derive(Debug, Clone, Copy)]
pub(crate) struct CaretBlink {
    /// 当前是否显示光标。
    visible: bool,
}

impl CaretBlink {
    pub(crate) fn new() -> Self {
        Self { visible: true }
    }

    /// 读数：只在聚焦时画光标，未聚焦一律隐藏。
    pub(crate) fn visible(&self, focused: bool) -> bool {
        focused && self.visible
    }

    pub(crate) fn toggle(&mut self) {
        self.visible = !self.visible;
    }

    /// 输入或移动光标后回到「亮」，避免在用户刚操作时正好灭掉。
    pub(crate) fn reset(&mut self) {
        self.visible = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_when_not_focused() {
        let blink = CaretBlink::new();
        assert!(blink.visible(true));
        assert!(!blink.visible(false));
    }

    #[test]
    fn toggles_and_resets() {
        let mut blink = CaretBlink::new();
        blink.toggle();
        assert!(!blink.visible(true));
        blink.reset();
        assert!(blink.visible(true));
    }
}
