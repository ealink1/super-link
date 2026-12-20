use super::*;

/// 扁平工具条的尺寸：与参考图中的紧凑下拉一致。
const BAR_HEIGHT: f32 = 40.0;
const CHIP_HEIGHT: f32 = 28.0;
const ICON_BUTTON: f32 = 28.0;

impl QueryPage {
    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let profile_label = self
            .profile
            .as_ref()
            .map(|profile| profile.name.clone())
            .unwrap_or_else(|| "未选择连接".to_string());
        let profile_kind = self
            .profile
            .as_ref()
            .map(|profile| profile.sql_dialect().to_string())
            .unwrap_or_default();
        let limit = self.settings.row_limit();

        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px_3()
            .min_h(px(BAR_HEIGHT))
            .py_1()
            .flex_wrap()
            .border_b_1()
            .border_color(theme.border)
            .flex_shrink_0()
            .bg(theme.toolbar)
            .when_some(self.profile.as_ref(), |bar, p| {
                let prod = p.environment == "prod";
                let env = match p.environment.as_str() {
                    "prod" => "生产",
                    "test" => "测试",
                    "dev" => "开发",
                    _ => "未标记",
                };
                let access = if p.read_only || p.config.read_only {
                    " · 只读"
                } else {
                    ""
                };
                bar.child(
                    div()
                        .flex_shrink_0()
                        .px_1()
                        .text_color(if prod { theme.danger } else { theme.muted })
                        .child(format!("{env}{access}")),
                )
            })
            // 连接下拉
            .child(self.chip_bounds_wrapper(
                self.profile_bounds.clone(),
                self.connection_chip(&profile_label, &profile_kind, cx),
            ))
            // 数据库 / Namespace：输入框兼作搜索框，候选弹层宽度与输入框一致。
            .child(self.scope_chip(cx))
            // 行数上限（下拉选择）
            .child(
                self.chip_bounds_wrapper(
                    self.limit_bounds.clone(),
                    div()
                        .id("limit-pill")
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .min_w(px(limit_picker::LIMIT_PILL_WIDTH))
                        .tooltip(theme.hint("查询结果行数上限"))
                        .px_2()
                        .h(px(CHIP_HEIGHT))
                        .rounded_md()
                        .bg(if self.limit_open {
                            theme.accent_soft
                        } else {
                            theme.muted.opacity(0.10)
                        })
                        .cursor_pointer()
                        .hover(move |style| style.bg(theme.muted.opacity(0.18)))
                        .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                            this.toggle_limit(event, cx);
                        }))
                        .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                        .text_color(theme.text)
                        .child(SharedString::from(format!("最多 {limit} 行")))
                        .child(icons::icon(
                            "superlink/chevron-up-down.svg",
                            11.0,
                            theme.muted,
                        )),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    // 运行：图标 + 文字，右侧小箭头展开执行方式。
                    .child(self.run_split(cx))
                    // 停止：仅在执行中可用。
                    .child(self.icon_action(
                        "stop-query",
                        "superlink/stop.svg",
                        self.running,
                        if self.running {
                            theme.danger
                        } else {
                            theme.muted.opacity(0.45)
                        },
                        cx,
                        |this, _, cx| this.stop_query(cx),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_1()
                    .child(self.icon_action(
                        "save-query",
                        "shell/save.svg",
                        false,
                        theme.muted,
                        cx,
                        |this, _, cx| {
                            this.save_active(cx);
                            this.status = "已保存到草稿".into();
                            cx.notify();
                        },
                    ))
                    .child(self.icon_action(
                        "export-csv",
                        "superlink/export.svg",
                        false,
                        theme.muted,
                        cx,
                        |this, _, cx| this.export_result_csv(cx),
                    ))
                    .child(self.icon_action(
                        "history",
                        "superlink/history.svg",
                        self.history_open,
                        if self.history_open {
                            theme.accent
                        } else {
                            theme.muted
                        },
                        cx,
                        |this, _, cx| this.toggle_history(cx),
                    ))
                    .child(self.tool_toggle(cx)),
            )
    }

    /// 记录控件上一帧的区域，供锚定弹层定位。
    fn chip_bounds_wrapper(
        &self,
        slot: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
        content: impl IntoElement,
    ) -> AnyElement {
        div()
            .flex_shrink_0()
            .on_children_prepainted(move |bounds, _, _| {
                if let Some(bounds) = bounds.first() {
                    *slot.borrow_mut() = Some(*bounds);
                }
            })
            .child(content)
            .into_any_element()
    }

    fn connection_chip(&self, label: &str, kind: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .id("profile-pill")
            .tooltip(theme.hint(label.to_owned()))
            .flex()
            .items_center()
            .gap_1()
            .w(px(PROFILE_PILL_WIDTH))
            .flex_shrink_0()
            .px_2()
            .h(px(CHIP_HEIGHT))
            .rounded_md()
            .bg(if self.profiles_open {
                theme.accent_soft
            } else {
                theme.muted.opacity(0.10)
            })
            .cursor_pointer()
            .hover(move |style| style.bg(theme.muted.opacity(0.18)))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                this.toggle_profiles(event, cx);
            }))
            .child(icons::icon(icons::datasource_icon(kind), 14.0, theme.muted))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                    .text_color(theme.text)
                    .child(SharedString::from(crate::text::shorten(label, 18))),
            )
            .child(icons::icon(
                "superlink/chevron-up-down.svg",
                11.0,
                theme.muted,
            ))
    }

    /// 数据库 / Namespace：扁平输入框 + 候选弹层。
    fn scope_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        div()
            .relative()
            .w(px(SCOPE_BUTTON_WIDTH))
            .flex_shrink_0()
            .child(
                div()
                    .on_children_prepainted({
                        let slot = self.scope_input_bounds.clone();
                        move |bounds, _, _| {
                            if let Some(bounds) = bounds.first() {
                                *slot.borrow_mut() = Some(*bounds);
                            }
                        }
                    })
                    .w_full()
                    .h(px(CHIP_HEIGHT))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded_md()
                    .bg(if self.scope_open {
                        theme.accent_soft
                    } else {
                        theme.muted.opacity(0.10)
                    })
                    .hover(move |style| style.bg(theme.muted.opacity(0.18)))
                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                    .text_color(theme.text)
                    .child(icons::icon("superlink/database.svg", 13.0, theme.muted))
                    .child(
                        div()
                            .id("query-scope-field")
                            .tooltip(theme.hint(if self.scope.is_empty() {
                                "选择数据库".into()
                            } else {
                                self.scope.clone()
                            }))
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .cursor(gpui::CursorStyle::IBeam)
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.focus_scope_editor(window, cx);
                                }),
                            )
                            .child(self.scope_search.clone()),
                    )
                    .child(
                        div()
                            .id("query-scope-toggle")
                            .flex_shrink_0()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _event: &gpui::ClickEvent, window, cx| {
                                this.toggle_scope(window, cx);
                            }))
                            .child(icons::icon("shell/chevron-down.svg", 12.0, theme.muted)),
                    ),
            )
            .children(self.scope_picker(cx))
            .into_any_element()
    }

    /// 运行按钮与执行方式菜单。
    fn run_split(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let enabled = !self.running && self.profile.is_some();
        let glyph = if enabled { theme.surface } else { theme.muted };
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .rounded_md()
            .bg(if enabled { theme.accent } else { theme.button })
            .on_children_prepainted({
                let slot = self.run_bounds.clone();
                move |bounds, _, _| {
                    if let Some(bounds) = bounds.first() {
                        *slot.borrow_mut() = Some(*bounds);
                    }
                }
            })
            .child(
                div()
                    .id("run-query")
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr_1()
                    .h(px(CHIP_HEIGHT))
                    .tooltip(theme.hint(if self.running {
                        "正在执行"
                    } else if !enabled {
                        "请先选择连接"
                    } else if cfg!(target_os = "macos") {
                        "运行当前语句或选区  ⌘ Enter"
                    } else {
                        "运行当前语句或选区  Ctrl Enter"
                    }))
                    .when(enabled, |button| {
                        button
                            .cursor_pointer()
                            .hover(move |s| s.bg(theme.surface.opacity(0.15)))
                            .on_click(cx.listener(|this, _, _, cx| this.run(cx)))
                    })
                    .child(icons::icon("superlink/play.svg", 13.0, glyph))
                    .child(
                        div()
                            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                            .text_color(glyph)
                            .child(if !self.editor.read(cx).selection().is_empty() {
                                "运行选中"
                            } else {
                                "运行"
                            }),
                    ),
            )
            .child(
                div()
                    .id("run-menu-toggle")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(24.0))
                    .tooltip(theme.hint("执行方式与 SQL 预览"))
                    .h(px(CHIP_HEIGHT))
                    .cursor_pointer()
                    .hover(move |style| style.bg(theme.muted.opacity(0.16)))
                    .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                        this.toggle_run_menu(event, cx);
                    }))
                    .child(icons::icon("shell/chevron-down.svg", 11.0, glyph)),
            )
            .into_any_element()
    }

    fn icon_action(
        &self,
        id: &'static str,
        icon: &'static str,
        active: bool,
        tint: gpui::Hsla,
        cx: &mut Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let theme = self.theme;
        let (enabled, hint) = match id {
            "stop-query" => (self.running, "停止当前查询"),
            "save-query" => (self.profile.is_some(), "保存到草稿"),
            "export-csv" => (
                !self.running
                    && self.result.as_ref().is_some_and(|r| !r.columns.is_empty())
                    && self.export_operation.is_none(),
                "导出查询结果",
            ),
            _ => (true, "执行历史"),
        };
        div()
            .id(id)
            .tooltip(theme.hint(hint))
            .flex()
            .items_center()
            .justify_center()
            .size(px(ICON_BUTTON))
            .flex_shrink_0()
            .rounded_md()
            .when(active, |style| style.bg(theme.accent_soft))
            .when(enabled, |s| {
                s.cursor_pointer()
                    .hover(move |style| style.bg(theme.muted.opacity(0.16)))
                    .on_click(
                        cx.listener(move |this, _event, window, cx| handler(this, window, cx)),
                    )
            })
            .child(icons::icon(
                icon,
                16.0,
                if enabled {
                    tint
                } else {
                    theme.muted.opacity(0.42)
                },
            ))
            .into_any_element()
    }
}

impl QueryPage {
    /// 运行按钮下拉：切换执行方式（运行 / 只执行选中语句）。
    pub(super) fn toggle_run_menu(&mut self, event: &gpui::ClickEvent, cx: &mut Context<Self>) {
        self.run_menu_open = !self.run_menu_open;
        if self.run_menu_open {
            self.profiles_open = false;
            self.scope_open = false;
            self.limit_open = false;
            let bounds = *self.run_bounds.borrow();
            let position = event.position();
            self.run_anchor = match bounds {
                Some(bounds) => gpui::point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height + px(4.0),
                ),
                None => gpui::point(position.x, position.y + px(16.0)),
            };
        }
        cx.notify();
    }

    pub(super) fn run_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.run_menu_open {
            return div().into_any_element();
        }
        let theme = self.theme;
        gpui::deferred(
            gpui::anchored().position(self.run_anchor).child(
                div()
                    .id("query-run-menu")
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .w(px(180.0))
                    .p_1()
                    .bg(theme.surface)
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.run_menu_open = false;
                        cx.notify();
                    }))
                    .child(self.run_menu_item("运行当前语句 / 选区", RunMode::Current, cx))
                    .child(self.run_menu_item("运行全部语句", RunMode::All, cx))
                    .child(self.run_menu_item("运行选中文本", RunMode::Selection, cx))
                    .child(self.run_menu_item("仅生成 SQL 预览", RunMode::Preview, cx))
                    .child(self.run_menu_item("查看执行计划", RunMode::Plan, cx))
                    .child(self.run_menu_item("事务 · 执行后回滚", RunMode::Rehearse, cx))
                    .child(self.run_menu_item("事务 · 整批提交", RunMode::Commit, cx))
                    .children(self.manual_menu(cx)),
            ),
        )
        .with_priority(2)
        .into_any_element()
    }

    fn run_menu_item(
        &self,
        label: &'static str,
        mode: RunMode,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .id(SharedString::from(format!("run-menu-{label}")))
            .h(px(28.0))
            .flex_shrink_0()
            .px_2()
            .flex()
            .items_center()
            .rounded_sm()
            .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
            .text_color(theme.muted)
            .when(
                !self.running
                    && (self.profile.is_some() || mode == RunMode::Preview)
                    && (mode != RunMode::Selection || !self.editor.read(cx).selection().is_empty()),
                |row| {
                    row.text_color(theme.text)
                        .cursor_pointer()
                        .hover(move |row| row.bg(theme.hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_menu_open = false;
                            this.choose_run(mode, cx);
                        }))
                },
            )
            .child(label)
            .into_any_element()
    }
}

impl QueryPage {
    pub(super) fn editor_panel(&self) -> AnyElement {
        let theme = self.theme;
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .bg(theme.canvas)
            .border_b_1()
            .border_color(theme.border)
            .text_color(theme.text);
        if self.has_result_output() {
            panel = panel.h(px(self.editor_height));
        } else {
            panel = panel.flex_1().min_h(px(120.0)).border_b(px(0.0));
        }
        panel.child(self.editor.clone()).into_any_element()
    }

    /// 结果区标签栏：居中的分段控件，收起按钮在右侧。
    pub(super) fn result_tab_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let tabs = div()
            .flex()
            .items_center()
            .gap_1()
            .children(ResultTab::ALL.iter().map(|tab| {
                let active = *tab == self.result_tab;
                div()
                    .id(SharedString::from(format!("result-tab-{:?}", tab)))
                    .px_3()
                    .py(px(3.0))
                    .rounded_md()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(if active { theme.surface } else { theme.muted })
                    .when(active, |style| style.bg(theme.accent))
                    .cursor_pointer()
                    .hover(move |style| {
                        if active {
                            style
                        } else {
                            style.bg(theme.muted.opacity(0.12)).text_color(theme.text)
                        }
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.result_tab = *tab;
                        this.result_collapsed = false;
                        cx.notify();
                    }))
                    .child(tab.label())
            }))
            .into_any_element();
        div()
            .flex()
            .items_center()
            .h(px(34.0))
            .flex_shrink_0()
            .px_3()
            .border_t_1()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.surface)
            .child(div().flex_1())
            .child(tabs)
            .child(
                div().flex_1().flex().justify_end().child(
                    div()
                        .id("toggle-result-collapse")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.0))
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(move |style| style.bg(theme.muted.opacity(0.14)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.result_collapsed = !this.result_collapsed;
                            cx.notify();
                        }))
                        .child(icons::icon(
                            if self.result_collapsed {
                                "shell/chevron-down.svg"
                            } else {
                                "shell/chevron-up.svg"
                            },
                            13.0,
                            theme.muted,
                        )),
                ),
            )
            .into_any_element()
    }

    pub(super) fn result_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .bg(theme.surface)
            .child(self.result_tab_bar(cx));
        // 收起时只留标签栏的高度，让编辑器占满剩余空间。
        if self.result_collapsed {
            return panel.flex_none().into_any_element();
        }

        let content: AnyElement = match self.result_tab {
            ResultTab::Insights => self.insights(cx),
            ResultTab::Log => {
                let mut log = div().flex().flex_col().gap_2().p_3();
                match (&self.last_sql, &self.error) {
                    (Some(sql), error) => {
                        let status_text: String = if let Some(err) = error {
                            err.to_string()
                        } else {
                            format!(
                                "成功 · {:.1} ms",
                                self.last_duration
                                    .map(|ns| ns as f64 / 1_000_000.0)
                                    .unwrap_or_default()
                            )
                        };
                        log = log.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(crate::ui_typography::size(
                                            crate::theme::TEXT_SIZE,
                                        ))
                                        .text_color(theme.muted)
                                        .child("状态"),
                                )
                                .child(
                                    div()
                                        .text_size(crate::ui_typography::size(
                                            crate::theme::TEXT_SIZE,
                                        ))
                                        .text_color(if error.is_some() {
                                            theme.danger
                                        } else {
                                            theme.text
                                        })
                                        .child(SharedString::from(status_text)),
                                ),
                        );
                        log = log.child(
                            div()
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.muted)
                                .child("语句"),
                        );
                        log = log.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.canvas)
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.text)
                                .child(SharedString::from(sql.clone())),
                        );
                    }
                    _ => {
                        log = log.child(
                            div()
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.muted)
                                .child("还没有执行记录"),
                        );
                    }
                }
                log.into_any_element()
            }
            ResultTab::Params => div()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child("填写 JSON 对象绑定 :name，或 JSON 数组绑定位置参数")
                .child(self.parameters.clone())
                .into_any_element(),
            ResultTab::Fields => {
                let Some(result) = self.result.as_ref() else {
                    return panel
                        .child(
                            div()
                                .flex_1()
                                .p_3()
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.muted)
                                .child("执行查询后显示字段"),
                        )
                        .into_any_element();
                };
                let mut fields = div().flex().flex_col().gap_1().p_3();
                for (position, column) in result.columns.iter().enumerate() {
                    fields = fields.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(28.0))
                                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                    .text_color(theme.muted)
                                    .child(format!("{}", position + 1)),
                            )
                            .child(
                                div()
                                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                    .text_color(theme.text)
                                    .child(SharedString::from(column.name.clone())),
                            ),
                    );
                }
                fields.into_any_element()
            }
            ResultTab::Ddl => {
                let Some(sql) = self.last_sql.as_ref() else {
                    return panel
                        .child(
                            div()
                                .flex_1()
                                .p_3()
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.muted)
                                .child("执行查询后显示语句"),
                        )
                        .into_any_element();
                };
                div()
                    .p_3()
                    .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                    .text_color(theme.text)
                    .child(SharedString::from(sql.clone()))
                    .into_any_element()
            }
            ResultTab::Result => {
                if let Some(error) = self.error.clone() {
                    return panel
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.danger)
                                .child(error),
                        )
                        .into_any_element();
                }
                let Some(result) = self.result.as_ref() else {
                    return panel
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .text_size(crate::ui_typography::size(crate::theme::TEXT_SIZE))
                                .text_color(theme.muted)
                                .child("执行查询后显示结果"),
                        )
                        .into_any_element();
                };

                self.result_grid(result, cx)
            }
        };
        panel.child(content).into_any_element()
    }
}
