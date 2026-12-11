use super::sections::metric;
use super::*;
use crate::note_page::settings::Destination;

impl SuperLinkApp {
    pub(super) fn note_management(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let summary = self.note_page.read(cx).settings_summary();
        if !summary.loaded {
            return self.settings_panel(
                "本机笔记",
                self.settings_label(if summary.failed {
                    "暂时无法读取笔记，请在 Note 工作区查看错误提示。"
                } else {
                    "正在读取笔记…"
                }),
            );
        }
        div().w_full().max_w(px(880.)).flex().flex_col().gap_4().flex_shrink_0()
            .child(self.settings_surface(div().w_full().flex().flex_wrap().gap_4()
                .child(metric(summary.notes, "笔记", "shell/notebook-pen.svg", theme))
                .child(metric(summary.groups, "笔记分组", "shell/folder.svg", theme))
                .child(metric(summary.trash, "回收站", "shell/trash-2.svg", theme)).into_any_element()))
            .child(self.settings_panel("笔记管理", div().flex().flex_col().gap_2()
                .child(self.settings_shortcut("shell/notebook-pen.svg", "笔记工作区", "查看与编辑本机 Markdown 笔记。",
                    self.settings_action("settings-note-open", "打开笔记", true, |this, _, cx| this.open_note_destination(Destination::Notes, cx), cx)))
                .child(div().h(px(1.)).bg(theme.border.opacity(0.5)))
                .child(self.settings_shortcut("shell/folder.svg", "笔记分组", "整理笔记分类，与 SQL 连接分组分别管理。",
                    self.settings_action("settings-note-groups", "管理分组", false, |this, _, cx| this.open_note_destination(Destination::Groups, cx), cx)))
                .child(div().h(px(1.)).bg(theme.border.opacity(0.5)))
                .child(self.settings_shortcut("shell/trash-2.svg", "回收站", "查看已删除笔记，按需恢复或清理。",
                    self.settings_action("settings-note-trash", "打开回收站", false, |this, _, cx| this.open_note_destination(Destination::Trash, cx), cx)))
                .into_any_element()))
            .child(self.settings_panel("保存与外观", self.settings_label("笔记修改会自动保存。应用主题、界面字号与字重在「通用设置 → 主题与界面」中统一调整。")))
            .into_any_element()
    }
    fn open_note_destination(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if !self.note_page.read(cx).settings_summary().loaded || !self.park_workbench(cx) {
            return;
        }
        self.settings_open = false;
        self.workspace = Workspace::Note;
        self.note_page
            .update(cx, |page, cx| page.open_from_settings(destination, cx));
        cx.notify();
    }
}
