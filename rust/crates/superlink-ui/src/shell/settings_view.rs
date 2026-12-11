//! 设置中心按作用范围归类：通用、SQL、Shell 与 Note。
use super::*;

mod about;
mod appearance;
mod appearance_preview;
mod fonts;
mod navigation;
mod note_management;
mod preference_controls;
mod query_preferences;
mod sections;
mod shell_preferences;
mod widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Common,
    Sql,
    Shell,
    Note,
}
impl Scope {
    fn label(self) -> &'static str {
        match self {
            Self::Common => "通用设置",
            Self::Sql => "SQL",
            Self::Shell => "Shell",
            Self::Note => "Note",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Section {
    #[default]
    Appearance,
    About,
    Query,
    Connections,
    Shell,
    Note,
}
impl Section {
    pub(super) const ALL: [Self; 6] = [
        Self::Appearance,
        Self::About,
        Self::Query,
        Self::Connections,
        Self::Shell,
        Self::Note,
    ];
    pub(super) fn for_workspace(workspace: Workspace) -> Self {
        match workspace {
            Workspace::Sql => Self::Query,
            Workspace::Shell => Self::Shell,
            Workspace::Note => Self::Note,
        }
    }
    fn scope(self) -> Scope {
        match self {
            Self::Appearance | Self::About => Scope::Common,
            Self::Query | Self::Connections => Scope::Sql,
            Self::Shell => Scope::Shell,
            Self::Note => Scope::Note,
        }
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Appearance => "主题与界面",
            Self::About => "关于与更新",
            Self::Query => "查询与记录",
            Self::Connections => "连接与驱动",
            Self::Shell => "终端与主机",
            Self::Note => "笔记与分组",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => "superlink/sun.svg",
            Self::About => "shell/shield.svg",
            Self::Query => "shell/file-code.svg",
            Self::Connections => "superlink/database.svg",
            Self::Shell => "shell/terminal.svg",
            Self::Note => "shell/notebook-pen.svg",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Appearance => "统一 SQL、Shell、Note 的主题、界面字号与字重。",
            Self::About => "查看应用版本、检查更新与管理共享的本机数据。",
            Self::Query => "设置结果上限，管理 SQL 草稿与执行历史。",
            Self::Connections => "管理 SQL 数据源连接、分组和驱动。",
            Self::Shell => "调整终端偏好，管理 SSH 主机。",
            Self::Note => "管理本机笔记、分组与回收站。",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::About => "about",
            Self::Query => "sql-query",
            Self::Connections => "connections",
            Self::Shell => "shell",
            Self::Note => "note",
        }
    }
}

impl SuperLinkApp {
    pub(super) fn settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("settings-root")
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .bg(theme.canvas)
            .child(self.settings_navigation(cx))
            .child(
                div()
                    .id("settings-body")
                    .flex()
                    .items_center()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_y_scroll()
                    .p_6()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w_full()
                            .max_w(px(880.))
                            .flex_shrink_0()
                            .gap_1()
                            .mb_2()
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(22.))
                                    .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                    .text_color(theme.text)
                                    .child(self.settings_section.title()),
                            )
                            .child(self.settings_label(self.settings_section.description())),
                    )
                    .children(match self.settings_section {
                        Section::Appearance => vec![self.appearance_section(cx)],
                        Section::Query => vec![self.query_preferences(cx), self.query_records(cx)],
                        Section::Shell => vec![self.shell_preferences(cx)],
                        Section::Note => vec![self.note_management(cx)],
                        Section::Connections => {
                            vec![self.connections_section(cx), self.drivers_section(cx)]
                        }
                        Section::About => vec![
                            self.about_section(cx),
                            self.update_section(cx),
                            self.storage_section(cx),
                            self.diagnostics_section(cx),
                        ],
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_separates_shared_settings_and_workspace_destinations() {
        assert_eq!(Section::Appearance.scope(), Scope::Common);
        assert_eq!(Section::About.scope(), Scope::Common);
        for section in [Section::Query, Section::Connections] {
            assert_eq!(section.scope(), Scope::Sql);
        }
        assert_eq!(Section::for_workspace(Workspace::Sql), Section::Query);
        assert_eq!(
            Section::for_workspace(Workspace::Shell).scope(),
            Scope::Shell
        );
        assert_eq!(Section::for_workspace(Workspace::Note).scope(), Scope::Note);
        let keys: std::collections::HashSet<_> =
            Section::ALL.iter().map(|section| section.key()).collect();
        assert_eq!(keys.len(), Section::ALL.len());
        assert_eq!(
            Section::ALL
                .iter()
                .filter(|s| s.scope() == Scope::Sql)
                .count(),
            2
        );
    }
}
