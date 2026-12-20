//! SQLite schema cookies are checked on the same file handle and in the same
//! read transaction as both the schema definitions and the actual table data.
use super::*;
use crate::{QueryError, readers::Reader};
use std::hash::{DefaultHasher, Hash, Hasher};
use superlink_drivers::budget::ResultBudget;

type Definitions = BTreeMap<String, u64>;
pub(crate) struct Snapshot {
    cookie: i64,
    definitions: Definitions,
    diagram: Arc<Diagram>,
    // Conservative upper bounds. A full reload resets accumulated slack.
    rows: usize,
    bytes: usize,
}

const TABLES: &str = "SELECT name,sql FROM sqlite_schema WHERE type='table' AND lower(substr(name,1,7)) != 'sqlite_'";

fn definitions(r: &Reader) -> Result<Option<Definitions>, QueryError> {
    let rows = r.db.query(TABLES, &[], 50000)?;
    if rows.truncated {
        return Ok(None);
    }
    let mut result = Definitions::new();
    for row in rows.rows {
        let [Value::String(name), Value::String(ddl)] = row.as_slice() else {
            return Ok(None);
        };
        let mut hash = DefaultHasher::new();
        ddl.hash(&mut hash);
        result.insert(name.clone(), hash.finish());
    }
    Ok(Some(result))
}

pub(super) fn refresh(
    reader: &mut Reader,
    cancel: &QueryCancel,
) -> Result<Arc<Diagram>, QueryError> {
    reader.db.query("BEGIN", &[], 1)?;
    let row = reader.db.query("PRAGMA main.schema_version", &[], 1)?;
    let cookie = row
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(Value::as_i64)
        .ok_or_else(|| QueryError::Policy("无法读取结构版本".into()))?;
    let result = if let Some(cache) = &reader.snapshot
        && cache.cookie == cookie
    {
        cache.diagram.clone()
    } else {
        load(reader, cookie, cancel)?
    };
    // On error the entire handle is discarded, rolling back its read lock.
    reader.db.query("COMMIT", &[], 1)?;
    Ok(result)
}

fn load(
    reader: &mut Reader,
    cookie: i64,
    cancel: &QueryCancel,
) -> Result<Arc<Diagram>, QueryError> {
    let defs = definitions(reader)?;
    if let Some(mut old) = reader.snapshot.take()
        && let Some(current) = &defs
        && patch(reader, &mut old, current, cancel)?
    {
        old.cookie = cookie;
        old.definitions = defs.unwrap();
        let result = old.diagram.clone();
        reader.snapshot = Some(old);
        return Ok(result);
    }
    let mut budget = ResultBudget::default();
    let set = reader
        .db
        .query_with_budget(SQLITE, &[], 50000, &mut budget)?;
    let rows = set.rows.len();
    let diagram = Arc::new(parse(set).map_err(QueryError::Policy)?);
    if let Some(definitions) = defs
        && budget.used() <= 4 << 20
    {
        reader.snapshot = Some(Snapshot {
            cookie,
            definitions,
            diagram: diagram.clone(),
            rows,
            bytes: budget.used(),
        });
    }
    Ok(diagram)
}

fn patch(
    r: &Reader,
    old: &mut Snapshot,
    current: &Definitions,
    cancel: &QueryCancel,
) -> Result<bool, QueryError> {
    let mut changed: BTreeSet<_> = current
        .iter()
        .filter(|(k, v)| old.definitions.get(*k) != Some(*v))
        .map(|(k, _)| k.clone())
        .collect();
    let removed: BTreeSet<_> = old
        .definitions
        .keys()
        .filter(|k| !current.contains_key(*k))
        .cloned()
        .collect();
    if changed.len() + removed.len() > 32 {
        return Ok(false);
    }
    if changed.is_empty() && removed.is_empty() {
        return Ok(true);
    }
    // A dropped or newly available parent can change the canonical spelling
    // of a relationship even if its child's CREATE statement didn't change.
    let names: BTreeSet<_> = removed
        .iter()
        .chain(changed.iter().filter(|k| !old.definitions.contains_key(*k)))
        .map(|s| s.to_ascii_lowercase())
        .collect();
    for (name, table) in old.diagram.iter() {
        if current.contains_key(name)
            && table
                .outbound
                .iter()
                .any(|(p, _)| names.contains(&p.to_ascii_lowercase()))
        {
            changed.insert(name.clone());
        }
    }
    if changed.len() > 32 {
        return Ok(false);
    }
    let graph = Arc::make_mut(&mut old.diagram);
    graph.retain(|name, _| current.contains_key(name) && !changed.contains(name));
    let query = SQLITE
        .replace("WHERE src.type=", "WHERE src.name=?1 AND src.type=")
        .replace("WHERE m.type=", "WHERE m.name=?1 AND m.type=");
    let mut budget = ResultBudget::default();
    for name in changed {
        if cancel.is_cancelled() {
            return Err(QueryError::Cancelled);
        }
        let set =
            r.db.query_with_budget(&query, &[Value::String(name.clone())], 50000, &mut budget)?;
        old.rows += set.rows.len();
        if set.truncated || old.rows > 50000 || budget.used() + old.bytes > 4 << 20 {
            return Ok(false);
        }
        if let Some(table) = parse(set).map_err(QueryError::Policy)?.remove(&name) {
            graph.insert(name, table);
        }
    }
    old.bytes += budget.used();
    rebuild_inbound(graph);
    Ok(true)
}
