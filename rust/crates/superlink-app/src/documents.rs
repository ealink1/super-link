//! Bounded user-selected text documents; filesystem work belongs on a worker.
use std::path::{Path, PathBuf};
use superlink_domain::Note;
use superlink_files::{cancel::NeverCancelled, query_file};

pub fn read_document(path: &Path) -> Result<String, String> {
    query_file::read(&NeverCancelled, path).map_err(|e| e.to_string())
}
pub fn write_document(path: &Path, text: &str) -> Result<(), String> {
    query_file::save(&NeverCancelled, path, text, true).map_err(|e| e.to_string())
}
/// Batch exports must not replace a file created after choosing the name.
pub fn create_note_file(path: &Path, text: &str) -> Result<(), String> {
    query_file::save_note(&NeverCancelled, path, text, false).map_err(|e| e.to_string())
}

pub fn write_note(path: &Path, text: &str) -> Result<(), String> {
    query_file::save_note(&NeverCancelled, path, text, true).map_err(|e| e.to_string())
}

fn read_note(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "无法打开笔记文件")?;
    let mut bytes = Vec::new();
    file.take(superlink_domain::note::MAX_NOTE_BODY as u64 + 4)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取笔记失败")?;
    let body = String::from_utf8(bytes).map_err(|_| "请选择 UTF-8 文本")?;
    if body.contains('\0') {
        return Err("笔记不能包含空字符".into());
    }
    if let Some(clean) = body.strip_prefix('\u{feff}') {
        return Ok(clean.to_owned());
    }
    Ok(body)
}
pub fn read_notes(paths: &[PathBuf], group: &str) -> Result<Vec<Note>, String> {
    if paths.len() > superlink_domain::note::MAX_NOTES {
        return Err("一次导入的笔记过多".into());
    }
    let mut notes = Vec::new();
    let mut bytes = 0usize;
    for path in paths {
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if !matches!(
            extension.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "txt"
        ) {
            return Err("请选择 Markdown 或文本文件".into());
        }
        if !path.is_file()
            || path.metadata().map_err(|_| "无法读取笔记文件信息")?.len()
                > superlink_domain::note::MAX_NOTE_BODY as u64 + 3
        {
            return Err("请选择不超过 2 MiB 的普通文本文件".into());
        }
        let body = read_note(path).map_err(|_| "无法读取笔记，请检查文件权限和 UTF-8 编码")?;
        bytes += body.len();
        if bytes > superlink_domain::note::MAX_NOTEBOOK_BYTES {
            return Err("导入内容超过笔记本 128 MiB 容量，请减少文件数量".into());
        }
        if body.len() > superlink_domain::note::MAX_NOTE_BODY {
            return Err("单篇笔记不能超过 2 MiB".into());
        }
        notes.push(Note {
            id: uuid::Uuid::new_v4().to_string(),
            title: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .take(200)
                .collect(),
            body,
            group_id: group.into(),
            updated_at: Some(chrono::Utc::now()),
            ..Default::default()
        });
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_import_checks_size_encoding_and_combined_budget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("笔记.MD");
        std::fs::write(&path, "\u{feff}标题").unwrap();
        let notes = read_notes(std::slice::from_ref(&path), "group").unwrap();
        assert_eq!(notes[0].body, "标题");
        assert_eq!(notes[0].group_id, "group");
        std::fs::write(&path, [0xff]).unwrap();
        assert!(read_notes(std::slice::from_ref(&path), "").is_err());
        std::fs::write(&path, vec![b'x'; 256 << 10]).unwrap();
        assert_eq!(read_notes(&vec![path.clone(); 25], "").unwrap().len(), 25);
        let large = "x".repeat(superlink_domain::note::MAX_NOTE_BODY);
        write_note(&path, &large).unwrap();
        assert_eq!(
            read_notes(std::slice::from_ref(&path), "").unwrap()[0].body,
            large
        );
        std::fs::write(&path, vec![b'x'; superlink_domain::note::MAX_NOTE_BODY + 1]).unwrap();
        assert!(read_notes(&[path], "").is_err());
    }
    #[test]
    fn note_export_refuses_a_racing_destination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.md");
        std::fs::write(&path, "prior").unwrap();
        assert!(create_note_file(&path, "replacement").is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "prior");
    }
}
