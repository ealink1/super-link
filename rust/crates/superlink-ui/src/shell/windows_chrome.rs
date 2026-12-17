use super::*;
use gpui::WindowControlArea as Area;

// GPUI translates these areas to HTMINBUTTON, HTMAXBUTTON and HTCLOSE.
// Windows handles snap layouts, restore and WM_CLOSE (including the save guard).
pub(super) fn controls(theme: Theme, maximized: bool) -> impl IntoElement {
    let maximize = if maximized { "\u{e923}" } else { "\u{e922}" };
    div().flex().h_full().flex_shrink_0().children(
        [
            ("win-min", Area::Min, "\u{e921}"),
            ("win-max", Area::Max, maximize),
            ("win-close", Area::Close, "\u{e8bb}"),
        ]
        .map(|(id, area, glyph)| {
            div()
                .id(id)
                .window_control_area(area)
                .flex()
                .items_center()
                .justify_center()
                .w(px(46.))
                .h_full()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .text_color(theme.text)
                .hover(move |s| {
                    if area == Area::Close {
                        s.bg(gpui::rgb(0xc42b1c)).text_color(gpui::white())
                    } else {
                        s.bg(theme.hover)
                    }
                })
                .child(glyph)
        }),
    )
}

impl SuperLinkApp {
    pub(super) fn menu_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let was_open = self.app_menu_open;
        div()
            .id("windows-menu")
            .flex()
            .items_center()
            .justify_center()
            .h_full()
            .w(px(42.))
            .flex_shrink_0()
            .cursor_pointer()
            .font_family("Segoe MDL2 Assets")
            .text_size(px(14.))
            .text_color(theme.text)
            .hover(move |s| s.bg(theme.hover))
            .child("\u{e700}")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.app_menu_open = !was_open;
                cx.notify();
            }))
    }

    pub(super) fn app_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.app_menu_open {
            return None;
        }
        let theme = self.theme;
        let mut panel = div()
            .id("app-menu")
            .absolute()
            .left(px(4.))
            .top(px(TITLEBAR_HEIGHT))
            .w(px(242.))
            .p_1()
            .rounded_md()
            .shadow_md()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.app_menu_open = false;
                cx.notify();
            }));
        // Reuse the menu actions so every entry respects the same save and quit handlers.
        let entries: [(&str, &str, Box<dyn gpui::Action>); 8] = [
            ("新建查询", "Ctrl+N", Box::new(desktop::NewQuery)),
            ("新建连接", "Ctrl+Shift+N", Box::new(desktop::NewConnection)),
            ("保存", "Ctrl+S", Box::new(desktop::SaveDocument)),
            ("新建本地终端", "Ctrl+Alt+T", Box::new(desktop::NewTerminal)),
            ("主机管理", "Ctrl+Alt+H", Box::new(desktop::ManageHosts)),
            ("设置", "Ctrl+,", Box::new(desktop::Settings)),
            ("检测更新", "", Box::new(desktop::CheckUpdates)),
            ("退出 SuperLink", "Ctrl+Q", Box::new(desktop::Quit)),
        ];
        for (index, (title, shortcut, action)) in entries.into_iter().enumerate() {
            if matches!(index, 3 | 5 | 7) {
                panel = panel.child(div().my_1().h(px(1.)).bg(theme.border));
            }
            panel = panel.child(
                div()
                    .id(("app-action", index))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded_sm()
                    .px_2()
                    .py_1()
                    .text_color(theme.text)
                    .cursor_pointer()
                    .hover(move |s| s.bg(theme.hover))
                    .child(title)
                    .child(
                        div()
                            .text_color(theme.muted)
                            .text_size(px(12.))
                            .child(shortcut),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.app_menu_open = false;
                        window.dispatch_action(action.boxed_clone(), cx);
                        cx.notify();
                    })),
            );
        }
        Some(panel.into_any_element())
    }
}
