use super::*;

mod widgets;

impl TerminalPage {
    pub(super) fn host_cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let matches: Vec<_> = self
            .host_list
            .iter()
            .enumerate()
            .filter(|(_, host)| self.host_matches(host))
            .collect();
        if matches.is_empty() {
            let empty = self.host_list.is_empty();
            return div()
                .id("host-cards")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .items_center()
                .justify_center()
                .gap_3()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(64.))
                        .rounded_xl()
                        .bg(theme.accent_soft)
                        .child(icons::icon("shell/server.svg", 28., theme.accent)),
                )
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text)
                        .child(if empty {
                            "添加第一台主机"
                        } else {
                            "没有匹配的主机"
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child(if empty {
                            "保存 SSH 连接，集中管理你的远程服务器"
                        } else {
                            "试试其他关键词，或清除分组和标签筛选"
                        }),
                )
                .child(
                    div()
                        .id("host-empty-action")
                        .mt_2()
                        .px_4()
                        .py_2()
                        .rounded_md()
                        .bg(theme.accent)
                        .text_color(theme.surface)
                        .text_size(px(12.))
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.88))
                        .child(if empty {
                            "新建主机"
                        } else {
                            "清除筛选"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if empty {
                                this.open_host_form(cx);
                            } else {
                                this.filter.clear();
                                this.group.clear();
                                this.tag.clear();
                                this.search.update(cx, |editor, cx| editor.set_text("", cx));
                                cx.notify();
                            }
                        })),
                );
        }
        div()
            .id("host-cards")
            .flex()
            .flex_wrap()
            .content_start()
            .items_start()
            .gap_4()
            .p_5()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_y_scroll()
            .children(
                matches
                    .into_iter()
                    .map(|(index, host)| self.host_card(index, host, cx)),
            )
    }

    pub(super) fn host_card(
        &self,
        index: usize,
        host: &ShellHost,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        let address = if self.privacy {
            "••••@••••••".into()
        } else {
            format!("{}@{}:{}", host.user, host.host, host.port)
        };
        let notes = host.notes.lines().next().unwrap_or_default().trim();
        let card = div()
            .id(("host-card", index))
            .relative()
            .flex()
            .flex_col()
            .min_w(px(0.))
            .flex_shrink_0()
            .p_4()
            .line_height(px(18.))
            .rounded_lg()
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .hover(move |s| s.border_color(theme.accent.opacity(0.55)));
        let title = div().flex().items_center().gap_2().min_w(px(0.)).child(
            div()
                .min_w(px(0.))
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(host.name.clone()),
        );
        let address = div()
            .min_w(px(0.))
            .truncate()
            .font_family("monospace")
            .text_size(px(11.5))
            .text_color(theme.muted)
            .child(address);
        if self.list_mode {
            return card
                .w_full()
                .h(px(88.))
                .justify_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(self.host_identity_icon())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.))
                                .gap_2()
                                .child(title.child(protocol_badge(theme)))
                                .child(address),
                        )
                        .child(
                            div()
                                .min_w(px(0.))
                                .max_w(relative(0.22))
                                .truncate()
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .child(if notes.is_empty() {
                                    group_label(&host.group)
                                } else {
                                    notes.to_owned()
                                }),
                        )
                        .children(self.latency_badge(host))
                        .child(self.host_menu_button(index, cx))
                        .child(self.host_connect_button(index, cx)),
                )
                .children(
                    (self.host_menu == Some(index)).then(|| self.host_actions_menu(index, cx)),
                );
        }
        card.w(px(300.))
            .max_w_full()
            .h(px(204.))
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(self.host_identity_icon())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(title)
                            .child(
                                div().text_size(px(11.)).text_color(theme.muted).child(
                                    if host.operating_system.is_empty() {
                                        "SSH 服务器"
                                    } else {
                                        &host.operating_system
                                    }
                                    .to_owned(),
                                ),
                            ),
                    )
                    .child(self.host_menu_button(index, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_2()
                    .child(address)
                    .when(!notes.is_empty(), |body| {
                        body.child(
                            div()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(12.))
                                .text_color(theme.muted)
                                .child(notes.to_owned()),
                        )
                    })
                    .child(self.host_metadata(host)),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(protocol_badge(theme))
                            .children(self.latency_badge(host)),
                    )
                    .child(self.host_connect_button(index, cx)),
            )
            .children((self.host_menu == Some(index)).then(|| self.host_actions_menu(index, cx)))
    }

    /// Refresh stale latency probes only while the hosts page is alive.
    pub(super) fn start_latency_sweeper(&mut self, cx: &mut Context<Self>) {
        if self.latency_sweeper_running {
            return;
        }
        self.latency_sweeper_running = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let keep_going = this
                    .update(cx, |this, cx| {
                        if !this.latency_sweeper_running {
                            return false;
                        }
                        this.measure_latencies(cx);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }
}
