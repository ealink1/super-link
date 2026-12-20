use serde_json::Value;
use superlink_domain::{ConnectionConfig, ResultSet};
use superlink_drivers::{
    NativeMysql, NativePostgres, NativeSqlite, QueryCancel, TableEntry, TableStructure,
};

#[cfg(extended_sdk)]
use superlink_drivers::NativeClickHouse;
pub enum Sql {
    Sqlite(NativeSqlite),
    Mysql(NativeMysql),
    Postgres(NativePostgres),
    #[cfg(extended_sdk)]
    ClickHouse(NativeClickHouse),
    #[cfg(service_agent)]
    Redis(crate::redis::Redis),
    #[cfg(service_agent)]
    Mongo(crate::mongo::Mongo),
    #[cfg(service_agent)]
    Rest(crate::http::Rest),
    #[cfg(oracle_sdk)]
    Oracle(crate::oracle::Oracle),
    #[cfg(extended_sdk)]
    Dameng(crate::dameng::Dameng),
    #[cfg(sqlserver_sdk)]
    Mssql(Box<crate::sqlserver::SqlServer>),
    #[cfg(service_agent)]
    Kafka(crate::kafka::Kafka),
    #[cfg(service_agent)]
    Mqtt(crate::mqtt::Mqtt),
    #[cfg(service_agent)]
    Pulsar(crate::pulsar::PulsarDriver),
    #[cfg(service_agent)]
    RocketMq(crate::rocketmq::RocketMq),
    #[cfg(extended_sdk)]
    Iris(crate::iris::Iris),
    #[cfg(duckdb_sdk)]
    DuckDb(crate::duckdb::DuckDb),
    #[cfg(extended_sdk)]
    IotDb(crate::iotdb::IotDb),
    #[cfg(extended_sdk)]
    Gauss(crate::gauss::Gauss),
    Navicat(Box<crate::navicat::Navicat>),
}
pub fn protocol_kind(config: &ConnectionConfig) -> &str {
    match config.kind.as_str() {
        "mysql" | "goldendb" | "mariadb" | "diros" | "starrocks" | "sphinx" => "mysql",
        "oceanbase" if !config.oceanbase_protocol.eq_ignore_ascii_case("oracle") => "mysql",
        "postgres" | "kingbase" | "vastbase" => "postgres",
        "opengauss" | "gaussdb" | "highgo" => "gauss",
        "custom" => match config.driver.to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" | "pgx" | "pq" => "postgres",
            "sqlite" | "sqlite3" => "sqlite",
            "mssql" | "sqlserver" => "sqlserver",
            "oracle" | "oci8" | "go-ora" | "godror" => "oracle",
            "dm" | "dameng" => "dameng",
            "mysql" => "mysql",
            "duckdb" => "duckdb",
            _ => config.driver.as_str(),
        },
        kind => kind,
    }
}
impl Sql {
    pub fn open(config: &ConnectionConfig, cancel: &QueryCancel) -> Result<Self, String> {
        if crate::navicat::Navicat::configured(config) {
            if protocol_kind(config) != "mysql" {
                return Err("脚本式 HTTP 隧道仅支持 MySQL 协议".into());
            }
            return Ok(Self::Navicat(Box::new(crate::navicat::Navicat::open(
                config, cancel,
            )?)));
        }
        let driver = match protocol_kind(config) {
            "sqlite" => {
                let d = NativeSqlite::open(config).map_err(|e| e.to_string())?;
                d.set_cancellation(cancel);
                Self::Sqlite(d)
            }
            "mysql" => {
                let d = NativeMysql::open(config).map_err(|e| e.to_string())?;
                d.set_cancellation(cancel, config);
                Self::Mysql(d)
            }
            "postgres" => {
                let d = NativePostgres::open(config).map_err(|e| e.to_string())?;
                d.set_cancellation(cancel);
                Self::Postgres(d)
            }
            #[cfg(extended_sdk)]
            "clickhouse" => {
                let mut d = NativeClickHouse::open(config).map_err(|e| e.to_string())?;
                d.set_cancellation(cancel);
                Self::ClickHouse(d)
            }
            #[cfg(service_agent)]
            "redis" => Self::Redis(crate::redis::Redis::open(config)?),
            #[cfg(service_agent)]
            "mongodb" => Self::Mongo(crate::mongo::Mongo::open(config)?),
            #[cfg(service_agent)]
            "qdrant" | "chroma" | "milvus" | "nacos" | "rabbitmq" | "tdengine" | "trino"
            | "elasticsearch" => Self::Rest(crate::http::Rest::open(config, cancel)?),
            #[cfg(oracle_sdk)]
            "oracle" | "oceanbase" => Self::Oracle(crate::oracle::Oracle::open(config)?),
            #[cfg(extended_sdk)]
            "dameng" => Self::Dameng(crate::dameng::Dameng::open(config)?),
            #[cfg(sqlserver_sdk)]
            "sqlserver" => Self::Mssql(Box::new(crate::sqlserver::SqlServer::open(config)?)),
            #[cfg(service_agent)]
            "kafka" => Self::Kafka(crate::kafka::Kafka::open(config, cancel)?),
            #[cfg(service_agent)]
            "mqtt" => Self::Mqtt(crate::mqtt::Mqtt::open(config, cancel)?),
            #[cfg(service_agent)]
            "pulsar" => Self::Pulsar(crate::pulsar::PulsarDriver::open(config, cancel)?),
            #[cfg(service_agent)]
            "rocketmq" => Self::RocketMq(crate::rocketmq::RocketMq::open(config, cancel)?),
            #[cfg(extended_sdk)]
            "iris" | "cache" => Self::Iris(crate::iris::Iris::open(config, cancel)?),
            #[cfg(duckdb_sdk)]
            "duckdb" => {
                let d = crate::duckdb::DuckDb::open(config)?;
                d.set_cancellation(cancel);
                Self::DuckDb(d)
            }
            #[cfg(extended_sdk)]
            "iotdb" => Self::IotDb(crate::iotdb::IotDb::open(config)?),
            #[cfg(extended_sdk)]
            "gauss" => Self::Gauss(crate::gauss::Gauss::open(config, cancel)?),
            _ => return Err("该 Rust 驱动尚未迁移完成".into()),
        };
        Ok(driver)
    }
    pub fn transactional(&self) -> bool {
        match self {
            Self::Mysql(_) | Self::Sqlite(_) | Self::Postgres(_) => true,
            #[cfg(oracle_sdk)]
            Self::Oracle(_) => true,
            #[cfg(sqlserver_sdk)]
            Self::Mssql(_) => true,
            #[cfg(duckdb_sdk)]
            Self::DuckDb(_) => true,
            #[cfg(extended_sdk)]
            Self::Dameng(_) | Self::Iris(_) | Self::Gauss(_) => true,
            _ => false,
        }
    }
    #[cfg(any(oracle_sdk, extended_sdk))]
    pub(crate) fn oracle_catalog(&self) -> bool {
        match self {
            #[cfg(oracle_sdk)]
            Self::Oracle(_) => true,
            #[cfg(extended_sdk)]
            Self::Dameng(_) => true,
            _ => false,
        }
    }
    pub fn query(&mut self, text: &str, args: &[Value], limit: u32) -> Result<ResultSet, String> {
        match self {
            #[cfg(service_agent)]
            Self::Redis(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(service_agent)]
            Self::Mongo(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(service_agent)]
            Self::Rest(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(oracle_sdk)]
            Self::Oracle(d) => return d.query(text, args, limit),
            #[cfg(extended_sdk)]
            Self::Dameng(d) => return d.query(text, args, limit),
            #[cfg(sqlserver_sdk)]
            Self::Mssql(d) => return d.query(text, args, limit),
            #[cfg(service_agent)]
            Self::Kafka(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(service_agent)]
            Self::Mqtt(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(service_agent)]
            Self::Pulsar(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(service_agent)]
            Self::RocketMq(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(extended_sdk)]
            Self::IotDb(d) => {
                no_arguments(args)?;
                return d.query(text, limit);
            }
            #[cfg(extended_sdk)]
            Self::Iris(d) => return d.query(text, args, limit),
            #[cfg(duckdb_sdk)]
            Self::DuckDb(d) => return d.query(text, args, limit),
            #[cfg(extended_sdk)]
            Self::Gauss(d) => return d.query(text, args, limit),
            Self::Navicat(d) => return d.query(text, args, limit),
            _ => {}
        }
        match self {
            Self::Sqlite(d) => d.query(text, args, limit),
            Self::Mysql(d) => d.query(text, args, limit),
            Self::Postgres(d) => d.query(text, args, limit),
            #[cfg(extended_sdk)]
            Self::ClickHouse(d) => d.query(text, args, limit),
            _ => unreachable!(),
        }
        .map_err(|e| e.to_string())
    }
    pub fn databases(&mut self) -> Result<Vec<String>, String> {
        match self {
            #[cfg(service_agent)]
            Self::Redis(d) => return d.databases(),
            Self::Navicat(_) => {
                return Ok(crate::rows::list(self.query(
                    "SHOW DATABASES",
                    &[],
                    10000,
                )?));
            }
            #[cfg(service_agent)]
            Self::Mongo(d) => return d.databases(),
            #[cfg(service_agent)]
            Self::Rest(d) => return d.databases(),
            #[cfg(service_agent)]
            Self::Kafka(_) | Self::Mqtt(_) | Self::Pulsar(_) | Self::RocketMq(_) => {
                return Ok(vec!["topics".into()]);
            }
            #[cfg(extended_sdk)]
            Self::Gauss(_) => {
                return Ok(crate::rows::list(self.query(
                    "SELECT datname FROM pg_database WHERE datallowconn",
                    &[],
                    10000,
                )?));
            }
            #[cfg(duckdb_sdk)]
            Self::DuckDb(_) => {
                return Ok(crate::rows::list(self.query(
                    "SELECT database_name FROM duckdb_databases()",
                    &[],
                    10000,
                )?));
            }
            #[cfg(extended_sdk)]
            Self::Iris(d) => return d.databases(),
            #[cfg(extended_sdk)]
            Self::IotDb(_) => {
                return Ok(crate::rows::list(self.query(
                    "SHOW DATABASES",
                    &[],
                    10000,
                )?));
            }
            #[cfg(any(oracle_sdk, extended_sdk))]
            _ if self.oracle_catalog() => {
                return Ok(crate::rows::list(self.query(
                    "SELECT username FROM all_users",
                    &[],
                    10000,
                )?));
            }
            #[cfg(sqlserver_sdk)]
            Self::Mssql(_) => {
                return Ok(crate::rows::list(self.query(
                    "SELECT name FROM sys.databases",
                    &[],
                    10000,
                )?));
            }
            #[cfg(extended_sdk)]
            Self::ClickHouse(_) => {
                return Ok(crate::rows::list(self.query(
                    "SHOW DATABASES",
                    &[],
                    10000,
                )?));
            }
            _ => {}
        }
        match self {
            Self::Sqlite(d) => d.databases(),
            Self::Mysql(d) => d.databases(),
            Self::Postgres(d) => d.databases(),
            _ => return Ok(vec![]),
        }
        .map_err(|e| e.to_string())
    }
    pub fn tables(&mut self, database: &str) -> Result<Vec<TableEntry>, String> {
        let names = match self {
            #[cfg(service_agent)]
            Self::Redis(d) => Some(d.tables(database)?),
            #[cfg(service_agent)]
            Self::Mongo(d) => Some(d.tables(database)?),
            #[cfg(service_agent)]
            Self::Rest(d) => Some(d.tables(database)?),
            #[cfg(service_agent)]
            Self::Kafka(d) => Some(d.tables()?),
            #[cfg(service_agent)]
            Self::Mqtt(d) => Some(d.tables()),
            #[cfg(service_agent)]
            Self::Pulsar(d) => Some(d.tables()?),
            #[cfg(service_agent)]
            Self::RocketMq(d) => Some(d.tables()?),
            Self::Sqlite(_) | Self::Mysql(_) | Self::Postgres(_) => None,
            _ => Some(self.generic_tables(database)?),
        };
        if let Some(names) = names {
            return Ok(names
                .into_iter()
                .map(|name| TableEntry {
                    name,
                    kind: "object".into(),
                })
                .collect());
        }
        match self {
            Self::Sqlite(d) => d.tables(),
            Self::Mysql(d) => d.tables(database),
            Self::Postgres(d) => d.tables(),
            _ => return Err("目录实现尚未迁移".into()),
        }
        .map_err(|e| e.to_string())
    }
    pub fn structure(&mut self, database: &str, table: &str) -> Result<TableStructure, String> {
        match self {
            Self::Sqlite(d) => d.structure(table),
            Self::Mysql(d) => d.structure(database, table),
            Self::Postgres(d) => d.structure(table),
            Self::Navicat(_) => return self.generic_structure(database, table),
            #[cfg(service_agent)]
            _ => return self.object_structure(database, table),
            #[cfg(not(core_agent))]
            _ => return self.generic_structure(database, table),
        }
        .map_err(|e| e.to_string())
    }
}
#[cfg(any(extended_sdk, service_agent))]
fn no_arguments(args: &[Value]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err("此协议使用命令 JSON，不支持 SQL 参数绑定".into())
    }
}

#[cfg(not(core_agent))]
pub use crate::query_kind::is_query;
