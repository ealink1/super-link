use super::*;
use superlink_app::database_export::{supports_database_context, supports_drop_existing};
use widgets::*;

const MODES: [Mode; 3] = [Mode::StructureAndData, Mode::Structure, Mode::Data];

impl SuperLinkApp {
    pub(super) fn export_config(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let ui = &self.database_export;
        let draft = ui.draft.as_ref().unwrap();
        let sql = draft.format == Format::InsertSql;
        let mut body = div().w_full().flex().flex_col().gap_4();
        let modes = MODES.map(|m| {
            if m == Mode::StructureAndData && !sql {
                "表数据"
            } else if m == Mode::Data && !sql {
                "仅数据 SQL"
            } else {
                mode_name(m)
            }
        });
        body = body.child(self.transfer_choices(
            "export-mode",
            "导出内容",
            &modes,
            MODES.iter().position(|m| *m == draft.mode).unwrap(),
            |this, i, cx| this.select_export_mode(MODES[i], cx),
            cx,
        ));
        if draft.table.is_some() && draft.mode == Mode::StructureAndData {
            let formats = Format::ALL.map(|f| match f {
                Format::InsertSql => "SQL",
                Format::Markdown => "MD",
                _ => f.name(),
            });
            body = body.child(self.transfer_choices(
                "export-format",
                "文件格式",
                &formats,
                Format::ALL.iter().position(|f| *f == draft.format).unwrap(),
                |this, i, cx| this.select_export_format(Format::ALL[i], cx),
                cx,
            ));
        }
        if sql {
            let context = supports_database_context(draft.profile.sql_dialect());
            let drop =
                draft.mode != Mode::Data && supports_drop_existing(draft.profile.sql_dialect());
            body = body
                .child(self.export_toggle(
                    true,
                    draft.options.include_database_context,
                    context && !ui.busy(),
                    "包含数据库上下文",
                    if !context {
                        "当前数据库不支持创建并切换数据库。"
                    } else if draft.options.include_database_context {
                        "写入 CREATE DATABASE 和 USE，保留原库名。"
                    } else {
                        "导入前需先选择目标数据库。"
                    },
                    cx,
                ))
                .child(self.export_toggle(
                    false,
                    draft.options.drop_existing,
                    drop && !ui.busy(),
                    "重建前删除同名对象",
                    if draft.mode == Mode::Data {
                        "仅数据模式只写入 INSERT。"
                    } else if !drop {
                        "当前数据库不支持 DROP IF EXISTS。"
                    } else if draft.options.drop_existing {
                        "在文件开头集中写入 DROP IF EXISTS。"
                    } else {
                        "保留目标库中已有的表和视图。"
                    },
                    cx,
                ));
            if draft.options.drop_existing {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(t.warning_border)
                        .bg(t.warning_bg)
                        .child(icons::icon("shell/shield.svg", 16., t.warning_text))
                        .child(div().flex_1().child(text(
                            "执行此文件时会删除目标库中的同名表、视图及表内数据。",
                            12.,
                            t.warning_text,
                        ))),
                );
            }
        }
        body.into_any_element()
    }
}
