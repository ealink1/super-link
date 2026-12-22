use super::*;
use widgets::*;

impl SuperLinkApp {
    pub(super) fn export_toggle(
        &self,
        context: bool,
        checked: bool,
        enabled: bool,
        label: &'static str,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        div()
            .w_full()
            .min_w(px(0.))
            .id(if context {
                "export-context"
            } else {
                "export-drop"
            })
            .flex()
            .items_center()
            .gap_2()
            .opacity(if enabled { 1. } else { 0.6 })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(text(label, 13., theme.text))
                    .child(text(hint, 12., theme.muted)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .w(px(35.))
                    .h(px(20.))
                    .px(px(3.))
                    .rounded_full()
                    .bg(if checked {
                        theme.accent
                    } else {
                        theme.muted.opacity(0.45)
                    })
                    .when(checked, |s| s.justify_end())
                    .child(div().size(px(14.)).rounded_full().bg(gpui::white())),
            )
            .when(enabled, |s| {
                s.cursor_pointer()
                    .tab_index(0)
                    .rounded_md()
                    .focus(move |s| s.bg(theme.accent_soft))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if enabled {
                    this.toggle_export_option(context, cx);
                }
            }))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if enabled && activation(event) {
                    this.toggle_export_option(context, cx);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
    }

    pub(super) fn select_export_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if !self.database_export.busy()
            && let Some(draft) = self.database_export.draft.as_mut()
        {
            draft.mode = mode;
            if mode == Mode::Structure && draft.table.is_none() {
                self.database_export.picker.return_to_objects();
            }
            if mode == Mode::Data {
                draft.options.drop_existing = false;
            }
            if mode != Mode::StructureAndData {
                if draft.format != Format::InsertSql {
                    draft.options.include_database_context =
                        default_sql_options(&draft.profile).include_database_context;
                }
                draft.format = Format::InsertSql;
            }
            cx.notify();
        }
    }
    pub(super) fn select_export_format(&mut self, format: Format, cx: &mut Context<Self>) {
        if !self.database_export.busy()
            && let Some(draft) = self.database_export.draft.as_mut()
        {
            if format == Format::InsertSql && draft.format != format {
                draft.options.include_database_context =
                    default_sql_options(&draft.profile).include_database_context;
            }
            draft.format = format;
            if format != Format::InsertSql {
                draft.options.include_database_context = false;
                draft.options.drop_existing = false;
            }
            cx.notify();
        }
    }
    pub(super) fn toggle_export_option(&mut self, context: bool, cx: &mut Context<Self>) {
        if !self.database_export.busy()
            && let Some(draft) = self.database_export.draft.as_mut()
        {
            if context {
                draft.options.include_database_context = !draft.options.include_database_context;
            } else {
                draft.options.drop_existing = !draft.options.drop_existing;
            }
            cx.notify();
        }
    }
}
