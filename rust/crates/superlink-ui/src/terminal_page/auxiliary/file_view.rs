use super::*;

fn filtered_indices<'a>(
    files: &'a [RemoteFile],
    filter: &str,
    show_hidden: bool,
) -> impl Iterator<Item = usize> + 'a {
    let needle = filter.trim().to_lowercase();
    files.iter().enumerate().filter_map(move |(i, file)| {
        ((show_hidden || !file.name.starts_with('.'))
            && (needle.is_empty() || file.name.to_lowercase().contains(&needle)))
        .then_some(i)
    })
}

impl Auxiliary {
    pub(super) fn refilter(&mut self) {
        self.visible.clear();
        self.visible.extend(filtered_indices(
            &self.files,
            &self.filter_text,
            self.show_hidden,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtering_keeps_file_identity_and_respects_hidden_entries() {
        let file = RemoteFile {
            name: ".Env.PROD".into(),
            mode: "-rw-------".into(),
            size: 1,
            modified: None,
            directory: false,
        };
        let visible = |file: &RemoteFile, filter: &str, hidden| {
            filtered_indices(std::slice::from_ref(file), filter, hidden)
                .next()
                .is_some()
        };
        assert!(visible(&file, "prod", true));
        assert!(!visible(&file, "prod", false));
        assert!(!visible(&file, "missing", true));
        assert!(visible(&file, " env ", true));
    }

    #[test]
    fn compare_directory_redraws() {
        let files: Vec<_> = (0..10_000)
            .map(|i| RemoteFile {
                name: format!("report-{i}.TXT"),
                mode: String::new(),
                size: 1,
                modified: None,
                directory: false,
            })
            .collect();
        let run = |cache: bool| {
            let start = Instant::now();
            let mut visible = Vec::new();
            let mut scanned = 0;
            let mut checksum = 0;
            for frame in 0..20 {
                if !cache || frame == 0 {
                    visible.clear();
                    visible.extend(filtered_indices(&files, " 7.TXT ", false));
                    scanned += files.len();
                }
                checksum += std::hint::black_box(&visible)
                    .iter()
                    .take(200)
                    .sum::<usize>();
            }
            eprintln!(
                "directory cache={cache} scanned={scanned} elapsed={:?}",
                start.elapsed()
            );
            (checksum, scanned)
        };
        let (sum, scans) = run(false);
        assert!(sum > 0);
        assert_eq!(scans, 200_000);
        assert_eq!(run(true), (sum, 10_000));
    }
}
