use super::*;

/// Replace only the CREATE TABLE target; never rewrite defaults or references.
pub(super) fn retarget(ddl: &str, target: &str) -> Result<String> {
    let mut rest = ddl.trim_start();
    if !word(&mut rest, "CREATE") {
        return invalid();
    }
    if word(&mut rest, "OR") && !word(&mut rest, "REPLACE") {
        return invalid();
    }
    word(&mut rest, "TEMPORARY");
    if !word(&mut rest, "TABLE") {
        return invalid();
    }
    if word(&mut rest, "IF") && (!word(&mut rest, "NOT") || !word(&mut rest, "EXISTS")) {
        return invalid();
    }
    rest = rest.trim_start();
    let start = ddl.len() - rest.len();
    let mut end = start + name_part(rest)?;
    loop {
        let suffix = ddl[end..].trim_start();
        if let Some(after_dot) = suffix.strip_prefix('.') {
            let next = after_dot.trim_start();
            end = ddl.len() - next.len() + name_part(next)?;
        } else {
            break;
        }
    }
    Ok(format!("{}{target}{}", &ddl[..start], &ddl[end..]))
}
fn word(rest: &mut &str, wanted: &str) -> bool {
    let trimmed = rest.trim_start();
    let end = trimmed
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    if !trimmed[..end].eq_ignore_ascii_case(wanted) {
        return false;
    }
    *rest = &trimmed[end..];
    true
}
fn name_part(text: &str) -> Result<usize> {
    let mut chars = text.char_indices().peekable();
    let Some((_, first)) = chars.next() else {
        return invalid();
    };
    if matches!(first, '`' | '"' | '[') {
        let close = if first == '[' { ']' } else { first };
        while let Some((at, ch)) = chars.next() {
            if ch == close {
                if chars.peek().is_some_and(|(_, ch)| *ch == close) {
                    chars.next();
                } else {
                    return Ok(at + ch.len_utf8());
                }
            }
        }
        invalid()
    } else {
        let end = text
            .char_indices()
            .find(|(_, ch)| ch.is_whitespace() || matches!(ch, '.' | '(' | ';'))
            .map(|(at, _)| at)
            .unwrap_or(text.len());
        if end == 0 { invalid() } else { Ok(end) }
    }
}
fn invalid<T>() -> Result<T> {
    Err(FileError::invalid(
        "无法安全转换建表语句的目标名称，请启用数据库上下文或检查驱动返回的 DDL",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qualified_create_target_is_replaced_without_touching_body() {
        let ddl = "CREATE TABLE IF NOT EXISTS `old db` . `a``b` (id INT, value TEXT DEFAULT 'old db.a', FOREIGN KEY(id) REFERENCES `other`.`t`(id))";
        let expected = "CREATE TABLE IF NOT EXISTS `target` (id INT, value TEXT DEFAULT 'old db.a', FOREIGN KEY(id) REFERENCES `other`.`t`(id))";
        assert_eq!(retarget(ddl, "`target`").unwrap(), expected);
        assert_eq!(
            retarget("create table db.表(x int)", "`表`").unwrap(),
            "create table `表`(x int)"
        );
        assert!(retarget("CREATE TABLE `unterminated (x int)", "`x`").is_err());
        assert!(retarget("CREATE VIEW v AS SELECT 1", "`x`").is_err());
    }
}
