//! Source-based toolbar state and reversible block formatting.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Clone, Copy, Default)]
pub(crate) struct FormattingState {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    fenced: bool,
    blocks: u8,
    enabled: bool,
}
impl FormattingState {
    pub fn active(self, prefix: &str) -> bool {
        match prefix {
            "**" => self.bold,
            "*" => self.italic,
            "~~" => self.strike,
            "`" => self.code,
            "# " => self.blocks & 1 != 0,
            "## " => self.blocks & 2 != 0,
            "### " => self.blocks & 4 != 0,
            "- " => self.blocks & 8 != 0,
            "1. " => self.blocks & 16 != 0,
            "> " => self.blocks & 32 != 0,
            p if p.contains("```") => self.fenced,
            _ => false,
        }
    }
    pub fn disabled(self, prefix: &str, suffix: &str) -> bool {
        !self.enabled || self.fenced && !suffix.is_empty() && !prefix.contains("```")
    }
}
fn paragraph(source: &str, range: &Range<usize>) -> Range<usize> {
    let start = source[..range.start]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let end = source[range.end..]
        .find('\n')
        .map(|i| range.end + i)
        .unwrap_or(source.len());
    start..end
}
fn ordered_prefix(line: &str) -> usize {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && line[digits..].starts_with(". ") {
        digits + 2
    } else {
        0
    }
}
pub(crate) fn state(source: &str, selected: Range<usize>, enabled: bool) -> FormattingState {
    let range = paragraph(source, &selected);
    let text = &source[range.clone()];
    let fenced = source[..selected.start]
        .lines()
        .filter(|l| l.trim_start().starts_with("```"))
        .count()
        % 2
        == 1;
    let mut state = FormattingState {
        fenced,
        enabled,
        ..Default::default()
    };
    for (index, prefix) in ["# ", "## ", "### ", "- ", "1. ", "> "].iter().enumerate() {
        if text.split('\n').all(|line| {
            if *prefix == "1. " {
                ordered_prefix(line) > 0
            } else {
                line.starts_with(prefix)
            }
        }) {
            state.blocks |= 1 << index;
        }
    }
    let mut current = (false, false, false, false);
    let mut stack = Vec::new();
    let mut matching = Vec::new();
    let mut from = selected.start - range.start;
    let to = selected.end - range.start;
    if from == to && from == text.len() && from > 0 {
        from = text[..from].char_indices().next_back().unwrap().0;
    }
    for (event, span) in Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH).into_offset_iter() {
        match event {
            Event::Start(Tag::Strong | Tag::Emphasis | Tag::Strikethrough) => {
                stack.push(current);
                match event {
                    Event::Start(Tag::Strong) => current.0 = true,
                    Event::Start(Tag::Emphasis) => current.1 = true,
                    _ => current.2 = true,
                }
            }
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
                current = stack.pop().unwrap_or_default()
            }
            Event::Text(_) | Event::Code(_)
                if span.start <= from && from < span.end || from < span.end && span.start < to =>
            {
                let mut style = current;
                style.3 = matches!(event, Event::Code(_));
                matching.push(style);
            }
            _ => {}
        }
    }
    if !matching.is_empty() {
        state.bold = matching.iter().all(|s| s.0);
        state.italic = matching.iter().all(|s| s.1);
        state.strike = matching.iter().all(|s| s.2);
        state.code = matching.iter().all(|s| s.3);
    }
    state
}

pub(crate) fn toggle_block(text: &str, prefix: &str) -> String {
    let remove = text.split('\n').all(|line| {
        if prefix == "1. " {
            ordered_prefix(line) > 0
        } else {
            line.starts_with(prefix)
        }
    });
    text.split('\n')
        .enumerate()
        .map(|(index, line)| {
            if remove {
                return if prefix == "1. " {
                    line[ordered_prefix(line)..].into()
                } else {
                    line.strip_prefix(prefix).unwrap_or(line).into()
                };
            }
            let mut line = line;
            if prefix.starts_with('#') {
                let hashes = line.bytes().take_while(|b| *b == b'#').count();
                if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
                    line = &line[hashes + 1..];
                }
            }
            if prefix == "1. " {
                format!("{}. {line}", index + 1)
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) struct Edit {
    pub range: Range<usize>,
    pub replacement: String,
    pub selected: Range<usize>,
}

/// 同行格式的标记字符；链接等非分隔符标记返回 None。
fn marker_char(prefix: &str) -> Option<char> {
    let mut chars = prefix.chars();
    let c = chars.next()?;
    (matches!(c, '*' | '~' | '`') && chars.all(|x| x == c)).then_some(c)
}

/// CommonMark 的分隔符规则把标点与空白当作边界，粗略分类即可。
fn rough_punct(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

fn trailing_run(source: &str, end: usize, ch: char) -> usize {
    source[..end].chars().rev().take_while(|c| *c == ch).count()
}

fn leading_run(source: &str, start: usize, ch: char) -> usize {
    source[start..].chars().take_while(|c| *c == ch).count()
}

/// 切换行内格式。直接贴 `**` 会在标点边界或相邻同格式处失效：
/// CommonMark 要求分隔符紧贴文字，且相邻两个同类标记会并成 `****`。
/// 这里用 CommonMark 的 left/right-flanking 规则决定标记的落脚点：
/// 不满足条件时把边缘的标点、空白移到标记外；紧邻的同格式标记则复用以
/// 避免 `****`。`active` 为真时按取消格式处理，去掉覆盖选区的那层标记。
pub(crate) fn toggle_inline(
    source: &str,
    selected: Range<usize>,
    prefix: &str,
    suffix: &str,
    active: bool,
) -> Edit {
    let start = selected.start.min(source.len());
    let end = selected.end.min(source.len()).max(start);
    let raw = &source[start..end];
    let marker = marker_char(prefix);

    if active && let Some(edit) = remove_inline(source, start, end, prefix, suffix) {
        return edit;
    }

    let unchanged = Edit {
        range: start..end,
        replacement: raw.to_string(),
        selected: start..end,
    };

    // 选中范围已经包住完整标记时按取消格式处理；`**a**` 上点斜体这类
    // 嵌套情形不在此列，交给正常包裹生成 `***a***`。
    if let Some(ch) = marker
        && active
        && raw.len() >= prefix.len() + suffix.len()
        && raw.starts_with(prefix)
        && raw.ends_with(suffix)
    {
        let inner = &raw[prefix.len()..raw.len() - suffix.len()];
        if !inner.is_empty() && !inner.starts_with(ch) && !inner.ends_with(ch) {
            return Edit {
                range: start..end,
                replacement: inner.to_string(),
                selected: start..start + inner.len(),
            };
        }
    }

    let lead = raw.len() - raw.trim_start().len();
    let trail = raw.len() - raw.trim_end().len();
    let mut inner_start = start + lead;
    let mut inner_end = end - trail;

    if marker.is_some() {
        // 开标记必须 left-flanking，收标记必须 right-flanking；
        // 否则解析器会把标记当普通文字（例如 `**Nginx下载地址域名：**ott`）。
        while inner_start < inner_end {
            let prev = source[..inner_start].chars().next_back();
            let next = source[inner_start..].chars().next();
            if left_flanking(prev, next) {
                break;
            }
            inner_start += source[inner_start..]
                .chars()
                .next()
                .map_or(1, char::len_utf8);
        }
        while inner_end > inner_start {
            let prev = source[..inner_end].chars().next_back();
            let next = source[inner_end..].chars().next();
            if right_flanking(prev, next) {
                break;
            }
            let last = source[..inner_end].chars().next_back().unwrap_or(' ');
            inner_end -= last.len_utf8();
        }
    }

    if inner_start >= inner_end {
        return unchanged;
    }

    let mut left_consumed = 0;
    let mut right_consumed = 0;
    let mut kept_prefix = prefix.to_string();
    let mut kept_suffix = suffix.to_string();
    if let Some(ch) = marker {
        // 反引号必须成对且等长，合并相邻标记只对强调/删除线成立。
        if ch != '`' {
            if trailing_run(source, inner_start, ch) == prefix.chars().count() {
                left_consumed = prefix.len();
                kept_prefix.clear();
            }
            if leading_run(source, inner_end, ch) == suffix.chars().count() {
                right_consumed = suffix.len();
                kept_suffix.clear();
            }
        } else {
            // 内容里有反引号时必须用更长的反引号串，并两侧留空格；
            // 否则 CommonMark 会把内容边缘的反引号并入标记。
            let longest = longest_backtick_run(&source[inner_start..inner_end]);
            if longest > 0 {
                kept_prefix = "`".repeat(longest + 1);
                kept_suffix = kept_prefix.clone();
            }
        }
    }

    let outer_start = inner_start - left_consumed;
    let outer_end = inner_end + right_consumed;
    let inner = &source[inner_start..inner_end];
    let fenced = marker == Some('`') && kept_prefix.len() > 1;
    let replacement = if fenced {
        format!("{kept_prefix} {inner} {kept_suffix}")
    } else {
        format!("{kept_prefix}{inner}{kept_suffix}")
    };
    let content_start = outer_start + kept_prefix.len() + usize::from(fenced);
    let selected = content_start..content_start + inner.len();
    Edit {
        range: outer_start..outer_end,
        replacement,
        selected,
    }
}

/// CommonMark：分隔符左侧不能是空白，且要么左侧不是标点，要么右侧是空白
/// 或标点。行首（None）按空白处理。
fn left_flanking(prev: Option<char>, next: Option<char>) -> bool {
    let next_not_space = next.is_some_and(|c| !c.is_whitespace());
    let next_not_punct = next.is_none_or(|c| !rough_punct(c));
    let prev_ws_or_punct = prev.is_none_or(|c| c.is_whitespace() || rough_punct(c));
    next_not_space && (next_not_punct || prev_ws_or_punct)
}

/// CommonMark：分隔符右侧不能是空白，且要么左侧不是标点，要么右侧是空白
/// 或标点。行尾（None）按空白处理。
fn right_flanking(prev: Option<char>, next: Option<char>) -> bool {
    let prev_not_space = prev.is_some_and(|c| !c.is_whitespace());
    let prev_not_punct = prev.is_none_or(|c| !rough_punct(c));
    let next_ws_or_punct = next.is_none_or(|c| c.is_whitespace() || rough_punct(c));
    prev_not_space && (prev_not_punct || next_ws_or_punct)
}

/// 去掉一层现有行内标记：选区自身包含完整标记就去标记；否则找到包住
/// 选区的那对标记（空选区落在加粗文字中间也适用）。找不到返回 None。
fn remove_inline(
    source: &str,
    start: usize,
    end: usize,
    prefix: &str,
    suffix: &str,
) -> Option<Edit> {
    if end - start >= prefix.len() + suffix.len()
        && source[start..end].starts_with(prefix)
        && source[start..end].ends_with(suffix)
    {
        let inner = &source[start + prefix.len()..end - suffix.len()];
        if !inner.is_empty() {
            return Some(Edit {
                range: start..end,
                replacement: inner.to_string(),
                selected: start..start + inner.len(),
            });
        }
    }
    let left = source[..start].rfind(prefix)?;
    let right = start + source[start..].find(suffix)?;
    if left + prefix.len() > start || right + suffix.len() < end {
        return None;
    }
    let inner = &source[left + prefix.len()..right];
    if inner.is_empty() {
        return None;
    }
    Some(Edit {
        range: left..right + suffix.len(),
        replacement: inner.to_string(),
        selected: left..left + inner.len(),
    })
}

fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0;
    let mut current = 0;
    for c in text.chars() {
        if c == '`' {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

/// 施加一次编辑，返回新文本，供测试和调用方复用。
pub(crate) fn apply(source: &str, edit: &Edit) -> String {
    format!(
        "{}{}{}",
        &source[..edit.range.start],
        edit.replacement,
        &source[edit.range.end..]
    )
}

/// 块级格式作用于选区所在的整段（或多个段落），不展开标记。
pub(crate) fn toggle_block_edit(source: &str, selected: Range<usize>, prefix: &str) -> Edit {
    let mut range = selected;
    range.start = source[..range.start]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    range.end = source[range.end..]
        .find('\n')
        .map(|i| range.end + i)
        .unwrap_or(source.len());
    let replacement = toggle_block(&source[range.clone()], prefix);
    let selected = range.start..range.start + replacement.len();
    Edit {
        range,
        replacement,
        selected,
    }
}

pub(crate) fn toggle_fence(source: &str, selected: Range<usize>) -> Edit {
    let mut start = 0;
    let mut opening = None;
    for line in source.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            if let Some((from, body)) = opening.take() {
                if selected.start >= body && selected.end <= start {
                    let body_text = &source[body..start];
                    let mut replacement = body_text
                        .strip_suffix('\n')
                        .unwrap_or(body_text)
                        .to_string();
                    if line.ends_with('\n') {
                        replacement.push('\n');
                    }
                    let cursor = from + selected.start.saturating_sub(body).min(replacement.len());
                    let end = from + selected.end.saturating_sub(body).min(replacement.len());
                    return Edit {
                        range: from..start + line.len(),
                        replacement,
                        selected: cursor..end,
                    };
                }
            } else {
                opening = Some((start, start + line.len()));
            }
        }
        start += line.len();
    }
    let range = paragraph(source, &selected);
    let replacement = format!("```\n{}\n```", &source[range.clone()]);
    Edit {
        selected: selected.start + 4..selected.end + 4,
        range,
        replacement,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::{Event, Options, Parser};

    /// 加粗是否真的生效：解析结果里出现 Strong 起始且没有裸露的 `**`。
    fn renders_strong(text: &str) -> bool {
        let mut strong = false;
        let mut plain = false;
        for event in Parser::new(text) {
            match event {
                Event::Start(Tag::Strong) => strong = true,
                Event::Text(t) if t.contains("**") => plain = true,
                _ => {}
            }
        }
        strong && !plain
    }

    fn wrap(source: &str, selected: Range<usize>, prefix: &str, suffix: &str) -> String {
        apply(
            source,
            &toggle_inline(source, selected, prefix, suffix, false),
        )
    }

    #[test]
    fn bold_wrapped_around_chinese_punctuation_still_renders() {
        let text = "地址域名： ott-appdown-test";
        // 只选中「地址域名」，右侧是空格再接英文：直接贴 ** 会被当作非分隔符。
        let out = wrap(text, 0..12, "**", "**");
        assert_eq!(out, "**地址域名**： ott-appdown-test");
        assert!(renders_strong(&out));
    }

    #[test]
    fn bold_around_selection_ending_in_punctuation() {
        let text = "密码：ftptest777.";
        let out = wrap(text, 0..text.len(), "**", "**");
        // 冒号、句点本身不是字母，留在标记内也能解析。
        assert_eq!(out, "**密码：ftptest777.**");
        assert!(renders_strong(&out));
    }

    #[test]
    fn adjacent_bold_does_not_produce_four_asterisks() {
        let text = "**a**b";
        // 选中紧随已加粗片段的 b，复用左侧已有的 **，不应生成 ****。
        let out = wrap(text, 5..6, "**", "**");
        assert_eq!(out, "**ab**");
        assert!(renders_strong(&out));
    }

    #[test]
    fn leading_space_is_kept_outside_the_marker() {
        let out = wrap("  abc", 0..5, "**", "**");
        assert_eq!(out, "  **abc**");
    }

    #[test]
    fn italic_inside_bold_produces_triple_marker() {
        let text = "**a**";
        let out = wrap(text, 2..3, "*", "*");
        assert_eq!(out, "***a***");
    }

    #[test]
    fn removing_bold_leaves_plain_text() {
        let text = "**中文**";
        let edit = toggle_inline(text, 0..text.len(), "**", "**", true);
        assert_eq!(apply(text, &edit), "中文");
    }

    #[test]
    fn caret_inside_bold_removal_strips_surrounding_markers() {
        let text = "前**中文**后";
        let caret = "前**".len() + 3;
        let edit = toggle_inline(text, caret..caret, "**", "**", true);
        assert_eq!(apply(text, &edit), "前中文后");
    }

    #[test]
    fn empty_selection_outside_any_word_is_not_wrapped() {
        // toggle_inline 本身不负责扩大范围，空选区直接原样返回。
        let text = "abc";
        let edit = toggle_inline(text, 1..1, "**", "**", false);
        assert_eq!(apply(text, &edit), text);
    }

    #[test]
    fn code_span_with_backticks_gets_longer_fence() {
        let text = "`b`";
        let edit = toggle_inline(text, 0..text.len(), "`", "`", false);
        let out = apply(text, &edit);
        let inline = Parser::new(&out)
            .any(|event| matches!(event, Event::Code(code) if code.as_ref() == "`b`"));
        assert!(inline, "code span lost in {out:?}");
    }

    #[test]
    fn link_wraps_without_touching_flanking_rules() {
        let text = "文档";
        let out = wrap(text, 0..text.len(), "[", "](https://)");
        assert_eq!(out, "[文档](https://)");
        // 链接标记不参与分隔符规则，相邻字母不应被误挪。
        let text = "a b";
        let out = wrap(text, 2..3, "[", "](https://)");
        assert_eq!(out, "a [b](https://)");
    }

    /// 选中以全角冒号结尾的片段并加粗：右侧紧跟字母时也必须生效。
    #[test]
    fn bold_before_colon_and_ascii_text_renders() {
        let text = "Nginx下载地址域名：ott-appdown-test";
        let end = text.find('：').unwrap() + '：'.len_utf8();
        let out = wrap(text, 0..end, "**", "**");
        assert!(renders_strong(&out), "{out}");
        // 冒号被移到标记外，后续英文不受影响。
        assert_eq!(out, "**Nginx下载地址域名**：ott-appdown-test");
    }

    #[test]
    fn strikethrough_selection_applies_and_cancels() {
        let text = "密码：ftptest777.";
        let out = wrap(text, 0..9, "~~", "~~");
        let mut struck = false;
        for event in Parser::new_ext(&out, Options::ENABLE_STRIKETHROUGH) {
            if matches!(event, Event::Start(Tag::Strikethrough)) {
                struck = true;
            }
        }
        assert!(struck, "{out}");
        // 再点一次取消。
        let start = out.find("~~").unwrap();
        let end = out.rfind("~~").unwrap() + 2;
        let edit = toggle_inline(&out, start..end, "~~", "~~", true);
        assert_eq!(apply(&out, &edit), text);
    }

    #[test]
    fn selecting_a_fragment_inside_bold_then_italic_keeps_the_outer_bold() {
        // 光标选在已加粗片段的中间，点斜体：外层 `**` 必须保留。
        let text = "**FTP服务器地址域名**：x";
        let start = text.find("地址域名").unwrap();
        let end = start + "地址域名".len();
        let out = apply(text, &toggle_inline(text, start..end, "*", "*", false));
        let mut strong = false;
        let mut emphasis = false;
        for event in Parser::new(&out) {
            match event {
                Event::Start(Tag::Strong) => strong = true,
                Event::Start(Tag::Emphasis) => emphasis = true,
                _ => {}
            }
        }
        assert!(strong && emphasis, "{out}");
    }

    #[test]
    fn block_formats_apply_to_the_whole_paragraph() {
        let text = "第一行\n第二行";
        let edit = toggle_block_edit(text, 0..0, "# ");
        // 默认只作用于光标所在段落（这里的第一行）。
        assert_eq!(apply(text, &edit), "# 第一行\n第二行");
        // 跨行选区覆盖两段时一起加标题。
        let edit = toggle_block_edit(text, 0..text.len(), "# ");
        assert_eq!(apply(text, &edit), "# 第一行\n# 第二行");
    }
    #[test]
    fn toolbar_tracks_nested_styles_and_disables_inline_actions_in_fences() {
        let text = "***中文***";
        let s = state(text, 3..6, true);
        assert!(s.active("**") && s.active("*"));
        let s = state("```sql\n文字\n```", 7..7, true);
        assert!(s.active("\n```\n") && s.disabled("**", "**"));
    }
    #[test]
    fn headings_switch_level_and_numbering_round_trips() {
        assert_eq!(toggle_block("## 中文", "# "), "# 中文");
        let numbered = toggle_block("甲\n乙", "1. ");
        assert_eq!(numbered, "1. 甲\n2. 乙");
        assert_eq!(toggle_block(&numbered, "1. "), "甲\n乙");
    }
    #[test]
    fn fenced_block_toggle_keeps_source_selection() {
        let edit = toggle_fence("中文", 0..6);
        assert_eq!(edit.replacement, "```\n中文\n```");
        assert_eq!(edit.selected, 4..10);
        let undo = toggle_fence(&edit.replacement, edit.selected);
        assert_eq!(undo.replacement, "中文");
        assert_eq!(undo.selected, 0..6);
    }
    #[test]
    fn removing_a_fence_preserves_the_following_paragraph() {
        let source = "```sql\n中\n```\nafter";
        let edit = toggle_fence(source, 7..10);
        assert_eq!(
            format!(
                "{}{}{}",
                &source[..edit.range.start],
                edit.replacement,
                &source[edit.range.end..]
            ),
            "中\nafter"
        );
    }
}
