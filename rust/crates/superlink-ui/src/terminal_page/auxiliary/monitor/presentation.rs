use super::*;
use superlink_terminal::monitor::Partition;

pub(super) fn partition_percent(partition: &Partition) -> f64 {
    // df's percentage excludes reserved blocks from available space. Reuse
    // that percentage in both the overview and mounted-filesystem rows.
    if partition.percent.is_finite() && (0.0..=100.0).contains(&partition.percent) {
        partition.percent
    } else {
        widgets::ratio(partition.used, partition.total) * 100.
    }
}

pub(super) fn platform_caption(metrics: &Metrics) -> String {
    let fields: Vec<_> = metrics.details.kernel.split_whitespace().collect();
    // Remote uname -snr includes the system and hostname; the hostname is
    // already represented by the host identity above. Local probes give a version.
    let kernel = if fields.first().copied() == Some(metrics.system.as_str()) {
        fields.get(2).copied().unwrap_or("")
    } else {
        metrics.details.kernel.trim()
    };
    if kernel.is_empty() || kernel == metrics.system {
        metrics.system.clone()
    } else {
        format!("{} · {kernel}", metrics.system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superlink_terminal::monitor::parse_details;

    #[test]
    fn reserved_filesystem_blocks_do_not_change_the_display_between_views() {
        let details = parse_details("@PART\n/dev/vda1 1000 740 210 78% /\n", "");
        let root = &details.partitions[0];
        assert_eq!(widgets::ratio(root.used, root.total) * 100., 74.);
        assert_eq!(partition_percent(root), 78.);
        let invalid = Partition {
            percent: f64::NAN,
            ..root.clone()
        };
        assert_eq!(partition_percent(&invalid), 74.);
    }

    #[test]
    fn remote_and_local_kernel_captions_do_not_repeat_the_system() {
        let mut metrics = Metrics {
            system: "Linux".into(),
            details: MonitorDetails {
                kernel: "Linux gitserver 6.8.0-142-generic".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(platform_caption(&metrics), "Linux · 6.8.0-142-generic");
        metrics.details.kernel = "6.8.0".into();
        assert_eq!(platform_caption(&metrics), "Linux · 6.8.0");
        metrics.details.kernel = "Linux".into();
        assert_eq!(platform_caption(&metrics), "Linux");
    }
}
