//! 文本展示辅助。连接名等用户输入没有长度上限，展示时按字符数截断。

/// 双击选词时字符的归类。中文与西文分开，双击中文不会连带相邻的英文，
/// 反之亦然。
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordClass {
    Word,
    Cjk,
    Other,
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x11FF      // Hangul Jamo
            | 0x3040..=0x30FF // Hiragana + Katakana
            | 0x3400..=0x4DBF // CJK 扩展 A
            | 0x4E00..=0x9FFF // CJK 统一表意文字
            | 0xAC00..=0xD7AF // Hangul 音节
            | 0xF900..=0xFAFF // CJK 兼容表意文字
            | 0x20000..=0x2FA1F // CJK 扩展 B 及以上
    )
}

fn word_class(c: char) -> WordClass {
    if is_cjk(c) {
        WordClass::Cjk
    } else if c.is_alphanumeric() || matches!(c, '_' | '$' | '.') {
        WordClass::Word
    } else {
        WordClass::Other
    }
}

/// `offset` 处单词的字节范围。
///
/// 光标落在单词字符上时选该词；落在分隔符上时选左侧的词（双击词尾后的
/// 空格、逗号等仍选中刚点过的词），这一行为与 macOS 文本控件一致。
pub fn word_range(text: &str, offset: usize) -> std::ops::Range<usize> {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = chars.partition_point(|(index, _)| *index < offset);
    let class = |index: usize| word_class(chars[index].1);
    let anchor = if at < chars.len() && class(at) != WordClass::Other {
        at
    } else if at > 0 && class(at - 1) != WordClass::Other {
        at - 1
    } else {
        // 两侧都不是单词字符时，向右找第一个词；找不到就返回空范围。
        match (at..chars.len()).find(|&i| class(i) != WordClass::Other) {
            Some(i) => i,
            None => return offset..offset,
        }
    };
    let kind = class(anchor);
    let mut start = anchor;
    while start > 0 && class(start - 1) == kind {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < chars.len() && class(end) == kind {
        end += 1;
    }
    chars[start].0..chars.get(end).map_or(text.len(), |(index, _)| *index)
}

/// 超过 `max_chars` 个字符时截断并追加省略号；未超出则原样返回。
pub fn shorten(text: &str, max_chars: usize) -> String {
    // A tiny cell preview must not reserve the size of a multi-megabyte value.
    let mut result = String::with_capacity(
        text.len()
            .min(max_chars.saturating_mul(4).saturating_add(3)),
    );
    for (index, ch) in text.chars().enumerate() {
        if index == max_chars {
            result.push('…');
            break;
        }
        result.push(ch);
    }
    result
}

/// Ctrl+Arrow moves by word on Windows. Scan only the adjacent text.
pub fn word_step(text: &str, offset: usize, right: bool) -> usize {
    if right {
        let mut chars = text[offset..].char_indices().peekable();
        let Some(&(_, first)) = chars.peek() else {
            return text.len();
        };
        while chars
            .next_if(|(_, c)| word_class(*c) == word_class(first))
            .is_some()
        {}
        chars
            .find(|(_, c)| word_class(*c) != WordClass::Other)
            .map_or(text.len(), |(i, _)| offset + i)
    } else {
        let mut chars = text[..offset].char_indices().rev();
        let Some((mut start, first)) = chars.find(|(_, c)| word_class(*c) != WordClass::Other)
        else {
            return 0;
        };
        for (i, c) in chars {
            if word_class(c) != word_class(first) {
                break;
            }
            start = i;
        }
        start
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_word_motion_respects_utf8_and_spaces() {
        let s = "SQL  笔记 👍";
        assert_eq!(super::word_step(s, 0, true), 5);
        assert_eq!(super::word_step(s, s.len(), false), 5);
        assert_eq!(super::word_step(s, 5, false), 0);
        assert_eq!(super::word_step(s, 5, true), s.len());
    }
    use super::{shorten, word_range};

    #[test]
    fn preview_allocation_is_bounded_by_visible_characters() {
        let text = "汉".repeat(1_000_000);
        let preview = shorten(&text, 32);
        assert_eq!(preview.chars().count(), 33);
        assert!(preview.ends_with('…'));
        assert!(preview.capacity() <= 32 * 4 + 3);
    }

    #[test]
    fn word_range_covers_the_identifier_under_the_cursor() {
        let text = "SELECT * FROM `ott_inf`.`sys_menus` LIMIT 50";
        let offset = text.find("sys_menus").unwrap() + 3;
        // 反引号属于分隔符，双击表名只选中表名本身。
        assert_eq!(&text[word_range(text, offset)], "sys_menus");
    }

    #[test]
    fn word_range_stops_at_spaces_and_punctuation() {
        let text = "a, bc";
        assert_eq!(&text[word_range(text, 0)], "a");
        assert_eq!(&text[word_range(text, 1)], "a");
        assert_eq!(&text[word_range(text, 3)], "bc");
        // 逗号之后的空格两侧都不是单词字符，交给右侧的单词。
        assert_eq!(&text[word_range(text, 2)], "bc");
    }

    #[test]
    fn word_range_skips_leading_separators() {
        let text = "  select 1";
        // 光标落在前导空格里时选右侧第一个词。
        assert_eq!(&text[word_range(text, 0)], "select");
        assert_eq!(&text[word_range(text, 1)], "select");
    }

    #[test]
    fn word_range_clamps_to_text_bounds() {
        let text = "name";
        assert_eq!(&text[word_range(text, 0)], "name");
        assert_eq!(&text[word_range(text, 4)], "name");
        // 纯分隔符文本命中不到单词，返回空范围。
        assert!(word_range("   ", 1).is_empty());
    }

    #[test]
    fn word_range_keeps_qualified_names_together() {
        let text = "select ott.member from t";
        let offset = text.find("member").unwrap();
        assert_eq!(&text[word_range(text, offset)], "ott.member");
    }

    #[test]
    fn word_range_selects_the_right_side_after_a_space() {
        let text = "select name from t";
        // 双击词尾后的空格：按左侧单词处理。
        let space = text.find(" name").unwrap() + 4;
        assert_eq!(&text[word_range(text, space)], "name");
        // 光标直接落在单词起点时选中整词。
        let offset = text.find("name").unwrap();
        assert_eq!(&text[word_range(text, offset)], "name");
    }

    #[test]
    fn word_range_selects_chinese_instead_of_jumping_to_ascii() {
        let text = "地址域名： ott-appdown-test.buzo123.com";
        // 双击中文必须落在中文串本身，不能跳到后面的英文域名。
        let offset = text.find('址').unwrap();
        assert_eq!(&text[word_range(text, offset)], "地址域名");
        // 双击英文仍然只选英文（连字符按分隔符处理，维持原有行为）。
        let host = text.find("appdown").unwrap();
        assert_eq!(&text[word_range(text, host)], "appdown");
    }

    #[test]
    fn word_range_counts_wide_chars_as_one_column_each() {
        // 中文终点必须落在字符边界上，避免后续 slice panic。
        let text = "中文:)";
        let range = word_range(text, 0);
        assert_eq!(&text[range], "中文");
    }

    #[test]
    fn keeps_short_text() {
        assert_eq!(shorten("本地 MySQL", 22), "本地 MySQL");
    }

    #[test]
    fn keeps_exact_length() {
        assert_eq!(shorten("abcdef", 6), "abcdef");
    }

    #[test]
    fn truncates_long_text() {
        assert_eq!(shorten("abcdefgh", 6), "abcdef…");
    }

    #[test]
    fn counts_characters_not_bytes() {
        assert_eq!(shorten("数据库连接名称超长测试", 4), "数据库连…");
    }
}
