//! 表选项（引擎/字符集/排序规则）的差异 DDL。

use crate::design::TableOptions;
use crate::error::{SqlError, SqlResult};
use crate::identifier::object_name;
use crate::model::Object;

/// 只有 MySQL 能在 ALTER TABLE 里改表选项；其它方言只在值变化时报错。
pub fn option_diff(
    kind: &str,
    object: &Object,
    before: &TableOptions,
    draft: &TableOptions,
) -> SqlResult<Vec<String>> {
    let changed = engine(before) != engine(draft)
        || charset(before) != charset(draft)
        || collation(before) != collation(draft);
    if !changed {
        return Ok(Vec::new());
    }
    if kind != "mysql" {
        return Err(SqlError::new("该数据源不支持修改表选项"));
    }
    let table = object_name(kind, object)?;
    let mut clauses = Vec::new();
    if engine(before) != engine(draft) {
        clauses.push(format!("ENGINE={}", identifier(draft.engine.trim())?));
    }
    if charset(before) != charset(draft) || collation(before) != collation(draft) {
        let collation = draft.collation.trim();
        if !collation.is_empty() {
            clauses.push(format!("COLLATE={}", identifier(collation)?));
        } else if !draft.charset.trim().is_empty() {
            clauses.push(format!(
                "DEFAULT CHARACTER SET {}",
                identifier(draft.charset.trim())?
            ));
        }
    }
    if clauses.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![format!("ALTER TABLE {table} {}", clauses.join(" "))])
}

fn engine(options: &TableOptions) -> String {
    options.engine.trim().to_ascii_uppercase()
}

fn charset(options: &TableOptions) -> String {
    options.charset.trim().to_ascii_lowercase()
}

fn collation(options: &TableOptions) -> String {
    options.collation.trim().to_ascii_lowercase()
}

pub(crate) fn identifier(value: &str) -> SqlResult<&str> {
    if value.is_empty()
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '$'))
    {
        return Err(SqlError::new("表选项值只能使用字母、数字、下划线和连字符"));
    }
    Ok(value)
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

    #[test]
    fn unchanged_options_emit_nothing() {
        let before = TableOptions {
            engine: "InnoDB".into(),
            charset: "utf8mb4".into(),
            collation: "utf8mb4_general_ci".into(),
        };
        assert!(
            option_diff("mysql", &object(), &before, &before)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn charset_change_emits_collate_only() {
        let before = TableOptions {
            engine: "InnoDB".into(),
            charset: "utf8mb4".into(),
            collation: "utf8mb4_general_ci".into(),
        };
        let draft = TableOptions {
            collation: "utf8mb4_0900_ai_ci".into(),
            ..before.clone()
        };
        assert_eq!(
            option_diff("mysql", &object(), &before, &draft).unwrap(),
            vec!["ALTER TABLE `items` COLLATE=utf8mb4_0900_ai_ci"]
        );
    }

    #[test]
    fn engine_and_charset_changes_combine() {
        let before = TableOptions::default();
        let draft = TableOptions {
            engine: "MyISAM".into(),
            charset: "latin1".into(),
            collation: String::new(),
        };
        assert_eq!(
            option_diff("mysql", &object(), &before, &draft).unwrap(),
            vec!["ALTER TABLE `items` ENGINE=MyISAM DEFAULT CHARACTER SET latin1"]
        );
    }

    #[test]
    fn rejects_non_mysql_changes_and_unsafe_values() {
        let before = TableOptions::default();
        let draft = TableOptions {
            engine: "InnoDB".into(),
            ..Default::default()
        };
        assert!(option_diff("postgres", &object(), &before, &draft).is_err());
        let draft = TableOptions {
            engine: "InnoDB; DROP TABLE x".into(),
            ..Default::default()
        };
        assert!(option_diff("mysql", &object(), &before, &draft).is_err());
    }
}
