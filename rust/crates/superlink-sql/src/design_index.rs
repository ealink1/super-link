//! Index diffing for the schema designer draft.

use crate::design::DesignIndex;
use crate::error::{SqlError, SqlResult};
use crate::identifier::{ddl_text_literal, object_name, quote_identifier, text_literal};
use crate::model::Object;

pub(crate) const MAX_INDEXES: usize = 256;

/// 草稿与基线的索引差异：先删后建，改动的索引整体重建。
pub struct IndexDiff {
    pub drops: Vec<String>,
    pub creates: Vec<String>,
}

impl IndexDiff {
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.drops.is_empty() && self.creates.is_empty()
    }
}

/// 校验草稿索引，并生成按「先删后建」排序的 DDL。
pub fn index_diff(
    kind: &str,
    object: &Object,
    before: &[DesignIndex],
    draft: &[DesignIndex],
    columns: &[String],
) -> SqlResult<IndexDiff> {
    if draft.len() > MAX_INDEXES {
        return Err(SqlError::new("索引数量超过 256"));
    }
    let table = object_name(kind, object)?;
    let mut diff = IndexDiff {
        drops: Vec::new(),
        creates: Vec::new(),
    };
    for index in draft.iter().filter(|index| !is_primary(index)) {
        validate(kind, index, columns)?;
    }
    let mut keeps: Vec<&str> = Vec::new();
    for old in before.iter().filter(|index| !is_primary(index)) {
        let next = draft.iter().find(|index| {
            index.original.as_deref() == Some(old.name.as_str())
                || (index.original.is_none() && index.name == old.name)
        });
        match next {
            Some(index) if same_index(old, index) => keeps.push(&old.name),
            Some(_) | None => {
                diff.drops
                    .push(drop_statement(kind, object, &table, &old.name)?);
            }
        }
    }
    for index in draft.iter().filter(|index| !is_primary(index)) {
        let old = index
            .original
            .as_deref()
            .and_then(|name| before.iter().find(|old| old.name == name));
        if old.is_some_and(|old| keeps.contains(&old.name.as_str())) {
            continue;
        }
        diff.creates
            .extend(create_statements(kind, object, &table, index)?);
    }
    Ok(diff)
}

/// 主键索引由字段页的主键勾选驱动，索引差异不处理它。
fn is_primary(index: &DesignIndex) -> bool {
    index.name.trim().eq_ignore_ascii_case("PRIMARY")
        || index.index_type.trim().eq_ignore_ascii_case("PRIMARY")
}

fn same_index(old: &DesignIndex, next: &DesignIndex) -> bool {
    old.name == next.name
        && old.columns == next.columns
        && normalized_type(old) == normalized_type(next)
        && normalized_method(old) == normalized_method(next)
        && old.comment.trim() == next.comment.trim()
}

fn normalized_type(index: &DesignIndex) -> String {
    match index.index_type.trim().to_ascii_uppercase().as_str() {
        "" => if index.unique() { "UNIQUE" } else { "NORMAL" }.to_string(),
        "UNIQUE" => "UNIQUE".into(),
        other => other.to_string(),
    }
}

fn normalized_method(index: &DesignIndex) -> String {
    let method = index.method.trim().to_ascii_uppercase();
    if method.is_empty() {
        "BTREE".into()
    } else {
        method
    }
}

pub(crate) fn validate(kind: &str, index: &DesignIndex, columns: &[String]) -> SqlResult<()> {
    let name = index.name.trim();
    if name.is_empty() {
        return Err(SqlError::new("索引名不能为空"));
    }
    if name.eq_ignore_ascii_case("PRIMARY") || name.starts_with("sqlite_autoindex") {
        return Err(SqlError::new("主键索引请在字段页调整"));
    }
    if index.columns.is_empty() || index.columns.len() > 32 {
        return Err(SqlError::new("索引需要 1–32 个字段"));
    }
    for column in &index.columns {
        if !columns.contains(&column.name) {
            return Err(SqlError::new(format!("索引字段 {} 不存在", column.name)));
        }
    }
    let method = normalized_method(index);
    let allowed = method == "BTREE"
        || (kind != "sqlite" && method == "HASH")
        || (kind == "postgres" && matches!(method.as_str(), "GIN" | "GIST" | "BRIN" | "SPGIST"));
    if !allowed {
        return Err(SqlError::new("不支持的索引方法"));
    }
    match normalized_type(index).as_str() {
        "NORMAL" | "UNIQUE" => Ok(()),
        "FULLTEXT" | "SPATIAL" if kind == "mysql" => Ok(()),
        "FULLTEXT" | "SPATIAL" => Err(SqlError::new("该数据源不支持 FULLTEXT/SPATIAL 索引")),
        _ => Err(SqlError::new("不支持的索引类型")),
    }
}

fn drop_statement(kind: &str, object: &Object, table: &str, name: &str) -> SqlResult<String> {
    let quoted = quote_identifier(kind, name)?;
    let mut statement = if kind == "postgres" && !object.schema.is_empty() {
        format!(
            "DROP INDEX {}.{quoted}",
            quote_identifier(kind, &object.schema)?
        )
    } else {
        format!("DROP INDEX {quoted}")
    };
    if kind == "mysql" {
        statement.push_str(" ON ");
        statement.push_str(table);
    }
    Ok(statement)
}

pub(crate) fn create_statements(
    kind: &str,
    object: &Object,
    table: &str,
    index: &DesignIndex,
) -> SqlResult<Vec<String>> {
    let name = quote_identifier(kind, index.name.trim())?;
    let name = if kind == "sqlite" && !object.schema.is_empty() {
        format!("{}.{name}", quote_identifier(kind, &object.schema)?)
    } else {
        name
    };
    let index_type = normalized_type(index);
    let method = normalized_method(index);
    let sqlite_table;
    let table = if kind == "sqlite" && !object.schema.is_empty() {
        sqlite_table = quote_identifier(kind, &object.name)?;
        sqlite_table.as_str()
    } else {
        table
    };
    let columns = index
        .columns
        .iter()
        .map(|column| {
            let mut quoted = quote_identifier(kind, &column.name)?;
            if column.descending {
                quoted.push_str(" DESC");
            }
            Ok(quoted)
        })
        .collect::<SqlResult<Vec<_>>>()?
        .join(", ");
    let prefix = match index_type.as_str() {
        "UNIQUE" => "UNIQUE ",
        "FULLTEXT" => "FULLTEXT ",
        "SPATIAL" => "SPATIAL ",
        _ => "",
    };
    let special = matches!(prefix, "FULLTEXT " | "SPATIAL ");
    let access_method = if kind == "postgres" {
        format!(" USING {method}")
    } else {
        String::new()
    };
    let comment = index.comment.trim();
    let mut statement =
        format!("CREATE {prefix}INDEX {name} ON {table}{access_method} ({columns})");
    if kind == "mysql" {
        if !special {
            statement.push_str(&format!(" USING {method}"));
        }
        if !comment.is_empty() {
            statement.push_str(&format!(" COMMENT {}", ddl_text_literal(kind, comment)));
        }
    }
    let mut statements = vec![statement];
    if kind == "postgres" && !comment.is_empty() {
        let index_name = if object.schema.is_empty() {
            name.clone()
        } else {
            format!("{}.{name}", quote_identifier(kind, &object.schema)?)
        };
        statements.push(format!(
            "COMMENT ON INDEX {index_name} IS {}",
            text_literal(kind, comment)
        ));
    }
    Ok(statements)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::DesignColumn;

    fn object() -> Object {
        Object {
            name: "items".into(),
            kind: "table".into(),
            ..Default::default()
        }
    }

    fn column(name: &str) -> DesignColumn {
        DesignColumn {
            name: name.into(),
            descending: false,
        }
    }

    fn index(name: &str, kind: &str, method: &str) -> DesignIndex {
        DesignIndex {
            original: Some(name.into()),
            name: name.into(),
            columns: vec![column("code")],
            index_type: kind.into(),
            method: method.into(),
            comment: String::new(),
        }
    }

    #[test]
    fn unchanged_indexes_produce_no_sql() {
        let before = vec![index("idx", "NORMAL", "BTREE")];
        let diff = index_diff("mysql", &object(), &before, &before, &["code".into()]).unwrap();
        assert!(diff.is_empty());
    }

    #[test]
    fn creates_unique_fulltext_and_notes_changes() {
        let draft = vec![
            DesignIndex {
                name: "idx_code".into(),
                columns: vec![column("code")],
                index_type: "UNIQUE".into(),
                ..Default::default()
            },
            DesignIndex {
                name: "ft".into(),
                columns: vec![column("code")],
                index_type: "FULLTEXT".into(),
                ..Default::default()
            },
        ];
        let diff = index_diff("mysql", &object(), &[], &draft, &["code".into()]).unwrap();
        assert_eq!(diff.drops.len(), 0);
        assert!(diff.creates[0].starts_with("CREATE UNIQUE INDEX"));
        assert!(
            diff.creates[0].ends_with("(`code`) USING BTREE"),
            "{}",
            diff.creates[0]
        );
        assert_eq!(
            diff.creates[1],
            "CREATE FULLTEXT INDEX `ft` ON `items` (`code`)"
        );
        assert!(!diff.creates[1].contains("USING"));
    }

    #[test]
    fn changed_index_drops_original_name_first() {
        let before = vec![index("idx", "NORMAL", "BTREE")];
        let draft = vec![DesignIndex {
            original: Some("idx".into()),
            name: "idx2".into(),
            columns: vec![column("code")],
            index_type: "UNIQUE".into(),
            ..Default::default()
        }];
        let diff = index_diff("postgres", &object(), &before, &draft, &["code".into()]).unwrap();
        assert_eq!(diff.drops, vec!["DROP INDEX \"idx\"".to_string()]);
        assert_eq!(diff.creates.len(), 1);
        assert!(diff.creates[0].contains("USING BTREE"));
    }

    #[test]
    fn primary_index_is_ignored_by_index_diff() {
        let primary = DesignIndex {
            original: Some("PRIMARY".into()),
            name: "PRIMARY".into(),
            columns: vec![column("code")],
            index_type: "PRIMARY".into(),
            method: "BTREE".into(),
            comment: String::new(),
        };
        let before = vec![primary.clone()];
        let diff = index_diff("mysql", &object(), &before, &[primary], &["code".into()]).unwrap();
        assert!(diff.drops.is_empty());
        assert!(diff.creates.is_empty());
    }

    #[test]
    fn rejects_unknown_columns_and_unsupported_types() {
        let missing = vec![DesignIndex {
            name: "idx".into(),
            columns: vec![column("gone")],
            ..Default::default()
        }];
        assert!(index_diff("mysql", &object(), &[], &missing, &["code".into()]).is_err());
        let spatial = vec![DesignIndex {
            name: "sp".into(),
            columns: vec![column("code")],
            index_type: "SPATIAL".into(),
            ..Default::default()
        }];
        assert!(index_diff("sqlite", &object(), &[], &spatial, &["code".into()]).is_err());
    }
}
