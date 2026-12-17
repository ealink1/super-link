use super::{Cell, Screen};
use vte::{Params, Perform};

fn param(params: &Params, index: usize, default: usize) -> usize {
    params
        .iter()
        .nth(index)
        .and_then(|param| param.first().copied())
        .map(|value| value as usize)
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

impl Perform for Screen {
    fn print(&mut self, c: char) {
        self.put(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.line_feed(),
            b'\r' => self.cursor_col = 0,
            8 => self.cursor_col = self.cursor_col.saturating_sub(1),
            b'\t' => {
                let next = (self.cursor_col / 8 + 1) * 8;
                self.cursor_col = next.min(self.cols - 1);
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _ignore: bool, action: char) {
        if intermediates.contains(&b'?') && matches!(action, 'h' | 'l') {
            let enabled = action == 'h';
            for mode in params.iter().filter_map(|p| p.first()) {
                match *mode {
                    1 => self.application_cursor = enabled,
                    2004 => self.bracketed_paste = enabled,
                    25 => self.cursor_visible = enabled,
                    1000 | 1002 | 1003 | 1006 => self.mouse.set(*mode, enabled),
                    47 | 1047 | 1049 if enabled && self.alternate.is_none() => {
                        let grid = std::mem::replace(
                            &mut self.grid,
                            vec![vec![Cell::default(); self.cols]; self.rows],
                        );
                        self.alternate = Some((grid, self.cursor_row, self.cursor_col));
                        // 全屏程序会重新设置滚动区域；先复位，避免主屏带过来
                        // 已经收窄的区域，让 vim 的行插入/删除落到错误范围。
                        self.scroll_top = 0;
                        self.scroll_bottom = self.rows - 1;
                        self.cursor_row = 0;
                        self.cursor_col = 0;
                    }
                    47 | 1047 | 1049 if !enabled => {
                        if let Some((mut grid, row, col)) = self.alternate.take() {
                            grid.resize(self.rows, vec![Cell::default(); self.cols]);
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
                    _ => {}
                }
            }
            return;
        }
        match action {
            'n' => match param(params, 0, 0) {
                5 => self.reply(b"\x1b[0n"),
                6 => self.reply(
                    format!(
                        "\x1b[{};{}R",
                        self.cursor_row + 1,
                        self.cursor_col.min(self.cols - 1) + 1
                    )
                    .as_bytes(),
                ),
                _ => {}
            },
            'c' if param(params, 0, 0) == 0 => self.reply(b"\x1b[?1;2c"),
            'A' => self.cursor_row = self.cursor_row.saturating_sub(param(params, 0, 1)),
            'B' => {
                self.cursor_row = (self.cursor_row + param(params, 0, 1)).min(self.rows - 1);
            }
            'C' => {
                self.cursor_col = (self.cursor_col + param(params, 0, 1)).min(self.cols - 1);
            }
            'D' => self.cursor_col = self.cursor_col.saturating_sub(param(params, 0, 1)),
            'G' => self.cursor_col = param(params, 0, 1).saturating_sub(1).min(self.cols - 1),
            'd' => self.cursor_row = param(params, 0, 1).saturating_sub(1).min(self.rows - 1),
            'H' | 'f' => {
                self.cursor_row = param(params, 0, 1).saturating_sub(1).min(self.rows - 1);
                self.cursor_col = param(params, 1, 1).saturating_sub(1).min(self.cols - 1);
            }
            'J' => self.erase_in_display(param(params, 0, 0)),
            'K' => self.erase_in_line(param(params, 0, 0)),
            'S' => self.scroll_up(param(params, 0, 1)),
            'T' => self.scroll_down(param(params, 0, 1)),
            'L' => self.insert_lines(param(params, 0, 1)),
            'M' => self.delete_lines(param(params, 0, 1)),
            '@' => self.insert_chars(param(params, 0, 1)),
            'P' => self.delete_chars(param(params, 0, 1)),
            'X' => self.erase_chars(param(params, 0, 1)),
            'E' => self.next_line(param(params, 0, 1)),
            'F' => self.previous_line(param(params, 0, 1)),
            'm' => self.sgr(params),
            'r' => {
                let top = param(params, 0, 1).saturating_sub(1);
                let bottom = param(params, 1, self.rows)
                    .saturating_sub(1)
                    .min(self.rows - 1);
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    self.cursor_row = top;
                    self.cursor_col = 0;
                }
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, byte: u8) {
        match byte {
            b'7' => self.saved = (self.cursor_row, self.cursor_col),
            b'8' => {
                self.cursor_row = self.saved.0.min(self.rows - 1);
                self.cursor_col = self.saved.1.min(self.cols - 1);
            }
            b'M' => {
                if self.cursor_row == self.scroll_top {
                    for row in (self.scroll_top..self.scroll_bottom).rev() {
                        let next = self.grid[row].clone();
                        self.grid[row + 1] = next;
                    }
                    self.grid[self.scroll_top].fill(Cell::default());
                } else {
                    self.cursor_row = self.cursor_row.saturating_sub(1);
                }
            }
            b'c' => {
                let cols = self.cols;
                let rows = self.rows;
                *self = Screen::new(cols, rows);
            }
            _ => {}
        }
    }
}
