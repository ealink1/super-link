use super::Screen;

impl Screen {
    /// Selection columns are UTF-8 byte indices from the rendered lines.
    pub fn selected_text(&self, from: (usize, usize), to: (usize, usize)) -> String {
        let mut result = String::new();
        for index in from.0..=to.0 {
            let line = if index < self.scrollback.len() {
                self.scrollback.get(index)
            } else {
                self.grid.get(index - self.scrollback.len())
            };
            let Some(line) = line else { break };
            let mut text = String::with_capacity(line.len());
            for cell in line.iter() {
                if !cell.continuation && !cell.wrap_padding {
                    text.push(cell.ch);
                    text.push_str(&cell.combining);
                }
            }
            let start = if index == from.0 {
                from.1.min(text.len())
            } else {
                0
            };
            let end = if index == to.0 {
                to.1.min(text.len())
            } else {
                text.len()
            };
            let Some(part) = text.get(start..end) else {
                return String::new();
            };
            if index < to.0 && line.last().is_some_and(|cell| cell.wrap) {
                result.push_str(part);
            } else {
                result.push_str(part.trim_end_matches(' '));
                if index < to.0 {
                    result.push('\n');
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::Screen;

    #[test]
    fn copy_joins_soft_wraps_only_and_preserves_spaces() {
        let mut s = Screen::new(6, 6);
        s.feed(&mut vte::Parser::new(), b"echo  test\r\nnext");
        assert_eq!(s.selected_text((0, 0), (2, 4)), "echo  test\nnext");
    }

    #[test]
    fn wide_wrap_reflows_and_copies_without_losing_text() {
        for width in [5, 6] {
            let mut screen = Screen::new(width, 6);
            screen.feed(&mut vte::Parser::new(), "中文命令".as_bytes());
            assert_eq!(screen.selected_text((0, 0), (1, 100)), "中文命令");
            screen.resize(12, 6);
            assert_eq!(screen.row(0).0.trim_end(), "中文命令");
            assert!(screen.selected_text((0, 1), (0, 5)).is_empty());
        }
    }
}
