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
        let column = line
            .index_for_x(position.x - bounds.left())
            .unwrap_or(line.len());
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
        let mut selected = Vec::new();
        for row in from.0..=to.0 {
            let (text, _) = self.screen.document_row(row);
            let start = if row == from.0 {
                from.1.min(text.len())
            } else {
                0
            };
            let end = if row == to.0 {
                to.1.min(text.len())
            } else {
                text.len()
            };
            if text.is_char_boundary(start) && text.is_char_boundary(end) && start <= end {
                selected.push(text[start..end].trim_end().to_string());
            }
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(selected.join("\n")));
    }
    pub(super) fn selection_quads(
        &self,
        lines: &[ShapedLine],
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
                    from.1.min(line.len())
                } else {
                    0
                };
                let end = if absolute == to.0 {
                    to.1.min(line.len())
                } else {
                    line.len()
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
}
