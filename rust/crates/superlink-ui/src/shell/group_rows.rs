use super::*;

impl SuperLinkApp {
    pub(super) fn group_profile_row(
        &self,
        profile: &Profile,
        summaries: &[superlink_app::groups::GroupSummary],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let id = profile.id.clone();
        let open = self.group_move.as_ref() == Some(&id);
        let mut row = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(theme.border.opacity(0.5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(32.))
                            .rounded_md()
                            .bg(theme.canvas)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(
                                icons::datasource_icon(profile.sql_dialect()),
                                18.,
                                theme.muted,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(13.))
                                    .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                                    .text_color(theme.text)
                                    .child(profile.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(11.))
                                    .text_color(theme.muted)
                                    .child(profile.sql_dialect().to_uppercase()),
                            ),
                    )
                    .child(self.group_action(
                        format!("move-{id}").into(),
                        if open { "收起" } else { "移动到…" },
                        (false, false),
                        move |this, cx| {
                            this.group_move = if this.group_move.as_ref() == Some(&id) {
                                None
                            } else {
                                Some(id.clone())
                            };
                            cx.notify();
                        },
                        cx,
                    )),
            );
        if open {
            let current = superlink_app::groups::display_group(&profile.group);
            let mut targets: Vec<_> = summaries.iter().map(|g| g.name.clone()).collect();
            if !targets
                .iter()
                .any(|g| g == superlink_app::groups::DEFAULT_GROUP)
            {
                targets.push(superlink_app::groups::DEFAULT_GROUP.into());
            }
            let mut picker = div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(theme.canvas)
                .child(self.settings_label("选择目标分组"));
            let mut choices = div().flex().flex_wrap().gap_2();
            for target in targets.into_iter().filter(|g| g != &current) {
                let id = profile.id.clone();
                let target_for_click = target.clone();
                choices = choices.child(
                    div()
                        .id(SharedString::from(format!("move-to-{id}-{target}")))
                        .h(px(32.))
                        .px_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.surface)
                        .text_color(theme.text)
                        .text_size(crate::ui_typography::size(12.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.accent_soft))
                        .child(icons::icon("superlink/folder.svg", 14., theme.muted))
                        .child(target)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.group_busy {
                                this.move_profile_to(id.clone(), target_for_click.clone(), cx);
                            }
                        })),
                );
            }
            picker = picker.child(choices);
            row = row.child(picker);
        }
        row.into_any_element()
    }
}
