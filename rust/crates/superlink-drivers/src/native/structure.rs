//! 结构面板共用的数据类型。

/// 表/视图条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableEntry {
    pub name: String,
    pub kind: String,
}

/// information_schema 提供的表统计；不支持的方言保持默认值。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStats {
    /// 引擎估算行数（MySQL 的 TABLE_ROWS 是采样值）。
    pub rows: Option<u64>,
    /// 数据长度，单位字节。
    pub data_length: Option<u64>,
    pub engine: Option<String>,
    /// 建表时间，保留数据库返回的文本形式。
    pub created: Option<String>,
    pub updated: Option<String>,
    pub collation: Option<String>,
    pub comment: Option<String>,
}

/// 列定义。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColumnEntry {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub default_value: Option<String>,
    pub extra: String,
    /// PostgreSQL 的列注释（COMMENT ON COLUMN），其它方言留空。
    pub comment: Option<String>,
}

/// 索引类型：UI 的「索引类型」列，MySQL 的 FULLTEXT/SPATIAL 无法用唯一性表达。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IndexKind {
    #[default]
    Normal,
    Unique,
    FullText,
    Spatial,
}

impl IndexKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Unique => "UNIQUE",
            Self::FullText => "FULLTEXT",
            Self::Spatial => "SPATIAL",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_uppercase().as_str() {
            "NORMAL" | "NONUNIQUE" | "非唯一" => Some(Self::Normal),
            "UNIQUE" | "唯一" => Some(Self::Unique),
            "FULLTEXT" => Some(Self::FullText),
            "SPATIAL" => Some(Self::Spatial),
            _ => None,
        }
    }
}

/// 索引定义；列顺序即索引列顺序。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    /// 索引类型（NORMAL/UNIQUE/FULLTEXT/SPATIAL），未知时按唯一性推导。
    pub kind: IndexKind,
    /// 索引方法（BTREE/HASH/GIN…），驱动读不到时留空。
    pub method: String,
    /// 索引注释，仅 PostgreSQL 支持。
    pub comment: Option<String>,
}

impl IndexEntry {
    pub fn new(name: String, columns: Vec<String>, unique: bool) -> Self {
        Self {
            name,
            columns,
            unique,
            kind: if unique {
                IndexKind::Unique
            } else {
                IndexKind::Normal
            },
            method: String::new(),
            comment: None,
        }
    }
}

/// 外键定义。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeyEntry {
    pub name: String,
    pub columns: Vec<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
}

/// 检查约束定义；`expression` 保留数据库返回的原文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckEntry {
    pub name: String,
    pub expression: String,
}

/// 一次结构查询的完整结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableStructure {
    pub columns: Vec<ColumnEntry>,
    pub indexes: Vec<IndexEntry>,
    pub foreign_keys: Vec<ForeignKeyEntry>,
    pub checks: Vec<CheckEntry>,
}
