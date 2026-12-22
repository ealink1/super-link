use super::*;
gpui::actions!(
    superlink,
    [
        Quit,
        NewQuery,
        NewConnection,
        ToggleSqlSidebar,
        Commands,
        Tasks,
        Settings,
        SaveDocument,
        CheckUpdates,
        NewTerminal,
        ManageHosts
    ]
);
fn dispatch(
    window: gpui::WindowHandle<SuperLinkApp>,
    cx: &mut App,
    action: impl FnOnce(&mut SuperLinkApp, &mut Window, &mut Context<SuperLinkApp>) + 'static,
) {
    // GPUI temporarily removes the active Window while dispatching global actions.
    cx.defer(move |cx| {
        let _ = window.update(cx, |this, window, cx| {
            if !window.is_window_active() {
                window.activate_window();
            }
            action(this, window, cx)
        });
    });
}
pub(super) fn register(window: gpui::WindowHandle<SuperLinkApp>, cx: &mut App) {
    cx.on_action(move |_: &NewTerminal, cx| {
        dispatch(window, cx, |this, _, cx| {
            this.leave_overlays();
            this.workspace = Workspace::Shell;
            this.terminal_page
                .update(cx, |page, cx| page.new_terminal(cx));
            cx.notify();
        })
    });
    cx.on_action(move |_: &ManageHosts, cx| {
        dispatch(window, cx, |this, _, cx| {
            this.leave_overlays();
            this.workspace = Workspace::Shell;
            this.terminal_page
                .update(cx, |page, cx| page.manage_hosts(cx));
            cx.notify();
        })
    });
    cx.on_action(move |_: &CheckUpdates, cx| {
        dispatch(window, cx, |this, _, cx| {
            this.settings_open = true;
            this.settings_section = settings_view::Section::About;
            this.check_updates(cx);
        })
    });
    cx.on_action(move |_: &Quit, cx| dispatch(window, cx, |this, _, cx| this.request_quit(cx)));
    cx.on_action(move |_: &Commands, cx| {
        dispatch(window, cx, |this, w, cx| this.show_palette(false, w, cx))
    });
    cx.on_action(move |_: &Tasks, cx| {
        dispatch(window, cx, |this, w, cx| this.show_palette(true, w, cx))
    });
    cx.on_action(move |_: &ToggleSqlSidebar, cx| {
        dispatch(window, cx, |this, window, cx| {
            if this.workspace == Workspace::Sql
                && !this.profiles.is_empty()
                && !this.query_page.read(cx).form_open(cx)
            {
                this.toggle_sidebar(window, cx);
            }
        })
    });
    cx.on_action(move |_: &NewQuery, cx| {
        dispatch(window, cx, |this, window, cx| {
            this.new_query_action(window, cx)
        })
    });
    cx.on_action(move |_: &NewConnection, cx| {
        dispatch(window, cx, |this, window, cx| {
            this.new_connection_action(window, cx)
        })
    });
    cx.on_action(move |_: &Settings, cx| {
        dispatch(window, cx, |this, window, cx| {
            this.open_settings(window, cx)
        })
    });
    cx.on_action(move |_: &SaveDocument, cx| {
        dispatch(window, cx, |this, _, cx| match this.workspace {
            Workspace::Note => this.note_page.update(cx, |page, cx| page.save_document(cx)),
            Workspace::Sql => this
                .query_page
                .update(cx, |page, cx| page.save_document(cx)),
            Workspace::Shell => {}
        })
    });
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    // Ctrl+S, Ctrl+Q and Ctrl+N are shell input while the terminal has focus.
    let outside_terminal = cfg!(windows).then_some("!Terminal");
    cx.bind_keys([
        gpui::KeyBinding::new(&format!("{modifier}-q"), Quit, outside_terminal),
        gpui::KeyBinding::new(&format!("{modifier}-k"), Commands, outside_terminal),
        gpui::KeyBinding::new(&format!("{modifier}-shift-j"), Tasks, None),
        gpui::KeyBinding::new(&format!("{modifier}-shift-b"), ToggleSqlSidebar, None),
        gpui::KeyBinding::new(&format!("{modifier}-n"), NewQuery, outside_terminal),
        gpui::KeyBinding::new(&format!("{modifier}-shift-n"), NewConnection, None),
        gpui::KeyBinding::new(&format!("{modifier}-s"), SaveDocument, outside_terminal),
        gpui::KeyBinding::new(&format!("{modifier}-,"), Settings, None),
        gpui::KeyBinding::new(&format!("{modifier}-alt-t"), NewTerminal, None),
        gpui::KeyBinding::new(&format!("{modifier}-alt-h"), ManageHosts, None),
    ]);
    cx.set_menus(vec![
        gpui::Menu {
            name: "SuperLink".into(),
            items: vec![
                gpui::MenuItem::action("设置…", Settings),
                gpui::MenuItem::action("检测更新…", CheckUpdates),
                gpui::MenuItem::separator(),
                gpui::MenuItem::action("退出 SuperLink", Quit),
            ],
        },
        gpui::Menu {
            name: "Shell".into(),
            items: vec![
                gpui::MenuItem::action("新建本地终端", NewTerminal),
                gpui::MenuItem::action("主机管理", ManageHosts),
            ],
        },
        gpui::Menu {
            name: "文件".into(),
            items: vec![
                gpui::MenuItem::action("新建查询", NewQuery),
                gpui::MenuItem::action("新建连接", NewConnection),
                gpui::MenuItem::action("保存", SaveDocument),
                gpui::MenuItem::separator(),
                gpui::MenuItem::action("命令面板", Commands),
                gpui::MenuItem::action("后台任务", Tasks),
                gpui::MenuItem::action("切换 SQL 连接侧栏", ToggleSqlSidebar),
            ],
        },
    ]);
}
impl SuperLinkApp {
    pub(super) fn request_quit(&mut self, cx: &mut Context<Self>) {
        if self.protect_cell(cx) {
            return;
        }
        if self.quitting {
            return;
        }
        if self.query_page.read(cx).has_transaction() {
            self.error = Some("请先在 SQL 工作区结束手动事务".into());
            cx.notify();
            return;
        }
        if self.query_page.read(cx).quit_blocked(cx) {
            self.error = Some(
                "存在未绑定连接或超过 1 MiB 的查询，请先选择连接、缩短内容或另存并清空后退出"
                    .into(),
            );
            cx.notify();
            return;
        }
        if self
            .table_draft
            .as_ref()
            .is_some_and(|d| d.editor.read(cx).is_dirty() || d.editor.read(cx).is_busy())
        {
            self.error = Some("新建表仍有修改或操作正在执行，请先保存或关闭表设计".into());
            cx.notify();
            return;
        }
        if self
            .workbench
            .iter()
            .chain(self.parked_workbenches.iter())
            .any(|b| {
                !b.edits.is_empty()
                    || b.designer
                        .as_ref()
                        .is_some_and(|d| d.read(cx).is_dirty() || d.read(cx).is_busy())
            })
        {
            self.error = Some("请先保存或放弃所有表标签中的数据与结构草稿，再退出".into());
            cx.activate(true);
            cx.notify();
            return;
        }

        self.quitting = true;
        let mut cancels = self.query_page.update(cx, |page, cx| page.prepare_quit(cx));
        cancels.extend(
            [
                self.atlas.as_mut().and_then(|a| a.cancel.take()),
                self.monitor.cancel.take(),
                self.drivers.cancel.take(),
                self.updates.cancel.take(),
                self.database_export.script_cancel(),
                self.database_export
                    .active
                    .as_ref()
                    .map(|task| task.cancel.clone()),
                self.workbench.as_mut().and_then(|b| b.operation.take()),
            ]
            .into_iter()
            .flatten(),
        );
        self.quit_pending.extend(cancels);
        let pending = self.quit_pending.clone();
        self.reset_monitor(cx);
        let terminals = self.terminal_page.update(cx, |page, cx| page.close_all(cx));
        let notes = self
            .note_page
            .update(cx, |page, cx| page.flush_for_quit(cx));
        let settings = self.settings.clone();
        // The draft service flushes its ordered queue when its last Arc drops;
        // hold it here explicitly so Quit waits for the queue before termination.
        let drafts = self.query_page.read(cx).draft_service();
        let files = cx.background_executor().spawn(async move {
            let stopped = superlink_app::QueryCancel::cancel_all_and_wait(
                &pending,
                std::time::Duration::from_secs(15),
            );
            let mut result: Result<(), String> = if stopped {
                Ok(())
            } else {
                Err("后台请求尚未释放，请稍后再退出".into())
            };
            for terminal in terminals {
                result = result.and(terminal.close().map_err(|e| e.to_string()));
            }
            // Flush both queues even when another cleanup step failed.
            result.and(settings.flush()).and(drafts.flush())
        });
        let prepared = self.updates.prepared.clone();
        cx.spawn(async move |this, cx| {
            let result = notes.await.and(files.await);
            let updating = result.is_ok() && prepared.is_some();
            let result = match (result, prepared) {
                (Ok(()), Some(request)) => {
                    cx.background_executor()
                        .spawn(async move {
                            superlink_app::updates::launch_helper(
                                &request,
                                &superlink_app::data_root(),
                            )
                        })
                        .await
                }
                (other, _) => other,
            };
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => cx.quit(),
                Err(error) => {
                    this.quitting = false;
                    this.quit_pending
                        .retain(|task| !task.wait_finished(std::time::Duration::ZERO));
                    this.note_page.update(cx, |page, cx| {
                        page.resume_after_quit_error(error.clone(), cx)
                    });
                    if updating {
                        this.show_update_message("无法启动更新助手", error, cx);
                    } else {
                        this.workspace = Workspace::Note;
                    }
                    cx.activate(true);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
