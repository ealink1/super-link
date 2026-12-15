//! 检查约束的差异 DDL。

use crate::design::DesignCheck;
use crate::error::{SqlError, SqlResult};
use crate::identifier::{object_name, quote_identifier};
use crate::model::Object;

const MAX_CHECKS: usize = 256;

/// 校验草稿检查约束并生成 ALTER 语句；改动的约束整体重命名重建。
pub fn check_diff(
    kind: &str,
    object: &Object,
    before: &[DesignCheck],
    draft: &[DesignCheck],
) -> SqlResult<Vec<String>> {
    if draft.len() > MAX_CHECKS {
        return Err(SqlError::new("检查约束数量超过 256"));
    }
    let supports = matches!(kind, "mysql" | "postgres");
    if !supports
        && draft
            .iter()
            .any(|check| before.iter().all(|old| old.name != check.name))
    {
        return Err(SqlError::new("该数据源不支持新增检查约束"));
    }
    for check in draft {
        validate(check)?;
    }
    let table = object_name(kind, object)?;
    let mut statements = Vec::new();
    for old in before {
        let next = draft.iter().find(|check| {
            check.original.as_deref() == Some(old.name.as_str())
                || (check.original.is_none() && check.name == old.name)
        });
        if next.is_some_and(|check| same_check(old, check)) {
            continue;
        }
        statements.push(drop_statement(kind, &table, &old.name)?);
    }
    for check in draft {
        let unchanged = check.original.as_deref().is_some_and(|name| {
            before
                .iter()
                .find(|old| old.name == name)
                .is_some_and(|old| same_check(old, check))
        });
        if unchanged {
            continue;
        }
        statements.push(add_statement(kind, &table, check)?);
    }
    Ok(statements)
}

pub(crate) fn inline_check(kind: &str, check: &DesignCheck) -> SqlResult<String> {
    validate(check)?;
    let expression = check.expression.trim();
    if expression.contains(';')
        || expression.contains("--")
        || expression.contains("/*")
        || (kind == "mysql" && expression.contains('#'))
    {
        return Err(SqlError::new("检查约束只能包含单个表达式"));
    }
    Ok(format!(
        "CONSTRAINT {} CHECK ({expression})",
        quote_identifier(kind, check.name.trim())?
    ))
}

fn same_check(old: &DesignCheck, next: &DesignCheck) -> bool {
    old.name == next.name && normalize(&old.expression) == normalize(&next.expression)
}

fn normalize(expression: &str) -> String {
    expression
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '(' || c == ')')
        .to_ascii_lowercase()
}

fn validate(check: &DesignCheck) -> SqlResult<()> {
    let name = check.name.trim();
    if name.is_empty() {
        return Err(SqlError::new("检查约束名不能为空"));
    }
    if name.len() > 64
        || !name
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
    {
        return Err(SqlError::new(
            "检查约束名需以字母或下划线开头，且不超过 64 字符",
        ));
    }
    let expression = check.expression.trim();
    if expression.is_empty() || expression.len() > 4096 {
        return Err(SqlError::new("检查约束表达式不能为空且不超过 4096 字符"));
    }
    if !balanced(expression) {
        return Err(SqlError::new("检查约束表达式括号不匹配"));
    }
    Ok(())
}

/// 只允许括号配平的表达式，且拒绝注释符号。
fn balanced(expression: &str) -> bool {
    let mut depth = 0i32;
    let mut quote = false;
    for c in expression.chars() {
        match c {
            '\'' => quote = !quote,
            '(' if !quote => depth += 1,
            ')' if !quote => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0 && !quote
}

fn drop_statement(kind: &str, table: &str, name: &str) -> SqlResult<String> {
    let quoted = quote_identifier(kind, name)?;
    if kind == "mysql" {
        Ok(format!("ALTER TABLE {table} DROP CHECK {quoted}"))
    } else {
        Ok(format!("ALTER TABLE {table} DROP CONSTRAINT {quoted}"))
    }
}

fn add_statement(kind: &str, table: &str, check: &DesignCheck) -> SqlResult<String> {
    let quoted = quote_identifier(kind, check.name.trim())?;
    Ok(format!(
        "ALTER TABLE {table} ADD CONSTRAINT {quoted} CHECK ({})",
        check.expression.trim()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object() -> Object {
        Object {
            name: "items".into(),
            ..Default::default()
        }
    }

    fn check(name: &str, expression: &str) -> DesignCheck {
        DesignCheck {
            original: Some(name.into()),
            name: name.into(),
            expression: expression.into(),
        }
    }

    #[test]
    fn unchanged_checks_emit_nothing() {
        let before = vec![check("ck_qty", "qty > 0")];
        assert!(
            check_diff("mysql", &object(), &before, &before)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn changed_check_drops_then_adds() {
        let before = vec![check("ck_qty", "qty > 0")];
        let draft = vec![check("ck_qty", "qty >= 1")];
        let statements = check_diff("postgres", &object(), &before, &draft).unwrap();
        assert_eq!(
            statements,
            vec![
                "ALTER TABLE \"items\" DROP CONSTRAINT \"ck_qty\"".to_string(),
                "ALTER TABLE \"items\" ADD CONSTRAINT \"ck_qty\" CHECK (qty >= 1)".to_string(),
            ]
        );
    }

    #[test]
    fn mysql_drops_checks_with_drop_check() {
        let before = vec![check("ck_qty", "qty > 0")];
        let statements = check_diff("mysql", &object(), &before, &[]).unwrap();
        assert_eq!(statements, vec!["ALTER TABLE `items` DROP CHECK `ck_qty`"]);
    }

    #[test]
    fn rejects_unbalanced_expressions_and_sqlite_additions() {
        let draft = vec![check("ck", "(qty > 0")];
        assert!(check_diff("mysql", &object(), &[], &draft).is_err());
        let draft = vec![check("ck", "qty > 0")];
        assert!(check_diff("sqlite", &object(), &[], &draft).is_err());
    }
}
