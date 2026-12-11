//! 工具栏的「结果行数上限」下拉：列出候选值，选中即写入设置。

use super::*;

const LIMIT_CHOICES: [u32; 6] = [100, 500, 1_000, 5_000, 10_000, 20_000];
/// 按钮定宽，保证「20000」这类最长取值完整展示。
pub(super) const LIMIT_PILL_WIDTH: f32 = 96.0;
const LIMIT_MENU_WIDTH: f32 = 140.0;

impl QueryPage {
    pub(super) fn toggle_limit(&mut self, event: &gpui::ClickEvent, cx: &mut Context<Self>) {
        self.limit_open = !self.limit_open;
        if self.limit_open {
            self.profiles_open = false;
            self.scope_open = false;
            self.run_menu_open = false;
            // 以按钮实际绘制区域定位，弹层左缘与按钮对齐、贴按钮下缘。
            let bounds = *self.limit_bounds.borrow();
            let position = event.position();
            self.limit_anchor = match bounds {
                Some(bounds) => gpui::point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height + px(4.0),
                ),
                None => gpui::point(position.x - px(60.0), position.y + px(16.0)),
            };
        }
        cx.notify();
    }

    pub(super) fn choose_limit(&mut self, limit: u32, cx: &mut Context<Self>) {
        self.settings.set_row_limit(limit);
        self.limit_open = false;
        self.status = format!("结果行数上限 → {}", limit).into();
        cx.notify();
    }

    pub(super) fn limit_picker_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.limit_open {
            return div().into_any_element();
        }
        let theme = self.theme;
        let current = self.settings.row_limit();
        gpui::deferred(
            gpui::anchored().position(self.limit_anchor).child(
                div()
                    .id("query-limit-menu")
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .w(px(LIMIT_MENU_WIDTH))
                    .p_1()
                    .bg(theme.surface)
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.limit_open = false;
                        cx.notify();
                    }))
                    .children(LIMIT_CHOICES.into_iter().map(|limit| {
                        let selected = limit == current;
                        div()
                            .id(SharedString::from(format!("query-limit-{limit}")))
                            .h(px(28.0))
                            .flex_shrink_0()
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded_sm()
                            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                            .text_color(if selected { theme.accent } else { theme.text })
                            .when(selected, |row| {
                                row.bg(theme.accent_soft)
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                            })
                            .cursor_pointer()
                            .hover(move |row| row.bg(theme.hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_limit(limit, cx);
                            }))
                            .child(SharedString::from(format!("{limit} 行")))
                    })),
            ),
        )
        .with_priority(2)
        .into_any_element()
    }
}
