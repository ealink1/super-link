//! Only the authenticated local index uses this row format. Archives still
//! contain portable JSON. All integers are little endian, strings length-prefixed.
use super::*;
use superlink_domain::{
    NoteGroup,
    note::{MAX_NOTE_GROUPS, MAX_NOTES},
};
const V4: &[u8] = b"SLNOTES\x04";

fn put_size(out: &mut Vec<u8>, n: usize) -> NotebookResult<()> {
    out.extend_from_slice(
        &u32::try_from(n)
            .map_err(|_| NotebookError::Corrupt)?
            .to_le_bytes(),
    );
    Ok(())
}

fn put_str(out: &mut Vec<u8>, s: &str) -> NotebookResult<()> {
    put_size(out, s.len())?;
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn put_row(out: &mut Vec<u8>, n: &Note, b: &Blob) -> NotebookResult<()> {
    if !n.body.is_empty() {
        return Err(NotebookError::Corrupt);
    }
    for s in [
        &n.id,
        &n.title,
        &n.tags,
        &n.group_id,
        &b.reference,
        &b.info.summary,
        &b.info.digest,
    ] {
        put_str(out, s)?;
    }
    put_size(out, b.info.bytes)?;
    put_size(out, b.info.encoded_bytes)?;
    out.push(
        u8::from(n.deleted)
            | (u8::from(n.pinned) << 1)
            | (u8::from(n.starred) << 2)
            | (u8::from(n.updated_at.is_some()) << 3),
    );
    if let Some(t) = n.updated_at {
        out.extend_from_slice(&t.timestamp().to_le_bytes());
        out.extend_from_slice(&t.timestamp_subsec_nanos().to_le_bytes());
    }
    Ok(())
}

pub(super) fn encode(cat: &Catalog) -> NotebookResult<Vec<u8>> {
    let mut out = Vec::with_capacity(cat.book.notes.len() * 384 + 64);
    out.extend_from_slice(V4);
    put_str(&mut out, cat.legacy.as_deref().unwrap_or_default())?;
    put_size(&mut out, cat.book.groups.len())?;
    for g in &cat.book.groups {
        put_str(&mut out, &g.id)?;
        put_str(&mut out, &g.name)?;
    }
    put_size(&mut out, cat.book.notes.len())?;
    for n in &cat.book.notes {
        put_row(
            &mut out,
            n,
            cat.bodies.get(&n.id).ok_or(NotebookError::Corrupt)?,
        )?;
    }
    put_size(&mut out, cat.versions.len())?;
    for (n, blob) in &cat.versions {
        put_row(&mut out, n, blob)?;
    }
    Ok(out)
}

struct Input<'a>(&'a [u8]);
impl Input<'_> {
    fn read<const N: usize>(&mut self) -> NotebookResult<[u8; N]> {
        let (v, rest) = self.0.split_first_chunk().ok_or(NotebookError::Corrupt)?;
        self.0 = rest;
        Ok(*v)
    }
    fn size(&mut self, max: usize) -> NotebookResult<usize> {
        let n = u32::from_le_bytes(self.read()?) as usize;
        if n > max {
            return Err(NotebookError::Corrupt);
        }
        Ok(n)
    }
    fn string(&mut self) -> NotebookResult<String> {
        let len = self.size(self.0.len())?;
        let (s, rest) = self.0.split_at_checked(len).ok_or(NotebookError::Corrupt)?;
        self.0 = rest;
        Ok(std::str::from_utf8(s)
            .map_err(|_| NotebookError::Corrupt)?
            .to_owned())
    }
    fn row(&mut self) -> NotebookResult<(Note, Blob)> {
        use superlink_domain::note::MAX_NOTE_BODY;
        let mut n = Note {
            id: self.string()?,
            title: self.string()?,
            tags: self.string()?,
            group_id: self.string()?,
            ..Note::default()
        };
        let reference = self.string()?;
        let info = BodyInfo {
            summary: self.string()?,
            digest: self.string()?,
            bytes: self.size(MAX_NOTE_BODY)?,
            encoded_bytes: self.size(MAX_NOTE_BODY * 6)?,
        };
        let [flags] = self.read()?;
        if flags > 15
            || info.encoded_bytes < info.bytes
            || info.digest.len() != 64
            || !(reference.starts_with("local:v1:") || reference.starts_with("note:v1:"))
        {
            return Err(NotebookError::Corrupt);
        }
        n.deleted = flags & 1 != 0;
        n.pinned = flags & 2 != 0;
        n.starred = flags & 4 != 0;
        if flags & 8 != 0 {
            let sec = i64::from_le_bytes(self.read()?);
            let ns = u32::from_le_bytes(self.read()?);
            n.updated_at =
                Some(chrono::DateTime::from_timestamp(sec, ns).ok_or(NotebookError::Corrupt)?);
        }
        Ok((n, Blob { reference, info }))
    }
}

pub(super) fn decode(raw: &[u8]) -> NotebookResult<Catalog> {
    if let Some(json) = raw.strip_prefix(super::MAGIC) {
        let cat: Catalog = serde_json::from_slice(json).map_err(|_| NotebookError::Corrupt)?;
        if cat.bodies.len() != cat.book.notes.len()
            || cat.versions.len() > 256
            || cat
                .book
                .notes
                .iter()
                .any(|n| !cat.bodies.contains_key(&n.id) || !n.body.is_empty())
        {
            return Err(NotebookError::Corrupt);
        }
        return Ok(cat);
    }
    let mut input = Input(raw.strip_prefix(V4).ok_or(NotebookError::Corrupt)?);
    let mut cat = Catalog::default();
    let legacy = input.string()?;
    cat.legacy = (!legacy.is_empty()).then_some(legacy);
    for _ in 0..input.size(MAX_NOTE_GROUPS)? {
        cat.book.groups.push(NoteGroup {
            id: input.string()?,
            name: input.string()?,
        });
    }
    let rows = input.size(MAX_NOTES)?;
    cat.book.notes.reserve(rows);
    cat.bodies.reserve(rows);
    for _ in 0..rows {
        let (n, b) = input.row()?;
        if cat.bodies.insert(n.id.clone(), b).is_some() {
            return Err(NotebookError::Corrupt);
        }
        cat.book.notes.push(n);
    }
    for _ in 0..input.size(256)? {
        cat.versions.push(input.row()?);
    }
    if !input.0.is_empty() {
        return Err(NotebookError::Corrupt);
    }
    Ok(cat)
}

#[cfg(test)]
impl Catalog {
    // Compare only the representation and compression within the same build.
    pub(in crate::notebook) fn compare_codecs(&self) {
        use std::time::Instant;
        for json in [true, false] {
            let mut writes = Vec::new();
            let mut reads = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                let raw = if json {
                    let mut raw = MAGIC.to_vec();
                    serde_json::to_writer(&mut raw, self).unwrap();
                    raw
                } else {
                    encode(self).unwrap()
                };
                let packed = archive::pack(raw).unwrap();
                writes.push(start.elapsed());
                let start = Instant::now();
                let mut restored = decode(&archive::unpack(packed, usize::MAX).unwrap()).unwrap();
                reads.push(start.elapsed());
                restored.book.revision = self.book.revision;
                assert!(self.index() == restored.index());
            }
            reads.sort();
            writes.sort();
            eprintln!(
                "v{} unpack+decode={:?} encode+pack={:?}",
                if json { 2 } else { 4 },
                reads[2],
                writes[2]
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_and_new_formats_and_invalid_lengths() {
        let mut old = super::super::MAGIC.to_vec();
        serde_json::to_writer(&mut old, &Catalog::default()).unwrap();
        let encoded = encode(&decode(&old).unwrap()).unwrap();
        for i in 0..encoded.len() {
            assert!(decode(&encoded[..i]).is_err());
        }
        let mut bad = encoded.clone();
        bad[V4.len()..V4.len() + 4].fill(255);
        assert!(decode(&bad).is_err());
        let mut extra = encoded;
        extra.push(1);
        assert!(decode(&extra).is_err());
    }
}
