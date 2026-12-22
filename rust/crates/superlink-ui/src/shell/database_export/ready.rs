use super::*;
use widgets::*;

impl Draft {
    fn preview(&self) -> (String, String) {
        if let Some(names) = &self.databases {
            return (
                format!("{} 个数据库", names.len()),
                "选择保存目录，每个数据库生成一份 SQL 文件".into(),
            );
        }
        let scope = if let Some(table) = &self.table {
            if self.mode == Mode::Structure {
                "仅表结构".into()
            } else if let Some(fields) = self.selection.columns.get(table) {
                format!("已选 {} 个字段", fields.len())
            } else {
                "全部字段".into()
            }
        } else if let Some(objects) = &self.selection.objects {
            format!("已选 {} 个对象", objects.len())
        } else {
            "全部表和视图".into()
        };
        (self.filename(), format!("{scope} · 开始导出时选择保存位置"))
    }
}

impl SuperLinkApp {
    pub(super) fn export_ready(&self) -> AnyElement {
        let t = self.theme;
        let draft = self.database_export.draft.as_ref().unwrap();
        let (title, subtitle) = draft.preview();
        let glyph = if draft.databases.is_some() {
            "superlink/folder-open.svg"
        } else if draft.format == Format::InsertSql {
            "superlink/sql-doc.svg"
        } else {
            "superlink/table.svg"
        };
        div()
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .p_4()
            .rounded(px(8.))
            .bg(t.canvas)
            .border_1()
            .border_color(t.border)
            .child(icons::icon(glyph, 27., t.accent))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(bold(title, 14., t))
                    .child(text(subtitle, 12., t.muted)),
            )
            .child(
                div()
                    .max_w(gpui::relative(0.36))
                    .truncate()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(t.muted)
                    .child(if draft.profile.config.host.is_empty() {
                        "本地文件".to_string()
                    } else {
                        draft.profile.config.host.clone()
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_tracks_scope_and_suggested_filename() {
        let mut draft = Draft {
            profile: Profile::default(),
            database: "demo".into(),
            table: None,
            format: Format::InsertSql,
            mode: Mode::StructureAndData,
            options: Default::default(),
            selection: Default::default(),
            databases: None,
        };
        assert_eq!(draft.preview().0, "demo_backup.sql");
        draft.selection.objects = Some(["orders".into()].into());
        draft.mode = Mode::Structure;
        let (title, summary) = draft.preview();
        assert_eq!(title, "orders_schema.sql");
        assert!(summary.contains("已选 1 个对象"));
        draft.selection = Default::default();
        draft.databases = Some(["demo".into(), "sales".into()].into());
        assert_eq!(draft.preview().0, "2 个数据库");
    }
}
