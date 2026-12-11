use super::*;

impl SuperLinkApp {
    pub(super) fn connections_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let groups = superlink_app::groups::summarize(&self.profiles, &self.declared_groups).len();
        self.settings_surface(
            div()
                .w_full()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_4()
                .child(metric(
                    self.profiles.len(),
                    "已保存连接",
                    "superlink/database.svg",
                    theme,
                ))
                .child(metric(groups, "连接分组", "superlink/folder.svg", theme))
                .child(self.settings_action(
                    "settings-groups",
                    "管理分组",
                    false,
                    |this, window, cx| {
                        this.settings_open = false;
                        this.open_groups_action(window, cx);
                    },
                    cx,
                ))
                .child(self.settings_action(
                    "settings-new-connection",
                    "新建连接",
                    true,
                    |this, window, cx| {
                        this.settings_open = false;
                        this.new_connection_action(window, cx);
                    },
                    cx,
                ))
                .into_any_element(),
        )
    }

    pub(super) fn drivers_section(&self, cx: &mut Context<Self>) -> AnyElement {
        self.drivers_panel(cx)
    }

    pub(super) fn query_records(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let selected = self.profiles.get(self.selected);
        let history = if selected.is_some() {
            self.settings_action(
                "settings-open-history",
                "打开执行历史",
                false,
                |this, _, cx| {
                    if !this.park_workbench(cx) {
                        return;
                    }
                    this.settings_open = false;
                    this.workspace = Workspace::Sql;
                    this.sync_selection(cx);
                    this.query_page.update(cx, |page, cx| page.open_history(cx));
                    cx.notify();
                },
                cx,
            )
        } else {
            self.settings_action(
                "settings-history-new-connection",
                "新建连接",
                false,
                |this, window, cx| {
                    this.settings_open = false;
                    this.new_connection_action(window, cx);
                },
                cx,
            )
        };
        self.settings_panel(
            "草稿与执行历史",
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .child(self.settings_shortcut(
                    "shell/file-code.svg",
                    "查询草稿",
                    "查看已保存的 SQL，打开后继续编辑。",
                    self.settings_action(
                        "settings-saved-queries",
                        "打开草稿",
                        false,
                        |this, window, cx| {
                            if !this.park_workbench(cx) {
                                return;
                            }
                            this.settings_open = false;
                            this.workspace = Workspace::Sql;
                            this.sync_selection(cx);
                            this.query_page
                                .update(cx, |page, cx| page.open_saved(window, cx));
                            cx.notify();
                        },
                        cx,
                    ),
                ))
                .child(div().h(px(1.)).bg(theme.border.opacity(0.5)))
                .child(self.settings_shortcut(
                    "superlink/history.svg",
                    "执行历史",
                    "按连接查找记录，回填或复制后继续使用。",
                    history,
                ))
                .child(
                    self.settings_label(
                        selected
                            .map(|profile| format!("当前连接：{}", profile.name))
                            .unwrap_or_else(|| "新建或选择连接后即可查看执行历史。".into()),
                    ),
                )
                .into_any_element(),
        )
    }

    pub(super) fn settings_shortcut(
        &self,
        icon: &'static str,
        title: &'static str,
        description: &'static str,
        action: AnyElement,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_3()
            .py_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(38.))
                    .rounded_md()
                    .bg(theme.button)
                    .child(icons::icon(icon, 18., theme.muted)),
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
                            .text_size(crate::ui_typography::size(13.))
                            .font_weight(crate::ui_typography::weight(FontWeight::MEDIUM))
                            .text_color(theme.text)
                            .child(title),
                    )
                    .child(self.settings_label(description)),
            )
            .child(action)
            .into_any_element()
    }
}

pub(super) fn metric(
    value: usize,
    label: &'static str,
    icon: &'static str,
    theme: Theme,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .flex_1()
        .min_w(px(160.))
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(40.))
                .rounded_lg()
                .bg(theme.button)
                .child(icons::icon(icon, 19., theme.muted)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(crate::ui_typography::size(24.))
                        .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                        .text_color(theme.text)
                        .child(value.to_string()),
                )
                .child(
                    div()
                        .text_size(crate::ui_typography::size(12.))
                        .text_color(theme.muted)
                        .child(label),
                ),
        )
        .into_any_element()
}
