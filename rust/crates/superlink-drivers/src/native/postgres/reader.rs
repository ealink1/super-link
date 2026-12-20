//! Read operations own an isolated session until rollback and discard both succeed.
use super::{DriverError, NativePostgres};

#[derive(PartialEq, Eq)]
pub(super) enum QueryMode {
    // Only a fresh or fully reset session can become a pooled reader.
    // PostgreSQL accepts a nested BEGIN with a warning and ignores READ ONLY.
    Standard,
    Interactive,
    Planned,
    Reader,
    AwaitingReset,
    Catalog,
}

impl NativePostgres {
    pub fn start_catalog(&mut self) -> Result<(), DriverError> {
        if self.mode != QueryMode::Standard {
            return Err(DriverError::Native("目录读取需要独立会话".into()));
        }
        self.client
            .batch_execute("SET default_transaction_read_only = on")
            .map_err(|_| DriverError::Native("无法启用只读目录会话".into()))?;
        self.mode = QueryMode::Catalog;
        Ok(())
    }
    pub fn plan_reader(&mut self) -> Result<(), DriverError> {
        if self.mode != QueryMode::Standard || !matches!(self.client.reader_is_alive(), Ok(true)) {
            return Err(DriverError::Native("PostgreSQL 只读连接不可用".into()));
        }
        self.mode = QueryMode::Planned;
        Ok(())
    }

    pub fn begin_reader(&mut self) -> Result<(), DriverError> {
        if self.mode != QueryMode::Standard {
            return Err(DriverError::Native("当前连接已有只读任务".into()));
        }
        self.mode = QueryMode::AwaitingReset;
        self.start_read_only()?;
        self.mode = QueryMode::Reader;
        Ok(())
    }

    pub(super) fn start_read_only(&mut self) -> Result<(), DriverError> {
        self.client
            .batch_execute("BEGIN READ ONLY")
            .map_err(|_| DriverError::Native("无法启动 PostgreSQL 只读事务".into()))
    }

    pub fn reset_reader(&mut self) -> Result<(), DriverError> {
        if !matches!(self.mode, QueryMode::Reader | QueryMode::AwaitingReset) {
            return Err(DriverError::Native("当前连接没有只读事务".into()));
        }
        self.client
            .rollback_and_discard()
            .map_err(|_| DriverError::Native("无法重置 PostgreSQL 只读会话".into()))?;
        self.client.clear_type_cache();
        self.mode = QueryMode::Standard;
        Ok(())
    }

    /// Only direct unbound SELECTs use the combined startup protocol.
    pub fn can_combine_reader(sql: &str) -> bool {
        !sql.contains(';')
            && sql
                .split_whitespace()
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case("select"))
    }
}

#[cfg(test)]
mod tests {
    use super::NativePostgres;

    #[test]
    fn only_direct_selects_are_startup_candidates() {
        assert!(NativePostgres::can_combine_reader("  SeLeCt 1"));
        for sql in [
            "",
            "SELECTED 1",
            "SELECT 1; COMMIT",
            "WITH t AS (SELECT 1) SELECT * FROM t",
            "BEGIN",
            "/* comment */ SELECT 1",
        ] {
            assert!(!NativePostgres::can_combine_reader(sql));
        }
    }
}
