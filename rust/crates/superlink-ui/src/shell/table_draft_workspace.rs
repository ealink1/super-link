use super::*;
use crate::schema_designer::{DesignEvent, SchemaDesigner};
use crate::ui_typography::{size, weight};

pub(super) struct TableDraft {
    pub(super) editor: Entity<SchemaDesigner>,
    pub(super) visible: bool,
    pub(super) close_armed: bool,
    profile: Profile,
    database: String,
}

impl SuperLinkApp {
    pub(super) fn open_table_draft(&mut self, database: String, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles.get(self.selected).cloned() else {
            return;
        };
        if !self.park_workbench(cx) {
            return;
        }
        if self.table_draft.as_ref().is_some_and(|draft| {
            let editor = draft.editor.read(cx);
            !editor.is_creating() && !editor.is_dirty() && !editor.is_busy()
        }) {
            self.table_draft = None;
        }
        if let Some(draft) = self.table_draft.as_mut() {
            draft.visible = true;
            if draft.profile.id != profile.id
                || draft.database != database
                || !draft.editor.read(cx).is_creating()
            {
                self.notice = Some("已打开现有表设计标签；关闭它后可开始另一份新建表草稿。".into());
            }
        } else {
            let queries = self.queries.clone();
            let profiles = self.service.clone();
            let theme = self.theme;
            let editor = cx.new(|cx| {
                SchemaDesigner::new_table(
                    profile.clone(),
                    database.clone(),
                    queries,
                    profiles,
                    theme,
                    cx,
                )
            });
            cx.subscribe(&editor, |this, editor, event, cx| {
                let Some(draft) = this
                    .table_draft
                    .as_mut()
                    .filter(|draft| draft.editor == editor)
                else {
                    return;
                };
                match event {
                    DesignEvent::Changed => draft.close_armed = false,
                    DesignEvent::Saved(_) => {
                        let id = &draft.profile.id;
                        let database = draft.database.clone();
                        if let Some(index) =
                            this.profiles.iter().position(|profile| &profile.id == id)
                        {
                            this.fetch_tables(index, database, cx);
                        }
                    }
                    DesignEvent::SelectSection(_) => {}
                }
                cx.notify();
            })
            .detach();
            self.table_draft = Some(TableDraft {
                editor,
                visible: true,
                close_armed: false,
                profile,
                database,
            });
        }
        self.workspace = Workspace::Sql;
        cx.notify();
    }

    pub(super) fn table_draft_active(&self) -> bool {
        self.table_draft.as_ref().is_some_and(|draft| draft.visible)
    }

    pub(super) fn table_draft_panel(&self) -> AnyElement {
        self.table_draft
            .as_ref()
            .map(|draft| draft.editor.clone().into_any_element())
            .unwrap_or_else(|| div().into_any_element())
    }

    pub(super) fn table_draft_title(&self, cx: &App) -> Option<String> {
        self.table_draft
            .as_ref()
            .map(|draft| draft.editor.read(cx).table_title(cx))
    }

    fn close_table_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.table_draft.as_mut() else {
            return;
        };
        if draft.editor.read(cx).is_busy() {
            self.notice = Some("请等待表结构操作完成后再关闭。".into());
        } else if draft.editor.read(cx).is_dirty() {
            if draft.close_armed {
                return;
            }
            draft.close_armed = true;
            let editor = draft.editor.clone();
            let title = editor.read(cx).table_title(cx);
            let answer = window.prompt(
                gpui::PromptLevel::Warning,
                &format!("放弃「{title}」未保存的表设计？"),
                Some("继续编辑可返回设计页检查 SQL 并保存。"),
                &["继续编辑", "放弃修改"],
                cx,
            );
            cx.spawn(async move |this, cx| {
                let discard = answer.await == Ok(1);
                let _ = this.update(cx, |this, cx| {
                    if let Some(draft) = this
                        .table_draft
                        .as_mut()
                        .filter(|d| d.editor == editor && d.close_armed)
                    {
                        draft.close_armed = false;
                        if discard && !editor.read(cx).is_busy() {
                            this.table_draft = None;
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.table_draft = None;
            self.notice = None;
        }
        cx.notify();
    }

    pub(super) fn table_draft_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let title = self.table_draft_title(cx)?;
        let theme = self.theme;
        let active = self.table_draft_active();
        Some(
            div()
                .id("table-draft-tab")
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .px_3()
                .h(px(28.))
                .min_w(px(120.))
                .max_w(px(190.))
                .rounded_md()
                .border_1()
                .bg(if active {
                    theme.accent_soft
                } else {
                    theme.muted.opacity(0.10)
                })
                .border_color(if active {
                    theme.accent.opacity(0.20)
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .hover(move |style| style.bg(theme.hover))
                .child(icons::icon("superlink/table.svg", 12., theme.accent))
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(size(12.))
                        .font_weight(weight(gpui::FontWeight::MEDIUM))
                        .child(title),
                )
                .child(
                    div()
                        .id("close-table-draft-tab")
                        .cursor_pointer()
                        .child(icons::icon("shell/x.svg", 10., theme.muted))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_table_draft(window, cx);
                        })),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.table_draft_active() && this.park_workbench(cx) {
                        if let Some(draft) = this.table_draft.as_mut() {
                            draft.visible = true;
                        }
                        cx.notify();
                    }
                }))
                .into_any_element(),
        )
    }

    pub(super) fn table_draft_details(&self) -> AnyElement {
        let Some(draft) = self.table_draft.as_ref() else {
            return div().into_any_element();
        };
        let theme = self.theme;
        let database = draft.database.trim();
        let info = |icon, label: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .items_start()
                .child(div().pt_1().child(icons::icon(icon, 14., theme.muted)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_1()
                        .child(
                            div()
                                .text_color(theme.muted)
                                .text_size(size(11.))
                                .child(label),
                        )
                        .child(div().truncate().text_size(size(13.)).child(value)),
                )
        };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(190.))
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                div()
                    .px_4()
                    .py_3()
                    .text_size(size(12.))
                    .text_color(theme.muted)
                    .font_weight(weight(gpui::FontWeight::MEDIUM))
                    .child("连接上下文"),
            )
            .child(
                div()
                    .mx_3()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.surface)
                    .child(info(
                        "superlink/table.svg",
                        "连接",
                        draft.profile.name.clone(),
                    ))
                    .child(info(
                        "superlink/database.svg",
                        "数据库",
                        if database.is_empty() {
                            "默认".into()
                        } else {
                            database.into()
                        },
                    )),
            )
            .into_any_element()
    }
}
