use super::*;

impl QueryPage {
    /// 连接下拉：展开/收起，弹层锚在按钮下缘。
    pub(super) fn toggle_profiles(&mut self, event: &gpui::ClickEvent, cx: &mut Context<Self>) {
        self.profiles_open = !self.profiles_open;
        if self.profiles_open {
            self.scope_open = false;
            self.limit_open = false;
            self.run_menu_open = false;
            let bounds = *self.profile_bounds.borrow();
            let position = event.position();
            self.profiles_anchor = match bounds {
                Some(bounds) => gpui::point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height + px(4.0),
                ),
                None => gpui::point(position.x, position.y + px(16.0)),
            };
        }
        cx.notify();
    }

    pub(super) fn profile_options(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.profiles_open {
            return div().into_any_element();
        }
        let theme = self.theme;
        let current = self.profile.as_ref().map(|profile| profile.id.as_str());
        gpui::deferred(
            gpui::anchored().position(self.profiles_anchor).child(
                div()
                    .id("query-profile-menu")
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .w(px(220.0))
                    .max_h(px(320.0))
                    .overflow_y_scroll()
                    .scrollbar_width(px(8.0))
                    .p_1()
                    .bg(theme.surface)
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.profiles_open = false;
                        cx.notify();
                    }))
                    .children(self.profile_choices.clone().into_iter().map(|profile| {
                        let title = profile.name.clone();
                        let selected = current == Some(profile.id.as_str());
                        div()
                            .id(SharedString::from(format!("choose-profile-{}", profile.id)))
                            .h(px(28.0))
                            .flex_shrink_0()
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded_sm()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                            .text_color(if selected { theme.accent } else { theme.text })
                            .when(selected, |row| {
                                row.bg(theme.accent_soft)
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            })
                            .cursor_pointer()
                            .hover(move |row| row.bg(theme.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_profile(profile.clone(), cx);
                            }))
                            .child(SharedString::from(title))
                    })),
            ),
        )
        .with_priority(2)
        .into_any_element()
    }

    fn result_choices(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("result-choices")
            .max_w(px(200.))
            .overflow_x_scroll()
            .flex()
            .gap_1()
            .children(
                (0..self.other_results.len() + usize::from(self.result.is_some())).map(|index| {
                    div()
                        .id(("result-set", index))
                        .flex_shrink_0()
                        .px_2()
                        .cursor_pointer()
                        .text_color(if index == self.selected_result {
                            self.theme.accent
                        } else {
                            self.theme.muted
                        })
                        .child(format!("结果 {}", index + 1))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_result(index);
                            cx.notify();
                        }))
                }),
            )
            .into_any_element()
    }

    pub(super) fn result_pager(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.result.as_ref().map(|r| r.rows.len()).unwrap_or(0);
        let total = count.div_ceil(DISPLAY_ROWS).max(1);
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .h(px(28.0))
            .text_size(crate::ui_typography::size(12.0))
            .text_color(self.theme.muted)
            .child(self.result_choices(cx))
            .child(self.export_choices(cx))
            .child(
                div()
                    .id("result-window")
                    .cursor_pointer()
                    .px_1()
                    .hover(|s| s.bg(self.theme.hover))
                    .child("独立窗口")
                    .tooltip(self.theme.hint("在当前显示器打开只读结果快照"))
                    .on_click(cx.listener(|this, _, window, cx| this.detach_result(window, cx))),
            )
            .child(
                div()
                    .id("result-prev")
                    .cursor_pointer()
                    .child("上一页")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.display_page = this.display_page.saturating_sub(1);
                        this.result_vertical
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    })),
            )
            .child(format!("{} / {total} · {count} 行", self.display_page + 1))
            .when(self.result.as_ref().is_some_and(|r| r.truncated), |s| {
                s.child(
                    div()
                        .id("partial-results")
                        .text_color(self.theme.warning_text)
                        .bg(self.theme.warning_bg)
                        .px_2()
                        .rounded_md()
                        .child("仅部分结果")
                        .tooltip(
                            self.theme
                                .hint("已达到行数或内存上限。翻页和复制仅包含已加载的行。"),
                        ),
                )
            })
            .child(
                div()
                    .id("result-next")
                    .cursor_pointer()
                    .child("下一页")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.display_page = (this.display_page + 1).min(total - 1);
                        this.result_vertical
                            .scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("copy-result")
                    .cursor_pointer()
                    .child("复制结果")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(result) = &this.result {
                            let mut lines = vec![
                                result
                                    .columns
                                    .iter()
                                    .map(|c| c.name.as_str())
                                    .collect::<Vec<_>>()
                                    .join("\t"),
                            ];
                            lines.extend(result.rows.iter().map(|row| {
                                row.iter()
                                    .map(|v| cell_text(v).to_string().replace(['\t', '\n'], " "))
                                    .collect::<Vec<_>>()
                                    .join("\t")
                            }));
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                lines.join("\n"),
                            ));
                        }
                    })),
            )
            .into_any_element()
    }
}
