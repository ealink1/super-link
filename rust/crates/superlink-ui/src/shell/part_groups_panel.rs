use super::*;

impl SuperLinkApp {
    pub(super) fn groups_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let summaries = superlink_app::groups::summarize(&self.profiles, &self.declared_groups);
        let mut content = div()
            .w_full()
            .max_w(px(880.))
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .mb_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(22.))
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                    .text_color(theme.text)
                                    .child("管理连接分组"),
                            )
                            .child(self.settings_label(format!(
                                "{} 个分组 · {} 个连接，按项目或用途整理工作区。",
                                summaries.len(),
                                self.profiles.len()
                            ))),
                    )
                    .child(self.settings_action(
                        "close-groups",
                        "返回工作区",
                        false,
                        |this, _, cx| this.close_groups(cx),
                        cx,
                    )),
            )
            .child(
                self.settings_panel(
                    "新建分组",
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(self.settings_label("分组名称"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.))
                                        .h(px(36.))
                                        .px_3()
                                        .flex()
                                        .items_center()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.canvas)
                                        .child(self.group_new.clone()),
                                )
                                .child(self.group_action(
                                    "create-group".into(),
                                    "新建分组",
                                    (true, false),
                                    |this, cx| this.create_group(cx),
                                    cx,
                                )),
                        )
                        .into_any_element(),
                ),
            );
        if self.group_busy || self.group_note.is_some() {
            content = content.child(
                div()
                    .p_3()
                    .rounded_md()
                    .bg(theme.accent_soft)
                    .text_color(theme.accent)
                    .text_size(crate::ui_typography::size(13.))
                    .child(if self.group_busy {
                        SharedString::from("正在保存分组…")
                    } else {
                        self.group_note.clone().unwrap_or_default()
                    }),
            );
        }
        for group in &summaries {
            let name = group.name.clone();
            let rename_name = name.clone();
            let delete_name = name.clone();
            let mut header = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(
                    div()
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_md()
                        .bg(theme.accent_soft)
                        .child(icons::icon("superlink/folder.svg", 18., theme.accent)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(100.))
                        .text_size(crate::ui_typography::size(15.))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .text_color(theme.text)
                        .child(name.clone()),
                )
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(theme.button)
                        .text_color(theme.muted)
                        .text_size(crate::ui_typography::size(12.))
                        .child(format!("{} 个连接", group.count)),
                )
                .child(self.group_action(
                    format!("rename-group-{name}").into(),
                    "重命名",
                    (false, false),
                    move |this, cx| this.start_rename_group(rename_name.clone(), cx),
                    cx,
                ));
            if name != superlink_app::groups::DEFAULT_GROUP {
                header = header.child(self.group_action(
                    format!("delete-group-{name}").into(),
                    "删除分组",
                    (false, true),
                    move |this, cx| this.delete_group(delete_name.clone(), cx),
                    cx,
                ));
            }
            let mut block = div().flex().flex_col().gap_3().child(header);
            if let Some((from, editor)) = &self.group_rename
                && from == &name
            {
                let from = from.clone();
                block = block.child(
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(theme.canvas)
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(150.))
                                .h(px(34.))
                                .px_2()
                                .flex()
                                .items_center()
                                .rounded_md()
                                .border_1()
                                .border_color(theme.accent)
                                .bg(theme.surface)
                                .child(editor.clone()),
                        )
                        .child(self.group_action(
                            format!("confirm-rename-{name}").into(),
                            "保存名称",
                            (true, false),
                            move |this, cx| this.commit_rename_group(from.clone(), cx),
                            cx,
                        ))
                        .child(self.group_action(
                            format!("cancel-rename-{name}").into(),
                            "取消",
                            (false, false),
                            |this, cx| {
                                this.group_rename = None;
                                cx.notify();
                            },
                            cx,
                        )),
                );
            }
            if group.count == 0 {
                block = block.child(
                    div()
                        .py_3()
                        .child(self.settings_label("暂无连接，可从其他分组将连接移入这里。")),
                );
            }
            for profile in self
                .profiles
                .iter()
                .filter(|p| superlink_app::groups::display_group(&p.group) == name)
            {
                block = block.child(self.group_profile_row(profile, &summaries, cx));
            }
            content = content.child(self.settings_surface(block.into_any_element()));
        }
        if summaries.is_empty() {
            content = content.child(self.settings_panel(
                "开始整理连接",
                self.settings_label("创建第一个分组，再将连接移入对应项目。"),
            ));
        }
        content = content.child(self.settings_label("删除分组时，组内连接会移至默认分组。"));
        div()
            .id("connection-groups-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .bg(theme.canvas)
            .child(div().w_full().flex().justify_center().p_6().child(content))
            .into_any_element()
    }

    pub(super) fn group_action(
        &self,
        id: SharedString,
        label: &'static str,
        style: (bool, bool),
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let busy = self.group_busy;
        let (primary, danger) = style;
        div()
            .id(id)
            .h(px(32.))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .border_1()
            .border_color(if primary {
                theme.accent
            } else {
                theme.border.opacity(0.6)
            })
            .bg(if primary { theme.accent } else { theme.surface })
            .text_size(crate::ui_typography::size(12.))
            .text_color(if primary {
                theme.surface
            } else if danger {
                theme.danger
            } else {
                theme.text
            })
            .opacity(if busy { 0.5 } else { 1. })
            .cursor_pointer()
            .hover(move |s| {
                if busy {
                    s
                } else if primary {
                    s.opacity(0.88)
                } else {
                    s.bg(theme.button)
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.group_busy {
                    action(this, cx);
                }
            }))
            .child(label)
            .into_any_element()
    }
}
