use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WheelTarget {
    History,
    Alternate,
    Mouse,
}

fn target(screen: &Screen) -> WheelTarget {
    if screen.mouse_tracking() {
        WheelTarget::Mouse
    } else if screen.alternate_screen() {
        // 全屏程序（vim / less）没有本地历史，把滚轮转成方向键让它自己滚动。
        // 普通 Shell 仍滚动本地输出历史，不会把滚轮当成历史输入。
        WheelTarget::Alternate
    } else {
        WheelTarget::History
    }
}

#[derive(Default)]
pub(super) struct WheelAccumulator {
    remainder: f32,
    target: Option<WheelTarget>,
}

impl WheelAccumulator {
    fn lines(&mut self, delta: f32, target: WheelTarget, started: bool) -> isize {
        if !delta.is_finite() {
            return 0;
        }
        if started || self.target != Some(target) || self.remainder * delta < 0.0 {
            self.remainder = 0.0;
        }
        self.target = Some(target);
        // Bound work per event and retain only the fractional line.
        let total = self.remainder + delta.clamp(-128.0, 128.0);
        let lines = total.trunc();
        self.remainder = total - lines;
        lines as isize
    }
}

fn history_offset(offset: usize, lines: isize, limit: usize) -> usize {
    if lines > 0 {
        offset.saturating_add(lines as usize).min(limit)
    } else {
        offset.saturating_sub(lines.unsigned_abs()).min(limit)
    }
}

impl TerminalPage {
    pub(super) fn on_wheel(&mut self, event: &gpui::ScrollWheelEvent, cx: &mut Context<Self>) {
        let delta = match event.delta {
            gpui::ScrollDelta::Lines(delta) => delta.y,
            gpui::ScrollDelta::Pixels(delta) => delta.y / self.screen_line_height.max(px(1.0)),
        };
        let target = target(&self.screen);
        let lines = self.wheel.lines(
            delta,
            target,
            matches!(event.touch_phase, gpui::TouchPhase::Started),
        );
        if delta != 0.0 {
            cx.stop_propagation();
        }
        if lines == 0 {
            return;
        }
        if target == WheelTarget::History {
            let offset = history_offset(self.scroll_offset, lines, self.screen.scrollback_len());
            if offset != self.scroll_offset {
                self.scroll_offset = offset;
                // 拖选时滚轮滚动视口，选区按指针当前位置动态延伸/收缩。
                if self.selecting_text {
                    self.extend_selection(event.position, cx);
                }
                cx.notify();
            }
            return;
        }
        if target == WheelTarget::Alternate {
            if let Some(bytes) = input::encode(
                if lines > 0 { "up" } else { "down" },
                false,
                false,
                false,
                self.screen.application_cursor(),
            ) {
                // Bound the number of keys forwarded per wheel event.
                let steps = lines.unsigned_abs().clamp(1, 5);
                self.send(&bytes.repeat(steps), cx);
            }
            return;
        }
        let Some(bounds) = self.screen_bounds else {
            return;
        };
        let col = (f32::from(event.position.x - bounds.left()) / self.screen_cell_width.max(1.0))
            .max(0.0) as usize;
        let row = typography::row_at(
            event.position.y - bounds.top(),
            self.screen_line_height,
            self.screen.rows(),
        );
        let modifiers = u8::from(event.modifiers.shift) * 4
            + u8::from(event.modifiers.alt) * 8
            + u8::from(event.modifiers.control) * 16;
        let bytes = self.screen.mouse_wheel(lines > 0, col, row, modifiers);
        self.send(&bytes.repeat(lines.unsigned_abs()), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_trackpad_motion_accumulates_in_both_directions() {
        let mut wheel = WheelAccumulator::default();
        for delta in [0.25, 0.25, 0.25] {
            assert_eq!(wheel.lines(delta, WheelTarget::History, false), 0);
        }
        assert_eq!(wheel.lines(0.25, WheelTarget::History, false), 1);
        assert_eq!(wheel.lines(-0.5, WheelTarget::History, false), 0);
        assert_eq!(wheel.lines(-0.5, WheelTarget::History, false), -1);
    }

    #[test]
    fn gestures_modes_and_direction_changes_discard_stale_fractions() {
        let mut wheel = WheelAccumulator::default();
        assert_eq!(wheel.lines(0.75, WheelTarget::History, false), 0);
        assert_eq!(wheel.lines(0.5, WheelTarget::Mouse, false), 0);
        assert_eq!(wheel.lines(0.75, WheelTarget::Mouse, true), 0);
        assert_eq!(wheel.lines(-0.75, WheelTarget::Mouse, false), 0);
        assert_eq!(wheel.lines(-0.25, WheelTarget::Mouse, false), -1);
        assert_eq!(wheel.lines(f32::NAN, WheelTarget::Mouse, false), 0);
        assert_eq!(wheel.lines(1000.0, WheelTarget::Mouse, false), 128);
    }

    #[test]
    fn wheel_only_scrolls_output_or_reports_mouse_events() {
        let mut screen = Screen::new(80, 24);
        let mut parser = vte::Parser::new();
        assert_eq!(target(&screen), WheelTarget::History);
        screen.feed(&mut parser, b"\x1b[?1049h");
        assert_eq!(target(&screen), WheelTarget::Alternate);
        assert_eq!(history_offset(0, 5, screen.scrollback_len()), 0);
        assert!(screen.mouse_wheel(true, 0, 0, 0).is_empty());
        assert!(screen.mouse_wheel(false, 0, 0, 0).is_empty());
        screen.feed(&mut parser, b"\x1b[?1000;1006h");
        assert_eq!(target(&screen), WheelTarget::Mouse);
        assert_eq!(screen.mouse_wheel(true, 0, 0, 0), b"\x1b[<64;1;1M");
        assert_eq!(screen.mouse_wheel(false, 0, 0, 0), b"\x1b[<65;1;1M");
        screen.feed(&mut parser, b"\x1b[?1000l\x1b[?1049l");
        assert_eq!(target(&screen), WheelTarget::History);
    }

    #[test]
    fn shell_history_scrolls_and_clamps_to_available_rows() {
        let mut screen = Screen::new(20, 3);
        screen.feed(&mut vte::Parser::new(), b"one\r\ntwo\r\nthree\r\nfour");
        let offset = history_offset(0, 1, screen.scrollback_len());
        assert!(screen.visible_row(0, offset).0.starts_with("one"));
        assert!(screen.visible_row(0, 0).0.starts_with("two"));
        assert_eq!(history_offset(offset, 128, screen.scrollback_len()), 1);
        assert_eq!(history_offset(offset, -128, screen.scrollback_len()), 0);
    }
}
