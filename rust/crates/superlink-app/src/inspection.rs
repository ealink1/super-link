//! Read-only explicit catalog and health requests. No statement text from other sessions.
use crate::{Credentials, QueryCancel, QueryService};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use superlink_domain::{Execution, Profile, ResultSet};

mod incremental;
mod server;
pub(crate) use incremental::Snapshot;
pub(crate) use server::{ServerSnapshot, refresh as refresh_server};
use std::sync::Arc;

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct EntityInfo {
    pub fields: BTreeSet<String>,
    pub outbound: BTreeSet<(String, String)>,
    pub inbound: BTreeSet<String>,
}
pub type Diagram = BTreeMap<String, EntityInfo>;
// Collect foreign keys once per child table. Joining the pragma after
// table_xinfo would scan every foreign key again for each column.
// Diagram and its fields already use sorted maps and sets.
const SQLITE: &str = r#"SELECT m.name,c.name,c.type,c.pk,links.parent,links.target
FROM sqlite_schema m JOIN pragma_table_xinfo(m.name) c ON c.hidden != 1
LEFT JOIN (
  SELECT src.name AS child,f."from" AS field,coalesce(p.name,f."table") AS parent,f."to" AS target
  FROM sqlite_schema src JOIN pragma_foreign_key_list(src.name) f
  LEFT JOIN sqlite_schema p ON p.type='table' AND p.name=f."table" COLLATE NOCASE
  WHERE src.type='table'
) links ON links.child=m.name AND links.field=c.name COLLATE NOCASE
WHERE m.type='table' AND lower(substr(m.name,1,7)) != 'sqlite_'"#;
const MYSQL: &str = r#"SELECT c.table_name AS tbl,c.column_name AS col,c.column_type AS ty,IF(c.column_key='PRI',1,0) AS pk,k.referenced_table_name AS ref_tbl,k.referenced_column_name AS ref_col
FROM information_schema.columns c LEFT JOIN information_schema.key_column_usage k
ON k.table_schema=c.table_schema AND k.table_name=c.table_name AND k.column_name=c.column_name
AND k.referenced_table_schema=c.table_schema WHERE c.table_schema=database()"#;
const PG: &str = r#"SELECT n.nspname||'.'||t.relname AS tbl,a.attname AS col,format_type(a.atttypid,a.atttypmod) AS ty,
CASE WHEN EXISTS(SELECT 1 FROM pg_index i WHERE i.indrelid=t.oid AND i.indisprimary AND a.attnum=ANY(i.indkey)) THEN 1 ELSE 0 END AS pk,
rn.nspname||'.'||rt.relname AS ref_tbl,ra.attname AS ref_col
FROM pg_class t JOIN pg_namespace n ON n.oid=t.relnamespace
JOIN pg_attribute a ON a.attrelid=t.oid AND a.attnum>0 AND NOT a.attisdropped
LEFT JOIN pg_constraint k ON k.conrelid=t.oid AND k.contype='f' AND a.attnum=ANY(k.conkey)
LEFT JOIN pg_class rt ON rt.oid=k.confrelid LEFT JOIN pg_namespace rn ON rn.oid=rt.relnamespace
LEFT JOIN pg_attribute ra ON ra.attrelid=rt.oid AND ra.attnum=k.confkey[array_position(k.conkey,a.attnum)]
WHERE t.relkind IN ('r','p') AND left(n.nspname,3) != 'pg_' AND n.nspname!='information_schema'
AND has_table_privilege(t.oid,'SELECT')"#;

fn rebuild_inbound(graph: &mut Diagram) {
    let mut edges = Vec::new();
    for (name, table) in graph.iter_mut() {
        table.inbound.clear();
        for (target, _) in &table.outbound {
            edges.push((target.clone(), name.clone()));
        }
    }
    for (parent, child) in edges {
        graph.entry(parent).or_default().inbound.insert(child);
    }
}

fn parse(set: ResultSet) -> Result<Diagram, String> {
    if set.truncated {
        return Err("结构快照超过 50,000 行或内存限额，请改用单表关系".into());
    }
    let mut map = Diagram::new();
    for row in set.rows {
        let [
            Value::String(table),
            Value::String(field),
            ty,
            key,
            parent,
            column,
        ] = row.as_slice()
        else {
            return Err("驱动未返回完整字段定义".into());
        };
        let pk = if key.as_i64().is_some_and(|v| v > 0) || key == true || key == "1" {
            "PK · "
        } else {
            ""
        };
        let item = map.entry(table.clone()).or_default();
        if let Some(ty) = ty.as_str() {
            item.fields.insert(format!("{pk}{field}  {ty}"));
        }
        if let Some(name) = parent.as_str() {
            item.outbound.insert((
                name.into(),
                format!("{field} → {name}.{}", column.as_str().unwrap_or("PK")),
            ));
            map.entry(name.into())
                .or_default()
                .inbound
                .insert(table.clone());
        }
    }
    Ok(map)
}

#[derive(Debug, Clone)]
pub struct Sample {
    pub elapsed_ms: u64,
    pub metrics: Vec<(String, String)>,
}

impl QueryService {
    fn inspect(
        &self,
        p: &Profile,
        c: &Credentials,
        scope: &str,
        sql: &str,
        limit: u32,
        cancel: &QueryCancel,
    ) -> Result<ResultSet, String> {
        let path = p.config.database.trim();
        if p.sql_dialect() == "sqlite"
            && path != ":memory:"
            && !std::path::Path::new(path).is_file()
        {
            return Err("SQLite 文件不存在，检测不会创建数据库".into());
        }
        let mut p = p.clone();
        p.config.query_timeout = if limit > 100 { 60 } else { 10 };
        let req = Execution {
            revision: p.revision,
            scope: scope.into(),
            text: sql.into(),
            max_rows: limit,
            ..Default::default()
        };
        self.execute_request(&p, c, &req, cancel)
            .map_err(|e| e.to_string())?
            .pop()
            .ok_or("未返回结果".into())
    }
    pub fn diagram(
        &self,
        p: &Profile,
        c: &Credentials,
        scope: &str,
        cancel: &QueryCancel,
    ) -> Result<Arc<Diagram>, String> {
        if let Some(key) = self.reader_key(p, c, scope) {
            let _operation = crate::execution::Operation::new(cancel, 60);
            return self
                .with_reader(key, cancel, |reader| incremental::refresh(reader, cancel))
                .map_err(|e| e.to_string());
        }
        let sql = match p.sql_dialect() {
            "sqlite" => SQLITE,
            "mysql" | "mariadb" => MYSQL,
            "postgres" => PG,
            _ => return Err("全库画布支持 SQLite、MySQL、MariaDB 和 PostgreSQL".into()),
        };
        let mut current = p.clone();
        current.config.query_timeout = 60;
        crate::scope::apply(&mut current.config, scope)?;
        if let Some(key) = self
            .server_key(&current, c, scope)
            .map_err(|e| e.to_string())?
        {
            let operation = crate::execution::Operation::new(cancel, 60);
            let patch = self
                .server_diagram(key, &current, c, &operation)
                .map_err(|e| e.to_string())?;
            if let Some(diagram) = patch {
                return Ok(diagram);
            }
            operation.check().map_err(|e| e.to_string())?;
            // A failed aggregate may have aborted the original transaction.
            // Use a fresh handle but keep the same deadline.
            let mut db = self
                .open_operation(&current, c, cancel)
                .map_err(|e| e.to_string())?;
            let result = db.query(sql, &[], 50000).map_err(|e| e.to_string())?;
            if cancel.is_cancelled() {
                return Err(crate::QueryError::Cancelled.to_string());
            }
            return parse(result).map(Arc::new);
        }
        parse(self.inspect(p, c, scope, sql, 50000, cancel)?).map(Arc::new)
    }
    pub fn sample(
        &self,
        p: &Profile,
        c: &Credentials,
        cancel: &QueryCancel,
    ) -> Result<Sample, String> {
        let start = std::time::Instant::now();
        let (sql, labels) = match p.sql_dialect() {
            "sqlite" => (
                "SELECT (SELECT page_count FROM pragma_page_count),(SELECT page_size FROM pragma_page_size),(SELECT freelist_count FROM pragma_freelist_count)",
                ["总页数", "页大小 B", "空闲页"],
            ),
            "postgres" => (
                "SELECT count(*),count(*) FILTER (WHERE state='active'),count(*) FILTER (WHERE wait_event_type='Lock') FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid()",
                ["其他会话", "活跃会话", "锁等待"],
            ),
            "mysql" | "mariadb" => (
                "SELECT count(*),coalesce(sum(command<>'Sleep'),0),coalesce(sum(time>=30 AND command<>'Sleep'),0) FROM information_schema.processlist WHERE id<>connection_id()",
                ["可见会话", "活跃会话", "运行 ≥30s"],
            ),
            _ => {
                self.test_connection_with_cancel(p, c, cancel)
                    .map_err(|e| e.to_string())?;
                return Ok(Sample {
                    elapsed_ms: start.elapsed().as_millis() as u64,
                    metrics: vec![],
                });
            }
        };
        let set = self.inspect(p, c, "", sql, 1, cancel)?;
        let row = set.rows.first().ok_or("监控无结果")?;
        let metrics = labels
            .into_iter()
            .zip(row)
            .map(|(name, v)| {
                (
                    name.into(),
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string()),
                )
            })
            .collect();
        Ok(Sample {
            elapsed_ms: start.elapsed().as_millis() as u64,
            metrics,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagram_retains_composite_implicit_and_unresolved_references() {
        let dir = tempfile::tempdir().unwrap();
        let p = Profile {
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: dir.path().join("links.db").to_string_lossy().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let q = QueryService::new(dir.path());
        let c = Credentials::default();
        q.execute(
            &p,
            &c,
            "CREATE TABLE Pair(x,y, PRIMARY KEY(x,y));
            CREATE TABLE Owner(id INTEGER PRIMARY KEY);
            CREATE TABLE Items(A,B,owner_id REFERENCES owner,missing REFERENCES Absent(id),
                FOREIGN KEY(a,b) REFERENCES pair(x,y));
            CREATE TABLE Other(A,B)",
            1,
        )
        .unwrap();
        let diagram = q.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
        let edges = &diagram["Items"].outbound;
        assert_eq!(edges.len(), 4);
        for (target, label) in [
            ("Pair", "A → Pair.x"),
            ("Pair", "B → Pair.y"),
            ("Owner", "owner_id → Owner.PK"),
            ("Absent", "missing → Absent.id"),
        ] {
            assert!(edges.contains(&(target.into(), label.into())));
            assert!(diagram[target].inbound.contains("Items"));
        }
        assert!(diagram["Other"].outbound.is_empty());
    }

    #[test]
    fn catalog_uses_literal_system_prefixes_and_canonical_foreign_keys() {
        let dir = tempfile::tempdir().unwrap();
        let p = Profile {
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: dir.path().join("catalog.db").to_string_lossy().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let q = QueryService::new(dir.path());
        let c = Credentials::default();
        q.execute(
            &p,
            &c,
            "CREATE TABLE SQLiteSales(Id INTEGER PRIMARY KEY AUTOINCREMENT);
            CREATE TABLE Items (OrderId INTEGER, amount INTEGER, total INTEGER AS (amount*2),
            FOREIGN KEY(orderid) REFERENCES sqlitesales(id))",
            1,
        )
        .unwrap();
        let diagram = q.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
        assert!(diagram.contains_key("SQLiteSales"));
        assert_eq!(diagram.len(), 2);
        assert!(diagram["SQLiteSales"].inbound.contains("Items"));
        assert!(
            diagram["Items"]
                .fields
                .iter()
                .any(|f| f.starts_with("total "))
        );
        let catalog = q.tables(&p, &c, "").unwrap();
        assert!(catalog.iter().any(|t| t.name == "SQLiteSales"));
        assert!(!catalog.iter().any(|t| t.name == "sqlite_sequence"));
    }
    #[test]
    fn catalog_and_health_use_real_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let p = Profile {
            config: superlink_domain::ConnectionConfig {
                kind: "sqlite".into(),
                database: dir.path().join("db").to_string_lossy().into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let q = QueryService::new(dir.path());
        let c = Credentials::default();
        assert!(q.sample(&p, &c, &QueryCancel::new()).is_err());
        assert!(!std::path::Path::new(&p.config.database).exists());
        q.execute(&p,&c,"create table a(id integer primary key); create table b(k references a(id));create table isolated(n)",1).unwrap();
        let diagram = q.diagram(&p, &c, "", &QueryCancel::new()).unwrap();
        assert_eq!(diagram.len(), 3);
        assert!(diagram["a"].inbound.contains("b"));
        assert_eq!(diagram["b"].outbound.len(), 1);
        assert_eq!(
            q.sample(&p, &c, &QueryCancel::new()).unwrap().metrics.len(),
            3
        );
    }
}
