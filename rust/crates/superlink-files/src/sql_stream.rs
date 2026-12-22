//! Streaming statement splitter for SQL documents.
//!
//! Statements are emitted one at a time, so memory is proportional to a single
//! statement rather than to the whole file. Strings, dollar-quoted bodies,
//! quoted identifiers and comments are respected for each supported dialect.

use std::io::{self, BufRead, BufReader, Read};

pub mod external;
use sha2::{Digest, Sha256};

use crate::cancel::{Cancellation, check};
use crate::error::{FileError, Result};

const INVALID_TEXT: &str = "SQL 文件必须是 UTF-8 文本，且不能包含 NUL 字符";
const UNCLOSED: &str = "SQL 文件包含未闭合的字符串或注释";
const EXECUTABLE_COMMENT: &str = "暂不支持 MySQL 可执行注释，请使用普通 SQL 语句";
const UNCLOSED_STRING: &str = "SQL 字符串未闭合";

/// Lexer behaviour derived from the SQL dialect.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanOptions {
    /// Treats a leading hash as a line comment (MySQL family).
    pub hash_comments: bool,
    /// Treats a backslash inside a string as an escape (MySQL family).
    pub backslash_escapes: bool,
    /// Recognises dollar-quoted strings (PostgreSQL family).
    pub dollar_quotes: bool,
}

/// Maps a dialect name onto the lexer options it needs.
pub fn options_for_dialect(dialect: &str) -> ScanOptions {
    let normalized = normalize_dialect(dialect);
    let mut options = ScanOptions {
        backslash_escapes: matches!(
            normalized.as_str(),
            "mysql"
                | "mariadb"
                | "oceanbase"
                | "diros"
                | "starrocks"
                | "goldendb"
                | "sphinx"
                | "tidb"
        ),
        ..ScanOptions::default()
    };
    if normalized.is_empty() {
        options.hash_comments = true;
        options.dollar_quotes = true;
        return options;
    }
    match normalized.as_str() {
        "mysql" | "mariadb" | "oceanbase" | "diros" | "starrocks" | "goldendb" | "sphinx"
        | "tidb" | "clickhouse" => options.hash_comments = true,
        "postgres" | "opengauss" | "gaussdb" | "kingbase" | "highgo" | "vastbase" => {
            options.dollar_quotes = true;
        }
        _ => {}
    }
    options
}

fn normalize_dialect(dialect: &str) -> String {
    let normalized = dialect.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "postgresql" | "pg" | "pq" | "pgx" => "postgres".to_string(),
        "doris" => "diros".to_string(),
        "open_gauss" | "open-gauss" => "opengauss".to_string(),
        "gauss_db" | "gauss-db" => "gaussdb".to_string(),
        "kingbase8" | "kingbasees" | "kingbasev8" => "kingbase".to_string(),
        "greatdb" | "gdb" => "goldendb".to_string(),
        _ => normalized,
    }
}

/// Emits every statement found in the input and returns the SHA-256 of the file.
pub fn statements<F>(
    cancel: &dyn Cancellation,
    input: impl Read,
    dialect: &str,
    use_statement: F,
) -> Result<String>
where
    F: FnMut(&str, u64) -> Result<()>,
{
    let mut hasher = Sha256::new();
    let source = Source {
        reader: BufReader::with_capacity(64 << 10, input),
        hasher: Some(&mut hasher),
        offset: 0,
    };
    scan(cancel, source, dialect, false, use_statement)?;
    Ok(hex::encode(hasher.finalize()))
}

/// The editor already owns the entire text. Borrow it directly and apply the
/// same scanner and byte offsets without allocating a file buffer or digest.
pub fn text_statements(
    cancel: &dyn Cancellation,
    input: &str,
    dialect: &str,
    use_statement: impl FnMut(&str, u64) -> Result<()>,
) -> Result<()> {
    let source = Source {
        reader: input.as_bytes(),
        hasher: None,
        offset: 0,
    };
    scan(cancel, source, dialect, false, use_statement)
}

fn scan<R: BufRead>(
    cancel: &dyn Cancellation,
    mut source: Source<'_, R>,
    dialect: &str,
    external: bool,
    mut use_statement: impl FnMut(&str, u64) -> Result<()>,
) -> Result<()> {
    let options = options_for_dialect(dialect);
    let sqlserver = normalize_dialect(dialect) == "sqlserver";
    let sqlite = external && normalize_dialect(dialect) == "sqlite";
    let mut trigger_body = None;
    let mysql = options.hash_comments;
    let mut state = LexState::default();
    let mut previous = 0u8;
    let mut delimiter = vec![b';'];
    let mut directive = false;
    let mut conditional = false;
    let mut last_check = 0;
    let mut line_start = 0;

    loop {
        if state.statement.len() > 64 << 20 {
            return Err(FileError::invalid("单条 SQL 超过 64 MiB"));
        }
        if source.offset == 0 || source.offset - last_check >= 4096 {
            last_check = source.offset;
            check(cancel)?;
        }
        let Some(byte) = source.next_byte()? else {
            break;
        };
        let look = source.reader.fill_buf()?;
        let next = look.first().copied();
        let second = look.get(1).copied();

        if external && conditional {
            state.statement.push(byte);
            if byte == b'*' && next == Some(b'/') {
                source.next_byte()?;
                state.statement.push(b'/');
                conditional = false;
            }
            continue;
        }
        if state.consume(byte, next, &mut source)? {
            continue;
        }

        if external && mysql {
            if directive {
                if byte == b'\n' || byte == b'\r' {
                    delimiter = external::directive(&state.statement)?
                        .ok_or_else(|| FileError::invalid("无效的 DELIMITER 指令"))?;
                    state.statement.clear();
                    directive = false;
                } else {
                    state.statement.push(byte);
                }
                continue;
            }
            if byte.is_ascii_whitespace()
                && state.statement.len() >= 9
                && state.statement[state.statement.len() - 9..].eq_ignore_ascii_case(b"delimiter")
                && state
                    .statement
                    .trim_ascii()
                    .eq_ignore_ascii_case(b"delimiter")
            {
                directive = true;
                state.statement.push(byte);
                continue;
            }
            if delimiter != b";"
                && byte == *delimiter.last().unwrap()
                && state.statement.ends_with(&delimiter[..delimiter.len() - 1])
            {
                state
                    .statement
                    .truncate(state.statement.len() + 1 - delimiter.len());
                state.emit(source.offset, &mut use_statement)?;
                continue;
            }
        }
        if external && sqlserver && byte == b'\n' {
            if state.statement[line_start..]
                .trim_ascii()
                .eq_ignore_ascii_case(b"GO")
            {
                state.statement.truncate(line_start);
                state.emit(source.offset, &mut use_statement)?;
                line_start = 0;
                continue;
            }
            line_start = state.statement.len() + 1;
        }
        if byte == b'-' && next == Some(b'-') && (!mysql || second.is_none_or(|b| b <= b' ')) {
            source.next_byte()?;
            state.line_comment = true;
            state.statement.push(b' ');
            continue;
        }
        if mysql && byte == b'#' {
            state.line_comment = true;
            state.statement.push(b' ');
            continue;
        }
        if byte == b'/' && next == Some(b'*') {
            source.next_byte()?;
            let executable = source.reader.fill_buf()?.first() == Some(&b'!');
            if external && mysql && executable {
                conditional = true;
                state.statement.extend_from_slice(b"/*");
                continue;
            }
            if executable {
                return Err(FileError::invalid(EXECUTABLE_COMMENT));
            }
            state.depth = 1;
            state.statement.push(b' ');
            continue;
        }
        if byte == b';' && delimiter == b";" {
            if sqlite {
                if let Some(start) = trigger_body {
                    if !state.statement[start..]
                        .trim_ascii()
                        .eq_ignore_ascii_case(b"END")
                    {
                        state.statement.push(byte);
                        trigger_body = Some(state.statement.len());
                        continue;
                    }
                    trigger_body = None;
                } else if external::sqlite_trigger(&state.statement) {
                    state.statement.push(byte);
                    trigger_body = Some(state.statement.len());
                    continue;
                }
            }
            line_start = 0;
            state.emit(source.offset, &mut use_statement)?;
            continue;
        }
        if byte == b'\'' || byte == b'"' || byte == b'\x60' {
            state.quote = byte;
            state.escaped_quote = options.backslash_escapes
                || (byte == b'\''
                    && options.dollar_quotes
                    && (previous == b'e' || previous == b'E'));
        }
        if byte == b'[' && sqlserver {
            state.quote = b']';
        }
        if byte == b'$' && options.dollar_quotes {
            state.open_dollar(&mut source)?;
            previous = byte;
            continue;
        }
        state.statement.push(byte);
        previous = byte;
    }
    if directive && external::directive(&state.statement)?.is_some() {
        state.statement.clear();
        directive = false;
    }
    if let Some(start) = trigger_body
        && !state.statement[start..]
            .trim_ascii()
            .eq_ignore_ascii_case(b"END")
    {
        return Err(FileError::invalid("SQLite 触发器缺少 END"));
    }
    if conditional || directive {
        return Err(FileError::invalid(UNCLOSED));
    }
    if delimiter != b";" && !state.statement.trim_ascii().is_empty() {
        return Err(FileError::invalid("缺少 DELIMITER 结束标记"));
    }
    if external
        && sqlserver
        && state.statement[line_start..]
            .trim_ascii()
            .eq_ignore_ascii_case(b"GO")
    {
        state.statement.truncate(line_start);
    }
    state.finish(source.offset, &mut use_statement)
}

struct Source<'a, R> {
    reader: R,
    hasher: Option<&'a mut Sha256>,
    offset: u64,
}

impl<R: BufRead> Source<'_, R> {
    fn next_byte(&mut self) -> io::Result<Option<u8>> {
        let buffer = self.reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(None);
        }
        let byte = buffer[0];
        self.reader.consume(1);
        if let Some(hasher) = &mut self.hasher {
            hasher.update([byte]);
        }
        self.offset += 1;
        Ok(Some(byte))
    }
}

#[derive(Default)]
struct LexState {
    statement: Vec<u8>,
    quote: u8,
    dollar: Vec<u8>,
    dollar_start: usize,
    depth: usize,
    line_comment: bool,
    escaped_quote: bool,
}

impl LexState {
    fn consume<R: BufRead>(
        &mut self,
        byte: u8,
        next: Option<u8>,
        source: &mut Source<'_, R>,
    ) -> Result<bool> {
        if self.line_comment {
            if byte == b'\n' {
                self.line_comment = false;
                self.statement.push(b' ');
            }
            return Ok(true);
        }
        if self.depth > 0 {
            if byte == b'/' && next == Some(b'*') {
                source.next_byte()?;
                self.depth += 1;
            }
            if byte == b'*' && next == Some(b'/') {
                source.next_byte()?;
                self.depth -= 1;
                if self.depth == 0 {
                    self.statement.push(b' ');
                }
            }
            return Ok(true);
        }
        if !self.dollar.is_empty() {
            self.statement.push(byte);
            if byte == b'$' && self.statement[self.dollar_start..].ends_with(&self.dollar) {
                self.dollar.clear();
            }
            return Ok(true);
        }
        if self.quote != 0 {
            self.statement.push(byte);
            if byte == b'\\' && self.escaped_quote && self.quote != b'\x60' && self.quote != b']' {
                return match source.next_byte()? {
                    Some(escaped) => {
                        self.statement.push(escaped);
                        Ok(true)
                    }
                    None => Err(FileError::invalid(UNCLOSED_STRING)),
                };
            }
            if byte == self.quote {
                if next == Some(self.quote) {
                    if let Some(consumed) = source.next_byte()? {
                        self.statement.push(consumed);
                    }
                } else {
                    self.quote = 0;
                }
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn open_dollar<R: BufRead>(&mut self, source: &mut Source<'_, R>) -> Result<()> {
        let start = self.statement.len();
        self.statement.push(b'$');
        while let Some(byte) = source.reader.fill_buf()?.first().copied() {
            if byte == b'$' {
                source.next_byte()?;
                self.statement.push(byte);
                self.dollar.extend_from_slice(&self.statement[start..]);
                self.dollar_start = self.statement.len();
                break;
            }
            if !(byte == b'_'
                || byte.is_ascii_alphabetic()
                || (self.statement.len() > start + 1 && byte.is_ascii_digit()))
            {
                break;
            }
            if self.statement.len() - start > 4096 {
                return Err(FileError::invalid("SQL 美元引用标签过长"));
            }
            source.next_byte()?;
            self.statement.push(byte);
        }
        Ok(())
    }

    fn emit<F>(&mut self, offset: u64, use_statement: &mut F) -> Result<()>
    where
        F: FnMut(&str, u64) -> Result<()>,
    {
        let raw = std::mem::take(&mut self.statement);
        let text = String::from_utf8(raw).map_err(|_| FileError::invalid(INVALID_TEXT))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text).trim();
        if text.is_empty() {
            return Ok(());
        }
        if text.contains('\0') {
            return Err(FileError::invalid(INVALID_TEXT));
        }
        use_statement(text, offset)
    }

    fn finish<F>(&mut self, offset: u64, use_statement: &mut F) -> Result<()>
    where
        F: FnMut(&str, u64) -> Result<()>,
    {
        if self.quote != 0 || !self.dollar.is_empty() || self.depth != 0 {
            return Err(FileError::invalid(UNCLOSED));
        }
        self.emit(offset, use_statement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cancel::{CancelFlag, NeverCancelled};

    #[test]
    fn borrowed_and_file_sql_have_the_same_statements_and_offsets() {
        for (dialect, sql) in [
            (
                "postgres",
                "\u{feff}SELECT $a1$汉字; $; $a1$, $$b;c$$; SELECT 1",
            ),
            ("mysql", "# skip;\n SELECT `x;y`, 'z;z'; -- skip\n SELECT 2"),
            (
                "sqlserver",
                "SELECT [a;b], 'a'';b'; /* nested /* ; */ */ SELECT 3;",
            ),
            ("sqlite", "SELECT '😀;'; -- end\n SELECT 42"),
        ] {
            let mut file = Vec::new();
            let digest = statements(&NeverCancelled, sql.as_bytes(), dialect, |s, n| {
                file.push((s.to_owned(), n));
                Ok(())
            })
            .unwrap();
            assert_eq!(digest, hex::encode(Sha256::digest(sql.as_bytes())));
            let mut borrowed = Vec::new();
            text_statements(&NeverCancelled, sql, dialect, |s, n| {
                borrowed.push((s.to_owned(), n));
                Ok(())
            })
            .unwrap();
            assert_eq!(file, borrowed);
            assert_eq!(borrowed.len(), 2);
        }
    }

    #[test]
    fn editor_scans_across_file_buffer_boundaries_and_rejects_invalid_input() {
        let text = format!("{}/* ; */ SELECT 1;", " ".repeat(65535));
        let mut seen = vec![];
        text_statements(&NeverCancelled, &text, "sqlite", |sql, _| {
            seen.push(sql.to_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, ["SELECT 1"]);
        for malformed in [
            "SELECT '",
            "/*! invalid */",
            "SELECT \0",
            "SELECT $tag$body",
        ] {
            assert!(
                text_statements(&NeverCancelled, malformed, "postgres", |_, _| Ok(())).is_err()
            );
        }
        let flag = CancelFlag::new();
        flag.cancel();
        assert!(text_statements(&flag, "SELECT 1", "sqlite", |_, _| Ok(())).is_err());
    }
}
