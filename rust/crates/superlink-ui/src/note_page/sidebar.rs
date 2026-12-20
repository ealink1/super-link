use super::*;

impl NotePage {
    pub(super) fn sidebar(
        &self,
        width: f32,
        group_height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .w(px(width))
            .flex_shrink_0()
            .h_full()
            .child(self.note_list(group_height, cx))
            .into_any_element()
    }

    pub(super) fn group_list(&self) -> Vec<(String, String)> {
        let mut groups = vec![(String::new(), "默认分组".to_string())];
        groups.extend(
            self.notebook
                .groups
                .iter()
                .map(|g| (g.id.clone(), g.name.clone())),
        );
        groups[1..].sort_by(|a, b| a.1.cmp(&b.1));
        groups
    }
}
