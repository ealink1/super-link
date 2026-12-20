use super::*;
use superlink_domain::note::MAX_NOTE_BODY;

fn replace_all(text: &str, from: &str, to: &str) -> Option<String> {
    if from.is_empty() {
        return None;
    }
    let count = text.matches(from).count();
    let len = (text.len() - count * from.len()).checked_add(count.checked_mul(to.len())?)?;
    (len <= MAX_NOTE_BODY && count != 0).then(|| text.replace(from, to))
}
impl NotePage {
    pub(super) fn open_find(&mut self, cx: &mut Context<Self>) {
        self.desk.finding = true;
        self.desk.panel = None;
        if self.editor_mode == EditorMode::Preview {
            self.set_mode(EditorMode::Source, cx);
        }
        self.find.update(cx, |e, cx| e.select_all_text(cx));
        self.find_next(0, cx);
        cx.notify();
    }
    pub(super) fn close_find(&mut self, cx: &mut Context<Self>) {
        self.desk.finding = false;
        self.body_editor.update(cx, |e, cx| e.note_search("", cx));
        cx.notify()
    }
    pub(super) fn find_next(&mut self, dir: i32, cx: &mut Context<Self>) {
        if !self.desk.finding {
            return;
        }
        let needle = self.find.read(cx).text().to_owned();
        self.body_editor.update(cx, |e, cx| {
            e.note_search(&needle, cx);
            let hits = e.matches_in_note();
            if hits.is_empty() {
                return;
            }
            let pos = e.selection();
            let idx = match dir {
                0 => 0,
                1 => hits.partition_point(|r| r.start < pos.end) % hits.len(),
                _ => (hits.partition_point(|r| r.start < pos.start) + hits.len() - 1) % hits.len(),
            };
            e.note_jump(hits[idx].clone(), cx);
        });
        cx.notify();
    }
    pub(super) fn replace_match(&mut self, all: bool, cx: &mut Context<Self>) {
        let from = self.find.read(cx).text().to_owned();
        let to = self.replacement.read(cx).text().to_owned();
        let e = self.body_editor.read(cx);
        if from.is_empty() || !e.text().contains(&from) {
            return;
        }
        let edit = if all {
            replace_all(e.text(), &from, &to).map(|t| (0..e.text().len(), t))
        } else {
            let r = e.selection();
            if e.text().get(r.clone()) != Some(&from) {
                self.find_next(1, cx);
                return;
            }
            (e.text().len() - r.len() + to.len() <= MAX_NOTE_BODY).then_some((r, to))
        };
        if let Some((r, t)) = edit {
            self.body_editor
                .update(cx, |e, cx| e.note_replace(r, &t, cx));
            self.find_next(1, cx);
        } else {
            self.error = Some("替换后将超过单篇 2 MiB 限制".into());
            cx.notify();
        }
    }

    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let hits = self.body_editor.read(cx).matches_in_note().len();
        let field = |e: Entity<SqlEditor>| {
            div()
                .min_w(px(110.))
                .flex_1()
                .rounded_md()
                .p_2()
                .bg(self.theme.button)
                .child(e)
        };
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .px_3()
            .py_1()
            .gap_2()
            .text_size(px(12.))
            .text_color(self.theme.text)
            .child(field(self.find.clone()))
            .child(format!("{hits} 处"))
            .child(self.action("find-prev", "上一处", |p, cx| p.find_next(-1, cx), cx))
            .child(self.action("find-next", "下一处", |p, cx| p.find_next(1, cx), cx))
            .when(self.current().is_some_and(|n| !n.deleted), |row| {
                row.child(field(self.replacement.clone()))
                    .child(self.action("replace", "替换", |p, cx| p.replace_match(false, cx), cx))
                    .child(self.action(
                        "replace-all",
                        "全部替换",
                        |p, cx| p.replace_match(true, cx),
                        cx,
                    ))
            })
            .child(self.action("find-close", "关闭", Self::close_find, cx))
            .into_any_element()
    }

    pub(super) fn sync_scroll(&mut self, preview: bool, cx: &mut Context<Self>) {
        if self.editor_mode != EditorMode::Split {
            return;
        }
        let id = self.selected.clone();
        let page = cx.entity().downgrade();
        cx.defer(move |app| {
            let _ = page.update(app, |p, cx| {
                if p.selected != id || p.editor_mode != EditorMode::Split {
                    return;
                }
                if let Some(list) = p.preview.list.get() {
                    if preview {
                        let top = list.logical_scroll_top();
                        let h = list
                            .bounds_for_item(top.item_ix)
                            .map_or(1., |b| f32::from(b.size.height).max(1.));
                        let ratio = (top.item_ix as f32 + f32::from(top.offset_in_item) / h)
                            / list.item_count().max(1) as f32;
                        p.body_editor.update(cx, |e, cx| e.note_scroll(ratio, cx));
                    } else {
                        let ratio = p.body_editor.read(cx).note_fraction().clamp(0., 1.);
                        let pos = ratio * list.item_count() as f32;
                        let ix = (pos as usize).min(list.item_count());
                        let h = list
                            .bounds_for_item(ix)
                            .or_else(|| list.bounds_for_item(list.logical_scroll_top().item_ix))
                            .map_or(0., |b| f32::from(b.size.height));
                        list.scroll_to(gpui::ListOffset {
                            item_ix: ix,
                            offset_in_item: px(h * (pos - ix as f32)),
                        });
                        p.remember_preview(cx);
                    }
                    return;
                }
                let scroll = &p.desk.scroll;
                let max = f32::from(scroll.max_offset().height);
                if max <= 0. && preview {
                    return;
                }
                if preview {
                    let ratio = -f32::from(scroll.offset().y) / max;
                    p.body_editor.update(cx, |e, cx| e.note_scroll(ratio, cx));
                } else {
                    let ratio = p.body_editor.read(cx).note_fraction().clamp(0., 1.);
                    scroll.set_offset(gpui::point(px(0.), px(-ratio * max)));
                    cx.notify();
                }
            });
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_unicode_replace() {
        assert_eq!(replace_all("中🙂中", "中", "甲乙").unwrap(), "甲乙🙂甲乙");
        assert!(replace_all(&"a".repeat(MAX_NOTE_BODY), "a", &"b".repeat(8192)).is_none());
        assert!(replace_all("abc", "", "x").is_none());
    }
}
