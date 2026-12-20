//! Compare the visible catalog and conditionally emit table payloads in ONE
//! statement. No DDL notification assumptions, timestamp heuristics or gap
//! between checking a version and fetching its columns.
use super::*;
use crate::{QueryError, readers::server::ServerReader};

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    digest: String,
    rows: usize,
    bytes: usize,
}

pub(crate) struct ServerSnapshot {
    signatures: BTreeMap<String, Stamp>,
    diagram: Arc<Diagram>,
}

// Both projections cover the same fields and privilege filters as a
// full reload. A signature covers the qualified name as well as every field,
// type, primary key and foreign-key endpoint. Only digests cross back as args.
fn statement(pg: bool) -> String {
    if pg {
        format!(
            r#"SELECT tbl, n, sig, CASE WHEN strpos($1::text,sig)=0 THEN body END FROM (
 SELECT tbl,n,body, encode(sha256(convert_to(tbl||':'||body,'UTF8')),'hex') AS sig FROM (
 SELECT tbl,count(*) AS n,json_agg(json_build_array(col,ty,pk,ref_tbl,ref_col) ORDER BY col,ref_tbl,ref_col)::text AS body
 FROM ({PG}) fields GROUP BY tbl
 ) packed
) catalog"#
        )
    } else {
        // Separate catalog passes avoid joining a dictionary view once per
        // column. FK records have no type and only contribute edges.
        r#"SELECT tbl,n,sig,CASE WHEN LOCATE(sig,?)=0 THEN body END FROM (
 SELECT tbl,n,body,SHA2(CONCAT(tbl,':',body),256) AS sig FROM (
 SELECT tbl,count(*) AS n,CAST(JSON_ARRAYAGG(JSON_ARRAY(col,ty,pk,ref_tbl,ref_col)) AS CHAR CHARACTER SET utf8mb4) AS body
 FROM (
 SELECT table_name AS tbl,column_name AS col,column_type AS ty,IF(column_key='PRI',1,0) AS pk,
 NULL AS ref_tbl,NULL AS ref_col FROM information_schema.columns WHERE table_schema=DATABASE()
 UNION ALL
 SELECT table_name,column_name,NULL,0,referenced_table_name,referenced_column_name
 FROM information_schema.key_column_usage WHERE table_schema=DATABASE() AND referenced_table_schema=DATABASE()
 ) fields GROUP BY tbl, BINARY tbl
 ) packed
) catalog"#.to_string()
    }
}

pub(crate) fn refresh(
    r: &mut ServerReader,
    pg: bool,
    cancel: &QueryCancel,
) -> Result<Option<Arc<Diagram>>, QueryError> {
    let known = r
        .snapshot
        .as_ref()
        .map(|s| {
            s.signatures
                .values()
                .map(|s| s.digest.as_str())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    let result = r.db.query(&statement(pg), &[Value::String(known)], 50000)?;
    if cancel.is_cancelled() {
        return Err(QueryError::Cancelled);
    }
    // Older servers without the aggregate or digest functions, oversized
    // frames and incomplete aggregates fall back to the regular catalog.
    let Some(snapshot) = apply(r.snapshot.take(), result, cancel) else {
        r.snapshot = None;
        return Ok(None);
    };
    let diagram = snapshot.diagram.clone();
    r.snapshot = Some(snapshot);
    Ok(Some(diagram))
}

fn apply(
    old: Option<ServerSnapshot>,
    set: ResultSet,
    cancel: &QueryCancel,
) -> Option<ServerSnapshot> {
    if set.truncated || set.rows.len() > 2048 {
        return None;
    }
    let mut signatures = BTreeMap::new();
    let mut replacements = Vec::new();
    let mut count = 0;
    let mut bytes = 0;
    for row in set.rows {
        if cancel.is_cancelled() {
            return None;
        }
        let [Value::String(name), n, Value::String(sig), body] = row.as_slice() else {
            return None;
        };
        let n = usize::try_from(n.as_u64()?).ok()?;
        if n == 0
            || n > 50000 - count
            || sig.len() != 64
            || !sig.bytes().all(|b| b.is_ascii_hexdigit())
            || signatures.contains_key(name)
        {
            return None;
        }
        count += n;
        let stamp = if body.is_null() {
            let previous = old.as_ref()?.signatures.get(name)?;
            if previous.digest != *sig || previous.rows != n {
                return None;
            }
            previous.clone()
        } else {
            Stamp {
                digest: sig.clone(),
                rows: n,
                bytes: body.as_str()?.len() + name.len(),
            }
        };
        // Include unchanged tables: successive small changes must not grow
        // the retained graph beyond the per-reader budget.
        bytes += stamp.bytes;
        if bytes > 4 << 20 {
            return None;
        }
        signatures.insert(name.clone(), stamp);
        if body.is_null() {
            continue;
        }
        let mut rows: Vec<Vec<Value>> = serde_json::from_str(body.as_str()?).ok()?;
        if rows.len() != n {
            return None;
        }
        for row in &mut rows {
            if row.len() != 5
                || !(row[1].is_string() || (row[1].is_null() && row[3].is_string()))
                || !(row[2] == 0
                    || row[2] == 1
                    || row[2] == "1"
                    || row[2] == "0"
                    || row[2].is_boolean())
                || !(row[3].is_null() && row[4].is_null()
                    || row[3].is_string() && row[4].is_string())
            {
                return None;
            }
            row.insert(0, Value::String(name.clone()));
        }
        let mut table = parse(ResultSet {
            rows,
            ..Default::default()
        })
        .ok()?;
        let entity = table.remove(name)?;
        if entity.fields.is_empty() {
            return None;
        }
        replacements.push((name.clone(), entity));
    }
    if let Some(s) = &old
        && s.signatures == signatures
    {
        return old;
    }
    let mut diagram = old.map(|s| s.diagram).unwrap_or_default();
    let graph = Arc::make_mut(&mut diagram);
    graph.retain(|name, _| signatures.contains_key(name));
    graph.extend(replacements);
    rebuild_inbound(graph);
    Some(ServerSnapshot {
        signatures,
        diagram,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn table(name: &str, version: &str, data: Value) -> Vec<Value> {
        vec![json!(name), json!(1), json!(version.repeat(64)), data]
    }
    fn set(rows: Vec<Vec<Value>>) -> ResultSet {
        ResultSet {
            rows,
            ..Default::default()
        }
    }
    #[test]
    fn dropping_or_hiding_tables_clears_inbound_edges_and_keeps_previous_view() {
        let cancel = QueryCancel::new();
        let parent = table("p", "a", json!(r#"[["id","integer",1,null,null]]"#));
        let child = table("c", "b", json!(r#"[["pid","integer",0,"p","id"]]"#));
        let initial = apply(None, set(vec![parent, child]), &cancel).unwrap();
        let view = initial.diagram.clone();
        let unchanged = apply(
            Some(initial),
            set(vec![
                table("p", "a", Value::Null),
                table("c", "b", Value::Null),
            ]),
            &cancel,
        )
        .unwrap();
        assert!(Arc::ptr_eq(&view, &unchanged.diagram));
        let next = apply(
            Some(unchanged),
            set(vec![table("p", "a", Value::Null)]),
            &cancel,
        )
        .unwrap();
        assert!(view["p"].inbound.contains("c"));
        assert!(next.diagram["p"].inbound.is_empty());
        assert!(!next.diagram.contains_key("c"));
    }
    #[test]
    fn never_publish_incomplete_or_unvalidated_snapshots() {
        let cancel = QueryCancel::new();
        let row = table("new", "a", json!(r#"[["id","int",1,null,null]]"#));
        let initial = apply(None, set(vec![row.clone()]), &cancel).unwrap();
        assert!(
            apply(
                Some(initial),
                set(vec![table("new", "b", Value::Null)]),
                &cancel
            )
            .is_none()
        );
        assert!(apply(None, set(vec![row.clone(), row.clone()]), &cancel).is_none());
        let mut partial = set(vec![row.clone()]);
        partial.truncated = true;
        assert!(apply(None, partial, &cancel).is_none());
        let mut partial = row.clone();
        partial[1] = json!(2);
        assert!(apply(None, set(vec![partial]), &cancel).is_none());
        assert!(apply(None, set(vec![table("new", "b", json!("[["))]), &cancel).is_none());
        cancel.cancel();
        assert!(apply(None, set(vec![row]), &cancel).is_none());
    }
}
