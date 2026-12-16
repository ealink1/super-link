//! Cached table statistics queries.

use crate::identifier::text_literal;

/// Reads cached table statistics without scanning table rows.
///
/// An empty string means the dialect does not expose this metadata.
pub fn table_catalog_query(kind: &str, scope: &str) -> String {
    match kind {
        "mysql" | "mariadb" | "goldendb" => format!(
            "SELECT TABLE_NAME, TABLE_ROWS, DATA_LENGTH, ENGINE, CREATE_TIME, UPDATE_TIME, TABLE_COLLATION, TABLE_COMMENT, TIMESTAMPDIFF(SECOND, UTC_TIMESTAMP(), NOW()) FROM information_schema.TABLES WHERE TABLE_SCHEMA = {} AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME LIMIT 10000",
            text_literal(kind, scope)
        ),
        // PostgreSQL 不记录表的创建/修改时间和表级排序规则，这几列留空；
        // 行数与数据长度取 pg_class 的估算和物理大小，避免扫描表。
        "postgres" | "kingbase" | "vastbase" => {
            "SELECT CASE WHEN n.nspname = 'public' THEN c.relname \
                    ELSE n.nspname || '.' || c.relname END AS table_name, \
                    CASE WHEN c.reltuples < 0 THEN NULL ELSE c.reltuples::bigint END AS row_estimate, \
                    pg_total_relation_size(c.oid)::bigint AS data_length, \
                    am.amname AS engine, \
                    NULL::text AS created_at, NULL::text AS updated_at, \
                    NULL::text AS collation_name, \
                    obj_description(c.oid, 'pg_class') AS table_comment, \
                    0 AS offset_seconds \
             FROM pg_catalog.pg_class c \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             LEFT JOIN pg_catalog.pg_am am ON am.oid = c.relam \
             WHERE c.relkind IN ('r', 'p') \
               AND n.nspname NOT IN ('pg_catalog', 'information_schema') \
               AND n.nspname NOT LIKE 'pg_toast%' AND n.nspname NOT LIKE 'pg_temp_%' \
             ORDER BY 1 LIMIT 10000"
                .to_string()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_and_quotes_scope() {
        for kind in ["mysql", "mariadb", "goldendb"] {
            let query = table_catalog_query(kind, "db'\\; DROP TABLE x");
            assert!(!query.contains("DROP TABLE"), "{query}");
            assert!(query.contains("LIMIT 10000"), "{query}");
            assert!(query.contains("TABLE_ROWS"), "{query}");
        }
        assert_eq!(table_catalog_query("sqlite", "main"), "");
        for kind in ["postgres", "kingbase", "vastbase"] {
            let query = table_catalog_query(kind, "jay");
            assert!(query.contains("pg_catalog.pg_class"), "{query}");
            assert!(query.contains("LIMIT 10000"), "{query}");
            assert!(query.contains("reltuples"), "{query}");
        }
    }
}
