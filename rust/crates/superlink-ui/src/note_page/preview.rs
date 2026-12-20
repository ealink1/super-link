use super::*;
use chrono::Datelike;
#[path = "markdown_preview.rs"]
mod markdown_preview;
pub(super) use markdown_preview::Preview;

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
}
