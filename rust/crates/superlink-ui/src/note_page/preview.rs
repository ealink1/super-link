use super::*;
use chrono::Datelike;
#[path = "markdown_preview.rs"]
mod markdown_preview;
pub(super) use markdown_preview::markdown_blocks;

pub(super) fn trimmed(body: &str) -> String {
    if body.len() > PREVIEW_BYTES {
        let cut = floor_boundary(body, PREVIEW_BYTES);
        format!("{}…", &body[..cut])
    } else {
        body.to_string()
    }
}

fn floor_boundary(text: &str, limit: usize) -> usize {
    (0..=limit.min(text.len()))
        .rev()
        .find(|offset| text.is_char_boundary(*offset))
        .unwrap_or(0)
}

/// 列表里的时间：今天显示时刻，今年显示月/日，更早显示年月日。
pub(super) fn stamp(note: &Note) -> String {
    let Some(time) = note.updated_at else {
        return String::new();
    };
    let local = time.with_timezone(&chrono::Local);
    let today = chrono::Local::now().date_naive();
    match local.date_naive() {
        date if date == today => local.format("%H:%M").to_string(),
        date if date.year() == today.year() => local.format("%m/%d").to_string(),
        _ => local.format("%y/%m/%d").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn stamp_is_empty_without_a_timestamp() {
        assert_eq!(stamp(&Note::default()), "");
        let old = Note {
            updated_at: Some(Utc.with_ymd_and_hms(2020, 3, 4, 5, 6, 7).unwrap()),
            ..Default::default()
        };
        assert_eq!(stamp(&old), "20/03/04");
    }

    #[test]
    fn trimmed_cuts_on_a_char_boundary() {
        let body = "中".repeat(PREVIEW_BYTES);
        let cut = trimmed(&body);
        assert!(cut.ends_with('…'));
        assert!(body.starts_with(cut.trim_end_matches('…')));
    }
}
