use super::*;

// Only the background worker waits for capacity. Closing a tab, cancellation
// and dropping the UI can all release a producer waiting on a full queue.
pub(super) fn send(
    tx: &async_channel::Sender<ResultSet>,
    mut chunk: ResultSet,
    cancel: &QueryCancel,
) -> bool {
    while !cancel.is_cancelled() {
        match tx.try_send(chunk) {
            Ok(()) => return true,
            Err(async_channel::TrySendError::Closed(_)) => break,
            Err(async_channel::TrySendError::Full(value)) => {
                chunk = value;
                std::thread::sleep(std::time::Duration::from_micros(250));
            }
        }
    }
    false
}

fn append(output: &mut Option<ResultSet>, mut chunk: ResultSet) -> usize {
    if let Some(result) = output {
        result.rows.append(&mut chunk.rows);
        result.rows.len()
    } else {
        let count = chunk.rows.len();
        *output = Some(chunk);
        count
    }
}

pub(super) fn complete(
    prefix: Option<ResultSet>,
    results: &mut [ResultSet],
    expected: usize,
) -> bool {
    let (Some(mut prefix), [result]) = (prefix, results) else {
        return false;
    };
    if prefix.rows.len() != expected || prefix.columns != result.columns {
        return false;
    }
    prefix.rows.append(&mut result.rows);
    result.rows = prefix.rows;
    true
}

impl QueryPage {
    pub(super) fn receive_rows(
        &mut self,
        id: &str,
        generation: u64,
        chunk: ResultSet,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .jobs
            .get(id)
            .is_some_and(|j| j.generation == generation && !j.stopping && !j.cancel.is_cancelled())
        {
            return false;
        }
        if self.tabs.get(self.active).is_some_and(|t| t.id == id) {
            if self.result.is_none() {
                self.display_page = 0;
                self.column_page = 0;
                self.selected_result = 0;
                self.row_details = false;
                self.column_widths.clear();
                self.result_horizontal = Default::default();
                self.result_vertical = Default::default();
                self.result_tab = ResultTab::Result;
                self.result_collapsed = false;
            }
            let count = append(&mut self.result, chunk);
            self.status = format!("接收中 · 已加载 {count} 行").into();
            cx.notify();
        } else if let Some(tab) = self
            .tabs
            .iter_mut()
            .chain(self.tab_cache.values_mut().flat_map(|(t, _)| t.iter_mut()))
            .find(|t| t.id == id)
        {
            if tab.output.is_none() {
                tab.view = TabView {
                    editor: std::mem::take(&mut tab.view.editor),
                    height: tab.view.height,
                    panel: ResultTab::Result,
                    ..Default::default()
                };
                tab.selected_result = 0;
            }
            let count = append(&mut tab.output, chunk);
            tab.view.status = Some(format!("接收中 · 已加载 {count} 行").into());
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_batches_join_the_tail_once_and_reject_incomplete_prefixes() {
        let mut out = None;
        let chunk = |n| ResultSet {
            rows: vec![vec![serde_json::json!(n)]],
            ..Default::default()
        };
        assert_eq!(append(&mut out, chunk(1)), 1);
        assert_eq!(append(&mut out, chunk(2)), 2);
        let mut result = [chunk(3)];
        assert!(!complete(None, &mut result, 2));
        assert!(complete(out, &mut result, 2));
        assert_eq!(
            result[0]
                .rows
                .iter()
                .map(|row| row[0].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
    }
    #[test]
    fn stopped_or_closed_receivers_never_block_a_full_sender() {
        let (tx, rx) = async_channel::bounded(1);
        let token = QueryCancel::new();
        assert!(send(&tx, Default::default(), &token));
        token.cancel();
        assert!(!send(&tx, Default::default(), &token));
        drop(rx);
        assert!(!send(&tx, Default::default(), &QueryCancel::new()));
    }
    #[test]
    fn sqlite_worker_delivers_before_completion_and_joins_all_rows_in_order() {
        let (tx, rx) = async_channel::bounded(3);
        let worker = std::thread::spawn(move || {
            let mut profile = Profile::default();
            profile.config.kind = "sqlite".into();
            profile.config.database = ":memory:".into();
            let request = Execution {
                text: "WITH RECURSIVE x(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM x WHERE n<50000) SELECT n FROM x".into(),
                max_rows: 50000,
                ..Default::default()
            };
            let cancel = QueryCancel::new();
            QueryService::new(std::path::Path::new("."))
                .execute_progress(&profile, &Default::default(), &request, &cancel, |chunk| {
                    send(&tx, chunk, &cancel)
                })
                .unwrap()
        });
        let first = rx.recv_blocking().unwrap();
        assert_eq!(first.rows.len(), 128);
        assert!(!worker.is_finished());
        let mut output = Some(first);
        let mut count = 128;
        while let Ok(chunk) = rx.recv_blocking() {
            count = append(&mut output, chunk);
        }
        let mut sets = worker.join().unwrap();
        assert!(complete(output, &mut sets, count));
        assert_eq!(sets[0].rows.len(), 50000);
        assert!(!sets[0].truncated);
        for (i, row) in sets[0].rows.iter().enumerate() {
            assert_eq!(row[0], i + 1);
        }
    }
}
