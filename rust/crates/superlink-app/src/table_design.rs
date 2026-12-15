//! Whole-field designer reads and writes. No UI state or credentials are persisted.
use crate::{Credentials, QueryCancel, QueryError, QueryService};
use serde_json::Value;
use superlink_domain::{Execution, Profile};
use superlink_sql::design::{DesignDraft, DesignSnapshot, design_sql};
use superlink_sql::{ColumnDefinition, Object, text_literal};

pub struct DesignEdit<'a> {
    pub table: &'a str,
    pub before: &'a DesignSnapshot,
    pub draft: &'a DesignDraft,
}

impl QueryService {
    pub fn design_snapshot(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        database: &str,
        table: &str,
        cancel: &QueryCancel,
    ) -> Result<DesignSnapshot, QueryError> {
        let kind = profile.sql_dialect();
        if superlink_sql::structure_dialect(kind) == "mysql" {
            let scope = if database.is_empty() {
                &profile.config.database
            } else {
                database
            };
            let sql = format!(
                "SELECT COLUMN_NAME,COLUMN_TYPE,IS_NULLABLE,COLUMN_KEY,COLUMN_DEFAULT,EXTRA,COLUMN_COMMENT,CHARACTER_SET_NAME,COLLATION_NAME FROM information_schema.COLUMNS WHERE TABLE_SCHEMA={} AND TABLE_NAME={} ORDER BY ORDINAL_POSITION LIMIT 4096; \
                 SELECT TABLE_COMMENT,COALESCE(ENGINE,''),COALESCE(TABLE_COLLATION,'') FROM information_schema.TABLES WHERE TABLE_SCHEMA={} AND TABLE_NAME={} LIMIT 1; \
                 SELECT INDEX_NAME,NON_UNIQUE,COLUMN_NAME,INDEX_TYPE,COALESCE(INDEX_COMMENT,'') FROM information_schema.STATISTICS WHERE TABLE_SCHEMA={} AND TABLE_NAME={} ORDER BY INDEX_NAME,SEQ_IN_INDEX LIMIT 4096; \
                 SELECT tc.CONSTRAINT_NAME,COALESCE(cc.CHECK_CLAUSE,'') FROM information_schema.TABLE_CONSTRAINTS tc LEFT JOIN information_schema.CHECK_CONSTRAINTS cc ON cc.CONSTRAINT_SCHEMA=tc.CONSTRAINT_SCHEMA AND cc.CONSTRAINT_NAME=tc.CONSTRAINT_NAME WHERE tc.TABLE_SCHEMA={} AND tc.TABLE_NAME={} AND tc.CONSTRAINT_TYPE='CHECK' ORDER BY tc.CONSTRAINT_NAME LIMIT 4096",
                text_literal(kind, scope),
                text_literal(kind, table),
                text_literal(kind, scope),
                text_literal(kind, table),
                text_literal(kind, scope),
                text_literal(kind, table),
                text_literal(kind, scope),
                text_literal(kind, table)
            );
            let result = self.execute_request(
                profile,
                credentials,
                &Execution {
                    text: sql,
                    scope: database.into(),
                    max_rows: 4097,
                    revision: profile.revision,
                    ..Default::default()
                },
                cancel,
            )?;
            let columns = result
                .first()
                .ok_or_else(|| QueryError::Policy("字段目录响应缺失".into()))?
                .rows
                .iter()
                .map(|row| {
                    let get = |i| {
                        row.get(i)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    let extra = get(5);
                    let default = row.get(4).filter(|v| !v.is_null()).map(|v| {
                        let text = v
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| v.to_string());
                        if extra.to_lowercase().contains("default_generated") {
                            text
                        } else {
                            text_literal("sqlite", &text)
                        }
                    });
                    ColumnDefinition {
                        name: get(0),
                        data_type: get(1),
                        nullable: get(2),
                        key: get(3),
                        has_default: default.is_some(),
                        default,
                        extra,
                        comment: get(6),
                        charset: get(7),
                        collation: get(8),
                    }
                })
                .collect::<Vec<_>>();
            if columns.is_empty() {
                return Err(QueryError::Policy("目标表不存在或没有读取权限".into()));
            }
            let table_row = result.get(1).and_then(|r| r.rows.first());
            let cell = |i: usize| {
                table_row
                    .and_then(|row| row.get(i))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            };
            let comment = cell(0).to_string();
            let engine = cell(1).to_string();
            let collation = cell(2).to_string();
            // MySQL 的排序规则名以字符集开头，可直接反推字符集。
            let charset = collation
                .split('_')
                .next()
                .filter(|c| !c.is_empty())
                .unwrap_or_default()
                .to_string();
            let indexes = mysql_indexes(result.get(2));
            let checks = mysql_checks(result.get(3));
            return Ok(DesignSnapshot {
                columns,
                indexes,
                comment,
                checks,
                options: superlink_sql::design::TableOptions {
                    engine,
                    charset,
                    collation,
                },
            });
        }
        let structure = self.structure(profile, credentials, database, table)?;
        let info = crate::structure::table_info_from(&structure.columns, &structure.indexes);
        let (comment, declared_types) = if superlink_sql::structure_dialect(kind) == "postgres" {
            let object = design_object(kind, database, table);
            let path = superlink_sql::object_name(kind, &object)
                .map_err(|e| QueryError::Policy(e.to_string()))?;
            let relation = text_literal(kind, &path);
            let results = self.execute_request(
                profile,
                credentials,
                &Execution {
                    text: format!(
                        "SELECT obj_description(to_regclass({relation}),'pg_class'); \
                         SELECT attname, pg_catalog.format_type(atttypid, atttypmod) \
                         FROM pg_catalog.pg_attribute WHERE attrelid=to_regclass({relation}) \
                         AND attnum>0 AND NOT attisdropped ORDER BY attnum LIMIT 4096"
                    ),
                    scope: database.into(),
                    max_rows: 4096,
                    revision: profile.revision,
                    ..Default::default()
                },
                cancel,
            )?;
            let comment = results
                .first()
                .and_then(|result| result.rows.first())
                .and_then(|row| row.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let types = results
                .get(1)
                .into_iter()
                .flat_map(|result| &result.rows)
                .filter_map(|row| {
                    Some((
                        row.first()?.as_str()?.to_owned(),
                        row.get(1)?.as_str()?.to_owned(),
                    ))
                })
                .collect::<std::collections::HashMap<_, _>>();
            (comment, types)
        } else {
            (String::new(), Default::default())
        };
        let indexes = structure
            .indexes
            .iter()
            .map(|index| {
                superlink_sql::design::DesignIndex::from_metadata(
                    index.name.clone(),
                    index.columns.clone(),
                    index.kind.label().into(),
                    index.method.clone(),
                    index.comment.clone(),
                )
            })
            .collect();
        let checks = structure
            .checks
            .iter()
            .map(|check| superlink_sql::design::DesignCheck {
                original: Some(check.name.clone()),
                name: check.name.clone(),
                expression: check.expression.clone(),
            })
            .collect();
        Ok(DesignSnapshot {
            columns: info
                .columns
                .into_iter()
                .zip(structure.columns)
                .map(|(mut c, entry)| {
                    if let Some(data_type) = declared_types.get(&c.name) {
                        c.data_type = data_type.clone();
                    }
                    c.comment = entry.comment.unwrap_or_default();
                    if c.key == "PRI" {
                        c.nullable = "NO".into();
                    }
                    c
                })
                .collect(),
            indexes,
            comment,
            checks,
            options: Default::default(),
        })
    }

    pub fn save_design(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        database: &str,
        edit: DesignEdit<'_>,
        cancel: &QueryCancel,
    ) -> Result<DesignSnapshot, QueryError> {
        let DesignEdit {
            table,
            before,
            draft,
        } = edit;
        crate::execution_policy::authorize(profile, "ALTER TABLE object", true, "structure")
            .map_err(QueryError::Policy)?;
        let fresh = self.design_snapshot(profile, credentials, database, table, cancel)?;
        if &fresh != before {
            return Err(QueryError::Policy(
                "数据库字段结构已被修改，请重新读取后合并草稿".into(),
            ));
        }
        let object = design_object(profile.sql_dialect(), database, table);
        let statements = design_sql(profile.sql_dialect(), &object, before, draft)
            .map_err(|e| QueryError::Policy(e.to_string()))?;
        self.execute_design_sql(profile, credentials, database, &statements, cancel)?;
        self.design_snapshot(profile, credentials, database, table, cancel)
    }

    pub fn execute_design_sql(
        &self,
        profile: &Profile,
        credentials: &Credentials,
        database: &str,
        statements: &[String],
        cancel: &QueryCancel,
    ) -> Result<(), QueryError> {
        if statements.is_empty() {
            return Ok(());
        }
        let mut sql = statements.join(";\n");
        if superlink_sql::structure_dialect(profile.sql_dialect()) == "mysql" {
            sql = format!("{};\n{sql}", superlink_sql::identifier::MYSQL_DDL_SESSION);
        }
        if matches!(
            superlink_sql::structure_dialect(profile.sql_dialect()),
            "sqlite" | "postgres"
        ) {
            sql = format!("BEGIN;\n{sql};\nCOMMIT");
        }
        self.execute_request(
            profile,
            credentials,
            &Execution {
                text: sql,
                scope: database.into(),
                write: true,
                action: "structure".into(),
                revision: profile.revision,
                max_rows: 1,
                ..Default::default()
            },
            cancel,
        )?;
        Ok(())
    }
}

fn mysql_column(name: &str) -> superlink_sql::design::DesignColumn {
    // information_schema 用 "<col> DESC" 标记降序索引列。
    let (name, descending) = match name.rsplit_once(' ') {
        Some((base, "DESC")) => (base, true),
        _ => (name, false),
    };
    superlink_sql::design::DesignColumn {
        name: name.to_string(),
        descending,
    }
}

/// information_schema.STATISTICS 行按索引名合并；主键也一并列出，供索引页只读展示。
fn mysql_indexes(
    result: Option<&superlink_domain::ResultSet>,
) -> Vec<superlink_sql::design::DesignIndex> {
    let Some(result) = result else {
        return Vec::new();
    };
    let mut list: Vec<superlink_sql::design::DesignIndex> = Vec::new();
    for row in result.rows.iter().take(4096) {
        let get = |i: usize| row.get(i).and_then(Value::as_str).unwrap_or_default();
        let name = get(0);
        let primary = name.eq_ignore_ascii_case("PRIMARY");
        let unique = row.get(1).and_then(Value::as_i64) == Some(0);
        let index_type = get(3).to_uppercase();
        let kind = if primary {
            "PRIMARY".to_string()
        } else if unique {
            "UNIQUE".to_string()
        } else if matches!(index_type.as_str(), "FULLTEXT" | "SPATIAL") {
            index_type.clone()
        } else {
            "NORMAL".to_string()
        };
        let method = if matches!(index_type.as_str(), "BTREE" | "HASH") {
            index_type
        } else {
            String::new()
        };
        let comment = get(4);
        match list.iter_mut().find(|index| index.name == name) {
            Some(index) => index.columns.push(mysql_column(get(2))),
            None => list.push(superlink_sql::design::DesignIndex {
                original: None,
                name: name.to_string(),
                columns: vec![mysql_column(get(2))],
                index_type: kind,
                method,
                comment: comment.to_string(),
            }),
        }
    }
    list
}

/// information_schema 的检查约束行；MySQL 8.0.16 之前该表为空。
fn mysql_checks(
    result: Option<&superlink_domain::ResultSet>,
) -> Vec<superlink_sql::design::DesignCheck> {
    let Some(result) = result else {
        return Vec::new();
    };
    result
        .rows
        .iter()
        .take(4096)
        .filter_map(|row| {
            let name = row.first().and_then(Value::as_str).unwrap_or_default();
            if name.is_empty() {
                return None;
            }
            Some(superlink_sql::design::DesignCheck {
                original: Some(name.to_string()),
                name: name.to_string(),
                expression: row
                    .get(1)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            })
        })
        .collect()
}

pub fn design_object(kind: &str, database: &str, table: &str) -> Object {
    let (schema, name) = if superlink_sql::structure_dialect(kind) == "postgres" {
        table
            .split_once('.')
            .map(|(s, n)| (s.to_string(), n.to_string()))
            .unwrap_or_else(|| (String::new(), table.into()))
    } else {
        (String::new(), table.into())
    };
    Object {
        name,
        schema,
        scope: database.into(),
        kind: "table".into(),
    }
}

#[cfg(test)]
#[path = "table_design_tests.rs"]
mod tests;
