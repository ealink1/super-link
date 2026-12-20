//! 进程内 PostgreSQL 驱动。
//!
//! 覆盖 Rust 端当前用到的 query 子集：类型化取值、行预算、耗时统计。
//! 显式 TLS 要求禁止明文回退。PG 17+ 可用 sslnegotiation=direct 减少一次往返。

use std::time::{Duration, Instant};
mod reader;
mod rows;
use reader::QueryMode;
mod streaming;
mod tls;

use tls::tls_config;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use fallible_iterator::FallibleIterator;
use postgres::types::{FromSql, Type, WrongType};
use postgres::{Client, Config, NoTls, Row};
use postgres_rustls::MakeTlsConnector;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use serde_json::{Value, json};
use superlink_domain::{Column, ConnectionConfig, ResultSet};

use super::structure::{
    CheckEntry, ColumnEntry, ForeignKeyEntry, IndexEntry, IndexKind, TableEntry, TableStructure,
};

use crate::session::DriverError;

pub struct NativePostgres {
    client: Client,
    mode: QueryMode,
}

fn apply_forward(params: &mut Config, address: std::net::SocketAddr) -> Result<(), DriverError> {
    // Network::prepare already rewrote the port, including in URI mode.
    // postgres::Config::port appends a port instead of replacing one.
    if params.get_hosts().len() != 1
        || !params.get_hostaddrs().is_empty()
        || params.get_ports() != [address.port()]
        || !address.ip().is_loopback()
    {
        return Err(DriverError::Native(
            "PostgreSQL 隧道地址与连接配置不匹配".into(),
        ));
    }
    params.hostaddr(address.ip());
    Ok(())
}

impl NativePostgres {
    pub fn set_cancellation(&self, cancel: &superlink_infra::QueryCancel) {
        let token = self.client.cancel_token();
        cancel.on_cancel(move || {
            let _ = token.cancel_query(NoTls);
        });
    }
    pub fn open(config: &ConnectionConfig) -> Result<Self, DriverError> {
        let host = if config.host.trim().is_empty() {
            "127.0.0.1"
        } else {
            config.host.trim()
        };
        let source = if !config.dsn.is_empty() {
            &config.dsn
        } else {
            &config.uri
        };
        let mut params: Config = if source.is_empty() {
            Config::new()
        } else {
            source
                .parse()
                .map_err(|_| DriverError::Native("PostgreSQL DSN 无效".into()))?
        };
        if source.is_empty() {
            params
                .host(host)
                .port(if config.port == 0 { 5432 } else { config.port });
        }
        if let Some(address) = config
            .extra
            .get("rustConnectAddress")
            .and_then(Value::as_str)
        {
            let address: std::net::SocketAddr = address
                .parse()
                .map_err(|_| DriverError::Native("转发地址无效".into()))?;
            apply_forward(&mut params, address)?;
        }
        // 连接串 / 连接参数里的 query 项合并进 libpq 风格选项；未知键忽略。
        let mut transport = std::borrow::Cow::Borrowed(config);
        for (key, value) in
            super::connection_params::merged_params(&config.uri, &config.connection_params)
        {
            match key.to_ascii_lowercase().as_str() {
                "application_name" | "application name" => {
                    params.application_name(&value);
                }
                "sslmode" if config.ssl_mode.is_empty() => transport.to_mut().ssl_mode = value,
                "sslrootcert" if config.ssl_ca_path.is_empty() => {
                    transport.to_mut().ssl_ca_path = value
                }
                "sslnegotiation" => {
                    use postgres::config::SslNegotiation;
                    params.ssl_negotiation(match value.to_ascii_lowercase().as_str() {
                        "direct" => SslNegotiation::Direct,
                        "postgres" => SslNegotiation::Postgres,
                        _ => {
                            return Err(DriverError::Native(
                                "无效的 PostgreSQL TLS 协商模式".into(),
                            ));
                        }
                    });
                }
                "options" => {
                    params.options(&value);
                }
                "connect_timeout" | "connect timeout" => {
                    if let Ok(seconds) = value.parse::<u64>() {
                        params.connect_timeout(Duration::from_secs(seconds));
                    }
                }
                _ => {}
            }
        }
        params.application_name("SuperLink");
        if source.is_empty() && !config.user.trim().is_empty() {
            params.user(config.user.trim());
        }
        if source.is_empty() && !config.password.is_empty() {
            params.password(&config.password);
        }
        if source.is_empty() && !config.database.trim().is_empty() {
            params.dbname(config.database.trim());
        }
        params.connect_timeout(Duration::from_secs(if config.timeout == 0 {
            10
        } else {
            u64::from(config.timeout)
        }));
        let direct = params.get_ssl_negotiation() == postgres::config::SslNegotiation::Direct;
        if params.get_ssl_mode() == postgres::config::SslMode::Require
            && transport.ssl_mode.is_empty()
        {
            transport.to_mut().use_ssl = true;
        }
        let client = match tls_config(&transport)? {
            None if direct => return Err(DriverError::Native("直接 TLS 协商需要启用 SSL".into())),
            Some(mut tls) => {
                // Never let the default Prefer mode downgrade an explicit TLS request.
                params.ssl_mode(postgres::config::SslMode::Require);
                if direct {
                    tls.alpn_protocols = vec![b"postgresql".to_vec()];
                }
                let connector = MakeTlsConnector::new(tokio_rustls::TlsConnector::from(
                    std::sync::Arc::new(tls),
                ));
                params.connect(connector)
            }
            None => params.connect(NoTls),
        }
        .map_err(|err| {
            let text = err.to_string();
            // 握手即断开基本只有两类原因：openGauss/GaussDB 的 sha256 认证，
            // 或服务端要求非标准 SSL 协商，需要独立 Rust Gauss 协议实现。
            let hint = if text.contains("connection closed") || text.contains("communicating") {
                "（服务端在握手阶段断开：openGauss/GaussDB 的 sha256 认证或非标准 SSL 协商不受支持，请改用 agent）"
            } else {
                ""
            };
            DriverError::Native(format!("连接 PostgreSQL 失败：{text}{hint}"))
        })?;
        Ok(Self {
            client,
            mode: QueryMode::Standard,
        })
    }

    pub fn revision(&self) -> &'static str {
        "native-postgres"
    }

    pub fn query(
        &mut self,
        sql: &str,
        args: &[Value],
        max_rows: u32,
    ) -> Result<ResultSet, DriverError> {
        self.query_display(
            sql,
            args,
            max_rows,
            crate::budget::DisplayRows::new(&mut Default::default(), None),
        )
    }

    pub fn query_display(
        &mut self,
        sql: &str,
        args: &[Value],
        max_rows: u32,
        mut output: crate::budget::DisplayRows<'_>,
    ) -> Result<ResultSet, DriverError> {
        let started = Instant::now();
        let (columns, affected, truncated) = self.read_rows(
            sql,
            args,
            max_rows,
            |metadata| {
                Ok(metadata
                    .iter()
                    .map(|column| Column {
                        id: column.name().to_string(),
                        name: column.name().to_string(),
                    })
                    .collect::<Vec<_>>())
            },
            |columns, values| output.push(columns, values),
        )?;

        Ok(ResultSet {
            columns,
            rows: output.tail(),
            messages: Vec::new(),
            rows_affected: affected,
            truncated,
            duration_ns: started.elapsed().as_nanos() as u64,
        })
    }
}

/// public 之外的 schema 用 schema.table 限定，避免同名表冲突。
fn qualify(schema: &str, name: &str) -> String {
    if schema == "public" {
        name.to_string()
    } else {
        format!("{schema}.{name}")
    }
}

/// schema.table 拆分；无前缀按 public 处理。
fn split_table(table: &str) -> (String, String) {
    match table.split_once('.') {
        Some((schema, name)) => (schema.to_string(), name.to_string()),
        None => ("public".to_string(), table.to_string()),
    }
}

/// (索引名, 是否唯一, 列名, 访问方法, 注释) 按索引名合并，保持列顺序。
type IndexRow = (String, bool, String, String, Option<String>);
fn group_indexes(rows: Vec<IndexRow>) -> Vec<IndexEntry> {
    let mut list: Vec<IndexEntry> = Vec::new();
    for (name, unique, column, method, comment) in rows {
        match list.iter_mut().find(|entry| entry.name == name) {
            Some(entry) => entry.columns.push(column),
            None => list.push(IndexEntry {
                columns: vec![column],
                name,
                unique,
                kind: if unique {
                    IndexKind::Unique
                } else {
                    IndexKind::Normal
                },
                method,
                comment,
            }),
        }
    }
    list
}

/// (约束名, 本地列, 引用表, 引用列) 按约束名合并。
fn group_foreign_keys(rows: Vec<(String, String, String, String)>) -> Vec<ForeignKeyEntry> {
    let mut list: Vec<ForeignKeyEntry> = Vec::new();
    for (name, column, referenced_table, referenced_column) in rows {
        match list.iter_mut().find(|entry| entry.name == name) {
            Some(entry) => {
                entry.columns.push(column);
                entry.referenced_columns.push(referenced_column);
            }
            None => list.push(ForeignKeyEntry {
                columns: vec![column],
                name,
                referenced_table,
                referenced_columns: vec![referenced_column],
            }),
        }
    }
    list
}

/// `pg_get_constraintdef` 返回 `CHECK ((x > 0))`，去掉前缀只留表达式。
fn strip_check_prefix(definition: &str) -> String {
    definition
        .trim()
        .strip_prefix("CHECK")
        .unwrap_or(definition)
        .trim()
        .to_owned()
}

fn table_kind(raw: &str) -> &'static str {
    if raw.eq_ignore_ascii_case("VIEW") {
        "view"
    } else {
        "table"
    }
}

impl NativePostgres {
    /// 单事务执行多条语句；PG 的 DDL 是事务性的，失败可完整回滚。
    pub fn execute_batch(&mut self, statements: &[String]) -> Result<(), DriverError> {
        if !matches!(self.mode, QueryMode::Standard | QueryMode::Interactive) {
            return Err(DriverError::Native("只读会话不能执行批量事务".into()));
        }
        self.mode = QueryMode::Interactive;
        let mut transaction = self
            .client
            .transaction()
            .map_err(|err| DriverError::Native(format!("开启事务失败：{err}")))?;
        for statement in statements {
            transaction
                .batch_execute(statement)
                .map_err(|err| DriverError::Native(format!("执行失败：{err}")))?;
        }
        transaction
            .commit()
            .map_err(|err| DriverError::Native(format!("提交失败：{err}")))
    }
}

/// 结构浏览：系统 schema 之外的普通表与视图。
impl NativePostgres {
    /// 列出服务器上的普通数据库；打开具体库的表时由上层按库名重新连接。
    pub fn databases(&mut self) -> Result<Vec<String>, DriverError> {
        let rows = self
            .client
            .query(
                "SELECT datname FROM pg_catalog.pg_database \
                 WHERE datallowconn AND NOT datistemplate ORDER BY datname LIMIT 4096",
                &[],
            )
            .map_err(|err| DriverError::Native(format!("读取数据库列表失败：{err}")))?;
        Ok(rows.into_iter().map(|row| row.get(0)).collect())
    }

    pub fn tables(&mut self) -> Result<Vec<TableEntry>, DriverError> {
        let rows = self
            .client
            .query(
                "SELECT table_schema, table_name, table_type
                 FROM information_schema.tables
                 WHERE table_schema NOT IN ('pg_catalog', 'information_schema')
                 ORDER BY table_schema, table_name LIMIT 10000",
                &[],
            )
            .map_err(|err| DriverError::Native(format!("读取表列表失败：{err}")))?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let schema: String = row.get(0);
                let name: String = row.get(1);
                let kind: String = row.get(2);
                TableEntry {
                    name: qualify(&schema, &name),
                    kind: table_kind(&kind).to_string(),
                }
            })
            .collect())
    }

    pub fn structure(&mut self, table: &str) -> Result<TableStructure, DriverError> {
        Ok(TableStructure {
            columns: self.columns(table)?,
            indexes: self.indexes(table)?,
            foreign_keys: self.foreign_keys(table)?,
            checks: self.checks(table)?,
        })
    }

    fn checks(&mut self, table: &str) -> Result<Vec<CheckEntry>, DriverError> {
        let (schema, name) = split_table(table);
        let rows = self
            .client
            .query(
                "SELECT con.conname, pg_get_constraintdef(con.oid)
                 FROM pg_constraint con
                 JOIN pg_class cl ON cl.oid = con.conrelid
                 JOIN pg_namespace ns ON ns.oid = cl.relnamespace
                 WHERE con.contype = 'c' AND ns.nspname = $1 AND cl.relname = $2
                 ORDER BY con.conname LIMIT 4096",
                &[&schema, &name],
            )
            .map_err(|err| DriverError::Native(format!("读取检查约束失败：{err}")))?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let definition: String = row.get(1);
                CheckEntry {
                    name: row.get(0),
                    expression: strip_check_prefix(&definition),
                }
            })
            .collect())
    }

    /// COMMENT ON COLUMN 的注释，按列名返回（无注释的列不出现或为 None）。
    fn column_comments(
        &mut self,
        schema: &str,
        table: &str,
    ) -> Result<Vec<(String, Option<String>)>, DriverError> {
        let rows = self
            .client
            .query(
                "SELECT a.attname, d.description
                 FROM pg_class c
                 JOIN pg_namespace n ON n.oid = c.relnamespace
                 JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
                 LEFT JOIN pg_description d ON d.objoid = c.oid AND d.objsubid = a.attnum
                 WHERE n.nspname = $1 AND c.relname = $2 LIMIT 4096",
                &[&schema, &table],
            )
            .map_err(|err| DriverError::Native(format!("读取列注释失败：{err}")))?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get::<_, String>(0), row.get::<_, Option<String>>(1)))
            .collect())
    }

    /// pg_index + unnest(indkey)：表达式索引（attnum = 0）会被内连接过滤掉。
    fn indexes(&mut self, table: &str) -> Result<Vec<IndexEntry>, DriverError> {
        let (schema, name) = split_table(table);
        let rows = self
            .client
            .query(
                "SELECT i.relname, ix.indisunique, a.attname, am.amname,
                        (SELECT d.description FROM pg_description d
                         WHERE d.objoid = i.oid AND d.objsubid = 0)
                 FROM pg_class t
                 JOIN pg_namespace n ON n.oid = t.relnamespace
                 JOIN pg_index ix ON ix.indrelid = t.oid
                 JOIN pg_class i ON i.oid = ix.indexrelid
                 JOIN pg_am am ON am.oid = i.relam
                 JOIN LATERAL unnest(ix.indkey) WITH ORDINALITY AS k(attnum, ord) ON true
                 JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum
                 WHERE n.nspname = $1 AND t.relname = $2
                 ORDER BY i.relname, k.ord LIMIT 65536",
                &[&schema, &name],
            )
            .map_err(|err| DriverError::Native(format!("读取索引失败：{err}")))?;
        Ok(group_indexes(
            rows.into_iter()
                .map(|row| {
                    (
                        row.get::<_, String>(0),
                        row.get::<_, bool>(1),
                        row.get::<_, String>(2),
                        row.get::<_, String>(3).to_uppercase(),
                        row.get::<_, Option<String>>(4),
                    )
                })
                .collect(),
        ))
    }

    /// pg_constraint 的 conkey/confkey 位置对齐，复合外键不会串列。
    fn foreign_keys(&mut self, table: &str) -> Result<Vec<ForeignKeyEntry>, DriverError> {
        let (schema, name) = split_table(table);
        let rows = self
            .client
            .query(
                "SELECT con.conname, att.attname, fcl.relname, fatt.attname
                 FROM pg_constraint con
                 JOIN pg_class cl ON cl.oid = con.conrelid
                 JOIN pg_namespace ns ON ns.oid = cl.relnamespace
                 JOIN LATERAL unnest(con.conkey, con.confkey) WITH ORDINALITY
                      AS k(attnum, fattnum, ord) ON true
                 JOIN pg_attribute att ON att.attrelid = con.conrelid AND att.attnum = k.attnum
                 JOIN pg_attribute fatt ON fatt.attrelid = con.confrelid AND fatt.attnum = k.fattnum
                 JOIN pg_class fcl ON fcl.oid = con.confrelid
                 WHERE con.contype = 'f' AND ns.nspname = $1 AND cl.relname = $2
                 ORDER BY con.conname, k.ord LIMIT 65536",
                &[&schema, &name],
            )
            .map_err(|err| DriverError::Native(format!("读取外键失败：{err}")))?;
        Ok(group_foreign_keys(
            rows.into_iter()
                .map(|row| {
                    (
                        row.get::<_, String>(0),
                        row.get::<_, String>(1),
                        row.get::<_, String>(2),
                        row.get::<_, String>(3),
                    )
                })
                .collect(),
        ))
    }

    /// 列定义；主键通过 table_constraints 单独查询后合并。
    pub fn columns(&mut self, table: &str) -> Result<Vec<ColumnEntry>, DriverError> {
        let (schema, name) = split_table(table);
        let rows = self
            .client
            .query(
                "SELECT column_name, data_type, is_nullable, column_default,
                    CASE WHEN to_jsonb(c)->>'is_generated' = 'ALWAYS' OR to_jsonb(c)->>'identity_generation' = 'ALWAYS' THEN 'generated' ELSE '' END
                 FROM information_schema.columns c
                 WHERE table_schema = $1 AND table_name = $2
                 ORDER BY ordinal_position LIMIT 4096",
                &[&schema, &name],
            )
            .map_err(|err| DriverError::Native(format!("读取列失败：{err}")))?;

        let primary: Vec<String> = self
            .client
            .query(
                "SELECT kcu.column_name
                 FROM information_schema.table_constraints tc
                 JOIN information_schema.key_column_usage kcu
                   ON tc.constraint_name = kcu.constraint_name
                  AND tc.table_schema = kcu.table_schema
                 WHERE tc.constraint_type = 'PRIMARY KEY'
                   AND tc.table_schema = $1 AND tc.table_name = $2 LIMIT 4096",
                &[&schema, &name],
            )
            .map_err(|err| DriverError::Native(format!("读取主键失败：{err}")))?
            .into_iter()
            .map(|row| row.get::<_, String>(0))
            .collect();

        let comments = self.column_comments(&schema, &name)?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let column: String = row.get(0);
                let data_type: String = row.get(1);
                let nullable: String = row.get(2);
                let default_value: Option<String> = row.get(3);
                let comment = comments
                    .iter()
                    .find(|(name, _)| name == &column)
                    .and_then(|(_, comment)| comment.clone());
                ColumnEntry {
                    primary_key: primary.iter().any(|name| name == &column),
                    name: column,
                    data_type,
                    nullable: nullable.eq_ignore_ascii_case("YES"),
                    default_value,
                    extra: row.get(4),
                    comment,
                }
            })
            .collect())
    }
}

fn wrong(err: postgres::Error) -> DriverError {
    DriverError::Native(format!("类型转换失败：{err}"))
}

mod arguments;
use arguments::to_params;

// JSON has no non-finite numbers. Preserve PostgreSQL's spelling rather than
// converting these distinct database values to SQL NULL.
fn float_value(value: Option<f64>) -> Value {
    match value {
        None => Value::Null,
        Some(v) if v.is_nan() => json!("NaN"),
        Some(f64::INFINITY) => json!("Infinity"),
        Some(f64::NEG_INFINITY) => json!("-Infinity"),
        Some(v) => json!(v),
    }
}

fn to_json(row: &Row, index: usize) -> Result<Value, DriverError> {
    let kind = row.columns()[index].type_().clone();
    match kind {
        Type::BOOL => Ok(json!(row.try_get::<_, Option<bool>>(index).map_err(wrong)?)),
        Type::INT2 => Ok(json!(row.try_get::<_, Option<i16>>(index).map_err(wrong)?)),
        Type::INT4 => Ok(json!(row.try_get::<_, Option<i32>>(index).map_err(wrong)?)),
        Type::INT8 => Ok(json!(row.try_get::<_, Option<i64>>(index).map_err(wrong)?)),
        Type::FLOAT4 => Ok(float_value(
            row.try_get::<_, Option<f32>>(index)
                .map_err(wrong)?
                .map(f64::from),
        )),
        Type::FLOAT8 => Ok(float_value(
            row.try_get::<_, Option<f64>>(index).map_err(wrong)?,
        )),
        Type::TEXT | Type::VARCHAR | Type::BPCHAR | Type::NAME | Type::CHAR => Ok(json!(
            row.try_get::<_, Option<String>>(index).map_err(wrong)?
        )),
        Type::BYTEA => Ok(json!(
            row.try_get::<_, Option<Vec<u8>>>(index)
                .map_err(wrong)?
                .map(|bytes| BASE64.encode(bytes))
        )),
        Type::JSON | Type::JSONB => Ok(row
            .try_get::<_, Option<Value>>(index)
            .map_err(wrong)?
            .unwrap_or(Value::Null)),
        Type::DATE => Ok(json!(
            row.try_get::<_, Option<chrono::NaiveDate>>(index)
                .map_err(wrong)?
                .map(|value| value.format("%Y-%m-%d").to_string())
        )),
        Type::TIMESTAMP => Ok(json!(
            row.try_get::<_, Option<chrono::NaiveDateTime>>(index)
                .map_err(wrong)?
                .map(|value| value.format("%Y-%m-%dT%H:%M:%S%.f").to_string())
        )),
        Type::TIMESTAMPTZ => Ok(json!(
            row.try_get::<_, Option<chrono::DateTime<chrono::Utc>>>(index)
                .map_err(wrong)?
                .map(|value| value.to_rfc3339())
        )),
        Type::TIME => Ok(json!(
            row.try_get::<_, Option<chrono::NaiveTime>>(index)
                .map_err(wrong)?
                .map(|value| value.format("%H:%M:%S%.f").to_string())
        )),
        Type::NUMERIC => Ok(json!(
            row.try_get::<_, Option<Numeric>>(index)
                .map_err(wrong)?
                .map(|value| value.0)
        )),
        Type::UUID => Ok(json!(
            row.try_get::<_, Option<PgUuid>>(index)
                .map_err(wrong)?
                .map(|value| value.0)
        )),
        _ => Err(DriverError::Native(format!(
            "暂不支持的 PostgreSQL 类型：{}",
            kind.name()
        ))),
    }
}

/// PostgreSQL NUMERIC 的二进制解码：base-10000 数字 + 标度。
///
/// 布局：int16 ndigits, int16 weight, uint16 sign, uint16 dscale, ndigits × int16。
pub struct Numeric(pub String);

impl FromSql<'_> for Numeric {
    fn from_sql(ty: &Type, raw: &[u8]) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        if *ty != Type::NUMERIC {
            return Err(Box::new(WrongType::new::<Numeric>(ty.clone())));
        }
        Ok(Numeric(decode_numeric(raw)?))
    }

    fn accepts(ty: &Type) -> bool {
        *ty == Type::NUMERIC
    }
}

pub fn decode_numeric(raw: &[u8]) -> Result<String, String> {
    if raw.len() < 8 {
        return Err("numeric 帧过短".into());
    }
    let ndigits = i16::from_be_bytes([raw[0], raw[1]]) as usize;
    let weight = i16::from_be_bytes([raw[2], raw[3]]);
    let sign = u16::from_be_bytes([raw[4], raw[5]]);
    let dscale = u16::from_be_bytes([raw[6], raw[7]]) as usize;
    match sign {
        0xC000 => return Ok("NaN".into()),
        0xD000 => return Ok("Infinity".into()),
        0xF000 => return Ok("-Infinity".into()),
        _ => {}
    }
    if raw.len() < 8 + ndigits * 2 {
        return Err("numeric 位数与帧长不符".into());
    }
    let digits: Vec<i16> = (0..ndigits)
        .map(|index| i16::from_be_bytes([raw[8 + index * 2], raw[9 + index * 2]]))
        .collect();

    let mut integer = String::new();
    if weight >= 0 {
        for position in 0..=weight as usize {
            let digit = digits.get(position).copied().unwrap_or(0);
            if position == 0 {
                integer.push_str(&digit.to_string());
            } else {
                integer.push_str(&format!("{digit:04}"));
            }
        }
    } else {
        integer.push('0');
    }
    while integer.len() > 1 && integer.starts_with('0') {
        integer.remove(0);
    }

    let mut fraction = String::new();
    if dscale > 0 {
        let mut position = weight + 1;
        while fraction.len() < dscale {
            let digit = if position >= 0 {
                digits.get(position as usize).copied().unwrap_or(0)
            } else {
                0
            };
            fraction.push_str(&format!("{digit:04}"));
            position += 1;
        }
        fraction.truncate(dscale);
    }

    let negative = sign == 0x4000;
    let mut output = String::new();
    if negative && !(integer == "0" && fraction.chars().all(|ch| ch == '0')) {
        output.push('-');
    }
    output.push_str(&integer);
    if !fraction.is_empty() {
        output.push('.');
        output.push_str(&fraction);
    }
    Ok(output)
}

/// UUID 的二进制形态是 16 字节，直接转成带连字符的十六进制。
pub struct PgUuid(pub String);

impl FromSql<'_> for PgUuid {
    fn from_sql(ty: &Type, raw: &[u8]) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
        if *ty != Type::UUID {
            return Err(Box::new(WrongType::new::<PgUuid>(ty.clone())));
        }
        if raw.len() != 16 {
            return Err("uuid 长度不是 16 字节".into());
        }
        let hex: String = raw.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(PgUuid(format!(
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )))
    }

    fn accepts(ty: &Type) -> bool {
        *ty == Type::UUID
    }
}

#[cfg(test)]
mod tests;
