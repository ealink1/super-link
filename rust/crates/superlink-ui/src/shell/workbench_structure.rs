use super::*;

impl SuperLinkApp {
    /// 表结构区统一由结构设计器渲染，8 个分页都在设计器内部切换。
    pub(super) fn workbench_structure(&self, _cx: &mut Context<Self>) -> AnyElement {
        let Some(b) = self.workbench.as_ref() else {
            return div().into_any_element();
        };
        if let Some(editor) = &b.designer {
            return editor.clone().into_any_element();
        }
        let theme = self.theme;
        let key = (b.conn, b.database.clone(), b.table.clone());
        let message = match self.column_errors.get(&key) {
            Some(error) => div().text_color(theme.danger).child(error.clone()),
            None => div().text_color(theme.muted).child("正在打开结构设计器…"),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .p_3()
            .child(message)
            .into_any_element()
    }
}
