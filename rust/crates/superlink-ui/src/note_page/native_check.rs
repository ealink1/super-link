//! Only compiled into the opt-in native smoke test.
use super::*;
impl NotePage {
    #[doc(hidden)]
    pub fn check_quit(&mut self, cx: &mut Context<Self>) -> gpui::Task<Result<(), String>> {
        self.flush_for_quit(cx)
    }
    #[doc(hidden)]
    pub fn check_step(&mut self, step: usize, cx: &mut Context<Self>) -> bool {
        if !self.loaded {
            return false;
        }
        assert!(
            self.error.is_none(),
            "unexpected workspace error at step {step}"
        );
        match step {
            0 => {
                assert!(self.desk.panel == Some(Panel::Draft));
            }
            1 => {
                self.accept_version(cx);
            }
            2 => {
                if self.dirty || self.current().is_none_or(|n| n.deferred.is_some()) {
                    return false;
                }
                assert_eq!(
                    self.notebook
                        .notes
                        .iter()
                        .filter(|n| n.deferred.is_none())
                        .count(),
                    1
                );
                self.set_mode(EditorMode::Split, cx);
                self.find.update(cx, |e, cx| e.set_text("草稿", cx));
                self.replacement
                    .update(cx, |e, cx| e.set_text("正文🙂", cx));
                self.open_find(cx);
                assert_eq!(self.body_editor.read(cx).matches_in_note().len(), 2);
            }
            3 => {
                assert!(self.desk.scroll.max_offset().height > px(0.));
                self.body_editor.update(cx, |e, cx| e.note_scroll(0.6, cx));
                self.sync_scroll(false, cx);
            }
            4 => {
                let max = f32::from(self.desk.scroll.max_offset().height);
                assert!((-f32::from(self.desk.scroll.offset().y) / max - 0.6).abs() < 0.05);
                self.desk
                    .scroll
                    .set_offset(gpui::point(px(0.), px(-max * 0.3)));
                self.sync_scroll(true, cx);
            }
            5 => {
                assert!((self.body_editor.read(cx).note_fraction() - 0.3).abs() < 0.05);
                self.find_next(0, cx);
            }
            6 => {
                self.replace_match(true, cx);
                self.close_find(cx);
            }
            7 => {
                assert!(self.current().unwrap().body.contains("正文🙂"));
                self.select("1", cx);
            }
            8 => {
                if self.current().is_none_or(|n| n.deferred.is_some()) {
                    return false;
                }
                self.select("0", cx);
                self.body_editor.update(cx, |e, cx| e.undo(cx));
            }
            9 => {
                assert!(self.current().unwrap().body.contains("草稿"));
                self.set_theme(Theme::dark(), cx);
                self.desk.panel = Some(Panel::Tools);
            }
            10 => {
                self.desk.panel = Some(Panel::Outline);
                self.set_mode(EditorMode::Preview, cx);
            }
            11 => {
                self.desk.panel = None;
                self.filter_notes("previous", cx);
                self.search.update(cx, |e, cx| e.set_text("only-last", cx));
                self.filter_notes("only-last", cx);
            }
            12 => {
                if self.desk.search_job.is_some() {
                    return false;
                }
                assert_eq!(self.query.needle, "only-last");
                assert_eq!(self.visible_notes().len(), 1);
                assert_eq!(self.current().unwrap().id, "299");
                self.reset_search(cx);
                self.select("0", cx);
                self.desk.focus = true;
            }
            13 => {
                if self.dirty {
                    return false;
                }
                self.desk.focus = false;
                self.history(cx);
            }
            14 => {
                if self.desk.panel != Some(Panel::History) {
                    return false;
                }
            }
            15 => self.accept_version(cx),
            16 => {
                if self.dirty {
                    return false;
                }
                assert!(!self.current().unwrap().body.contains("草稿"));
            }
            17 => {
                self.select("1", cx);
                self.set_mode(EditorMode::Split, cx);
                self.desk.sort = 2;
                self.desk.collapsed = true;
            }
            18 => {
                if self.current().unwrap().deferred.is_some() {
                    return false;
                }
                self.body_editor.update(cx, |e, cx| {
                    e.note_replace(0..0, &"游标恢复🙂\n\n".repeat(125), cx)
                });
            }
            19 => {
                if self.dirty {
                    return false;
                }
                self.body_editor.update(cx, |e, cx| {
                    e.note_jump(3..9, cx);
                    e.note_scroll(0.42, cx);
                });
                self.sync_scroll(false, cx);
            }
            20 => {
                assert!((self.body_editor.read(cx).note_fraction() - 0.42).abs() < 0.05);
                assert!(self.desk.scroll.offset().y < px(0.));
            }
            21 => {
                if self.current().is_none_or(|n| n.deferred.is_some()) {
                    return false;
                }
                assert_eq!(self.current().unwrap().id, "1");
                assert!(
                    self.desk.collapsed
                        && self.desk.sort == 2
                        && self.editor_mode == EditorMode::Split
                );
            }
            22 => {
                let editor = self.body_editor.read(cx);
                assert_eq!(editor.selection(), 3..9);
                assert!((editor.note_fraction() - 0.42).abs() < 0.05);
                assert!(self.desk.scroll.offset().y < px(0.));
                self.body_editor.update(cx, |e, cx| e.undo(cx));
            }
            23 => {
                assert_eq!(self.current().unwrap().body, "previous");
                self.body_editor.update(cx, |e, cx| e.redo(cx));
            }
            24 => assert!(self.current().unwrap().body.starts_with("游标恢复")),
            25 => {
                self.set_mode(EditorMode::Edit, cx);
                self.select("2", cx);
            }
            26 => {
                if self.current().is_none_or(|n| n.deferred.is_some()) {
                    return false;
                }
                let end = self.body_editor.read(cx).text().len();
                assert_eq!(end, superlink_domain::note::MAX_NOTE_BODY);
                self.body_editor
                    .update(cx, |e, cx| e.note_jump(end..end, cx));
            }
            27 => assert!(self.body_editor.read(cx).note_fraction() > 0.95),
            28 => {
                self.set_mode(EditorMode::Preview, cx);
                assert_eq!(self.preview_position(), (0, 256));
            }
            29 => {
                let list = self.preview.list.get().unwrap();
                assert!(list.bounds_for_item(0).is_some());
                assert!(list.bounds_for_item(128).is_none());
                self.jump_section(255, cx)
            }
            30 => {
                assert_eq!(self.preview_position(), (255, 256));
                self.set_mode(EditorMode::Split, cx);
                self.jump_section(128, cx);
            }
            31 => {
                assert_eq!(self.preview_position(), (128, 256));
                self.jump_section(200, cx);
                self.preview
                    .list
                    .get()
                    .unwrap()
                    .scroll_to(gpui::ListOffset {
                        item_ix: 200,
                        offset_in_item: px(56.),
                    });
                self.remember_preview(cx);
            }
            32 => {
                if self.current().is_none_or(|n| n.deferred.is_some()) {
                    return false;
                }
                assert_eq!(self.current().unwrap().id, "2");
                assert_eq!(self.preview_position(), (200, 256));
                assert!(self.editor_mode == EditorMode::Split);
            }
            33 => {
                let list = self.preview.list.get().unwrap();
                let top = list.logical_scroll_top();
                assert_eq!(top.item_ix, 200);
                assert_eq!(top.offset_in_item, px(56.));
                let bounds = list.bounds_for_item(200).unwrap();
                list.scroll_to(gpui::ListOffset {
                    item_ix: 200,
                    offset_in_item: bounds.size.height - px(90.),
                });
            }
            34 => {
                let list = self.preview.list.get().unwrap();
                assert!(list.bounds_for_item(201).is_some());
                list.scroll_by(px(140.));
                self.remember_preview(cx);
                self.sync_scroll(true, cx);
            }
            35 => {
                let list = self.preview.list.get().unwrap();
                assert_eq!(list.logical_scroll_top().item_ix, 201);
                assert!((self.body_editor.read(cx).note_fraction() - 201. / 256.).abs() < 0.01);
                list.scroll_by(px(-140.));
                self.remember_preview(cx);
            }
            36 => {
                assert_eq!(self.preview_position(), (200, 256));
                self.jump_section(256, cx);
            }
            37 => {
                let list = self.preview.list.get().unwrap();
                assert_eq!(list.logical_scroll_top().item_ix, 255);
                assert!(list.logical_scroll_top().offset_in_item > px(0.));
                // Recreate the viewport as when switching tabs after jumping to the end.
                self.preview = Default::default();
            }
            38 => {
                let top = self.preview.list.get().unwrap().logical_scroll_top();
                assert_eq!(top.item_ix, 255);
                assert!(top.offset_in_item > px(0.));
                self.jump_section(0, cx);
            }
            39 => assert_eq!(
                self.preview
                    .list
                    .get()
                    .unwrap()
                    .logical_scroll_top()
                    .item_ix,
                0
            ),
            _ => unreachable!(),
        }
        cx.notify();
        true
    }
}
