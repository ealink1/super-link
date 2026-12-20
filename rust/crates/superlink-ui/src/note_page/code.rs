use super::*;
use gpui::{HighlightStyle, StyledText};
use std::sync::LazyLock;

// Bounded lexical highlights; nothing in a fenced block is executed or resolved.
static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
    r#"(?im)//[^\n]*|--[^\n]*|\#[^\n]*|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|\b[0-9]+(?:\.[0-9]+)?\b|\b(?:fn|pub|struct|let|mut|mod|impl|use|enum|match|async|await|return|break|continue|if|then|fi|elif|else|for|while|in|of|do|done|const|var|def|function|func|class|new|import|export|from|as|try|except|catch|true|false|none|null|self|select|insert|delete|update|into|where|group|by|order|join|and|or|not|limit|on|create|table|drop|values|set|case|when|end|echo|exit)\b"#
).expect("valid code tokens")
});

pub(super) fn styled(text: &str, theme: Theme) -> StyledText {
    let spans = TOKEN.find_iter(text).take(12000).map(|m| {
        let color = match m.as_str().as_bytes()[0] {
            b'#' | b'/' | b'-' => theme.muted,
            b'"' | b'\'' => theme.success,
            b'0'..=b'9' => theme.warning_text,
            _ => theme.accent,
        };
        (
            m.range(),
            HighlightStyle {
                color: Some(color),
                ..Default::default()
            },
        )
    });
    StyledText::new(text.to_string()).with_highlights(spans)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multilingual_tokens_preserve_strings() {
        let tokens = TOKEN
            .find_iter("SELECT '中文' -- test\nlet x = 42")
            .map(|m| m.as_str())
            .collect::<Vec<_>>();
        assert_eq!(tokens, ["SELECT", "'中文'", "-- test", "let", "42"]);
    }
}
