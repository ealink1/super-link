use superlink_terminal::UploadReport;

pub(super) fn describe(report: &UploadReport) -> (String, Option<String>) {
    let notice = format!(
        "{} · 已上传 {} 个文件 / {}",
        if report.cancelled {
            "已取消"
        } else {
            "上传完成"
        },
        report.uploaded,
        super::file_controls::bytes(report.uploaded_bytes as i64)
    );
    let warning = if !report.failures.is_empty() {
        let details = report
            .failures
            .iter()
            .take(3)
            .map(|failure| format!("{}：{}", failure.name, failure.reason))
            .collect::<Vec<_>>()
            .join("；");
        Some(format!(
            "{notice} · {} 项失败。{details}{}",
            report.failures.len(),
            if report.failures.len() > 3 {
                "；更多失败项请分批重试"
            } else {
                ""
            }
        ))
    } else {
        None
    };
    (notice, warning)
}

#[cfg(test)]
mod tests {
    use super::*;
    use superlink_terminal::UploadFailure;

    #[test]
    fn partial_failure_keeps_success_count_and_actionable_reasons() {
        let report = UploadReport {
            uploaded: 2,
            uploaded_bytes: 2048,
            failures: vec![UploadFailure {
                name: "config.yaml".into(),
                reason: "远程文件已存在".into(),
            }],
            cancelled: false,
        };
        let (notice, warning) = describe(&report);
        assert!(notice.contains("2 个文件"));
        let warning = warning.unwrap();
        assert!(warning.contains("1 项失败"));
        assert!(warning.contains("config.yaml：远程文件已存在"));
    }

    #[test]
    fn cancelled_batch_does_not_report_completion() {
        let (notice, warning) = describe(&UploadReport {
            uploaded: 1,
            cancelled: true,
            ..Default::default()
        });
        assert!(notice.starts_with("已取消"));
        assert!(!notice.contains("上传完成"));
        assert!(warning.is_none());
    }
}
