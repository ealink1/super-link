use super::*;
impl NativePostgres {
    pub fn stream_query(
        &mut self,
        sql: &str,
        args: &[Value],
        mut consume: impl FnMut(&[String], &[Vec<Value>]) -> Result<(), String>,
    ) -> Result<u64, DriverError> {
        let (sink, _, _) = self.read_rows(
            sql,
            args,
            0,
            |cols| {
                crate::stream::Rows::new(
                    cols.iter().map(|c| c.name().to_string()).collect(),
                    &mut consume,
                )
            },
            |sink, row| {
                sink.push(row)?;
                Ok(true)
            },
        )?;
        sink.finish()
    }
}
