//! Compare loaded snapshots by typed composite key. No network calls or target deletes.
use super::Workbench;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use superlink_sql::RowChange;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Difference {
    pub from: usize,
    pub to: Option<usize>,
    pub fields: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Comparison {
    pub source: String,
    pub generation: (u64, u64),
    pub mapping: Vec<usize>,
    pub differences: Vec<Difference>,
    pub equal: usize,
    pub target_only: usize,
    pub source_only: usize,
    pub allow_insert: bool,
}

fn keys(table: &Workbench, columns: &[usize]) -> Result<BTreeMap<String, usize>, String> {
    let set = table.result.as_ref().ok_or("请先加载表数据")?;
    let mut out = BTreeMap::new();
    for (i, row) in set.rows.iter().enumerate() {
        if row.len() != set.columns.len() {
            return Err("数据行不完整".into());
        }
        let parts = columns.iter().map(|&j| &row[j]).collect::<Vec<_>>();
        if parts
            .iter()
            .any(|v| v.is_null() || v.is_object() || v.is_array())
        {
            return Err("主键存在空值或不支持的类型".into());
        }
        let key = serde_json::to_string(&parts).map_err(|_| "无法解析主键")?;
        if key.len() > 4096 || out.insert(key, i).is_some() {
            return Err("主键过长或存在重复值".into());
        }
    }
    Ok(out)
}

fn ready(b: &Workbench) -> Result<(), String> {
    if b.stale || b.loading || !b.edits.is_empty() || b.cell.is_some() || b.error.is_some() {
        return Err("请先完成操作、关闭单元格编辑并刷新两张表".into());
    }
    let set = b.result.as_ref().ok_or("请先加载源表和目标表")?;
    if set.columns.len() != b.columns.len()
        || set.columns.len() > 512
        || set.rows.len() > 1000
        || set
            .columns
            .iter()
            .map(|c| &c.name)
            .collect::<HashSet<_>>()
            .len()
            != set.columns.len()
    {
        return Err("仅支持列完整、无同名字段且不超过 512 列、1000 行的快照".into());
    }
    Ok(())
}

pub fn compare(source: &Workbench, target: &Workbench) -> Result<Comparison, String> {
    ready(source)?;
    ready(target)?;
    let src = source.result.as_ref().unwrap();
    let dst = target.result.as_ref().unwrap();
    if src.columns.len() != dst.columns.len() {
        return Err("源表与目标表列数不同".into());
    }
    let mut mapping = vec![];
    let mut pk = vec![];
    let mut writable = vec![];
    let info = target.info();
    for (j, c) in dst.columns.iter().enumerate() {
        let i = src
            .columns
            .iter()
            .position(|s| s.name == c.name)
            .ok_or("字段名不一致")?;
        let a = source
            .columns
            .iter()
            .find(|s| s.name == c.name)
            .ok_or("源表缺少字段定义")?;
        let b = target
            .columns
            .iter()
            .find(|s| s.name == c.name)
            .ok_or("目标表缺少字段定义")?;
        if a.primary_key != b.primary_key || !a.data_type.eq_ignore_ascii_case(&b.data_type) {
            return Err(format!("字段 {} 类型或主键定义不匹配", c.name));
        }
        if b.primary_key {
            pk.push(j)
        }
        if info
            .columns
            .iter()
            .any(|v| v.name == c.name && v.writable())
        {
            writable.push(j)
        }
        mapping.push(i);
    }
    if pk.is_empty() {
        return Err("两张表需要相同的主键".into());
    }
    let src_keys = keys(source, &pk.iter().map(|&j| mapping[j]).collect::<Vec<_>>())?;
    let mut dst_keys = keys(target, &pk)?;
    let allow_insert = target.page == 1
        && target.filters.is_empty()
        && !dst.truncated
        && target.total == Some(dst.rows.len() as i64)
        && pk.iter().all(|j| writable.contains(j));
    let mut report = Comparison {
        source: source.id.clone(),
        generation: (source.request, target.request),
        mapping,
        differences: vec![],
        equal: 0,
        source_only: 0,
        target_only: 0,
        allow_insert,
    };
    for (key, from) in src_keys {
        let to = dst_keys.remove(&key);
        if to.is_none() {
            report.source_only += 1;
        }
        let fields = writable
            .iter()
            .copied()
            .filter(|&j| to.is_none_or(|r| src.rows[from][report.mapping[j]] != dst.rows[r][j]))
            .collect::<Vec<_>>();
        if fields.is_empty() {
            report.equal += 1;
            continue;
        }
        report.differences.push(Difference { from, to, fields });
    }
    report.target_only = dst_keys.len();
    Ok(report)
}

impl Comparison {
    pub fn stage(&self, source: &Workbench, target: &mut Workbench) -> Result<usize, String> {
        if self != &compare(source, target)? {
            return Err("快照已变化，请重新对比".into());
        }
        let src = source.result.as_ref().unwrap();
        let dst = target.result.as_mut().unwrap();
        let mut edits = BTreeMap::new();
        let mut added = 0;
        let mut bytes = 0usize;
        for d in &self.differences {
            if d.to.is_none() && !self.allow_insert {
                continue;
            }
            let mut change = RowChange::default();
            let row = if let Some(row) = d.to {
                change.kind = "update".into();
                change.original = dst
                    .columns
                    .iter()
                    .zip(&dst.rows[row])
                    .map(|(c, v)| (c.name.clone(), v.clone()))
                    .collect();
                row
            } else {
                change.kind = "insert".into();
                added += 1;
                dst.rows.len() + added - 1
            };
            for &j in &d.fields {
                let value = &src.rows[d.from][self.mapping[j]];
                if value.is_object() || value.is_array() {
                    return Err("复杂字段需手动核对，未暂存".into());
                }
                change
                    .values
                    .insert(dst.columns[j].name.clone(), value.clone());
            }
            bytes += serde_json::to_vec(&change)
                .map_err(|_| "无法编码变更")?
                .len()
                + 1;
            if bytes >= 16 << 20 {
                return Err("变更超过 16 MiB，缩小数据范围后重试".into());
            }
            edits.insert(row, change);
        }
        if edits.is_empty() {
            return Err("当前没有可安全暂存的变更".into());
        }
        dst.rows.resize_with(dst.rows.len() + added, || {
            vec![Value::Null; dst.columns.len()]
        });
        for (&row, change) in &edits {
            for (j, col) in dst.columns.iter().enumerate() {
                if let Some(v) = change.values.get(&col.name) {
                    dst.rows[row][j] = v.clone();
                }
            }
        }
        target.edits = edits;
        target.selected.clear();
        target.preview = None;
        target.diff_index = Some(0);
        target.inspected = None;
        target.text_view = false;
        target.tools_open = false;
        Ok(target.edits.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample(rows: Vec<Vec<Value>>) -> Workbench {
        let mut b = Workbench::new(
            0,
            "db".into(),
            "t".into(),
            ["id", "v"]
                .map(|name| superlink_drivers::ColumnEntry {
                    name: name.into(),
                    primary_key: name == "id",
                    data_type: "INTEGER".into(),
                    ..Default::default()
                })
                .to_vec(),
        );
        b.total = Some(rows.len() as i64);
        b.result = Some(superlink_domain::ResultSet {
            columns: b
                .columns
                .iter()
                .map(|c| superlink_domain::Column {
                    name: c.name.clone(),
                    ..Default::default()
                })
                .collect(),
            rows,
            ..Default::default()
        });
        b
    }
    #[test]
    fn partial_targets_never_insert_or_delete() {
        let a = sample(vec![vec![json!(1), json!(10)], vec![json!(2), json!(20)]]);
        let mut b = sample(vec![vec![json!(1), json!(0)], vec![json!(3), json!(30)]]);
        b.total = Some(100);
        let report = compare(&a, &b).unwrap();
        assert_eq!((report.source_only, report.target_only), (1, 1));
        assert_eq!(report.stage(&a, &mut b).unwrap(), 1);
        assert_eq!(b.edits[&0].original["v"], 0);
        assert_eq!(b.result.unwrap().rows[1][0], 3);
    }
    #[test]
    fn checks_generation_and_reorders_columns() {
        let mut a = sample(vec![vec![json!(42), json!(1)]]);
        a.result.as_mut().unwrap().columns.swap(0, 1);
        let mut b = sample(vec![]);
        let report = compare(&a, &b).unwrap();
        b.request += 1;
        assert!(report.stage(&a, &mut b).is_err());
        compare(&a, &b).unwrap().stage(&a, &mut b).unwrap();
        assert_eq!(b.edits[&0].values["v"], 42);
    }
    #[test]
    fn rejects_duplicate_keys() {
        let a = sample(vec![vec![json!(1), json!(0)]; 2]);
        assert!(compare(&a, &sample(vec![])).is_err());
    }
}
