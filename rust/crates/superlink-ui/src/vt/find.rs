use super::Screen;

type Position = (usize, usize);
type Hit = (Position, Position);

impl Screen {
    /// Search a logical line at a time. Store only the current line and the
    /// first/last candidate for wraparound, even on highly repetitive output.
    pub fn find_text(&self, needle: &str, after: Option<Position>, reverse: bool) -> Option<Hit> {
        if needle.is_empty() || needle.contains(['\r', '\n']) {
            return None;
        }
        let mut line = String::new();
        let mut starts = Vec::new();
        let mut fallback = None;
        let mut previous = None;
        let end = self.scrollback.len() + self.rows;
        let first = self.scrollback.len() - self.scrollback_len();
        for row in first..end {
            let cells = if row < self.scrollback.len() {
                &self.scrollback[row]
            } else {
                &self.grid[row - self.scrollback.len()]
            };
            starts.push((line.len(), row));
            for cell in cells.iter() {
                if !cell.continuation && !cell.wrap_padding {
                    line.push(cell.ch);
                    line.push_str(&cell.combining);
                }
            }
            if row + 1 < end && cells.last().is_some_and(|cell| cell.wrap) {
                continue;
            }
            let position = |byte: usize, end: bool| {
                let i =
                    starts.partition_point(|&(start, _)| start < byte || (!end && start == byte));
                let (base, row) = starts[i - 1];
                (row, byte - base)
            };
            for (index, _) in line.trim_end_matches(' ').match_indices(needle) {
                let hit = (position(index, false), position(index + needle.len(), true));
                if reverse {
                    fallback = Some(hit);
                    if after.is_none_or(|anchor| hit.0 < anchor) {
                        previous = Some(hit);
                    }
                } else {
                    fallback.get_or_insert(hit);
                    if after.is_none_or(|anchor| hit.0 > anchor) {
                        return Some(hit);
                    }
                }
            }
            line.clear();
            starts.clear();
        }
        previous.or(fallback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_across_soft_wraps_and_history_in_both_directions() {
        let mut s = Screen::new(5, 2);
        s.feed(
            &mut vte::Parser::new(),
            "中文字符\r\n中文字符\r\nend".as_bytes(),
        );
        let first = s.find_text("文字符", None, false).unwrap();
        assert_eq!(s.selected_text(first.0, first.1), "文字符");
        let second = s.find_text("文字符", Some(first.0), false).unwrap();
        assert!(second.0 > first.0);
        assert_eq!(s.find_text("文字符", Some(second.0), false), Some(first));
        assert_eq!(s.find_text("文字符", Some(first.0), true), Some(second));
        assert_eq!(s.find_text("文字符", Some(second.0), true), Some(first));
        assert_eq!(s.find_text("符中", None, false), None);
        assert_eq!(s.find_text("", None, false), None);
    }

    #[test]
    fn find_respects_row_edges_and_alternate_screen() {
        let mut s = Screen::new(4, 2);
        let mut parser = vte::Parser::new();
        s.feed(&mut parser, b"abcdabcd\r\nnext");
        assert_eq!(s.find_text("abcd", None, false), Some(((0, 0), (0, 4))));
        assert_eq!(s.find_text("abcd", None, true), Some(((1, 0), (1, 4))));
        s.feed(&mut parser, b"\x1b[?1049hview");
        assert_eq!(s.find_text("abcd", None, false), None);
        assert!(s.find_text("view", None, false).is_some());
    }
}
