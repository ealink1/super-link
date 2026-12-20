//! Ordered keyset scan. Recheck the entire preview in stable snapshots before
//! executing any DML. Only one bounded page of rows is retained at a time.
use crate::{
    Credentials, QueryCancel, QueryService,
    execution::{Connection, Operation},
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use superlink_domain::Profile;
use superlink_sql::{
    Object, RowChange, TableChanges, TableInfo, object_name, placeholder, quote_identifier,
};

const PAGE: usize = 128;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Preview,
    Write,
    Verify,
}
pub struct Endpoint {
    pub profile: Profile,
    pub credentials: Credentials,
    pub object: Object,
    pub info: TableInfo,
}
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub scanned: usize,
    pub inserted: usize,
    pub updated: usize,
    pub examples: Vec<String>,
    digest: [u8; 32],
}
struct Scan<'a> {
    src: &'a Endpoint,
    dst: &'a Endpoint,
    fields: Vec<String>,
    key: usize,
    cancel: &'a QueryCancel,
}
fn column_type(s: &str) -> Option<&'static str> {
    match s.to_ascii_lowercase().as_str() {
        "smallint" | "bigint" | "integer" | "int" | "int2" | "int4" | "int8" => Some("integer"),
        "text" | "varchar" | "character varying" => Some("text"),
        "real" | "double precision" | "float8" => Some("real"),
        _ => None,
    }
}
impl Endpoint {
    fn select(&self, names: &[String], key: usize) -> Result<(String, String), String> {
        let kind = self.profile.sql_dialect();
        let table = object_name(kind, &self.object).map_err(|e| e.to_string())?;
        let cols = names
            .iter()
            .map(|n| quote_identifier(kind, n).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut expr = cols.join(",");
        // SQLite's dynamic typing can otherwise turn BLOBs into base64 text.
        if kind == "sqlite" {
            for col in &cols {
                expr += &format!(",typeof({col})")
            }
        } else if kind == "postgres" {
            // Check on the server as agents may already have mapped a special
            // float to null by the time we receive JSON.
            let guards = names
                .iter()
                .zip(&cols)
                .filter(|(n, _)| {
                    self.info.columns.iter().any(|c| {
                        c.name.as_str() == n.as_str() && column_type(&c.data_type) == Some("real")
                    })
                })
                .map(|(_, col)| format!("CAST({col} AS text) IN ('NaN','Infinity','-Infinity')"))
                .collect::<Vec<_>>();
            if !guards.is_empty() {
                expr += &format!(", CASE WHEN {} THEN 1 ELSE 0 END", guards.join(" OR "));
            }
        }
        Ok((format!("SELECT {expr} FROM {table}"), cols[key].clone()))
    }
    fn page(
        &self,
        db: &mut Connection,
        sql: &str,
        args: &[Value],
        width: usize,
    ) -> Result<Vec<Vec<Value>>, String> {
        let mut data = db
            .query(sql, args, PAGE as u32 + 1)
            .map_err(|e| e.to_string())?;
        if data.truncated || data.rows.len() > PAGE {
            return Err("数据页过大或目标键不唯一，请检查主键和字段长度".into());
        }
        for row in &mut data.rows {
            if self.profile.sql_dialect() == "sqlite" {
                if row.len() != 2 * width || row[width..].iter().any(|v| v == "blob") {
                    return Err("全表同步不支持二进制值".into());
                }
                for (value, ty) in row[..width].iter().zip(&row[width..]) {
                    if (value.is_null() && ty != "null")
                        || value
                            .as_str()
                            .is_some_and(|s| s.contains(char::REPLACEMENT_CHARACTER))
                    {
                        return Err("检测到无法无损确认的 SQLite 文本或数值，已停止同步".into());
                    }
                }
                row.truncate(width);
            } else if row.len() == width + 1 && row.pop().and_then(|v| v.as_i64()) != Some(0) {
                return Err("浮点列含 NaN 或无穷值，无法保证无损同步".into());
            }
            if row.len() != width || row.iter().any(|v| v.is_array() || v.is_object()) {
                return Err("字段类型或列数不匹配".into());
            }
        }
        Ok(data.rows)
    }
}

impl<'a> Scan<'a> {
    fn new(src: &'a Endpoint, dst: &'a Endpoint, cancel: &'a QueryCancel) -> Result<Self, String> {
        if src.profile.id == dst.profile.id && src.object == dst.object {
            return Err("来源与目标是同一张表".into());
        }
        for ep in [src, dst] {
            if !matches!(ep.profile.sql_dialect(), "sqlite" | "postgres")
                || ep.info.columns.len() > 256
                || ep.info.columns.iter().filter(|c| c.key == "PRI").count() != 1
            {
                return Err("仅支持 SQLite、PostgreSQL，要求单列整数主键且不超过 256 列".into());
            }
        }
        if src.info.columns.len() != dst.info.columns.len() {
            return Err("字段数量不同".into());
        }
        let mut fields = vec![];
        let mut key = None;
        for (i, c) in dst.info.columns.iter().enumerate() {
            let s = src
                .info
                .columns
                .iter()
                .find(|s| s.name == c.name)
                .ok_or("字段名不同")?;
            let ty = column_type(&c.data_type);
            if !c.writable()
                || ty.is_none()
                || ty != column_type(&s.data_type)
                || s.key != c.key
                || fields.contains(&c.name)
            {
                return Err(format!(
                    "字段 {} 不兼容，仅支持可写的整数、文本、浮点字段",
                    c.name
                ));
            }
            if c.key == "PRI" && ty == Some("integer") {
                key = Some(i)
            }
            fields.push(c.name.clone());
        }
        Ok(Self {
            src,
            dst,
            fields,
            key: key.ok_or("需要整数主键")?,
            cancel,
        })
    }
    fn check(&self) -> Result<(), String> {
        if self.cancel.is_cancelled() {
            Err("已停止全表同步".into())
        } else {
            Ok(())
        }
    }
    fn scan(
        &self,
        source: &mut Connection,
        target: &mut Connection,
        phase: Phase,
        progress: &impl Fn(usize, Phase),
    ) -> Result<Report, String> {
        let mut report = Report::default();
        let mut hash = Sha256::new();
        for ep in [self.src, self.dst] {
            hash.update(
                serde_json::to_vec(&(&ep.profile.id, ep.profile.revision, &ep.object, &ep.info))
                    .map_err(|_| "无法校验元数据")?,
            );
        }
        let (from, pk) = self.src.select(&self.fields, self.key)?;
        let (dest, locator) = self.dst.select(&self.fields, self.key)?;
        let kind = self.dst.profile.sql_dialect();
        let mut cursor: Option<i64> = None;
        loop {
            self.check()?;
            let condition = if cursor.is_some() {
                format!(
                    "WHERE {pk} > {}",
                    placeholder(self.src.profile.sql_dialect(), 1)
                )
            } else {
                String::new()
            };
            let args = cursor.map(Value::from);
            let rows = self.src.page(
                source,
                &format!("{from} {condition} ORDER BY {pk} LIMIT {PAGE}"),
                args.as_slice(),
                self.fields.len(),
            )?;
            if rows.is_empty() {
                break;
            }
            let ids: Vec<_> = rows.iter().map(|r| r[self.key].clone()).collect();
            for id in &ids {
                let n = id.as_i64().ok_or("主键存在空值或不是整数")?;
                if cursor.is_some_and(|p| p >= n) {
                    return Err("主键顺序异常或重复".into());
                }
                cursor = Some(n);
            }
            self.check()?;
            let slots = (1..=ids.len())
                .map(|i| placeholder(kind, i))
                .collect::<Vec<_>>()
                .join(",");
            let mut existing = BTreeMap::new();
            for row in self.dst.page(
                target,
                &format!("{dest} WHERE {locator} IN ({slots})"),
                &ids,
                self.fields.len(),
            )? {
                let id = row[self.key].as_i64().ok_or("目标主键类型错误")?;
                if existing.insert(id, row).is_some() {
                    return Err("目标主键重复".into());
                }
            }
            let mut changes = TableChanges {
                object: self.dst.object.clone(),
                revision: self.dst.profile.revision,
                check_original: true,
                ..Default::default()
            };
            for row in rows {
                let old = existing.remove(&row[self.key].as_i64().unwrap());
                if phase == Phase::Verify {
                    if old.as_ref() != Some(&row) {
                        return Err(
                            "回读结果与来源不一致，已停止提交，请检查触发器和类型转换".into()
                        );
                    }
                } else {
                    serde_json::to_writer(&mut hash, &(&row, &old))
                        .map_err(|_| "无法计算数据摘要")?;
                }
                report.scanned += 1;
                if old.as_ref() == Some(&row) {
                    continue;
                }
                let mut values = Map::new();
                for (i, v) in row.into_iter().enumerate() {
                    if old.as_ref().is_none_or(|r| r[i] != v) {
                        values.insert(self.fields[i].clone(), v);
                    }
                }
                let (action, original) = if let Some(old) = old {
                    report.updated += 1;
                    ("update", self.fields.iter().cloned().zip(old).collect())
                } else {
                    report.inserted += 1;
                    ("insert", Map::new())
                };
                if report.examples.len() < 5 {
                    report.examples.push(format!(
                        "第 {} 行 · {} · {}",
                        report.scanned,
                        if action == "insert" {
                            "新增"
                        } else {
                            "更新"
                        },
                        values
                            .keys()
                            .take(8)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                changes.rows.push(RowChange {
                    kind: action.into(),
                    original,
                    values,
                });
            }
            if !changes.rows.is_empty() {
                let statements = superlink_sql::build_changes(kind, &changes, &self.dst.info)
                    .map_err(|e| e.to_string())?;
                if phase == Phase::Write {
                    for stmt in statements {
                        self.check()?;
                        let args = stmt.args.iter().map(|v| v.to_json()).collect::<Vec<_>>();
                        if target
                            .query(&stmt.sql, &args, 1)
                            .map_err(|_| "写入失败，请检查目标约束和字段类型")?
                            .rows_affected
                            != 1
                        {
                            return Err("目标记录发生冲突".into());
                        }
                    }
                }
            }
            progress(report.scanned, phase);
            if ids.len() < PAGE {
                break;
            }
        }
        report.digest = hash.finalize().into();
        Ok(report)
    }
}

impl QueryService {
    pub fn full_sync(
        &self,
        mut src: Endpoint,
        mut dst: Endpoint,
        approved: Option<&Report>,
        cancel: &QueryCancel,
        progress: impl Fn(usize, Phase),
    ) -> Result<Report, String> {
        for ep in [&mut src, &mut dst] {
            crate::scope::apply(&mut ep.profile.config, &ep.object.scope)?;
        }
        crate::execution_policy::authorize(&dst.profile, "UPDATE target", true, "data")?;
        let scan = Scan::new(&src, &dst, cancel)?;
        scan.check()?;
        let _timer = Operation::new(cancel, 1800);
        let left = QueryCancel::new();
        let right = QueryCancel::new();
        let (l, r) = (left.clone(), right.clone());
        cancel.on_cancel(move || {
            l.cancel();
            r.cancel();
        });
        let mut source = self
            .open_operation(&src.profile, &src.credentials, &left)
            .map_err(|e| e.to_string())?;
        let mut target = self
            .open_operation(&dst.profile, &dst.credentials, &right)
            .map_err(|e| e.to_string())?;
        if !source.transactional() || !target.transactional() {
            return Err("驱动不支持稳定快照".into());
        }
        if approved.is_some() && dst.profile.sql_dialect() == "sqlite" {
            target
                .query("PRAGMA foreign_keys = ON", &[], 1)
                .map_err(|_| "目标库无法开启外键校验")?;
        }
        for (db, ep, writing) in [
            (&mut source, &src, false),
            (&mut target, &dst, approved.is_some()),
        ] {
            let begin = match ep.profile.sql_dialect() {
                "postgres" => "BEGIN ISOLATION LEVEL REPEATABLE READ",
                _ if writing => "BEGIN IMMEDIATE",
                _ => "BEGIN",
            };
            db.query(begin, &[], 1).map_err(|e| e.to_string())?;
        }
        let result = (|| {
            let preview = scan.scan(&mut source, &mut target, Phase::Preview, &progress)?;
            if let Some(expected) = approved {
                if expected != &preview {
                    return Err("数据或配置已变化，请重新预览".to_owned());
                }
                let applied = scan.scan(&mut source, &mut target, Phase::Write, &progress)?;
                if applied != preview {
                    return Err("同步期间快照变化".to_owned());
                }
                // Verify all pages after the final write. Triggers may affect earlier pages.
                let checked = scan.scan(&mut source, &mut target, Phase::Verify, &progress)?;
                if checked.scanned != preview.scanned {
                    return Err("回读行数与预览不符".into());
                }
            }
            scan.check()?;
            Ok(preview)
        })();
        let _ = source.query("ROLLBACK", &[], 1);
        if result.is_ok() && approved.is_some() && !cancel.is_cancelled() {
            target
                .query("COMMIT", &[], 1)
                .map_err(|_| "无法确认同步提交结果，请刷新核对")?;
        } else {
            let rollback = target.query("ROLLBACK", &[], 1);
            if approved.is_some() && rollback.is_err() {
                return Err("回滚结果待核对，请刷新目标表".into());
            }
            scan.check()?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superlink_domain::ConnectionConfig;
    #[test]
    fn cross_database_large_sync_requires_current_preview() {
        let dir = tempfile::tempdir().unwrap();
        let service = QueryService::new(dir.path());
        let endpoint = |id: &str| Endpoint {
            profile: Profile {
                id: id.into(),
                config: ConnectionConfig {
                    kind: "sqlite".into(),
                    database: dir.path().join(id).to_string_lossy().into(),
                    ..Default::default()
                },
                ..Default::default()
            },
            credentials: Credentials::default(),
            object: Object {
                name: "t".into(),
                ..Default::default()
            },
            info: TableInfo {
                columns: ["id", "v"]
                    .map(|name| superlink_sql::ColumnDefinition {
                        name: name.into(),
                        key: if name == "id" { "PRI" } else { "" }.into(),
                        data_type: "INTEGER".into(),
                        ..Default::default()
                    })
                    .to_vec(),
                ..Default::default()
            },
        };
        let run = |id, sql| {
            service
                .execute(&endpoint(id).profile, &Credentials::default(), sql, 10)
                .unwrap()
        };
        for id in ["a", "b"] {
            run(id, "CREATE TABLE t(id INTEGER PRIMARY KEY,v INTEGER)");
        }
        run(
            "a",
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1200) INSERT INTO t SELECT i,i FROM n",
        );
        run("b", "INSERT INTO t VALUES(1,0),(2000,0)");
        let sync = |report| {
            service.full_sync(
                endpoint("a"),
                endpoint("b"),
                report,
                &QueryCancel::new(),
                |_, _| {},
            )
        };
        let first = sync(None).unwrap();
        assert_eq!((first.inserted, first.updated), (1199, 1));
        run("a", "UPDATE t SET v=2 WHERE id=1");
        assert!(sync(Some(&first)).is_err());
        let report = sync(None).unwrap();
        let cancel = QueryCancel::new();
        assert!(
            service
                .full_sync(
                    endpoint("a"),
                    endpoint("b"),
                    Some(&report),
                    &cancel,
                    |_, phase| if phase == Phase::Write {
                        cancel.cancel()
                    }
                )
                .is_err()
        );
        assert_eq!(run("b", "select count(*) from t").rows[0][0], 2);
        // The trigger body contains a semicolon; install the fixture as one native statement.
        superlink_drivers::NativeSqlite::open(&endpoint("b").profile.config).unwrap().query(
            "CREATE TRIGGER rewrite AFTER INSERT ON t WHEN new.id=1200 BEGIN UPDATE t SET v=-1 WHERE id=1; END",
            &[],1
        ).unwrap();
        assert!(sync(Some(&report)).unwrap_err().contains("回读"));
        assert_eq!(run("b", "select count(*) from t").rows[0][0], 2);
        run("b", "DROP TRIGGER rewrite");
        sync(Some(&report)).unwrap();
        assert_eq!(run("b", "select count(*) from t").rows[0][0], 1201);
        assert_eq!(run("b", "select v from t where id=1").rows[0][0], 2);
        run("a", "UPDATE t SET v=x'ABC0' WHERE id=1");
        assert!(sync(None).unwrap_err().contains("二进制"));
        run("a", "UPDATE t SET v=CAST(x'AB' AS TEXT) WHERE id=1");
        assert!(sync(None).unwrap_err().contains("无损"));
    }
}
