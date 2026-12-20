use super::*;
use pulldown_cmark::{Event, Parser, Tag};
use superlink_domain::note::{MAX_NOTE_BODY, MAX_NOTEBOOK_BYTES, MAX_NOTES};

fn tags(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
}
fn headings(body: &str) -> Vec<(usize, String)> {
    Parser::new(body)
        .into_offset_iter()
        .filter_map(|(event, r)| {
            let Event::Start(Tag::Heading { level, .. }) = event else {
                return None;
            };
            let title = body[r.clone()]
                .lines()
                .next()?
                .trim_start_matches('#')
                .trim();
            Some((
                r.start,
                format!(
                    "{}{}",
                    "　".repeat(level as usize - 1),
                    title.chars().take(80).collect::<String>()
                ),
            ))
        })
        .take(300)
        .collect()
}

impl NotePage {
    pub(super) fn smart_match(&self, n: &Note) -> bool {
        (!self.desk.favorites || n.starred)
            && self
                .desk
                .tag
                .as_ref()
                .is_none_or(|tag| tags(&n.tags).any(|s| s == tag))
    }
    pub(super) fn refresh_filter(&mut self, cx: &mut Context<Self>) {
        self.desk.remove_tag = None;
        self.desk.panel = None;
        let text = self.search.read(cx).text().to_owned();
        self.filter_notes(&text, cx);
        cx.notify();
    }
    fn toggle_flag(&mut self, pin: bool, cx: &mut Context<Self>) {
        if let Some(n) = self.current_mut().filter(|n| !n.deleted) {
            if pin {
                n.pinned = !n.pinned;
            } else {
                n.starred = !n.starred;
            }
            self.refresh_filter(cx);
            self.changed(cx);
        }
    }
    fn rename_tag(&mut self, remove: bool, cx: &mut Context<Self>) {
        let Some(tag) = &self.desk.tag else { return };
        let name = self.tag_edit.read(cx).text().trim().to_string();
        if !remove && (name.is_empty() || name.contains([',', '，'])) {
            self.error = Some("请输入单个标签名".into());
            cx.notify();
            return;
        }
        if remove && self.desk.remove_tag.as_ref() != Some(tag) {
            self.desk.remove_tag = Some(tag.clone());
            cx.notify();
            return;
        }
        self.desk.remove_tag = None;
        let mut book = self.notebook.clone();
        for n in book
            .notes
            .iter_mut()
            .filter(|n| !n.deleted && tags(&n.tags).any(|s| s == tag))
        {
            let mut names = Vec::new();
            for item in tags(&n.tags) {
                let item = if item == tag {
                    if remove { continue } else { name.as_str() }
                } else {
                    item
                };
                if !names.contains(&item) {
                    names.push(item);
                }
            }
            n.tags = names.join(", ");
            n.updated_at = Some(chrono::Utc::now());
        }
        if let Err(e) = book.validate() {
            self.error = Some(e.to_string().into());
            cx.notify();
            return;
        }
        self.notebook = book;
        self.desk.tag = (!remove).then_some(name);
        self.tag_edit.update(cx, |e, cx| e.set_text("", cx));
        self.refresh_filter(cx);
        self.bind_note(cx);
        self.changed(cx);
    }

    pub(super) fn budget_warning(&self) -> Option<String> {
        let total: usize = self
            .notebook
            .notes
            .iter()
            .map(|n| {
                n.deferred
                    .as_ref()
                    .map_or(n.body.len(), |d| d.encoded_bytes)
                    + n.title.len()
                    + n.tags.len()
                    + n.id.len()
                    + n.group_id.len()
                    + 105
            })
            .sum();
        let size = self.current().map_or(0, |n| n.body.len());
        (total>=MAX_NOTEBOOK_BYTES*9/10 || size>=MAX_NOTE_BODY*9/10 || self.notebook.notes.len()>=MAX_NOTES*9/10 || self.notebook.groups.len()>=superlink_domain::note::MAX_NOTE_GROUPS*9/10).then(||format!(
            "容量提醒 · 本篇 {} / 2048 KiB · 全部约 {:.1} / 128 MiB · {} / 10000 篇 · {} / 512 组",
            size.div_ceil(1024),total as f32/1048576.,self.notebook.notes.len(),self.notebook.groups.len()))
    }

    pub(super) fn tools_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let mut row = div()
            .id("note-options")
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .p_2()
            .max_h(px(184.))
            .overflow_y_scroll()
            .flex_shrink_0()
            .bg(theme.sidebar)
            .text_size(px(12.))
            .text_color(theme.muted);
        row = row.child(self.action(
            "tools-close",
            "收起",
            |p, cx| {
                p.desk.panel = None;
                cx.notify()
            },
            cx,
        ));
        match self.desk.panel? {
            Panel::Tools => {
                if let Some(n) = self.current().filter(|n| n.deferred.is_none()) {
                    row = row
                        .child(self.action("note-find", "查找替换", Self::open_find, cx))
                        .child(self.action(
                            "note-outline",
                            "大纲",
                            |p, cx| {
                                p.desk.panel = Some(Panel::Outline);
                                cx.notify()
                            },
                            cx,
                        ));
                    if !n.deleted {
                        row = row
                            .child(self.action(
                                "pin",
                                if n.pinned { "取消置顶" } else { "置顶" },
                                |p, cx| p.toggle_flag(true, cx),
                                cx,
                            ))
                            .child(self.action(
                                "star",
                                if n.starred { "取消收藏" } else { "收藏" },
                                |p, cx| p.toggle_flag(false, cx),
                                cx,
                            ))
                            .child(self.action("versions", "历史版本", Self::history, cx));
                    }
                }
                row = row
                    .child(self.action(
                        "tags",
                        "标签管理",
                        |p, cx| {
                            p.desk.panel = Some(Panel::Tags);
                            cx.notify()
                        },
                        cx,
                    ))
                    .child(self.action(
                        "focus",
                        "专注写作",
                        |p, cx| {
                            p.desk.focus = true;
                            p.desk.panel = None;
                            cx.notify()
                        },
                        cx,
                    ))
                    .child(self.action("backup", "本机备份", Self::backup, cx))
                    .child(self.action("portable", "跨设备备份", Self::portable, cx))
                    .child(self.action("restore", "还原备份", |p, cx| p.restore(false, cx), cx))
                    .child(self.action("legacy", "迁移前快照", |p, cx| p.restore(true, cx), cx))
                    .child("本机备份需原密钥，跨设备备份使用独立口令。");
            }
            Panel::Tags => {
                let list: std::collections::BTreeSet<_> = self
                    .notebook
                    .notes
                    .iter()
                    .filter(|n| !n.deleted)
                    .flat_map(|n| tags(&n.tags))
                    .collect();
                if list.is_empty() {
                    row = row.child("在标题下输入标签，用逗号分隔。");
                }
                if let Some(tag) = &self.desk.tag {
                    row = row
                        .child(format!("全部非回收站笔记 · {tag}"))
                        .child(
                            div()
                                .w(px(140.))
                                .bg(theme.surface)
                                .p_2()
                                .child(self.tag_edit.clone()),
                        )
                        .child(self.action(
                            "rename-tag",
                            "批量改名",
                            |p, cx| p.rename_tag(false, cx),
                            cx,
                        ))
                        .child(self.action(
                            "remove-tag",
                            if self.desk.remove_tag.as_ref() == Some(tag) {
                                "确认移除该标签"
                            } else {
                                "批量移除"
                            },
                            |p, cx| p.rename_tag(true, cx),
                            cx,
                        ));
                }
                for (i, tag) in list.into_iter().take(500).enumerate() {
                    let tag = tag.to_owned();
                    row = row.child(
                        div()
                            .id(("note-tag", i))
                            .rounded_md()
                            .p_2()
                            .cursor_pointer()
                            .bg(theme.accent_soft)
                            .text_color(theme.accent)
                            .child(tag.clone())
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.desk.tag = Some(tag.clone());
                                p.refresh_filter(cx)
                            })),
                    );
                }
            }
            Panel::Outline => {
                let entries = headings(&self.current()?.body);
                if entries.is_empty() {
                    row = row.child("尚无 Markdown 标题");
                }
                row = row.flex_col().flex_nowrap().items_start();
                for (offset, label) in entries {
                    row = row.child(
                        div()
                            .id(("heading", offset))
                            .w_full()
                            .truncate()
                            .cursor_pointer()
                            .flex_shrink_0()
                            .p_1()
                            .hover(move |s| s.bg(theme.hover))
                            .child(label)
                            .on_click(cx.listener(move |p, _, window, cx| {
                                p.desk.panel = None;
                                if p.editor_mode == EditorMode::Preview {
                                    p.set_mode(EditorMode::Edit, cx);
                                }
                                p.body_editor
                                    .update(cx, |e, cx| e.note_jump(offset..offset, cx));
                                p.body_editor.read(cx).focus_handle(cx).focus(window);
                                cx.notify();
                            })),
                    );
                }
            }
            _ => return None,
        }
        Some(row.into_any_element())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outline_ignores_fenced_code_and_maps_unicode() {
        let body = "🙂\n\n~~~\n# ignore\n~~~\n\n## 中文\n";
        let rows = headings(body);
        assert_eq!(rows.len(), 1);
        assert!(body[rows[0].0..].starts_with("## 中文"));
        assert_eq!(tags("一， 二, ,三").collect::<Vec<_>>(), ["一", "二", "三"]);
    }
}
