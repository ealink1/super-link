use super::*;
use std::borrow::Cow;
use superlink_files::dialect::quote_identifier;
type Result<T> = superlink_files::error::Result<T>;

#[derive(Default)]
pub(super) struct Inspection {
    pub count: usize,
    pub destructive: usize,
    pub gtid: usize,
    pub database: Option<String>,
    pub bootstrap: bool,
    pub requires_file_scope: bool,
}

fn mysql(dialect: &str) -> bool {
    matches!(
        dialect,
        "mysql" | "mariadb" | "oceanbase" | "goldendb" | "starrocks" | "diros" | "sphinx" | "tidb"
    )
}

fn effective(sql: &str) -> &str {
    sql.strip_prefix("/*!")
        .and_then(|s| s.strip_suffix("*/"))
        .map(|s| s.trim_start_matches(|c: char| c.is_ascii_digit()).trim())
        .unwrap_or(sql)
}

fn gtid(sql: &str) -> bool {
    let sql = effective(sql);
    if !sql.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("SET")) {
        return false;
    }
    let Some((lhs, _)) = sql.split_once('=') else {
        return false;
    };
    let name = lhs
        .chars()
        .filter(|c| !c.is_whitespace())
        .take(48)
        .collect::<String>()
        .to_ascii_uppercase();
    matches!(
        name.trim_end_matches(':'),
        "SET@@GLOBAL.GTID_PURGED" | "SETGLOBALGTID_PURGED"
    )
}

pub(super) fn reset_sql(version: &str) -> Result<&'static str> {
    let mut parts = version.split('.');
    let major = parts.next().and_then(|v| v.parse::<u32>().ok());
    let minor = parts.next().and_then(|v| v.parse::<u32>().ok());
    match (major, minor) {
        (Some(major), Some(minor)) if !version.to_lowercase().contains("mariadb") => {
            Ok(if (major, minor) >= (8, 4) {
                "RESET BINARY LOGS AND GTIDS"
            } else {
                "RESET MASTER"
            })
        }
        _ => Err(FileError::invalid("无法确定 MySQL 版本，未重置 GTID")),
    }
}

fn database(sql: &str) -> Result<Option<String>> {
    let sql = sql.trim_start();
    let mut words = sql.split_whitespace();
    let Some(first) = words.next() else {
        return Ok(None);
    };
    let mut rest = sql[first.len()..].trim();
    if first.eq_ignore_ascii_case("create") {
        if !words
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("database"))
        {
            return Ok(None);
        }
        rest = rest[8..].trim();
        if rest
            .get(..13)
            .is_some_and(|p| p.eq_ignore_ascii_case("if not exists"))
        {
            rest = rest[13..].trim();
        }
    } else if !first.eq_ignore_ascii_case("use") {
        return Ok(None);
    }
    let rest = if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '`' | '"' | '[')) {
        let end = if quote == '[' { ']' } else { quote };
        let mut chars = rest.char_indices().skip(1).peekable();
        let mut pos = None;
        while let Some((i, c)) = chars.next() {
            if c == end {
                if chars.peek().is_some_and(|(_, next)| *next == end) {
                    chars.next();
                } else {
                    pos = Some(i + 1);
                    break;
                }
            }
        }
        &rest[..pos.ok_or_else(|| FileError::invalid("数据库名称缺少结束引号"))?]
    } else {
        rest.split_whitespace().next().unwrap_or("")
    };
    let parts = superlink_sql::identifier::parse_catalog_path(rest)
        .map_err(|_| FileError::invalid("无效的数据库名称"))?;
    if parts.len() != 1 {
        return Err(FileError::invalid("无法识别数据库名称"));
    }
    Ok(parts.into_iter().next())
}

impl Inspection {
    pub fn inspect(&mut self, dialect: &str, sql: &str) -> Result<()> {
        self.count += 1;
        let sql = effective(sql);
        let mut words = sql.split_whitespace();
        let first = words.next().unwrap_or("").to_ascii_uppercase();
        let second = words.next().unwrap_or("");
        if first.starts_with(['\\', '.', ':', '@'])
            || matches!(
                first.as_str(),
                "SOURCE" | "SYSTEM" | "SPOOL" | "PROMPT" | "HOST" | "DELIMITER"
            )
            || (first == "COPY"
                && sql
                    .split_whitespace()
                    .any(|w| w.eq_ignore_ascii_case("stdin")))
        {
            return Err(FileError::invalid(
                "包含客户端专用命令或 COPY FROM STDIN，请先转换为普通 SQL",
            ));
        }
        if matches!(
            first.as_str(),
            "DROP" | "TRUNCATE" | "DELETE" | "REPLACE" | "ALTER"
        ) {
            self.destructive += 1;
        }
        if dialect == "mysql" && gtid(sql) {
            self.gtid += 1;
        }
        if (mysql(dialect) || matches!(dialect, "clickhouse" | "sqlserver" | "hive" | "tdengine"))
            && let Some(name) = database(sql)?
        {
            self.bootstrap |= self.count == 1 && first == "CREATE" && mysql(dialect);
            if self.database.as_ref().is_some_and(|old| old != &name) {
                self.requires_file_scope = true;
            }
            self.database = Some(name);
        }
        if first == "DROP" && second.eq_ignore_ascii_case("database") {
            self.requires_file_scope = true;
        }
        Ok(())
    }
}

pub(super) fn prepare<'a>(plan: &ScriptPlan, sql: &'a str) -> Result<Option<Cow<'a, str>>> {
    let dialect = plan.profile.sql_dialect();
    if mysql(dialect) && plan.options.skip_gtid && gtid(sql) {
        return Ok(None);
    }
    if plan.options.use_file_database {
        return Ok(Some(Cow::Borrowed(sql)));
    }
    let Some(source) = &plan.file_database else {
        return Ok(Some(Cow::Borrowed(sql)));
    };
    let target = quote_identifier(dialect, &plan.scope)?;
    if database(effective(sql))?.is_some() {
        if effective(sql)
            .split_whitespace()
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("use"))
        {
            return Ok(Some(Cow::Owned(format!("USE {target}"))));
        }
        return Ok(None);
    }
    if source == &plan.scope || !mysql(dialect) {
        return Ok(Some(Cow::Borrowed(sql)));
    }
    Ok(Some(requalify(sql, source, &target)))
}

// Rewrite only complete schema identifiers before a dot. Quoted data, including
// escaped apostrophes and backticks embedded in INSERT values, stays verbatim.
fn requalify<'a>(sql: &'a str, source: &str, target: &str) -> Cow<'a, str> {
    let bytes = sql.as_bytes();
    let (mut i, mut last) = (0, 0);
    let mut out = String::new();
    let quoted = format!("`{}`", source.replace('`', "``"));
    while i < bytes.len() {
        let start = i;
        let b = bytes[i];
        i += 1;
        if matches!(b, b'\'' | b'"' | b'`') {
            while i < bytes.len() {
                let c = bytes[i];
                i += 1;
                if c == b'\\' && b != b'`' {
                    i = (i + 1).min(bytes.len());
                } else if c == b {
                    if bytes.get(i) == Some(&b) {
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            if b != b'`' || sql[start..i] != quoted {
                continue;
            }
        } else if ident(b) {
            while i < bytes.len() && ident(bytes[i]) {
                i += 1;
            }
            if &sql[start..i] != source {
                continue;
            }
        } else {
            continue;
        }
        if sql[i..].trim_start().starts_with('.') {
            out.push_str(&sql[last..start]);
            out.push_str(target);
            last = i;
        }
    }
    if last == 0 {
        Cow::Borrowed(sql)
    } else {
        out.push_str(&sql[last..]);
        Cow::Owned(out)
    }
}
fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') || b >= 128
}

pub(super) fn error_kind(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    for (needle, description) in [
        ("already exists", "对象已存在"),
        ("duplicate", "重复键或对象"),
        ("unique", "唯一约束冲突"),
        ("foreign key", "外键约束失败"),
        ("syntax", "SQL 语法错误"),
        ("no such table", "目标表不存在"),
        ("doesn't exist", "目标对象不存在"),
        ("not null", "非空约束失败"),
        ("denied", "权限不足"),
        ("timeout", "执行超时"),
        ("incomplete input", "SQL 语句不完整"),
        ("locked", "数据库已锁定"),
    ] {
        if lower.contains(needle) {
            return description;
        }
    }
    "数据库执行失败，请检查语句、权限及连接"
}
