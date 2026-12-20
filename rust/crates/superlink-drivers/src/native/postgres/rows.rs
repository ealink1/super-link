use super::*;

impl NativePostgres {
    /// Single round trip for unparameterized reader SELECTs and for the
    /// fixed catalog query (one text parameter). Other parameter types still
    /// use server inference, including binary, decimal and timestamp values.
    pub(super) fn read_rows<T>(
        &mut self,
        sql: &str,
        args: &[Value],
        max_rows: u32,
        start: impl FnOnce(&[postgres::Column]) -> Result<T, DriverError>,
        mut push: impl FnMut(&mut T, Vec<Value>) -> Result<bool, DriverError>,
    ) -> Result<(T, i64, bool), DriverError> {
        let combined =
            self.mode == QueryMode::Planned && args.is_empty() && Self::can_combine_reader(sql);
        let fast = match self.mode {
            QueryMode::AwaitingReset => {
                return Err(DriverError::Native("只读请求已结束，请先重置会话".into()));
            }
            QueryMode::Standard | QueryMode::Interactive => {
                self.mode = QueryMode::Interactive;
                false
            }
            QueryMode::Planned | QueryMode::Reader => {
                // Consume the plan before any fallible step. In particular, a
                // failed BEGIN must never permit another query outside a transaction.
                let needs_begin = self.mode == QueryMode::Planned && !combined;
                if self.mode == QueryMode::Planned || !sql.starts_with("SET search_path TO ") {
                    self.mode = QueryMode::AwaitingReset;
                }
                if needs_begin {
                    self.start_read_only()?;
                }
                args.is_empty()
                    && sql.split_whitespace().next().is_some_and(|w| {
                        w.eq_ignore_ascii_case("select") || w.eq_ignore_ascii_case("with")
                    })
            }
            QueryMode::Catalog => matches!(args, [Value::String(_)]),
        };
        let params = to_params(args)?;
        let mut rows = if combined {
            self.client.query_read_only(sql)
        } else if fast {
            self.client
                .query_typed_raw(sql, params.iter().map(|v| (v.as_ref(), Type::TEXT)))
        } else {
            let statement = self
                .client
                .prepare(sql)
                .map_err(|e| DriverError::Native(format!("语句准备失败：{e}")))?;
            self.client
                .query_raw(&statement, params.iter().map(|v| v.as_ref()))
        }
        .map_err(|e| DriverError::Native(format!("查询失败：{e}")))?;
        let mut out = start(rows.columns())?;
        let mut count = 0u64;
        let mut truncated = false;
        while let Some(row) = rows
            .next()
            .map_err(|e| DriverError::Native(format!("读取行失败：{e}")))?
        {
            if max_rows != 0 && count >= u64::from(max_rows) {
                truncated = true;
                break;
            }
            let mut values = Vec::with_capacity(row.len());
            for index in 0..row.len() {
                values.push(to_json(&row, index)?)
            }
            if !push(&mut out, values)? {
                truncated = true;
                break;
            }
            count += 1;
        }
        let affected = rows.rows_affected().unwrap_or(0) as i64;
        Ok((out, affected, truncated))
    }
}
