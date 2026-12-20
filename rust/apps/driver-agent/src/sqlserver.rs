use futures_util::TryStreamExt;
use serde_json::{Value, json};
use superlink_domain::{Column, ConnectionConfig, ResultSet};
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};
pub struct SqlServer {
    client: tiberius::Client<Compat<tokio::net::TcpStream>>,
    runtime: tokio::runtime::Runtime,
}
impl SqlServer {
    pub fn open(config: &ConnectionConfig) -> Result<Self, String> {
        let mut options = if config.dsn.is_empty() {
            tiberius::Config::new()
        } else {
            ado_config(&config.dsn, !config.ssl_ca_path.is_empty())?
        };
        if config.dsn.is_empty() {
            options.host(&config.host);
            options.port(if config.port == 0 { 1433 } else { config.port });
        }
        if config.dsn.is_empty() && !config.database.is_empty() {
            options.database(&config.database);
        }
        if config.dsn.is_empty() {
            options.authentication(tiberius::AuthMethod::sql_server(
                &config.user,
                &config.password,
            ));
        }
        if config.use_ssl {
            options.encryption(tiberius::EncryptionLevel::Required);
        } else if config.dsn.is_empty() {
            options.encryption(tiberius::EncryptionLevel::Off);
        }
        if !config.ssl_ca_path.is_empty() {
            options.trust_cert_ca(&config.ssl_ca_path);
        }
        let address = config
            .extra
            .get("rustConnectAddress")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| options.get_addr());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "SQL Server 运行时初始化失败")?;
        let client = runtime.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(config.timeout.max(1).into()),
                async {
                    let tcp = tokio::net::TcpStream::connect(address)
                        .await
                        .map_err(|_| "SQL Server 连接失败")?;
                    tcp.set_nodelay(true)
                        .map_err(|_| "SQL Server 连接设置失败")?;
                    tiberius::Client::connect(options, tcp.compat_write())
                        .await
                        .map_err(|e| match e {
                            tiberius::error::Error::Tls(_) => {
                                "SQL Server TLS 握手失败，请检查证书信任链和主机名"
                            }
                            tiberius::error::Error::Server(_) => {
                                "SQL Server 拒绝登录，请检查账户和数据库权限"
                            }
                            _ => "SQL Server 握手失败",
                        })
                },
            )
            .await
            .map_err(|_| "SQL Server 连接超时")?
        })?;
        Ok(Self { client, runtime })
    }
    pub fn query(&mut self, text: &str, args: &[Value], limit: u32) -> Result<ResultSet, String> {
        let control = text.trim().trim_end_matches(';').to_ascii_uppercase();
        let command = match control.as_str() {
            "BEGIN" | "BEGIN TRANSACTION" | "START TRANSACTION" => Some("BEGIN TRANSACTION"),
            "COMMIT" | "COMMIT TRANSACTION" => Some("COMMIT TRANSACTION"),
            "ROLLBACK" | "ROLLBACK TRANSACTION" => Some("ROLLBACK TRANSACTION"),
            _ => None,
        };
        self.runtime.block_on(async {
            // sp_executesql cannot return with a different transaction count.
            if let Some(command) = command {
                if !args.is_empty() {
                    return Err("事务控制不接受参数".into());
                }
                let mut stream = self
                    .client
                    .simple_query(command)
                    .await
                    .map_err(|_| "SQL Server 事务控制失败")?;
                while stream
                    .try_next()
                    .await
                    .map_err(|_| "SQL Server 事务结果未确认")?
                    .is_some()
                {}
                return Ok(ResultSet::default());
            }
            let mut query = tiberius::Query::new(text);
            let binaries: Vec<_> = args
                .iter()
                .map(superlink_drivers::arguments::binary)
                .collect::<Result<_, _>>()
                .map_err(|_| "二进制参数无效")?;
            for (value, binary) in args.iter().zip(&binaries) {
                if let Some(binary) = binary {
                    query.bind(binary.as_slice());
                    continue;
                }
                match value {
                    Value::Null => query.bind(None::<&str>),
                    Value::Bool(v) => query.bind(*v),
                    Value::Number(n) if n.is_i64() => query.bind(n.as_i64().unwrap()),
                    Value::Number(n) => query.bind(n.as_f64().ok_or("数值参数无效")?),
                    Value::String(v) => query.bind(v.as_str()),
                    _ => return Err("绑定参数类型无效".into()),
                }
            }
            if !crate::sql::is_query(text) {
                let result = query
                    .execute(&mut self.client)
                    .await
                    .map_err(|_| "SQL Server 执行失败")?;
                return Ok(ResultSet {
                    rows_affected: result.total() as i64,
                    ..Default::default()
                });
            }
            let mut stream = query
                .query(&mut self.client)
                .await
                .map_err(|_| "SQL Server 查询失败")?;
            let mut result = ResultSet::default();
            if let Some(columns) = stream
                .columns()
                .await
                .map_err(|_| "SQL Server 元数据读取失败")?
            {
                result.columns = columns
                    .iter()
                    .map(|c| Column {
                        id: c.name().into(),
                        name: c.name().into(),
                    })
                    .collect();
            }
            let mut budget = superlink_drivers::budget::ResultBudget::default();
            while let Some(item) = stream
                .try_next()
                .await
                .map_err(|_| "SQL Server 读取结果失败")?
            {
                let tiberius::QueryItem::Row(row) = item else {
                    continue;
                };
                if result.columns.is_empty() {
                    result.columns = row
                        .columns()
                        .iter()
                        .map(|c| Column {
                            id: c.name().into(),
                            name: c.name().into(),
                        })
                        .collect();
                }
                if limit > 0 && result.rows.len() >= limit as usize {
                    result.truncated = true;
                    break;
                }
                let values = row
                    .cells()
                    .map(|(_, value)| convert(value))
                    .collect::<Result<Vec<_>, _>>()?;
                if !budget.accept(&values) {
                    result.truncated = true;
                    break;
                }
                result.rows.push(values);
            }
            Ok(result)
        })
    }
}
fn convert(value: &tiberius::ColumnData<'static>) -> Result<Value, String> {
    use tiberius::ColumnData::*;
    Ok(match value {
        U8(v) => json!(v),
        I16(v) => json!(v),
        I32(v) => json!(v),
        I64(v) => json!(v),
        F32(v) => json!(v),
        F64(v) => json!(v),
        Bit(v) => json!(v),
        String(v) => json!(v),
        Guid(v) => json!(v.map(|x| x.to_string())),
        Binary(v) => v
            .as_ref()
            .map(|v| superlink_drivers::arguments::bytes(v))
            .unwrap_or(Value::Null),
        Numeric(v) => json!(v.map(|n| decimal(n.value(), n.scale()))),
        Xml(v) => json!(v.as_ref().map(|v| v.to_string())),
        DateTime(_) | SmallDateTime(_) | DateTime2(_) => temporal::<chrono::NaiveDateTime>(value)?,
        Time(_) => temporal::<chrono::NaiveTime>(value)?,
        Date(_) => temporal::<chrono::NaiveDate>(value)?,
        DateTimeOffset(_) => temporal::<chrono::DateTime<chrono::FixedOffset>>(value)?,
    })
}
fn temporal<'a, T: tiberius::FromSql<'a> + ToString>(
    value: &'a tiberius::ColumnData<'static>,
) -> Result<Value, String> {
    T::from_sql(value)
        .map(|v| json!(v.map(|v| v.to_string())))
        .map_err(|_| "SQL Server 日期时间解码失败".into())
}

// Format the signed coefficient once, including values between -1 and 0.
fn decimal(value: i128, scale: u8) -> String {
    if scale == 0 {
        return value.to_string();
    }
    let scale = usize::from(scale);
    let mut digits = format!("{:0width$}", value.unsigned_abs(), width = scale + 1);
    digits.insert(digits.len() - scale, '.');
    if value < 0 {
        digits.insert(0, '-');
    }
    digits
}

#[test]
fn decimal_preserves_sign_and_scale() {
    assert_eq!(decimal(-123, 4), "-0.0123");
    assert_eq!(decimal(-1200, 2), "-12.00");
    assert_eq!(decimal(0, 2), "0.00");
    assert_eq!(decimal(i128::MAX, 0), i128::MAX.to_string());
    assert_eq!(decimal(1, 38).len(), 40);
}

fn ado_config(dsn: &str, external_ca: bool) -> Result<tiberius::Config, String> {
    let fields = dsn
        .parse::<connection_string::AdoNetString>()
        .map_err(|_| "SQL Server DSN 无效")?;
    if fields
        .get("encrypt")
        .is_some_and(|v| v == "DANGER_PLAINTEXT")
    {
        return Err("不支持禁用登录加密".into());
    }
    // Tiberius panics when trust_cert and trust_cert_ca are combined.
    if fields
        .get("trustservercertificate")
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "yes"))
        && (external_ca || fields.contains_key("trustservercertificateca"))
    {
        return Err("SQL Server 证书信任设置与 CA 配置冲突".into());
    }
    tiberius::Config::from_ado_string(dsn).map_err(|_| "SQL Server DSN 无效".into())
}

#[test]
fn rejects_conflicting_certificate_options() {
    assert!(ado_config("server=localhost;TrustServerCertificate=true", true).is_err());
    assert!(
        ado_config(
            "server=localhost;TrustServerCertificate=yes;TrustServerCertificateCA=cert.pem",
            false
        )
        .is_err()
    );
    assert!(ado_config("server=localhost;Encrypt=true", true).is_ok());
}
