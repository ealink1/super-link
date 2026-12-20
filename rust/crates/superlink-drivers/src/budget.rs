//! Bounds retained query values without allocating a second serialized copy.
use serde_json::Value;
use std::io::{self, Write};
use superlink_domain::{Column, ResultSet};
const MAX_BYTES: usize = 32 << 20;
const MAX_FIELD: usize = 1 << 20;
#[derive(Default)]
pub struct ResultBudget {
    bytes: usize,
}
impl ResultBudget {
    pub fn used(&self) -> usize {
        self.bytes
    }
    pub fn accept(&mut self, row: &[Value]) -> bool {
        if row.len() > 4096
            || row
                .iter()
                .any(|v| v.as_str().is_some_and(|s| s.len() > MAX_FIELD))
        {
            return false;
        }
        // Most grid rows contain only integers and short plain strings. Their
        // compact JSON size is exact without formatting. All other rows,
        // including escaped strings and floats, use serde_json itself.
        if let Some(size) = plain_size(row) {
            if size > MAX_BYTES - self.bytes {
                return false;
            }
            self.bytes += size;
            return true;
        }
        let mut counter = Counter {
            bytes: 0,
            limit: MAX_BYTES.saturating_sub(self.bytes),
        };
        if serde_json::to_writer(&mut counter, row).is_err() {
            return false;
        }
        self.bytes += counter.bytes;
        true
    }
}
fn plain_size(row: &[Value]) -> Option<usize> {
    let mut size = 2 + row.len().saturating_sub(1);
    for v in row {
        size += match v {
            Value::Null | Value::Bool(true) => 4,
            Value::Bool(false) => 5,
            Value::Number(n) => {
                let (magnitude, sign) = if let Some(i) = n.as_i64() {
                    (i.unsigned_abs(), usize::from(i < 0))
                } else {
                    (n.as_u64()?, 0)
                };
                sign + 1 + magnitude.checked_ilog10().unwrap_or(0) as usize
            }
            Value::String(s)
                if s.len() <= 128 && s.bytes().all(|b| b >= 32 && !matches!(b, b'"' | b'\\')) =>
            {
                s.len() + 2
            }
            _ => return None,
        }
    }
    Some(size)
}

/// A single budget spans the delivered prefix and the final, possibly empty
/// tail. The consumer takes ownership, so the driver never retains old pages.
pub struct DisplayRows<'a> {
    budget: &'a mut ResultBudget,
    deliver: Option<&'a mut dyn FnMut(ResultSet) -> bool>,
    pending: Vec<Vec<Value>>,
    count: usize,
    last_bytes: usize,
    limit: usize,
}
impl<'a> DisplayRows<'a> {
    pub fn new(
        budget: &'a mut ResultBudget,
        deliver: Option<&'a mut dyn FnMut(ResultSet) -> bool>,
    ) -> Self {
        Self {
            limit: MAX_BYTES,
            last_bytes: budget.used(),
            budget,
            deliver,
            pending: Vec::new(),
            count: 0,
        }
    }
    pub(crate) fn agent_limit(&mut self) {
        self.limit = 24 << 20;
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn tail(self) -> Vec<Vec<Value>> {
        self.pending
    }
    pub fn push(
        &mut self,
        columns: &[Column],
        row: Vec<Value>,
    ) -> Result<bool, crate::DriverError> {
        if !self.budget.accept(&row) || self.budget.used() > self.limit {
            return Ok(false);
        }
        self.pending.push(row);
        self.count += 1;
        if let Some(send) = self.deliver.as_mut() {
            let first = self.count == self.pending.len();
            let batch = if first { 128 } else { 512 };
            if self.pending.len() >= batch || self.budget.used() - self.last_bytes >= 512 << 10 {
                let chunk = ResultSet {
                    columns: if first { columns.to_vec() } else { Vec::new() },
                    rows: std::mem::take(&mut self.pending),
                    ..Default::default()
                };
                if !send(chunk) {
                    return Err(crate::DriverError::Native("已停止接收查询结果".into()));
                }
                self.last_bytes = self.budget.used();
                self.pending.reserve(512);
            }
        }
        Ok(true)
    }
}

struct Counter {
    bytes: usize,
    limit: usize,
}
impl Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes) {
            return Err(io::Error::other("result budget exceeded"));
        }
        self.bytes += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_large_fields_without_retaining_them() {
        let mut budget = ResultBudget::default();
        assert!(!budget.accept(&[Value::String("x".repeat(MAX_FIELD + 1))]));
        assert!(budget.accept(&[Value::from(42)]));
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn size_matches_json_for_simple_and_fallback_rows() {
        let mut budget = ResultBudget::default();
        let mut bytes = 0;
        for values in [
            vec![],
            vec![
                json!(i64::MIN),
                json!(u64::MAX),
                json!(0),
                json!(-10),
                json!(false),
                json!(true),
                Value::Null,
                json!("中文😀"),
            ],
            vec![
                json!("\n\t\\\""),
                json!(1.25),
                json!([1, 2]),
                json!({"值":null}),
            ],
            vec![json!("a".repeat(500))],
        ] {
            bytes += serde_json::to_vec(&values).unwrap().len();
            assert!(budget.accept(&values));
            assert_eq!(budget.used(), bytes);
        }
    }
    #[test]
    fn delivery_never_resets_the_byte_limit() {
        let mut budget = ResultBudget {
            bytes: MAX_BYTES - 3 * 129,
        };
        let mut n = 0;
        let mut consume = |chunk: ResultSet| {
            n += chunk.rows.len();
            true
        };
        let mut rows = DisplayRows::new(&mut budget, Some(&mut consume));
        for _ in 0..129 {
            assert!(rows.push(&[], vec![json!(1)]).unwrap())
        }
        assert!(!rows.push(&[], vec![json!(2)]).unwrap());
        assert_eq!(rows.count(), 129);
        assert_eq!(rows.tail().len(), 1);
        assert_eq!(n, 128);
    }
}
