use super::*;
use status::DriverStatus;

impl SuperLinkApp {
    pub(in crate::shell) fn drivers_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let descriptor = superlink_domain::resolve(&self.drivers.kind).expect("catalog selection");
        let installed = self.queries.installed_drivers();
        let driver = installed.iter().find(|d| d.kind == self.drivers.kind);
        let state = DriverStatus::from_driver(driver);
        let busy = self.drivers.cancel.is_some();
        let mut selected = div().flex().flex_col().gap_4().child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_3()
                .child(
                    div()
                        .size(px(44.))
                        .rounded_lg()
                        .bg(theme.accent_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(
                            icons::datasource_icon(descriptor.key),
                            24.,
                            theme.accent,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(140.))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(crate::ui_typography::size(17.))
                                .font_weight(crate::ui_typography::weight(FontWeight::SEMIBOLD))
                                .text_color(theme.text)
                                .child(descriptor.name),
                        )
                        .child(self.settings_label(status::family(descriptor.family))),
                )
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(theme.button)
                        .text_size(crate::ui_typography::size(12.))
                        .text_color(state.color(theme))
                        .child(format!("驱动代理 · {}", state.label())),
                )
                .children((!busy).then(|| {
                    self.settings_action(
                        "toggle-driver-picker",
                        if self.drivers.expanded {
                            "收起列表"
                        } else {
                            "更换数据源"
                        },
                        false,
                        |this, window, cx| {
                            this.drivers.expanded = !this.drivers.expanded;
                            if this.drivers.expanded {
                                use gpui::Focusable as _;
                                window.focus(&this.drivers.search.read(cx).focus_handle(cx));
                            }
                            cx.notify();
                        },
                        cx,
                    )
                })),
        );
        if self.drivers.expanded && !busy {
            selected = selected.child(self.driver_picker(cx));
        }
        if let Some(problem) = driver.and_then(|d| d.problem.as_ref()) {
            selected = selected.child(
                div()
                    .text_size(crate::ui_typography::size(12.))
                    .text_color(theme.danger)
                    .child(problem.clone()),
            );
        } else if state == DriverStatus::Discovered {
            selected =
                selected.child(self.settings_label("已发现本地代理，将在首次使用前完成校验。"));
        }
        let mut official = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.settings_label("检查签名发布，为当前数据源下载并安装驱动代理。"))
            .child(
                div()
                    .p_3()
                    .rounded_md()
                    .bg(theme.canvas)
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(icons::icon("superlink/config-file.svg", 16., theme.muted))
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::ui_typography::size(13.))
                            .text_color(theme.text)
                            .child(self.drivers.message.clone()),
                    ),
            );
        let mut actions = div().flex().flex_wrap().gap_2();
        if busy {
            actions = actions.child(self.settings_action(
                "stop-driver-install",
                "取消驱动任务",
                false,
                |this, _, cx| {
                    if let Some(cancel) = this.drivers.cancel.clone() {
                        cx.background_executor()
                            .spawn(async move {
                                cancel.cancel();
                            })
                            .detach();
                        this.drivers.message = "正在取消驱动任务…".into();
                        cx.notify();
                    }
                },
                cx,
            ));
        } else {
            if self.drivers.release.is_some() {
                actions = actions.child(self.settings_action(
                    "download-selected-driver",
                    "下载并安装",
                    true,
                    |this, _, cx| this.install_selected_driver(None, cx),
                    cx,
                ));
            }
            actions = actions.child(self.settings_action(
                "check-driver-release",
                if self.drivers.release.is_some() {
                    "重新检查"
                } else {
                    "检查驱动发布"
                },
                self.drivers.release.is_none(),
                |this, _, cx| this.check_driver_release(cx),
                cx,
            ));
        }
        official = official.child(actions);
        let mut local = div().flex().flex_col().gap_3().child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(180.))
                        .child(self.settings_label("已有驱动文件时，可通过 SHA256 校验后安装。")),
                )
                .children((!busy).then(|| {
                    self.settings_action(
                        "toggle-local-driver",
                        if self.drivers.local_open {
                            "收起"
                        } else {
                            "从本地安装…"
                        },
                        false,
                        |this, _, cx| {
                            this.drivers.local_open = !this.drivers.local_open;
                            cx.notify();
                        },
                        cx,
                    )
                })),
        );
        if self.drivers.local_open && !busy {
            local = local
                .child(self.settings_label("官方发布文件的 SHA256 校验和"))
                .child(
                    div()
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .px_3()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.canvas)
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(self.drivers.checksum.clone()),
                        ),
                )
                .child(div().flex().child(self.settings_action(
                    "choose-local-driver",
                    "选择驱动文件并安装…",
                    false,
                    |this, _, cx| this.choose_local_driver(cx),
                    cx,
                )));
        }
        div()
            .w_full()
            .max_w(px(880.))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap_4()
            .child(self.settings_panel("驱动数据源", selected.into_any_element()))
            .child(self.settings_panel("官方驱动发布", official.into_any_element()))
            .child(self.settings_panel("本地安装", local.into_any_element()))
            .into_any_element()
    }

    fn choose_local_driver(&mut self, cx: &mut Context<Self>) {
        if self.drivers.cancel.is_some() {
            return;
        }
        let kind = self.drivers.kind.clone();
        let picker = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择与当前数据源对应的驱动代理文件".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    if this.drivers.kind == kind && this.drivers.cancel.is_none() {
                        this.install_selected_driver(Some(path), cx);
                    }
                });
            }
        })
        .detach();
    }
}
