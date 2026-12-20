use super::*;
/// 终端双击断词：字母数字与常见路径/令牌符号连成一个词，引号和空白作为分隔。
fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric()
        || matches!(
            ch,
            '_' | '-' | '.' | '/' | '~' | '@' | ':' | '+' | '=' | '%' | '&' | '?' | '\\'
        )
}

fn word_range(text: &str, column: usize) -> Option<(usize, usize)> {
    if text.is_empty() {
        return None;
    }
    let column = column.min(text.len());
    let (start, ch) = text
        .char_indices()
        .find(|(start, ch)| column >= *start && column < start + ch.len_utf8())
        .or_else(|| text.char_indices().last())?;
    if !is_word_char(ch) {
        return None;
    }
    let mut start = start;
    while let Some((index, previous)) = text[..start].char_indices().next_back() {
        if is_word_char(previous) {
            start = index;
        } else {
            break;
        }
    }
    let mut end = start + ch.len_utf8();
    while let Some(next) = text[end..].chars().next() {
        if is_word_char(next) {
            end += next.len_utf8();
        } else {
            break;
        }
    }
    Some((start, end))
}

impl TerminalPage {
    fn selection_position(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        let bounds = self.screen_bounds?;
        let row = typography::row_at(
            position.y - bounds.top(),
            self.screen_line_height,
            self.screen.rows(),
        );
        let line = self.screen_lines.get(row)?;
        let column = line.index_for_x(position.x - bounds.left());
        // 选区使用文档绝对行号，滚动后仍锚定原来的文本，并可随滚轮延伸。
        Some((self.screen.absolute_row(row, self.scroll_offset), column))
    }
    pub(super) fn start_selection(
        &mut self,
        position: gpui::Point<Pixels>,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self.selection_position(position) else {
            return;
        };
        if click_count >= 2 {
            let (text, _) = self.screen.document_row(position.0);
            if let Some((start, end)) = word_range(&text, position.1) {
                self.selection = Some(((position.0, start), (position.0, end)));
                self.selecting_text = false;
                cx.notify();
                return;
            }
        }
        self.selection = Some((position, position));
        self.selecting_text = true;
        cx.notify();
    }
    pub(super) fn extend_selection(
        &mut self,
        position: gpui::Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let (Some(position), Some((anchor, _))) =
            (self.selection_position(position), self.selection)
        {
            self.selection = Some((anchor, position));
            cx.notify();
        }
    }
    pub(super) fn copy_selection(&self, cx: &mut Context<Self>) {
        let Some((a, b)) = self.selection else {
            return;
        };
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        if from == to {
            return;
        }
        let text = self.screen.selected_text(from, to);
        if !text.is_empty() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        }
    }
    pub(super) fn selection_quads(
        &self,
        lines: &[std::rc::Rc<RenderedLine>],
        bounds: Bounds<Pixels>,
        height: Pixels,
    ) -> Vec<PaintQuad> {
        let Some((a, b)) = self.selection else {
            return Vec::new();
        };
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        lines
            .iter()
            .enumerate()
            .filter_map(|(row, line)| {
                let absolute = self.screen.absolute_row(row, self.scroll_offset);
                if absolute < from.0 || absolute > to.0 {
                    return None;
                }
                let start = if absolute == from.0 {
                    from.1.min(line.bytes)
                } else {
                    0
                };
                let end = if absolute == to.0 {
                    to.1.min(line.bytes)
                } else {
                    line.bytes
                };
                let left = line.x_for_index(start);
                let right = line.x_for_index(end);
                if right <= left {
                    return None;
                }
                Some(fill(
                    Bounds::new(
                        point(bounds.left() + left, bounds.top() + height * row as f32),
                        size(right - left, height),
                    ),
                    self.theme.accent.opacity(0.2),
                ))
            })
            .collect()
    }
}

type Selection = ((usize, usize), (usize, usize));

/// Absolute row indices move only when the oldest rows leave the document.
pub(super) struct OutputAnchor {
    pub(super) scrolled: usize,
    history: usize,
    alternate: bool,
}

impl OutputAnchor {
    pub(super) fn capture(screen: &Screen) -> Self {
        Self {
            scrolled: screen.lines_scrolled(),
            history: screen.absolute_row(0, 0),
            alternate: screen.alternate_screen(),
        }
    }
    pub(super) fn update(&self, screen: &Screen, ((a, x), (b, y)): Selection) -> Option<Selection> {
        if self.alternate != screen.alternate_screen() {
            return None;
        }
        let grown = screen.lines_scrolled().checked_sub(self.scrolled)?;
        let removed = (self.history + grown).saturating_sub(screen.absolute_row(0, 0));
        Some(((a.checked_sub(removed)?, x), (b.checked_sub(removed)?, y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_words_split_on_quotes_and_whitespace() {
        let line = r#""ServerPrivateKey": "Ls0tLS1abc-DEF_12==","#;
        let key = line.find("ServerPrivateKey").unwrap();
        assert_eq!(
            word_range(line, key + 3).map(|(a, b)| &line[a..b]),
            Some("ServerPrivateKey")
        );
        let token = line.find("Ls0t").unwrap();
        assert_eq!(
            word_range(line, token + 2).map(|(a, b)| &line[a..b]),
            Some("Ls0tLS1abc-DEF_12==")
        );
        assert_eq!(word_range(line, line.find(' ').unwrap()), None);
        assert_eq!(word_range(line, line.find('"').unwrap()), None);
    }

    #[test]
    fn double_click_keeps_paths_and_joined_columns_together() {
        let line = "kaifa@kaifaserver:~/otc/core/api$ ";
        assert_eq!(
            word_range(line, 4).map(|(a, b)| &line[a..b]),
            Some("kaifa@kaifaserver:~/otc/core/api")
        );
        assert_eq!(word_range(line, line.len() - 1), None);
    }
    #[test]
    fn selection_follows_output_and_expires_with_history() {
        let mut screen = Screen::new(10, 2);
        let mut parser = vte::Parser::new();
        screen.feed(&mut parser, &vec![b'\n'; crate::vt::SCROLLBACK_LIMIT + 2]);
        screen.feed(&mut parser, b"abc");
        let selected = screen.find_text("abc", None, false).unwrap();
        let anchor = OutputAnchor::capture(&screen);
        screen.feed(&mut parser, b"\r\n123\r\n456");
        let (a, b) = anchor.update(&screen, selected).unwrap();
        assert_eq!(screen.selected_text(a, b), "abc");
        assert_eq!(anchor.update(&screen, ((0, 0), (0, 1))), None);
        screen.feed(&mut parser, b"\x1b[?1049h");
        assert_eq!(anchor.update(&screen, selected), None);
    }
}
