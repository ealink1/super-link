//! 「新建数据库」弹窗：Navicat 风格的常规 / SQL 预览两个标签，
//! 字符集与排序规则从服务器加载，底部取消 / 好按钮。

use super::*;
use crate::icons;
use crate::shell::object_actions::{DbDesignerTab, DbDropdown, DbDropdownKind};
use crate::theme::TEXT_SIZE;

const DIALOG_WIDTH: f32 = 480.0;
const DIALOG_HEIGHT: f32 = 360.0;
const FORM_WIDTH: f32 = 300.0;
const LABEL_WIDTH: f32 = 80.0;
const SQL_PREVIEW_HEIGHT: f32 = 120.0;

impl SuperLinkApp {
    /// 弹窗主体：遮罩 + 居中卡片。
    pub(super) fn db_designer_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = self.designer.as_ref() else {
            return div().into_any_element();
        };
        let theme = self.theme;
        let sql = match self.designer_database_sql(cx) {
            Ok(sql) => sql,
            Err(error) => error.to_string(),
        };
        div()
            .id("db-designer-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000044))
            .occlude()
            .child(
                div()
                    .id("db-designer-dialog")
                    .flex()
                    .flex_col()
                    .w(px(DIALOG_WIDTH))
                    .h(px(DIALOG_HEIGHT))
                    .rounded_lg()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.border)
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::rgba(0x00000033).into(),
                        offset: gpui::point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(0.0),
                    }])
                    .text_color(theme.text)
                    .text_size(crate::ui_typography::size(TEXT_SIZE))
                    .child(self.db_designer_title(cx))
                    .child(
                        div()
                            .id("db-designer-body")
                            .flex_1()
                            .min_h(px(0.0))
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .scrollbar_width(px(8.0))
                            .child(match form.tab {
                                DbDesignerTab::General => self.db_designer_general(cx),
                                DbDesignerTab::Sql => self.db_designer_sql(&sql),
                            }),
                    )
                    .child(self.db_designer_footer(cx)),
            )
            .into_any_element()
    }

    fn db_designer_title(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let active = self
            .designer
            .as_ref()
            .map(|form| form.tab)
            .unwrap_or(DbDesignerTab::General);
        let tab = |label: &'static str, target: DbDesignerTab| {
            let on = active == target;
            div()
                .id(SharedString::from(format!("db-designer-tab-{label}")))
                .px_3()
                .py(px(3.0))
                .rounded_md()
                .cursor_pointer()
                .bg(if on { theme.accent } else { theme.surface })
                .text_color(if on { theme.surface } else { theme.text })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(form) = this.designer.as_mut() {
                        form.tab = target;
                        form.charset_menu = None;
                    }
                    cx.notify();
                }))
        };
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .h(px(40.0))
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme.border)
            .child(tab("常规", DbDesignerTab::General))
            .child(tab("SQL 预览", DbDesignerTab::Sql))
            .child(
                div().absolute().right(px(10.0)).top(px(9.0)).child(
                    div()
                        .id("db-designer-close")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.0))
                        .rounded_md()
                        .cursor_pointer()
                        .hover(move |style| style.bg(theme.accent_soft))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.designer = None;
                            cx.notify();
                        }))
                        .child(icons::icon("shell/x.svg", 13.0, theme.muted)),
                ),
            )
            .into_any_element()
    }

    /// 常规标签：数据库名称 + 字符集 + 排序规则三个下拉字段。
    fn db_designer_general(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = self.designer.as_ref() else {
            return div().into_any_element();
        };
        let theme = self.theme;
        let charset_supported =
            superlink_sql::database_charset_supported(form.profile.sql_dialect());
        let row = |label: &'static str, control: AnyElement, theme: Theme| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(LABEL_WIDTH))
                        .flex_shrink_0()
                        .text_right()
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(control)
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .py_6()
            .w_full()
            .child(row(
                "数据库名称:",
                div()
                    .w(px(FORM_WIDTH))
                    .h(px(30.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.canvas)
                    .child(form.name.clone())
                    .into_any_element(),
                theme,
            ))
            .children(charset_supported.then(|| {
                row(
                    "字符集:",
                    self.db_designer_dropdown(
                        "db-charset",
                        &form.charset,
                        "utf8mb4",
                        &form.charsets,
                        DbDropdownKind::Charset,
                        cx,
                    ),
                    theme,
                )
            }))
            .children(charset_supported.then(|| {
                row(
                    "排序规则:",
                    self.db_designer_dropdown(
                        "db-collation",
                        &form.collation,
                        "",
                        &form.collations,
                        DbDropdownKind::Collation,
                        cx,
                    ),
                    theme,
                )
            }))
            .children(form.error.clone().map(|error| {
                div()
                    .text_color(theme.danger)
                    .child(error)
                    .into_any_element()
            }))
            .into_any_element()
    }

    /// 下拉触发按钮：定宽，显示当前值或占位。
    fn db_designer_dropdown(
        &self,
        id: &'static str,
        value: &str,
        placeholder: &'static str,
        options: &[String],
        kind: DbDropdownKind,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let open = self
            .designer
            .as_ref()
            .and_then(|form| form.charset_menu.as_ref())
            .is_some_and(|menu| menu.kind == kind);
        let loading = options.is_empty();
        let label = if value.is_empty() {
            placeholder.to_string()
        } else {
            value.to_string()
        };
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .w(px(FORM_WIDTH))
            .h(px(30.0))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(if open { theme.accent } else { theme.border })
            .bg(theme.canvas)
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.toggle_db_dropdown(kind, event, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(if value.is_empty() && !loading {
                        theme.muted
                    } else {
                        theme.text
                    })
                    .child(if loading {
                        "加载中…".to_string()
                    } else {
                        label
                    }),
            )
            .child(icons::icon("shell/chevron-down.svg", 12.0, theme.muted))
            .into_any_element()
    }

    /// SQL 预览标签：展示将要执行的语句，只读。
    fn db_designer_sql(&self, sql: &str) -> AnyElement {
        let theme = self.theme;
        div()
            .id("db-designer-sql")
            .flex_1()
            .min_h(px(SQL_PREVIEW_HEIGHT))
            .p_4()
            .text_color(theme.text)
            .child(sql.to_string())
            .into_any_element()
    }

    fn db_designer_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let button = |id: &'static str,
                      label: &'static str,
                      primary: bool,
                      handler: fn(&mut SuperLinkApp, &mut Context<Self>),
                      theme: crate::theme::Theme,
                      cx: &mut Context<Self>| {
            div()
                .id(id)
                .px_4()
                .py(px(5.0))
                .rounded_md()
                .cursor_pointer()
                .border_1()
                .border_color(if primary { theme.accent } else { theme.border })
                .bg(if primary { theme.accent } else { theme.surface })
                .text_color(if primary { theme.surface } else { theme.text })
                .hover(move |style| style.bg(theme.accent_soft))
                .on_click(cx.listener(move |this, _, _, cx| handler(this, cx)))
                .child(label)
        };
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .px_4()
            .h(px(46.0))
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .child(button(
                "db-designer-cancel",
                "取消",
                false,
                |this, cx| {
                    this.designer = None;
                    cx.notify();
                },
                theme,
                cx,
            ))
            .child(button(
                "db-designer-ok",
                "好",
                true,
                |this, cx| this.preview_designer(cx),
                theme,
                cx,
            ))
            .into_any_element()
    }

    /// 展开 / 收起字符集或排序规则下拉，并记录弹层锚点。
    pub(super) fn toggle_db_dropdown(
        &mut self,
        kind: DbDropdownKind,
        event: &gpui::ClickEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.designer.as_mut() else {
            return;
        };
        let open = form
            .charset_menu
            .as_ref()
            .is_some_and(|menu| menu.kind == kind);
        form.charset_menu = if open {
            None
        } else {
            let position = event.position();
            Some(DbDropdown {
                kind,
                anchor: gpui::point(position.x, position.y + px(16.0)),
            })
        };
        cx.notify();
    }

    /// 字符集 / 排序规则候选弹层，锚在触发按钮下缘。
    pub(super) fn db_dropdown_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.designer.as_ref()?;
        let menu = form.charset_menu.as_ref()?;
        let (options, current) = match menu.kind {
            DbDropdownKind::Charset => (&form.charsets, &form.charset),
            DbDropdownKind::Collation => (&form.collations, &form.collation),
        };
        let kind = menu.kind;
        let anchor = menu.anchor;
        let theme = self.theme;
        let panel = div()
            .id("db-dropdown-menu")
            .flex()
            .flex_col()
            .w(px(FORM_WIDTH))
            .max_h(px(200.0))
            .overflow_y_scroll()
            .scrollbar_width(px(8.0))
            .p_1()
            .bg(theme.surface)
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .shadow_md()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if let Some(form) = this.designer.as_mut() {
                    form.charset_menu = None;
                }
                cx.notify();
            }))
            .children(options.iter().map(|option| {
                let selected = option == current;
                let value = option.clone();
                div()
                    .id(SharedString::from(format!("db-dropdown-{option}")))
                    .h(px(26.0))
                    .flex_shrink_0()
                    .px_2()
                    .flex()
                    .items_center()
                    .rounded_sm()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(crate::ui_typography::size(TEXT_SIZE))
                    .text_color(if selected { theme.accent } else { theme.text })
                    .when(selected, |row| {
                        row.bg(theme.accent_soft)
                            .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                    })
                    .cursor_pointer()
                    .hover(move |row| row.bg(theme.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(form) = this.designer.as_mut() {
                            match kind {
                                DbDropdownKind::Charset => form.charset = value.clone(),
                                DbDropdownKind::Collation => form.collation = value.clone(),
                            }
                            form.charset_menu = None;
                        }
                        cx.notify();
                    }))
                    .child(option.clone())
            }));
        Some(
            gpui::deferred(gpui::anchored().position(anchor).child(panel))
                .with_priority(2)
                .into_any_element(),
        )
    }

    /// 从服务器拉取字符集与排序规则；仅 MySQL 系提供这两个选项。
    pub(super) fn load_db_charset_options(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.designer.as_ref() else {
            return;
        };
        if !superlink_sql::database_charset_supported(form.profile.sql_dialect()) {
            return;
        }
        let profile = form.profile.clone();
        let identity = (profile.id.clone(), profile.revision);
        let queries = self.queries.clone();
        let profiles = self.service.clone();
        let task = cx.background_executor().spawn(async move {
            let credentials = match read_credentials(&profiles, &profile) {
                Ok(credentials) => credentials,
                Err(error) => {
                    let message = error.to_string();
                    return (
                        Err(superlink_app::QueryError::Policy(message.clone())),
                        Err(superlink_app::QueryError::Policy(message)),
                    );
                }
            };
            let request = superlink_domain::Execution {
                text: "SELECT character_set_name FROM information_schema.CHARACTER_SETS \
                       WHERE character_set_name NOT IN ('binary') ORDER BY character_set_name LIMIT 256"
                    .into(),
                max_rows: 256,
                revision: profile.revision,
                ..Default::default()
            };
            let charsets = queries
                .execute_request(
                    &profile,
                    &credentials,
                    &request,
                    &superlink_app::QueryCancel::new(),
                )
                .map(|mut results| {
                    results
                        .pop()
                        .map(|set| {
                            set.rows
                                .iter()
                                .filter_map(|row| {
                                    row.first().and_then(serde_json::Value::as_str).map(str::to_owned)
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                });
            let request = superlink_domain::Execution {
                text: "SELECT collation_name FROM information_schema.COLLATIONS \
                       ORDER BY collation_name LIMIT 1024"
                    .into(),
                max_rows: 1024,
                revision: profile.revision,
                ..Default::default()
            };
            let collations = queries
                .execute_request(
                    &profile,
                    &credentials,
                    &request,
                    &superlink_app::QueryCancel::new(),
                )
                .map(|mut results| {
                    results
                        .pop()
                        .map(|set| {
                            set.rows
                                .iter()
                                .filter_map(|row| {
                                    row.first().and_then(serde_json::Value::as_str).map(str::to_owned)
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                });
            (charsets, collations)
        });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, |this, cx| {
                if this
                    .profiles
                    .get(this.selected)
                    .map(|p| (&p.id, p.revision))
                    != Some((&identity.0, identity.1))
                {
                    return;
                }
                if let Some(form) = this.designer.as_mut() {
                    match outcome {
                        (Ok(charsets), Ok(collations)) => {
                            form.charsets = charsets;
                            form.collations = collations;
                        }
                        (Err(error), _) | (_, Err(error)) => {
                            form.error = Some(error.to_string().into());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
