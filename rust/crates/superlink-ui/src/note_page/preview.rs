use super::*;
use chrono::Datelike;
#[path = "markdown_preview.rs"]
mod markdown_preview;
pub(super) use markdown_preview::markdown_blocks;

/// 摘要最多向前扫描的行数：长文档不必为了第一行可见内容解析全文。
const SNIPPET_LINES: usize = 40;

pub(super) fn trimmed(body: &str) -> String {
    if body.len() > PREVIEW_BYTES {
        let cut = floor_boundary(body, PREVIEW_BYTES);
        format!("{}…", &body[..cut])
    } else {
        body.to_string()
    }
}

fn floor_boundary(text: &str, limit: usize) -> usize {
    (0..=limit.min(text.len()))
        .rev()
        .find(|offset| text.is_char_boundary(*offset))
        .unwrap_or(0)
}

/// 去掉一行里的 Markdown 标记，只留文字。
///
/// 侧栏摘要只需要「看起来像正文」，所以这里不追求完整语法：行内强调、
/// 行内代码、链接目标、图片前缀和转义符都去掉，`[文档](url)` 只留文档。
/// 词中间的单个下划线（`foo_bar`）不是强调，保留原样。
fn plain_inline(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '\\' => match chars.peek().copied() {
                Some((_, next)) if next.is_ascii_punctuation() => {
                    out.push(next);
                    chars.next();
                }
                _ => out.push(ch),
            },
            '!' if line[index + 1..].starts_with('[') => {}
            '*' | '~' | '`' => {}
            '_' => {
                let prev = out.chars().next_back();
                let next = line[index + 1..].chars().next();
                let isolated = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
                if isolated(prev) || isolated(next) || next == Some('_') {
                    continue;
                }
                out.push('_');
            }
            '[' => {}
            ']' if line[index + 1..].starts_with('(') => {
                // 跳过 `(目标)`，括号可以嵌套，按深度匹配。
                let mut depth = 0usize;
                for (_, inner) in chars.by_ref() {
                    match inner {
                        '(' => depth += 1,
                        ')' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            '<' => match line[index..].find('>') {
                // 自动链接 `<https://…>` 保留地址，其余 HTML 标签整体跳过。
                Some(end) => {
                    let inner = &line[index + 1..index + end];
                    if inner.starts_with("http") {
                        out.push_str(inner);
                    }
                    for _ in 0..line[index..=index + end].chars().count() - 1 {
                        chars.next();
                    }
                }
                None => out.push(ch),
            },
            _ => out.push(ch),
        }
    }
    out
}

/// 侧栏摘要：第一段有内容的文字，已去掉 Markdown 标记并按字符数截断。
pub(super) fn snippet(body: &str, limit: usize) -> String {
    for line in body.lines().take(SNIPPET_LINES) {
        let line = line.trim();
        if line.is_empty() || line.starts_with("```") {
            continue;
        }
        let line = line.trim_start_matches(['#', '>', '-', '*', '+']).trim();
        if line.is_empty() || line.chars().all(|c| c == '-' || c == '=' || c == '*') {
            continue;
        }
        let text = plain_inline(line);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        return text.chars().take(limit).collect();
    }
    String::new()
}

/// 列表里的时间：今天显示时刻，今年显示月/日，更早显示年月日。
pub(super) fn stamp(note: &Note) -> String {
    let Some(time) = note.updated_at else {
        return String::new();
    };
    let local = time.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    match local.date_naive() {
        date if date == today => local.format("%H:%M").to_string(),
        date if date.year() == today.year() => local.format("%m/%d").to_string(),
        _ => local.format("%y/%m/%d").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn snippet_drops_inline_markup() {
        assert_eq!(
            snippet("# **FTP服务器地址域名： ott-ftp-test.buzo123.com**", 80),
            "FTP服务器地址域名： ott-ftp-test.buzo123.com"
        );
        assert_eq!(
            snippet("下***载地址***前缀： /app/", 80),
            "下载地址前缀： /app/"
        );
        assert_eq!(snippet("~~废弃~~ 说明", 80), "废弃 说明");
        assert_eq!(snippet("`ftpuser` 账号", 80), "ftpuser 账号");
    }

    #[test]
    fn snippet_keeps_link_text_and_autolinks() {
        assert_eq!(
            snippet("[文档](https://example.invalid/a(b)) 说明", 80),
            "文档 说明"
        );
        assert_eq!(
            snippet("见 <https://example.invalid/>", 80),
            "见 https://example.invalid/"
        );
    }

    #[test]
    fn snippet_skips_fences_blank_lines_and_rules() {
        assert_eq!(snippet("\n```sql\nselect 1;\n```\n正文", 80), "select 1;");
        assert_eq!(snippet("---\n\n  正文  ", 80), "正文");
        assert_eq!(snippet("", 80), "");
        assert_eq!(snippet("   \n\n", 80), "");
    }

    #[test]
    fn snippet_keeps_intra_word_underscores_and_escapes() {
        assert_eq!(snippet("foo_bar 与 \\*星号\\*", 80), "foo_bar 与 *星号*");
    }

    #[test]
    fn snippet_truncates_by_characters() {
        let text = snippet("一二三四五六七八九十", 4);
        assert_eq!(text, "一二三四");
        assert_eq!(text.chars().count(), 4);
    }

    #[test]
    fn stamp_is_empty_without_a_timestamp() {
        assert_eq!(stamp(&Note::default()), "");
        let old = Note {
            updated_at: Some(Utc.with_ymd_and_hms(2020, 3, 4, 5, 6, 7).unwrap()),
            ..Default::default()
        };
        assert_eq!(stamp(&old), "20/03/04");
    }

    #[test]
    fn trimmed_cuts_on_a_char_boundary() {
        let body = "中".repeat(PREVIEW_BYTES);
        let cut = trimmed(&body);
        assert!(cut.ends_with('…'));
        assert!(body.starts_with(cut.trim_end_matches('…')));
    }
}
