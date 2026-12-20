//! Native file pickers run before prompting so no passphrase is retained while
//! a picker is open. Only ciphertext is ever published to the chosen file.
use super::*;
use std::path::PathBuf;
use zeroize::Zeroizing;

pub(super) struct Transfer {
    path: PathBuf,
    export: bool,
    input: Entity<SqlEditor>,
    confirm: Entity<SqlEditor>,
    focus: bool,
    busy: bool,
    message: Option<SharedString>,
}
impl NotePage {
    pub(super) fn portable(&mut self, cx: &mut Context<Self>) {
        let picker = cx.prompt_for_new_path(
            &superlink_app::data_root(),
            Some("SuperLink-portable.slnotes"),
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picker.await else {
                return;
            };
            let _ = this.update(cx, |p, cx| p.prompt_transfer(path, true, cx));
        })
        .detach();
    }
    pub(super) fn prompt_transfer(&mut self, path: PathBuf, export: bool, cx: &mut Context<Self>) {
        if self.closing || self.desk.transfer.is_some() {
            return;
        }
        let field = |caption: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut e = SqlEditor::new(cx);
                e.set_masked(true, cx);
                e.set_placeholder(caption, cx);
                e
            })
        };
        self.desk.transfer = Some(Transfer {
            path,
            export,
            input: field("备份口令", cx),
            confirm: field("再次输入口令", cx),
            focus: true,
            busy: false,
            message: None,
        });
        self.desk.panel = None;
        cx.notify();
    }
    fn submit_transfer(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.desk.transfer.as_mut() else {
            return;
        };
        if form.busy {
            return;
        }
        let password = Zeroizing::new(form.input.read(cx).text().to_owned());
        if password.trim().chars().count() < 12 || password.len() > 1024 {
            form.message = Some("口令至少 12 个字符，最多 1024 字节。".into());
            cx.notify();
            return;
        }
        if form.export && form.confirm.read(cx).text() != password.as_str() {
            form.message = Some("两次口令不一致。".into());
            cx.notify();
            return;
        }
        for e in [&form.input, &form.confirm] {
            e.update(cx, |e, cx| e.set_text("", cx));
        }
        form.busy = true;
        form.message = None;
        let path = form.path.clone();
        let source = form.export.then(|| self.notebook.clone());
        let svc = self.service.clone();
        let task = cx.background_executor().spawn(async move {
            if let Some(book) = source {
                svc.portable_backup(&path, book, &password).map(|()| None)
            } else {
                svc.open_portable(&path, &password).map(Some)
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                let Some(form) = p.desk.transfer.as_mut() else {
                    return;
                };
                form.busy = false;
                match result {
                    Ok(Some(book)) => {
                        p.desk.transfer = None;
                        if p.dirty
                            || p.pending_save.is_some()
                            || (p.loaded && p.notebook.revision != book.revision)
                        {
                            p.error = Some("笔记已更改，请重新打开备份。".into())
                        } else {
                            p.desk.index = 0;
                            p.desk.incoming = Some(book);
                            p.desk.panel = Some(Panel::Restore);
                        }
                    }
                    Ok(None) => {
                        p.desk.transfer = None;
                        p.notice = Some("已导出跨设备加密备份".into());
                    }
                    Err(e) => {
                        form.message = Some(e.to_string().into());
                        form.focus = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn transfer_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = self.theme;
        let form = self.desk.transfer.as_mut()?;
        if std::mem::take(&mut form.focus) {
            form.input.read(cx).focus_handle(cx).focus(window);
        }
        let form = self.desk.transfer.as_ref()?;
        let field = |editor: &Entity<SqlEditor>| {
            div()
                .w_full()
                .p_3()
                .bg(theme.button)
                .rounded_md()
                .child(editor.clone())
        };
        let mut card = div()
            .w_full()
            .max_w(px(490.))
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .rounded_xl()
            .bg(theme.surface)
            .text_size(px(14.))
            .text_color(theme.text)
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if form.export {
                        "跨设备加密备份"
                    } else {
                        "打开跨设备备份"
                    }),
            );
        if form.busy {
            card = card.child(if form.export {
                "正在加密并写入备份…"
            } else {
                "正在验证并解密备份…"
            });
        } else {
            card=card.child(div().text_color(theme.muted).child(if form.export{
                "请使用至少 12 个字符的独立口令并妥善保管。口令遗失将无法恢复。文件包含当前笔记、分组和回收站，不含历史、编辑状态或工作区密钥。"
            }else{"请输入导出时设置的口令。验证成功后可先预览，再决定是否替换当前笔记本。"}))
                .child(field(&form.input)).children(form.export.then(||field(&form.confirm)))
                .children(form.message.clone().map(|e|div().text_color(theme.danger).child(e)))
                .child(div().flex().gap_2().justify_end()
                    .child(self.action("transfer-back","取消",|p,cx|{p.desk.transfer=None;cx.notify()},cx))
                    .child(self.action("transfer-submit",if form.export{"加密并导出"}else{"验证并预览"},Self::submit_transfer,cx)));
        }
        Some(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .bg(theme.sidebar)
                .p_4()
                .child(card)
                .into_any_element(),
        )
    }
}
