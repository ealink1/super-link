use super::*;

impl Screen {
    pub fn lines_scrolled(&self) -> usize {
        self.lines_scrolled
    }

    pub fn history_anchor(&self, before: usize, offset: usize) -> usize {
        if offset == 0 || self.lines_scrolled < before {
            // Follow live output, or discard the anchor after a terminal reset.
            return 0;
        }
        offset
            .saturating_add(self.lines_scrolled - before)
            .min(self.scrollback_len())
    }

    pub(super) fn restore_main_grid(&mut self) {
        if let Some((mut grid, row, col)) = self.alternate.take() {
            grid.resize(self.rows, vec![Cell::default(); self.cols].into());
            for line in &mut grid {
                line.resize(self.cols, Cell::default());
            }
            self.grid = grid;
            self.scroll_top = 0;
            self.scroll_bottom = self.rows - 1;
            self.cursor_row = row.min(self.rows - 1);
            self.cursor_col = col.min(self.cols - 1);
        }
    }

    /// Preserve the transcript, never a partial escape sequence or remote input modes.
    pub fn end_session(&mut self, parser: &mut vte::Parser) {
        self.revision = next_revision();
        *parser = vte::Parser::new();
        self.restore_main_grid();
        self.style = Style::default();
        self.saved = (0, 0);
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        self.application_cursor = false;
        self.cursor_visible = true;
        self.bracketed_paste = false;
        self.mouse = mouse::MouseModes::default();
        self.replies.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_preserves_text_but_drops_old_terminal_modes() {
        let mut screen = Screen::new(40, 4);
        let mut parser = vte::Parser::new();
        screen.feed(
            &mut parser,
            b"old\x1b[?1049h\x1b[?2004h\x1b[?1h\x1b[?1000h\x1b[?25l\x1b[6n\x1b]0;unfinished",
        );
        assert!(screen.alternate_screen());
        screen.end_session(&mut parser);
        screen.feed(&mut parser, b"new");
        assert!(screen.row(0).0.starts_with("oldnew"));
        assert!(
            !screen.mouse_tracking() && !screen.application_cursor() && screen.cursor_visible()
        );
        assert_eq!(screen.paste("abc"), b"abc");
        assert!(screen.take_replies().is_empty());
    }

    #[test]
    fn scroll_count_advances_even_after_history_is_full() {
        let mut screen = Screen::new(8, 3);
        let mut parser = vte::Parser::new();
        screen.feed(&mut parser, &vec![b'\n'; SCROLLBACK_LIMIT + 10]);
        let before = screen.lines_scrolled();
        screen.feed(&mut parser, b"\n\n");
        assert_eq!(screen.scrollback_len(), SCROLLBACK_LIMIT);
        assert_eq!(screen.lines_scrolled() - before, 2);
        assert_eq!(screen.history_anchor(before, 5), 7);
        assert_eq!(screen.history_anchor(before, 0), 0);
        screen.feed(&mut parser, b"\x1bc");
        assert_eq!(screen.history_anchor(before, 5), 0);
    }
}
