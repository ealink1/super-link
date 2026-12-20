//! Opt-in hooks for the standalone native window benchmark.
use super::*;

impl TerminalPage {
    pub fn benchmark_feed(&mut self, data: Vec<u8>, reuse: bool, cx: &mut Context<Self>) {
        self.target = Some(Target::Local(None));
        self.paint_sample = None;
        self.benchmark_baseline = !reuse;
        if !reuse {
            self.line_key = None;
        }
        self.apply(vec![Event::Data(data)], cx);
    }

    pub fn benchmark_sample(&mut self, verify: bool) -> Option<(Duration, usize)> {
        let sample = self.paint_sample.take()?;
        if verify {
            assert_eq!(self.screen_lines.len(), self.screen.rows());
            for (row, line) in self.screen_lines.iter().enumerate() {
                let full = self.screen.visible_row(row, 0).0;
                assert_eq!(full.len(), line.bytes);
                assert!(full.starts_with(line.shaped.text.as_ref()));
                assert!(full[line.shaped.len()..].bytes().all(|c| c == b' '));
            }
        }
        Some(sample)
    }
}
