use super::*;
use superlink_sql::TokenKind;

fn occurrence(text: &str, term: &str, selected: Range<usize>, back: bool) -> Option<Range<usize>> {
    if term.is_empty() {
        return None;
    }
    let start = if back {
        text[..selected.start]
            .rfind(term)
            .or_else(|| text.rfind(term))
    } else {
        text[selected.end..]
            .find(term)
            .map(|i| i + selected.end)
            .or_else(|| text.find(term))
    }?;
    Some(start..start + term.len())
}

fn replace_all(text: &str, term: &str, to: &str) -> Option<(String, usize)> {
    if term.is_empty() {
        return None;
    }
    let count = text.matches(term).count();
    let len = (text.len() - term.len() * count).checked_add(to.len().checked_mul(count)?)?;
    (len <= 8 * 1024 * 1024).then(|| (text.replace(term, to), count))
}

// Only break existing whitespace at clause boundaries. Never re-case identifiers.
fn layout(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = String::new();
    let mut depth = 0usize;
    let mut previous = String::new();
    let mut line_comment = false;
    let mut bracketed = false;
    for token in tokenize(text) {
        // Some dialects recognize # comments and [quoted identifiers]. The
        // display lexer does not classify either, so avoid splitting inside.
        if token.text == "#" {
            line_comment = true
        }
        if line_comment && token.text.contains('\n') {
            line_comment = false
        }
        if !line_comment && token.text == "[" {
            bracketed = true
        }
        if token.text == "]" {
            bracketed = false
        }
        if token.text.trim().is_empty() {
            space.push_str(&token.text);
            continue;
        }
        let word = token.text.to_ascii_uppercase();
        let split = token.kind == TokenKind::Keyword
            && match word.as_str() {
                "FROM" | "WHERE" | "HAVING" | "GROUP" | "ORDER" | "LIMIT" | "OFFSET" | "UNION"
                | "RETURNING" | "VALUES" | "SET" | "LEFT" | "RIGHT" | "INNER" | "FULL"
                | "CROSS" => true,
                "JOIN" => !matches!(
                    previous.as_str(),
                    "LEFT" | "RIGHT" | "INNER" | "OUTER" | "FULL" | "CROSS"
                ),
                "SELECT" => matches!(previous.as_str(), "UNION" | "ALL" | ";"),
                _ => false,
            };
        if split
            && !bracketed
            && !line_comment
            && depth == 0
            && !out.is_empty()
            && !space.is_empty()
            && !space.contains(['\n', '\r'])
        {
            out.push('\n');
        } else {
            out.push_str(&space)
        }
        space.clear();
        match word.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push_str(&token.text);
        previous = word;
    }
    out + &space
}

fn comment(text: &str) -> String {
    let remove = text
        .lines()
        .filter(|s| !s.trim().is_empty())
        .all(|s| s.trim_start().starts_with("--"));
    text.split('\n')
        .map(|line| {
            let body = line.trim_start();
            if body.is_empty() {
                return line.to_owned();
            }
            let indent = &line[..line.len() - body.len()];
            if remove {
                let rest = &body[2..];
                format!("{indent}{}", rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                format!("{indent}-- {body}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl SqlTextEditor {
    pub(crate) fn selected_text(&self) -> &str {
        &self.content[self.selected_range.clone()]
    }

    fn reveal(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.close_completion(cx);
        self.selected_range = range;
        self.selection_reversed = false;
        self.ensure_caret_visible();
        self.blink.reset();
        cx.notify();
    }

    fn change(&mut self, range: Range<usize>, value: &str, select: bool, cx: &mut Context<Self>) {
        if self.content[range.clone()] == *value {
            return;
        }
        self.record_edit();
        let end = range.start + value.len();
        self.content =
            (self.content[..range.start].to_owned() + value + &self.content[range.end..]).into();
        self.rebuild();
        self.reveal(if select { range.start..end } else { end..end }, cx);
        self.emit_change(cx);
    }

    pub(crate) fn search_sql(
        &mut self,
        term: &str,
        to: Option<&str>,
        all: bool,
        back: bool,
        cx: &mut Context<Self>,
    ) -> String {
        if term.is_empty() {
            return "请输入查找内容".into();
        }
        if self.marked_range.is_some() || !self.enabled {
            return "当前无法编辑".into();
        }
        if let Some(value) = to {
            if all {
                let Some((next, count)) = replace_all(&self.content, term, value) else {
                    return "替换结果超过 8 MiB".into();
                };
                self.change(0..self.content.len(), &next, false, cx);
                return format!("已替换 {count} 处");
            }
            if self.selected_text() == term {
                self.change(self.selected_range.clone(), value, false, cx);
            }
        }
        if let Some(range) = occurrence(&self.content, term, self.selected_range.clone(), back) {
            self.reveal(range, cx);
            format!("共 {} 处", self.content.matches(term).count())
        } else {
            "无匹配".into()
        }
    }

    pub(crate) fn transform_sql(&mut self, comments: bool, cx: &mut Context<Self>) {
        if !self.enabled || self.marked_range.is_some() {
            return;
        }
        let mut range = self.selected_range.clone();
        let select = !range.is_empty();
        let old = self.cursor_offset();
        if comments {
            if select && self.content[..range.end].ends_with('\n') {
                range.end -= 1
            }
            range.start = self.content[..range.start].rfind('\n').map_or(0, |i| i + 1);
            range.end += self.content[range.end..]
                .find('\n')
                .unwrap_or(self.content.len() - range.end);
        } else if !select {
            range = 0..self.content.len()
        }
        let source = &self.content[range.clone()];
        let value = if comments {
            comment(source)
        } else {
            layout(source)
        };
        let mut caret = if comments {
            old.saturating_add(value.len())
                .saturating_sub(source.len())
                .max(range.start)
        } else {
            old.min(value.len())
        };
        let base = range.start;
        while !value.is_char_boundary(caret - base) {
            caret -= 1;
        }
        self.change(range, &value, select, cx);
        if !select {
            self.reveal(caret..caret, cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_wrap() {
        assert_eq!(occurrence("中a中", "中", 4..7, false), Some(0..3));
        assert_eq!(occurrence("中a中", "中", 0..3, true), Some(4..7));
        assert!(occurrence("中", "", 0..0, true).is_none());
    }
    #[test]
    fn bounded_replacement() {
        assert_eq!(replace_all("中a中", "中", ""), Some(("a".into(), 2)));
        assert!(replace_all(&"a".repeat(4096), "a", &"b".repeat(4096)).is_none());
    }
    #[test]
    fn reversible_comments() {
        let s = "  select 1\n\n  from 表";
        assert_eq!(comment(&comment(s)), s);
    }
    #[test]
    fn preserve_dialect_quotes_and_comments() {
        let s = "select [my from table] from data # where deleted\nlimit 5";
        assert_eq!(
            layout(s),
            "select [my from table]\nfrom data # where deleted\nlimit 5"
        );
    }
    #[test]
    fn literals_and_subqueries() {
        let s = "select 'a from b', $$ where $$, (select c from t) from 表 left join b on true where x=1 -- from here";
        let expected = "select 'a from b', $$ where $$, (select c from t)\nfrom 表\nleft join b on true\nwhere x=1 -- from here";
        assert_eq!(layout(s), expected);
        assert_eq!(layout(expected), expected);
    }
}
