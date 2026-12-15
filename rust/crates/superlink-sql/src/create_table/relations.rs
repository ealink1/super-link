//! Index and foreign key definitions for a new table.

use super::build_create_table_inner;
use crate::design::{DesignDraft, DesignIndex, TableOptions};
use crate::design_index;
use crate::identifier::{ddl_text_literal, object_name, quote_identifier, structure_dialect};
use crate::{ColumnDefinition, Object, SqlError, SqlResult};
use std::collections::{HashMap, HashSet};

const MAX_FOREIGN_KEYS: usize = 256;
const MAX_KEY_FIELDS: usize = 32;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReferentialAction {
    #[default]
    NoAction,
    Restrict,
    Cascade,
    SetNull,
    SetDefault,
}

impl ReferentialAction {
    pub fn parse(value: &str) -> SqlResult<Self> {
        match value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_uppercase()
            .as_str()
        {
            "" | "NO ACTION" => Ok(Self::NoAction),
            "RESTRICT" => Ok(Self::Restrict),
            "CASCADE" => Ok(Self::Cascade),
            "SET NULL" => Ok(Self::SetNull),
            "SET DEFAULT" => Ok(Self::SetDefault),
            _ => Err(SqlError::new(format!("不支持的外键动作：{value}"))),
        }
    }

    fn sql(self) -> &'static str {
        match self {
            Self::NoAction => "NO ACTION",
            Self::Restrict => "RESTRICT",
            Self::Cascade => "CASCADE",
            Self::SetNull => "SET NULL",
            Self::SetDefault => "SET DEFAULT",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ForeignKeyDefinition {
    pub name: String,
    pub columns: Vec<String>,
    /// MySQL database or PostgreSQL schema. SQLite references the same database.
    pub reference_scope: String,
    pub reference_table: String,
    pub reference_columns: Vec<String>,
    pub on_delete: ReferentialAction,
    pub on_update: ReferentialAction,
}

/// Validates all relations before emitting DDL. Target keys and compatible
/// data types are verified by the server when the user runs the script.
pub fn build_create_table_with_relations(
    dialect: &str,
    object: &Object,
    columns: &[ColumnDefinition],
    indexes: &[DesignIndex],
    foreign_keys: &[ForeignKeyDefinition],
) -> SqlResult<String> {
    build_table(dialect, object, columns, indexes, foreign_keys, None)
}

pub fn build_create_design(
    dialect: &str,
    object: &Object,
    draft: &DesignDraft,
    foreign_keys: &[ForeignKeyDefinition],
) -> SqlResult<String> {
    let columns = draft
        .fields
        .iter()
        .map(|field| field.column.clone())
        .collect::<Vec<_>>();
    build_table(
        dialect,
        object,
        &columns,
        &draft.indexes,
        foreign_keys,
        Some(draft),
    )
}

fn build_table(
    dialect: &str,
    object: &Object,
    columns: &[ColumnDefinition],
    indexes: &[DesignIndex],
    foreign_keys: &[ForeignKeyDefinition],
    draft: Option<&DesignDraft>,
) -> SqlResult<String> {
    let kind = structure_dialect(dialect);
    if kind.is_empty() {
        return Err(SqlError::new("此数据库暂不支持可视化建表"));
    }
    if indexes.len() > design_index::MAX_INDEXES || foreign_keys.len() > MAX_FOREIGN_KEYS {
        return Err(SqlError::new("索引和外键各最多支持 256 行"));
    }
    let fields: HashMap<_, _> = columns
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    let definitions = foreign_definitions(kind, object, &fields, foreign_keys)?;
    // A self-reference can target a unique index created by this same script.
    // SQLite cannot add a foreign key later, so its constraints always stay inline.
    let (mut inline, mut deferred) = (Vec::new(), Vec::new());
    for (key, definition) in foreign_keys.iter().zip(definitions) {
        if kind != "sqlite" && !indexes.is_empty() && key.reference_table.trim() == object.name {
            deferred.push(definition);
        } else {
            inline.push(definition);
        }
    }
    let mut options = if kind == "mysql" && !foreign_keys.is_empty() {
        " ENGINE=InnoDB".to_string()
    } else {
        String::new()
    };
    if let Some(draft) = draft {
        let mut names = foreign_keys
            .iter()
            .map(|key| key.name.trim().to_lowercase())
            .collect::<HashSet<_>>();
        if draft.checks.len() > 256 {
            return Err(SqlError::new("检查约束数量超过 256"));
        }
        for check in &draft.checks {
            if !names.insert(check.name.trim().to_lowercase()) {
                return Err(SqlError::new("约束名称不能重复"));
            }
            inline.push(crate::design_check::inline_check(kind, check)?);
        }
        options = create_options(
            kind,
            &draft.options,
            &draft.comment,
            !foreign_keys.is_empty(),
        )?;
    }
    let mut sql = build_create_table_inner(dialect, object, columns, &inline, &options)?;
    let names: Vec<_> = columns.iter().map(|column| column.name.clone()).collect();
    let table = object_name(kind, object)?;
    let mut seen = HashSet::new();
    for index in indexes {
        let statements = index_statements(kind, object, &table, index, &names, &mut seen)
            .map_err(|error| SqlError::new(format!("索引 {}：{error}", index.name)))?;
        for statement in statements {
            sql.push('\n');
            sql.push_str(&statement);
            sql.push(';');
        }
    }
    for definition in deferred {
        sql.push_str(&format!("\nALTER TABLE {table} ADD {definition};"));
    }
    if kind == "postgres"
        && let Some(draft) = draft
        && !draft.comment.is_empty()
    {
        sql.push_str(&format!(
            "\nCOMMENT ON TABLE {table} IS {};",
            ddl_text_literal(kind, &draft.comment)
        ));
    }
    Ok(sql)
}

fn create_options(
    kind: &str,
    options: &TableOptions,
    comment: &str,
    foreign: bool,
) -> SqlResult<String> {
    if kind != "mysql" {
        if *options != TableOptions::default() {
            return Err(SqlError::new("该数据源不支持这些表选项"));
        }
        if kind == "sqlite" && !comment.is_empty() {
            return Err(SqlError::new("SQLite 不支持表备注"));
        }
        return Ok(String::new());
    }
    let engine = options.engine.trim();
    if foreign && !engine.is_empty() && !engine.eq_ignore_ascii_case("InnoDB") {
        return Err(SqlError::new("含外键的表需使用 InnoDB"));
    }
    let engine = if foreign && engine.is_empty() {
        "InnoDB"
    } else {
        engine
    };
    let mut sql = String::new();
    for (label, value) in [
        ("ENGINE=", engine),
        ("DEFAULT CHARACTER SET ", options.charset.trim()),
        ("COLLATE=", options.collation.trim()),
    ] {
        if !value.is_empty() {
            sql.push_str(&format!(
                " {label}{}",
                crate::design_option::identifier(value)?
            ));
        }
    }
    if !comment.is_empty() {
        sql.push_str(&format!(" COMMENT={}", ddl_text_literal(kind, comment)));
    }
    Ok(sql)
}

fn index_statements(
    kind: &str,
    object: &Object,
    table: &str,
    index: &DesignIndex,
    columns: &[String],
    seen: &mut HashSet<String>,
) -> SqlResult<Vec<String>> {
    design_index::validate(kind, index, columns)?;
    let name = index.name.trim();
    if name.to_ascii_lowercase().starts_with("sqlite_autoindex")
        || !seen.insert(name.to_ascii_lowercase())
    {
        return Err(SqlError::new("索引名称重复或为保留名称"));
    }
    let method = index.method.trim().to_ascii_uppercase();
    let btree = method.is_empty() || method == "BTREE";
    let special = matches!(
        index.index_type.trim().to_ascii_uppercase().as_str(),
        "FULLTEXT" | "SPATIAL"
    );
    let mut fields = HashSet::new();
    for field in &index.columns {
        if !fields.insert(field.name.as_str()) {
            return Err(SqlError::new("索引字段不能重复"));
        }
        if field.descending && (!btree || special) {
            return Err(SqlError::new("当前索引类型或方法不支持降序字段"));
        }
    }
    if special && !btree {
        return Err(SqlError::new("FULLTEXT 和 SPATIAL 不支持指定此索引方法"));
    }
    if kind == "postgres"
        && ((!btree && index.index_type.trim().eq_ignore_ascii_case("UNIQUE"))
            || (method == "HASH" && index.columns.len() != 1))
    {
        return Err(SqlError::new(
            "PostgreSQL 唯一索引需要 BTREE，HASH 索引仅支持一个字段",
        ));
    }
    if kind == "sqlite" && !index.comment.trim().is_empty() {
        return Err(SqlError::new("SQLite 不支持索引注释"));
    }
    if kind == "mysql"
        && (index.comment.chars().count() > 1024 || index.comment.contains(['\\', '\0']))
    {
        return Err(SqlError::new(
            "MySQL 索引注释最多 1024 个字符，且不能包含反斜杠或空字符",
        ));
    }
    // SQLite qualifies the index name, not the table name, for attached databases.
    design_index::create_statements(kind, object, table, index)
}

fn foreign_definitions(
    kind: &str,
    object: &Object,
    fields: &HashMap<&str, &ColumnDefinition>,
    foreign_keys: &[ForeignKeyDefinition],
) -> SqlResult<Vec<String>> {
    let mut names = HashSet::new();
    foreign_keys
        .iter()
        .map(|key| {
            let result = if !names.insert(key.name.trim().to_ascii_lowercase()) {
                Err(SqlError::new("外键名称不能重复"))
            } else {
                foreign_definition(kind, object, fields, key)
            };
            result.map_err(|error| SqlError::new(format!("外键 {}：{error}", key.name)))
        })
        .collect()
}

fn foreign_definition(
    kind: &str,
    object: &Object,
    fields: &HashMap<&str, &ColumnDefinition>,
    key: &ForeignKeyDefinition,
) -> SqlResult<String> {
    let name = quote_identifier(kind, key.name.trim())?;
    if key.columns.is_empty()
        || key.columns.len() > MAX_KEY_FIELDS
        || key.columns.len() != key.reference_columns.len()
    {
        return Err(SqlError::new("本表字段与引用字段须一一对应，每组 1–32 列"));
    }
    let actions = [key.on_delete, key.on_update];
    if kind == "mysql" && actions.contains(&ReferentialAction::SetDefault) {
        return Err(SqlError::new("InnoDB 外键不支持 SET DEFAULT"));
    }
    let mut seen = HashSet::new();
    for field in &key.columns {
        let Some(column) = fields.get(field.as_str()) else {
            return Err(SqlError::new(format!("本表字段 {field} 不存在")));
        };
        if !seen.insert(field) {
            return Err(SqlError::new("本表字段不能重复"));
        }
        if actions.contains(&ReferentialAction::SetNull)
            && (column.key == "PRI" || column.nullable.eq_ignore_ascii_case("NO"))
        {
            return Err(SqlError::new(format!("SET NULL 要求字段 {field} 允许为空")));
        }
    }
    if key.reference_columns.iter().collect::<HashSet<_>>().len() != key.reference_columns.len() {
        return Err(SqlError::new("引用字段不能重复"));
    }
    let target = reference_table(kind, object, key)?;
    let quote_list = |fields: &[String]| -> SqlResult<String> {
        Ok(fields
            .iter()
            .map(|field| quote_identifier(kind, field))
            .collect::<SqlResult<Vec<_>>>()?
            .join(", "))
    };
    Ok(format!(
        "CONSTRAINT {name} FOREIGN KEY ({}) REFERENCES {target} ({}) ON DELETE {} ON UPDATE {}",
        quote_list(&key.columns)?,
        quote_list(&key.reference_columns)?,
        key.on_delete.sql(),
        key.on_update.sql()
    ))
}

fn reference_table(kind: &str, object: &Object, key: &ForeignKeyDefinition) -> SqlResult<String> {
    let table = quote_identifier(kind, key.reference_table.trim())?;
    let scope = key.reference_scope.trim();
    if kind == "sqlite" {
        if !scope.is_empty() {
            return Err(SqlError::new(
                "SQLite 外键只能引用同一数据库，引用数据库须留空",
            ));
        }
        return Ok(table);
    }
    let scope = if !scope.is_empty() {
        scope
    } else if !object.schema.is_empty() {
        &object.schema
    } else if kind == "mysql" {
        &object.scope
    } else {
        ""
    };
    if scope.is_empty() {
        return Ok(table);
    }
    Ok(format!("{}.{table}", quote_identifier(kind, scope)?))
}

#[cfg(test)]
mod tests;
