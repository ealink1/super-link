use crate::{
    sql::Sql,
    sql_catalog::{identifier, literal, qualified},
};
use serde_json::Value;
#[cfg(not(duck_only))]
use serde_json::json;
impl Sql {
    pub fn create_statement(&mut self, database: &str, table: &str) -> Result<String, String> {
        let exact = match self {
            #[cfg(not(duck_only))]
            Self::Sqlite(_) => Some((
                "SELECT sql FROM sqlite_master WHERE name=?1".into(),
                vec![json!(table)],
                0,
            )),
            #[cfg(not(duck_only))]
            Self::Mysql(_) | Self::Navicat(_) => Some((
                format!(
                    "SHOW CREATE TABLE {}",
                    if database.is_empty() {
                        mysql_name(table)
                    } else {
                        format!("{} . {}", mysql_name(database), mysql_name(table))
                    }
                ),
                vec![],
                1,
            )),
            #[cfg(oracle_sdk)]
            Self::Oracle(_) => {
                let (schema, name) = table.split_once('.').unwrap_or((database, table));
                Some((
                    format!(
                        "SELECT DBMS_METADATA.GET_DDL('TABLE',{}, {}) FROM DUAL",
                        literal(name),
                        if schema.is_empty() {
                            "USER".into()
                        } else {
                            literal(schema)
                        }
                    ),
                    vec![],
                    0,
                ))
            }
            #[cfg(extended_sdk)]
            Self::ClickHouse(_) => {
                Some((format!("SHOW CREATE TABLE {}", qualified(table)), vec![], 0))
            }
            #[cfg(duckdb_sdk)]
            Self::DuckDb(_) => Some((
                format!(
                    "SELECT sql FROM duckdb_tables() WHERE table_name={}",
                    literal(&crate::sql_catalog::metadata_parts("", table)?.2)
                ),
                vec![],
                0,
            )),
            #[cfg(service_agent)]
            Self::Rest(rest) if rest.config.kind == "elasticsearch" => {
                return rest
                    .call(
                        reqwest::Method::GET,
                        &format!("/{}/_mapping", crate::http::segment(table)),
                        None,
                    )
                    .and_then(|v| {
                        serde_json::to_string_pretty(&v).map_err(|_| "映射编码失败".into())
                    });
            }
            #[cfg(service_agent)]
            Self::Rest(rest)
                if ["qdrant", "chroma", "milvus"].contains(&rest.config.kind.as_str()) =>
            {
                return rest.object_definition(table);
            }
            #[cfg(not(duck_only))]
            _ => None,
        };
        if let Some((sql, args, column)) = exact {
            let rows = self.query(&sql, &args, 1)?;
            return rows
                .rows
                .first()
                .and_then(|r| r.get(column))
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or("未找到对象定义".into());
        }
        if !self.transactional() {
            return Ok(format!(
                "-- {}\n-- 此对象不使用关系表 DDL",
                table.replace(['\n', '\r'], " ")
            ));
        }
        let structure = self.structure(database, table)?;
        if structure.columns.is_empty() {
            return Err("未找到列定义".into());
        }
        let mut lines = structure
            .columns
            .iter()
            .map(|c| {
                format!(
                    "  {} {}{}{}",
                    identifier(&c.name),
                    c.data_type,
                    if c.nullable { "" } else { " NOT NULL" },
                    c.default_value
                        .as_ref()
                        .map(|v| format!(" DEFAULT {v}"))
                        .unwrap_or_default()
                )
            })
            .collect::<Vec<_>>();
        let primary = structure
            .columns
            .iter()
            .filter(|c| c.primary_key)
            .map(|c| identifier(&c.name))
            .collect::<Vec<_>>();
        if !primary.is_empty() {
            lines.push(format!("  PRIMARY KEY ({})", primary.join(", ")));
        }
        for fk in structure.foreign_keys {
            lines.push(format!(
                "  CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
                identifier(&fk.name),
                fk.columns
                    .iter()
                    .map(|c| identifier(c))
                    .collect::<Vec<_>>()
                    .join(", "),
                qualified(&fk.referenced_table),
                fk.referenced_columns
                    .iter()
                    .map(|c| identifier(c))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Ok(format!(
            "CREATE TABLE {} (\n{}\n);",
            qualified(table),
            lines.join(",\n")
        ))
    }
    #[cfg(not(duck_only))]
    pub fn triggers(&mut self, database: &str, table: &str) -> Result<Value, String> {
        let (schema, name) = table.split_once('.').unwrap_or((database, table));
        let query = match self {
            #[cfg(not(duck_only))]
            Self::Sqlite(_) => format!(
                "SELECT name,'','',sql,'ROW' FROM sqlite_master WHERE type='trigger' AND tbl_name={}",
                literal(table)
            ),
            #[cfg(any(oracle_sdk, extended_sdk))]
            _ if self.oracle_catalog() => format!(
                "SELECT trigger_name,trigger_type,triggering_event,trigger_body,'ROW' FROM all_triggers WHERE table_owner={} AND table_name={}",
                if schema.is_empty() {
                    "USER".into()
                } else {
                    literal(schema)
                },
                literal(name)
            ),
            #[cfg(sqlserver_sdk)]
            Self::Mssql(_) => format!(
                "SELECT name,'','',OBJECT_DEFINITION(object_id),'STATEMENT' FROM sys.triggers WHERE parent_id=OBJECT_ID({})",
                literal(table)
            ),
            #[cfg(extended_sdk)]
            Self::ClickHouse(_) | Self::IotDb(_) => return Ok(json!([])),
            #[cfg(duckdb_sdk)]
            Self::DuckDb(_) => return Ok(json!([])),
            _ if !self.transactional() && !matches!(self, Self::Navicat(_)) => {
                return Ok(json!([]));
            }
            _ => format!(
                "SELECT trigger_name,action_timing,event_manipulation,action_statement,action_orientation FROM information_schema.triggers WHERE event_object_table={}{}",
                literal(name),
                if schema.is_empty() {
                    String::new()
                } else {
                    format!(" AND event_object_schema={}", literal(schema))
                }
            ),
        };
        let rows = self.query(&query, &[], 4096)?;
        Ok(json!(rows.rows.into_iter().map(|r|json!({"name":r.first(),"timing":r.get(1),"event":r.get(2),"statement":r.get(3),"orientation":r.get(4)})).collect::<Vec<_>>()))
    }
}
#[cfg(not(duck_only))]
fn mysql_name(s: &str) -> String {
    format!("`{}`", s.replace('`', "``"))
}
