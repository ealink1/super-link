use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{DomainError, DomainResult};

pub const MAX_NOTE_BODY: usize = 2 << 20;
pub const MAX_NOTEBOOK_BYTES: usize = 128 << 20;
pub const MAX_NOTES: usize = 10_000;
pub const MAX_NOTE_GROUPS: usize = 512;

/// A local Markdown document; deleted notes stay recoverable in the trash.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(rename = "groupId", default)]
    pub group_id: String,
    #[serde(default)]
    pub tags: String,
    #[serde(rename = "updatedAt", default)]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub starred: bool,
    /// Never serialize a catalog row as a complete document.
    #[serde(skip)]
    pub deferred: Option<BodyInfo>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyInfo {
    pub summary: String,
    pub bytes: usize,
    pub encoded_bytes: usize,
    pub digest: String,
}

/// An explicitly named collection; the default group has no id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NoteGroup {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// A logical notebook, published under a single revision.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Notebook {
    // Go 把空切片写成 null，旧版快照需要按默认值读取。
    #[serde(default, deserialize_with = "bounded_list::<_, Note, MAX_NOTES>")]
    pub notes: Vec<Note>,
    #[serde(
        default,
        deserialize_with = "bounded_list::<_, NoteGroup, MAX_NOTE_GROUPS>"
    )]
    pub groups: Vec<NoteGroup>,
    #[serde(skip)]
    pub revision: i64,
}

// Enforce counts during decoding as well as validation. A compact array of
// empty objects can otherwise expand far beyond the archive byte budget.
fn bounded_list<'de, D, T, const LIMIT: usize>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct List<T, const LIMIT: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> serde::de::Visitor<'de> for List<T, LIMIT> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "null or at most {LIMIT} entries")
        }
        fn visit_unit<E>(self) -> Result<Vec<T>, E> {
            Ok(Vec::new())
        }
        fn visit_seq<S: serde::de::SeqAccess<'de>>(self, mut seq: S) -> Result<Vec<T>, S::Error> {
            let mut items = Vec::new();
            while let Some(item) = seq.next_element()? {
                if items.len() == LIMIT {
                    return Err(serde::de::Error::invalid_length(LIMIT + 1, &self));
                }
                items.push(item);
            }
            Ok(items)
        }
    }
    d.deserialize_any(List::<T, LIMIT>(std::marker::PhantomData))
}

struct Budget<W> {
    remaining: usize,
    output: W,
}
impl<W: std::io::Write> std::io::Write for Budget<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        let n = self.output.write(bytes)?;
        self.remaining -= n;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.output.flush()
    }
}
impl Notebook {
    /// Checks references and budgets without disclosing document contents.
    pub fn validate(&self) -> DomainResult<()> {
        self.validated_len().map(drop)
    }

    /// Exact snapshot cost including deferred JSON string escapes.
    pub fn validated_len(&self) -> DomainResult<usize> {
        self.checked_bytes(std::io::sink())
    }

    /// Serialize once so the exact bytes checked against the size budget are sealed.
    pub fn validated_snapshot(&self) -> DomainResult<Vec<u8>> {
        if self.notes.iter().any(|n| n.deferred.is_some()) {
            return Err(DomainError::validation("请先加载完整正文"));
        }
        let mut raw = Vec::new();
        self.checked_bytes(&mut raw)?;
        Ok(raw)
    }

    fn checked_bytes(&self, output: impl std::io::Write) -> DomainResult<usize> {
        if self.notes.len() > MAX_NOTES || self.groups.len() > MAX_NOTE_GROUPS {
            return Err(DomainError::validation("笔记或分组数量超过限制"));
        }
        let mut group_ids: HashSet<&str> = HashSet::from([""]);
        let mut group_names: HashSet<String> =
            HashSet::from(["默认分组".to_string(), "全部笔记".to_string()]);
        for group in &self.groups {
            let name = group.name.trim().to_lowercase();
            if group.id.is_empty()
                || group_ids.contains(group.id.as_str())
                || name.is_empty()
                || group_names.contains(&name)
                || group.name.chars().count() > 80
            {
                return Err(DomainError::validation("笔记分组无效或重名"));
            }
            group_ids.insert(&group.id);
            group_names.insert(name);
        }
        let mut ids: HashSet<&str> = HashSet::new();
        let mut remaining = MAX_NOTEBOOK_BYTES;
        for note in &self.notes {
            if let Some(info) = &note.deferred {
                if !note.body.is_empty()
                    || info.bytes > MAX_NOTE_BODY
                    || info.encoded_bytes < info.bytes
                    || info.encoded_bytes > remaining
                {
                    return Err(DomainError::validation("正文索引无效或笔记本超过 128 MiB"));
                }
                remaining -= info.encoded_bytes;
            }
            if note.id.is_empty()
                || ids.contains(note.id.as_str())
                || !group_ids.contains(note.group_id.as_str())
            {
                return Err(DomainError::validation("笔记标识或分组无效"));
            }
            if note.body.len() > MAX_NOTE_BODY
                || note.title.chars().count() > 200
                || note.tags.len() > 512
            {
                return Err(DomainError::validation(
                    "笔记格式无效，标题最多 200 字，标签最多 512 字节，正文最多 2 MiB",
                ));
            }
            ids.insert(&note.id);
        }
        let mut budget = Budget { remaining, output };
        serde_json::to_writer(&mut budget, self)
            .map_err(|_| DomainError::validation("笔记本超过 128 MiB，请先导出并整理"))?;
        Ok(MAX_NOTEBOOK_BYTES - budget.remaining)
    }

    /// Owns slice storage; immutable strings can be shared between snapshots.
    pub fn clone_deep(&self) -> Self {
        self.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, group: &str) -> Note {
        Note {
            id: id.into(),
            group_id: group.into(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_go_style_null_arrays() {
        let book: Notebook = serde_json::from_str(r#"{"notes":null,"groups":null}"#).unwrap();
        assert!(book.notes.is_empty());
        assert!(book.groups.is_empty());

        let empty: Notebook = serde_json::from_str("{}").unwrap();
        assert!(empty.notes.is_empty() && empty.groups.is_empty());
    }

    #[test]
    fn rejects_duplicate_and_reserved_groups() {
        let mut book = Notebook::default();
        book.groups.push(NoteGroup {
            id: "g1".into(),
            name: "默认分组".into(),
        });
        assert!(book.validate().is_err());

        let mut book = Notebook::default();
        book.groups.push(NoteGroup {
            id: "g1".into(),
            name: "Work".into(),
        });
        book.groups.push(NoteGroup {
            id: "g1".into(),
            name: "Home".into(),
        });
        assert!(book.validate().is_err());
    }

    #[test]
    fn rejects_orphan_and_duplicate_notes() {
        let mut book = Notebook::default();
        book.notes.push(note("n1", "missing"));
        assert!(book.validate().is_err());

        let mut book = Notebook::default();
        book.notes.push(note("n1", ""));
        book.notes.push(note("n1", ""));
        assert!(book.validate().is_err());
    }

    #[test]
    fn accepts_a_default_group_note() {
        let mut book = Notebook::default();
        book.notes.push(note("n1", ""));
        assert!(book.validate().is_ok());
    }

    #[test]
    fn enforces_the_title_budget_by_characters() {
        let mut book = Notebook::default();
        book.notes.push(Note {
            id: "n1".into(),
            title: "中".repeat(201),
            ..Default::default()
        });
        assert!(book.validate().is_err());
        book.notes[0].title = "中".repeat(200);
        assert!(book.validate().is_ok());
    }

    #[test]
    fn limits_apply_during_decode_and_to_unloaded_trash() {
        for (key, max) in [("notes", MAX_NOTES), ("groups", MAX_NOTE_GROUPS)] {
            let raw = format!(r#"{{"{key}":[{}{{}}]}}"#, "{},".repeat(max));
            assert!(serde_json::from_str::<Notebook>(&raw).is_err());
        }
        let mut book = Notebook::default();
        for i in 0..MAX_NOTEBOOK_BYTES / MAX_NOTE_BODY {
            book.notes.push(Note {
                deleted: true,
                deferred: Some(BodyInfo {
                    bytes: MAX_NOTE_BODY,
                    encoded_bytes: MAX_NOTE_BODY,
                    ..Default::default()
                }),
                ..note(&i.to_string(), "")
            });
        }
        assert!(book.validate().is_err()); // Metadata counts too.
        book.notes.pop();
        book.validate().unwrap();
    }
}
