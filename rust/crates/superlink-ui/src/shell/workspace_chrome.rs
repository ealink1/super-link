use super::*;

/// Respect the saved width again when the user enlarges the window.
pub(super) fn sidebar_width(preferred: f32, viewport: f32) -> f32 {
    preferred.clamp(200., (viewport - 650.).clamp(200., 480.))
}

impl SuperLinkApp {
    pub(super) fn toolbar_key(
        handler: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::KeyDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                cx.stop_propagation();
                handler(this, window, cx);
            }
        })
    }
    pub(super) fn toggle_sidebar(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar_hidden = !self.sidebar_hidden;
        self.settings
            .set("sql.sidebarHidden", serde_json::json!(self.sidebar_hidden));
        cx.notify();
    }

    pub(super) fn welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let shortcut = if cfg!(target_os = "macos") {
            "⌘ ⇧ N"
        } else {
            "Ctrl Shift N"
        };
        let primary = div()
            .id("welcome-create")
            .tab_index(0)
            .focus(move |s| s.shadow_md())
            .on_key_down(Self::toolbar_key(Self::new_connection_action, cx))
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .h(px(36.))
            .rounded_md()
            .bg(theme.accent)
            .text_color(theme.surface)
            .cursor_pointer()
            .hover(move |s| s.bg(theme.accent.opacity(0.9)))
            .child(icons::icon("shell/plus.svg", 16., theme.surface))
            .child("新建连接")
            .child(
                div()
                    .text_size(crate::ui_typography::size(11.))
                    .child(shortcut),
            )
            .on_click(cx.listener(|this, _, window, cx| this.new_connection_action(window, cx)));
        let skip = div()
            .id("welcome-skip")
            .cursor_pointer()
            .px_2()
            .py_1()
            .rounded_md()
            .text_color(theme.muted)
            .hover(move |s| s.bg(theme.hover).text_color(theme.text))
            .child("先写 SQL")
            .tab_index(0)
            .focus(move |s| s.bg(theme.accent_soft))
            .on_key_down(Self::toolbar_key(Self::dismiss_welcome, cx))
            .on_click(cx.listener(|this, _, window, cx| this.dismiss_welcome(window, cx)));
        let drivers = [
            ("mysql", "MySQL"),
            ("postgres", "PostgreSQL"),
            ("redis", "Redis"),
            ("sqlite", "打开 SQLite 文件"),
        ];
        let choices = div().flex().flex_wrap().gap_2().children(
            drivers
                .into_iter()
                .map(|(kind, label)| self.driver_button(kind, label, cx)),
        );
        let content = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(496.))
            .gap_3()
            .child(icons::icon("superlink/database.svg", 34., theme.accent))
            .child(
                div()
                    .text_size(crate::ui_typography::size(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text)
                    .child("连接你的第一个数据库"),
            )
            .child(
                div()
                    .text_color(theme.muted)
                    .child("选择常用数据库，或从完整列表中添加其他数据源。"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .mt_2()
                    .flex_wrap()
                    .child(primary)
                    .child(skip),
            )
            .child(
                div()
                    .mt_4()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_color(theme.muted)
                    .text_size(crate::ui_typography::size(12.))
                    .child("快速连接"),
            )
            .child(choices);
        div()
            .id("sql-welcome")
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_y_scroll()
            .bg(theme.canvas)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .min_h_full()
                    .px_5()
                    .py_6()
                    .child(content),
            )
            .into_any_element()
    }

    fn dismiss_welcome(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.welcome_dismissed = true;
        cx.notify();
    }

    fn driver_button(
        &self,
        kind: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let open = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.query_page
                .update(cx, |page, cx| page.quick_connect(kind, window, cx));
            cx.notify();
        };
        div()
            .id(kind)
            .tab_index(0)
            .focus(move |s| s.border_color(theme.accent))
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                        cx.stop_propagation();
                        open(this, window, cx);
                    }
                }),
            )
            .flex()
            .items_center()
            .gap_3()
            .flex_grow()
            .min_w(px(194.))
            .w(px(226.))
            .px_3()
            .h(px(48.))
            .bg(theme.surface)
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .text_color(theme.text)
            .cursor_pointer()
            .hover(move |s| s.bg(theme.accent_soft).border_color(theme.accent))
            .child(icons::icon(icons::datasource_icon(kind), 20., theme.muted))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| open(this, window, cx)))
            .into_any_element()
    }

    pub(super) fn status_strip(&self, cx: &App) -> AnyElement {
        let theme = self.theme;
        let page = self.query_page.read(cx);
        let (location, detail) = if self.settings_open
            || self.groups_open
            || self.designer.is_some()
            || self.workspace != Workspace::Sql
        {
            (String::new(), String::new())
        } else if page.form_open(cx) {
            ("连接配置".into(), String::new())
        } else if self.table_draft_active() {
            (
                "表设计".into(),
                self.table_draft_title(cx).unwrap_or_default(),
            )
        } else if let Some(b) = &self.workbench {
            (
                format!(
                    "{} / {} / {}",
                    self.profiles
                        .get(b.conn)
                        .map_or("已移除连接", |p| p.name.as_str()),
                    b.database,
                    b.table
                ),
                format!("{} 行已选    {} 行待提交", b.selected.len(), b.edits.len()),
            )
        } else if self.object_preview.is_some() {
            ("对象浏览".into(), String::new())
        } else if self.profiles.is_empty() && !self.welcome_dismissed {
            ("本地工作区".into(), String::new())
        } else {
            page.status_details(cx)
        };
        let message = self
            .error
            .as_ref()
            .or(self.notice.as_ref())
            .map(ToString::to_string)
            .unwrap_or(location);
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .h(px(24.))
            .w_full()
            .flex_shrink_0()
            .bg(theme.toolbar)
            .border_t_1()
            .border_color(theme.border)
            .text_color(theme.muted)
            .text_size(crate::ui_typography::size(12.))
            .whitespace_nowrap()
            .overflow_hidden()
            .child(format!("{} 个连接", self.profiles.len()))
            .child(div().w(px(1.)).h(px(12.)).bg(theme.border))
            .child(
                div()
                    .id("status-detail")
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .tooltip(theme.hint(message.clone()))
                    .text_color(if self.error.is_some() {
                        theme.danger
                    } else {
                        theme.text
                    })
                    .child(message),
            )
            .child(div().flex_shrink_0().child(detail))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_use_available_drivers() {
        for kind in ["mysql", "postgres", "redis", "sqlite"] {
            assert!(superlink_domain::resolve(kind).is_ok());
        }
    }

    #[test]
    fn sidebar_reserves_query_space_without_losing_the_preference() {
        assert_eq!(sidebar_width(440., 940.), 290.);
        assert_eq!(sidebar_width(440., 1280.), 440.);
        assert_eq!(sidebar_width(252., 720.), 200.);
    }
}
