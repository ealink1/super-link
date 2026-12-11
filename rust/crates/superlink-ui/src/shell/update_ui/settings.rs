use super::*;

impl SuperLinkApp {
    pub(in crate::shell) fn update_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let busy = self.updates.cancel.is_some();
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if busy {
            actions = actions.child(self.update_button(
                "cancel-update",
                "取消任务",
                false,
                |this, cx| this.cancel_update_task(cx),
                cx,
            ));
        } else if self.updates.prepared.is_some() {
            actions = actions.child(self.update_button(
                "settings-review-update",
                "查看安装选项",
                true,
                |this, cx| {
                    this.updates.dialog = Dialog::Confirm;
                    cx.notify();
                },
                cx,
            ));
        } else if let Some(release) = self.updates.release.as_ref() {
            actions = actions.child(self.update_button(
                "start-update",
                format!("下载 {}", release.manifest.version),
                true,
                |this, cx| this.download_update(cx),
                cx,
            ));
        } else {
            actions = actions.child(self.update_button(
                "check-updates",
                "检测更新",
                true,
                |this, cx| this.check_updates(cx),
                cx,
            ));
        }
        let title = if self.updates.message.is_empty() {
            SharedString::from("保持 SuperLink 为最新版本")
        } else {
            self.updates.message.clone()
        };
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_4()
            .text_size(crate::ui_typography::size(13.))
            .text_color(theme.text)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(40.))
                    .rounded_lg()
                    .flex_shrink_0()
                    .bg(theme.accent_soft)
                    .child(icons::icon("shell/refresh-cw.svg", 19., theme.accent)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(180.))
                    .gap_1()
                    .child(
                        div()
                            .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(12.))
                            .line_height(px(18.))
                            .text_color(theme.muted)
                            .child("下载完成后，由你确认安装与重启。"),
                    ),
            )
            .child(actions)
            .into_any_element()
    }
}
