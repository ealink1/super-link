use super::*;

#[derive(Clone, Copy)]
enum Setting {
    Scope,
    Errors,
    Gtid,
}

impl Setting {
    fn choices(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::Scope => ("script-scope", "目标库来源", &["当前数据库", "文件指定"]),
            Self::Errors => ("script-errors", "执行出错时", &["停止执行", "继续执行"]),
            Self::Gtid => (
                "script-gtid",
                "GTID 冲突",
                &["停止执行", "跳过设置", "重置实例"],
            ),
        }
    }

    fn selected(self, o: &ScriptOptions) -> usize {
        match self {
            Self::Scope => usize::from(o.use_file_database),
            Self::Errors => usize::from(o.continue_on_error),
            Self::Gtid if o.reset_gtid => 2,
            Self::Gtid => usize::from(o.skip_gtid),
        }
    }

    fn apply(self, o: &mut ScriptOptions, index: usize) {
        match self {
            Self::Scope => o.use_file_database = index == 1,
            Self::Errors => o.continue_on_error = index == 1,
            Self::Gtid => {
                o.skip_gtid = index == 1;
                o.reset_gtid = index == 2;
            }
        }
    }
}

impl SuperLinkApp {
    fn script_setting(
        &self,
        ui: &ScriptUi,
        setting: Setting,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, label, choices) = setting.choices();
        self.transfer_choices(
            id,
            label,
            choices,
            setting.selected(&ui.options),
            move |this, i, cx| this.choose_script_setting(setting, i, cx),
            cx,
        )
    }

    fn choose_script_setting(&mut self, setting: Setting, index: usize, cx: &mut Context<Self>) {
        if !self.database_export.busy()
            && let Some(ui) = &mut self.database_export.script
        {
            setting.apply(&mut ui.options, index);
            cx.notify();
        }
    }

    pub(super) fn script_settings(
        &self,
        ui: &ScriptUi,
        plan: &ScriptPlan,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let mut settings = div().flex().flex_col().gap_3().w_full();
        let mut warnings = vec![];
        if plan.file_database.is_some() || plan.requires_file_scope {
            settings = settings.child(self.script_setting(ui, Setting::Scope, cx));
            if plan.requires_file_scope {
                warnings.push("脚本涉及多个库或删除数据库，请核对后选择「文件指定」。".to_owned());
            } else if let Some(db) = &plan.file_database
                && db != &ui.scope
            {
                warnings.push(format!(
                    "脚本指定 {db}，当前库为 {}。请核对跨库引用。",
                    ui.scope
                ));
            }
        }
        settings = settings.child(self.script_setting(ui, Setting::Errors, cx));
        if plan.gtid > 0 {
            settings = settings.child(self.script_setting(ui, Setting::Gtid, cx));
            if ui.options.reset_gtid {
                warnings
                    .push("重置将清除整个实例的二进制日志和 GTID 历史，影响所有数据库。".into());
            } else {
                settings = settings.child(text(
                    format!("脚本包含 {} 条 GTID 设置。", plan.gtid),
                    12.,
                    t.muted,
                ));
            }
        }
        if plan.destructive > 0 {
            warnings.push(format!(
                "{} 条语句涉及删除、替换或结构变更。",
                plan.destructive
            ));
        }
        if !warnings.is_empty() {
            settings = settings.child(
                div()
                    .mt_1()
                    .flex()
                    .items_start()
                    .gap_2()
                    .p_3()
                    .rounded(px(7.))
                    .bg(t.warning_bg)
                    .border_1()
                    .border_color(t.warning_border)
                    .child(icons::icon("shell/shield.svg", 16., t.warning_text))
                    .child(div().flex_1().min_w(px(0.)).child(text(
                        warnings.join(" "),
                        12.,
                        t.warning_text,
                    ))),
            );
        }
        settings.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selecting_the_same_choice_twice_does_not_toggle_it() {
        let mut o = ScriptOptions::default();
        for s in [Setting::Scope, Setting::Errors, Setting::Gtid] {
            for i in 0..s.choices().2.len() {
                s.apply(&mut o, i);
                s.apply(&mut o, i);
                assert_eq!(s.selected(&o), i);
                assert!(!(o.skip_gtid && o.reset_gtid));
            }
        }
        Setting::Gtid.apply(&mut o, 0);
        assert!(!o.reset_gtid && !o.skip_gtid);
    }
}
