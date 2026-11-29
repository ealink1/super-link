//! 设置中心：左侧分区导航 + 右侧内容页，对齐 Fyne 版的五项结构
//! （主题与外观 / 连接与配置 / 驱动管理 / SQL 执行历史 / 关于与更新）。
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Section {
    Appearance,
    Connections,
    Drivers,
    History,
    #[default]
    About,
}

impl Section {
    pub(super) const ALL: [Section; 5] = [
        Section::Appearance,
        Section::Connections,
        Section::Drivers,
        Section::History,
        Section::About,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Section::Appearance => "主题与外观",
            Section::Connections => "连接与配置",
            Section::Drivers => "驱动管理",
            Section::History => "SQL 执行历史",
            Section::About => "关于与更新",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Section::Appearance => "appearance",
            Section::Connections => "connections",
            Section::Drivers => "drivers",
            Section::History => "history",
            Section::About => "about",
        }
    }
}

impl SuperLinkApp {
    pub(super) fn settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let nav = Section::ALL
            .into_iter()
            .map(|section| {
                let active = self.settings_section == section;
                div()
                    .id(SharedString::from(format!(
                        "settings-nav-{}",
                        section.key()
                    )))
                    .flex()
                    .items_center()
                    .h(px(38.))
                    .px_3()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(crate::theme::TEXT_SIZE))
                    .text_color(if active { theme.surface } else { theme.text })
                    .bg(if active { theme.accent } else { theme.canvas })
                    .hover(move |style| {
                        if active {
                            style
                        } else {
                            style.bg(theme.accent_soft)
                        }
                    })
                    .child(section.title())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = section;
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        div()
            .id("settings-root")
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(theme.canvas)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w(px(224.))
                    .h_full()
                    .p_4()
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .mb_2()
                            .child(icons::icon("superlink/settings.svg", 16.0, theme.muted))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.text)
                                    .child("设置中心"),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("close-settings")
                                    .px_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(move |style| style.bg(theme.accent_soft))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = false;
                                        cx.notify();
                                    }))
                                    .child(icons::icon("shell/x.svg", 13.0, theme.muted)),
                            ),
                    )
                    .children(nav)
                    .child(
                        div()
                            .mt_2()
                            .text_size(px(crate::theme::TEXT_SIZE))
                            .text_color(theme.muted)
                            .child("本机设置"),
                    ),
            )
            .child(
                div()
                    .id("settings-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_y_scroll()
                    .p_6()
                    .gap_4()
                    .children(match self.settings_section {
                        Section::Appearance => vec![self.appearance_section(cx)],
                        Section::Connections => vec![self.connections_section(cx)],
                        Section::Drivers => vec![self.drivers_section(cx)],
                        Section::History => vec![self.history_section()],
                        Section::About => vec![
                            self.about_section(cx),
                            self.update_section(cx),
                            self.diagnostics_section(),
                        ],
                    }),
            )
    }

    /// Panel shell shared by every section so paddings and borders match.
    fn settings_panel(&self, title: &'static str, body: AnyElement) -> AnyElement {
        let theme = self.theme;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .max_w(px(560.))
            .p_5()
            .rounded_md()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text)
                    .child(title),
            )
            .child(body)
            .into_any_element()
    }

    fn settings_label(&self, text: impl Into<SharedString>) -> AnyElement {
        let theme = self.theme;
        div()
            .text_size(px(crate::theme::TEXT_SIZE))
            .text_color(theme.muted)
            .child(text.into())
            .into_any_element()
    }

    fn settings_action(
        &self,
        id: &'static str,
        label: &'static str,
        primary: bool,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(px(30.))
            .px_4()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .border_color(if primary { theme.accent } else { theme.border })
            .bg(if primary { theme.accent } else { theme.surface })
            .text_size(px(crate::theme::TEXT_SIZE))
            .text_color(if primary { theme.surface } else { theme.text })
            .hover(move |style| {
                if primary {
                    style
                } else {
                    style.bg(theme.accent_soft)
                }
            })
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| action(this, window, cx)))
            .into_any_element()
    }

    fn appearance_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let modes = [
            (ThemeMode::System, "自动"),
            (ThemeMode::Light, "浅色"),
            (ThemeMode::Dark, "深色"),
        ];
        let mut mode_row = div().flex().items_center().gap_2();
        for (mode, label) in modes {
            let active = self.mode == mode;
            mode_row =
                mode_row.child(
                    div()
                        .id(SharedString::from(format!("theme-mode-{}", mode.as_key())))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(if active { theme.accent } else { theme.canvas })
                        .border_1()
                        .border_color(if active { theme.accent } else { theme.border })
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            this.set_mode(mode, window, cx)
                        }))
                        .child(
                            div()
                                .text_size(px(crate::theme::TEXT_SIZE))
                                .text_color(if active { theme.surface } else { theme.text })
                                .child(label),
                        ),
                );
        }

        let current_limit = self.settings.row_limit();
        let mut limit_row = div().flex().items_center().gap_2();
        for limit in [1_000u32, 5_000, 20_000] {
            let active = current_limit == limit;
            limit_row = limit_row.child(
                div()
                    .id(SharedString::from(format!("row-limit-{limit}")))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if active { theme.accent } else { theme.canvas })
                    .border_1()
                    .border_color(if active { theme.accent } else { theme.border })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.settings.set_row_limit(limit);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(crate::theme::TEXT_SIZE))
                            .text_color(if active { theme.surface } else { theme.text })
                            .child(format!("{limit} 行")),
                    ),
            );
        }

        self.settings_panel(
            "主题与外观",
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.settings_label("外观主题 · SQL / Shell / Note 同步"))
                .child(mode_row)
                .child(self.settings_label("结果行数上限"))
                .child(limit_row)
                .child(self.settings_label("原生 GPUI 工作区 · 日间与夜间配色跟随系统或手动指定"))
                .into_any_element(),
        )
    }

    fn connections_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let data = superlink_app::data_root();
        let count = self.profiles.len();
        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.settings_label(format!("数据目录 · {}", data.display())))
            .child(self.settings_label(format!(
                "已保存 {count} 个连接 · {} 个分组",
                self.declared_groups.len()
            )))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(self.settings_action(
                        "settings-new-connection",
                        "新建连接",
                        true,
                        |this, window, cx| {
                            this.settings_open = false;
                            this.new_connection_action(window, cx)
                        },
                        cx,
                    ))
                    .child(self.settings_action(
                        "settings-groups",
                        "管理连接分组",
                        false,
                        |this, window, cx| {
                            this.settings_open = false;
                            this.open_groups_action(window, cx)
                        },
                        cx,
                    ))
                    .child(self.settings_action(
                        "settings-saved-queries",
                        "管理查询草稿",
                        false,
                        |this, window, cx| {
                            this.settings_open = false;
                            this.workspace = Workspace::Sql;
                            this.query_page.update(cx, |page, cx| {
                                page.open_saved(window, cx);
                            });
                            cx.notify();
                        },
                        cx,
                    )),
            );
        self.settings_panel("连接与配置", body.into_any_element())
    }
    fn drivers_section(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_size(px(12.)).text_color(theme.text))
            .child(self.drivers_panel(cx));
        self.settings_panel("驱动管理", body.into_any_element())
    }

    fn history_section(&self) -> AnyElement {
        let theme = self.theme;
        self.settings_panel(
            "SQL 执行历史",
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.settings_label("执行历史按连接保存，可回填到当前查询页或复制语句。"))
                .child(
                    div()
                        .text_size(px(crate::theme::TEXT_SIZE))
                        .text_color(theme.muted)
                        .child("关闭设置中心后，在查询工具栏点「执行历史」即可查看。"),
                )
                .into_any_element(),
        )
    }

    fn about_section(&self, _cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let data = superlink_app::data_root();
        let line = |label: &'static str, value: String| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(96.))
                        .flex_shrink_0()
                        .text_size(px(crate::theme::TEXT_SIZE))
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(crate::theme::TEXT_SIZE))
                        .text_color(theme.text)
                        .child(value),
                )
        };
        self.settings_panel(
            "关于 SuperLink",
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(theme.accent_soft)
                                .text_color(theme.accent)
                                .font_weight(FontWeight::BOLD)
                                .child(format!(
                                    "版本 {}",
                                    superlink_app::updates::current_version()
                                )),
                        )
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(theme.border)
                                .text_color(theme.muted)
                                .child("Rust · GPUI"),
                        ),
                )
                .child(self.settings_label("连接、草稿与密码全部保存在本机。"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_3()
                        .rounded_md()
                        .bg(theme.canvas)
                        .border_1()
                        .border_color(theme.border)
                        .child(line("数据目录", data.display().to_string()))
                        .child(line("凭据", "本地加密保存，不明文写入磁盘".into()))
                        .child(line("更新仓库", "ealink1/super-link".into())),
                )
                .child(self.settings_label("数据库权限是最终保护边界，草稿可能包含业务数据。"))
                .into_any_element(),
        )
    }

    fn diagnostics_section(&self) -> AnyElement {
        let theme = self.theme;
        let rows = self
            .diagnostics
            .clone()
            .into_iter()
            .map(|(label, value)| {
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .w(px(112.))
                            .flex_shrink_0()
                            .text_size(px(crate::theme::TEXT_SIZE))
                            .text_color(theme.muted)
                            .child(SharedString::from(label)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(crate::theme::TEXT_SIZE))
                            .text_color(theme.text)
                            .child(SharedString::from(value)),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        self.settings_panel(
            "诊断",
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(if rows.is_empty() {
                    vec![self.settings_label("打开设置中心时读取诊断信息…")]
                } else {
                    rows
                })
                .into_any_element(),
        )
    }

    fn update_section(&self, cx: &mut Context<Self>) -> AnyElement {
        self.settings_panel("检查更新", self.update_panel(cx))
    }
}
