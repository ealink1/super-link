//! Continuous Markdown preview with variable-height GPUI list items. Byte
//! ranges preserve the old page anchors, CRLF and task marker offsets.
use super::*;
use std::ops::Range;

const PAGE: usize = 8192;
const LINES: usize = 128;
#[derive(Default)]
pub(super) struct Section {
    pub bytes: Range<usize>,
    pub prefix: String,
}

pub(super) fn sections(text: &str) -> Vec<Section> {
    if text.len() <= 64 << 10
        && text.lines().take(513).count() <= 512
        && !text.lines().any(|s| s.len() > PAGE)
    {
        return vec![Section {
            bytes: 0..text.len(),
            prefix: String::new(),
        }];
    }
    let mut out = Vec::new();
    let mut start = 0;
    let mut fence: Option<(u8, usize, String)> = None;
    while start < text.len() {
        let prefix = fence
            .as_ref()
            .map(|(_, _, s)| s.clone())
            .unwrap_or_default();
        let mut end = (start + PAGE).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let slice = &text[start..end];
        if let Some((i, _)) = slice.match_indices('\n').nth(LINES - 1) {
            end = start + i + 1;
        } else if end < text.len() {
            if let Some(i) = slice.rfind("\n\n").filter(|&i| i >= slice.len() / 2) {
                end = start + i + 2;
            } else if let Some(i) = slice.rfind('\n') {
                end = start + i + 1;
            }
        }
        if end < text.len() && text.as_bytes()[end - 1] == b'\r' && text.as_bytes()[end] == b'\n' {
            end += 1;
        }
        for (i, line) in text[start..end].split_inclusive('\n').enumerate() {
            if i == 0 && start > 0 && text.as_bytes()[start - 1] != b'\n' {
                continue;
            }
            let line = line.trim_start_matches(' ');
            let Some(&c @ (b'`' | b'~')) = line.as_bytes().first() else {
                continue;
            };
            let n = line.bytes().take_while(|b| *b == c).count();
            if n < 3 {
                continue;
            }
            match &fence {
                Some((ch, k, _)) if *ch == c && n >= *k && line[n..].trim().is_empty() => {
                    fence = None
                }
                None => {
                    let mut marker = line[..n.min(32)].to_owned();
                    marker.extend(line[n..].trim().chars().take(40));
                    marker.push('\n');
                    fence = Some((c, n, marker));
                }
                _ => {}
            }
        }
        out.push(Section {
            bytes: start..end,
            prefix,
        });
        start = end;
    }
    out
}

impl NotePage {
    pub(super) fn preview_position(&self) -> (usize, usize) {
        let Some(note) = self.current() else {
            return (0, 1);
        };
        let count = self.preview.count(&note.body);
        let i = self
            .desk
            .pages
            .get(&note.id)
            .copied()
            .unwrap_or(0)
            .min(count - 1);
        (i, count)
    }

    pub(super) fn remember_preview(&mut self, cx: &mut Context<Self>) {
        let (Some(list), Some(id)) = (self.preview.list.get(), &self.selected) else {
            return;
        };
        let pos = list.logical_scroll_top();
        // GPUI uses one past the last item for a pending jump to the end.
        self.desk.pages.insert(id.to_string(), pos.item_ix);
        self.desk
            .section_y
            .insert(id.to_string(), f32::from(pos.offset_in_item).max(0.));
        self.schedule_view(cx);
        cx.notify();
    }

    pub(super) fn jump_section(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(list) = self.preview.list.get() else {
            return;
        };
        let index = at.min(list.item_count());
        list.scroll_to(gpui::ListOffset {
            item_ix: index,
            offset_in_item: px(0.),
        });
        self.remember_preview(cx);
        self.sync_scroll(true, cx);
    }

    pub(super) fn virtual_preview(
        &self,
        note: &Note,
        i: usize,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self.preview.list.get_or_init(|| {
            let list = gpui::ListState::new(count, gpui::ListAlignment::Top, px(180.));
            let y = self
                .desk
                .section_y
                .get(&note.id)
                .copied()
                .unwrap_or(0.)
                .clamp(0., 1.0e6);
            list.scroll_to(gpui::ListOffset {
                item_ix: if self.desk.pages.get(&note.id) == Some(&count) {
                    count
                } else {
                    i
                },
                offset_in_item: px(y),
            });
            let page = cx.entity().downgrade();
            let selected = self.selected.clone();
            list.set_scroll_handler(move |_, _, app| {
                // The list is mutably borrowed until the event has returned.
                let page = page.clone();
                let selected = selected.clone();
                app.defer(move |cx| {
                    let _ = page.update(cx, |p, cx| {
                        if p.selected == selected {
                            p.remember_preview(cx);
                            p.sync_scroll(true, cx);
                        }
                    });
                });
            });
            list
        });
        let viewport = gpui::list(
            state.clone(),
            cx.processor(|page, index: usize, _, cx| {
                let Some(note) = page.current() else {
                    return div().into_any_element();
                };
                div()
                    .w_full()
                    .min_h(px(18.))
                    .px_6()
                    .children(page.preview.elements(
                        &note.body,
                        index,
                        page.theme,
                        cx.entity().downgrade(),
                        &page.body_editor,
                        &note.id,
                    ))
                    .into_any_element()
            }),
        )
        .flex_1()
        .min_h(px(0.))
        .w_full();
        div()
            .id("note-continuous")
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_size(crate::ui_typography::size(14.))
            .line_height(gpui::relative(1.65))
            .text_color(self.theme.text)
            .child(viewport)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(self.theme.muted)
                    .text_size(crate::ui_typography::size(12.))
                    .child(self.action(
                        "preview-first",
                        "回到开头",
                        |p, cx| p.jump_section(0, cx),
                        cx,
                    ))
                    .child(format!("{}%", i * 100 / (count - 1)))
                    .child(self.action(
                        "preview-last",
                        "到末尾",
                        move |p, cx| p.jump_section(count, cx),
                        cx,
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_preserve_every_byte_of_long_lines_and_fenced_blocks() {
        for text in [
            "🌍中x".repeat(262144),
            format!(
                "```sql\r\n{}```\r\n\r\n- [ ] end",
                "select 1;\r\n".repeat(13000)
            ),
            "\n".repeat(1024),
        ] {
            let parts = sections(&text);
            assert!(parts.len() > 1);
            assert!(parts.iter().all(|s| s.bytes.len() <= PAGE + 1));
            assert_eq!(
                parts
                    .iter()
                    .map(|p| &text[p.bytes.clone()])
                    .collect::<String>(),
                text
            );
            if text.starts_with('`') {
                assert_eq!(parts[1].prefix, "```sql\n");
            }
        }
    }
}
