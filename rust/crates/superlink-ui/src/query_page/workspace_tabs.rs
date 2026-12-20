use super::*;

impl QueryPage {
    pub(crate) fn has_tab(&self, id: &str) -> bool {
        self.tabs
            .iter()
            .chain(self.tab_cache.values().flat_map(|(tabs, _)| tabs))
            .any(|t| t.id == id)
    }
    pub(crate) fn all_tabs(&self) -> Vec<(String, String, String)> {
        let mut out = vec![];
        let mut collect = |profile: &str, tabs: &[QueryTab]| {
            out.extend(
                tabs.iter()
                    .map(|t| (profile.to_owned(), t.id.clone(), t.title.clone())),
            );
        };
        if let Some(p) = &self.profile {
            collect(&p.id, &self.tabs)
        }
        for (profile, (tabs, _)) in &self.tab_cache {
            collect(profile, tabs)
        }
        out
    }
    pub(crate) fn workspace_tabs(&self) -> Vec<(String, String, bool)> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let active = index == self.active;
                let state = if self.owns_tx(&tab.id) {
                    "[事务] "
                } else if self.jobs.contains_key(&tab.id) {
                    "◌ "
                } else if (active && self.error.is_some()) || tab.error.is_some() {
                    "! "
                } else if tab.output.is_some() {
                    "✓ "
                } else {
                    ""
                };
                let env = if self
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.environment == "prod")
                {
                    "[生产] "
                } else {
                    ""
                };
                (tab.id.clone(), format!("{env}{state}{}", tab.title), active)
            })
            .collect()
    }

    pub(crate) fn activate_workspace_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
            self.switch_tab(index, cx);
        }
    }

    pub(crate) fn close_snapshot(&self, id: &str, cx: &App) -> Result<String, &'static str> {
        if self.owns_tx(id) {
            return Err("请先结束手动事务");
        }
        if self.jobs.contains_key(id) {
            return Err("查询正在运行，请先停止或等待完成后再关闭");
        }
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or("标签已变化")?;
        Ok(if index == self.active {
            self.editor.read(cx).text().to_owned()
        } else {
            self.tabs[index].text.clone()
        })
    }

    pub(crate) fn quit_blocked(&self, cx: &App) -> bool {
        let text = self.editor.read(cx).text();
        text.len() > 1 << 20
            || (self.profile.is_none() && !text.is_empty())
            || self
                .tabs
                .iter()
                .enumerate()
                .any(|(i, t)| i != self.active && t.text.len() > 1 << 20)
            || self
                .tab_cache
                .values()
                .flat_map(|(tabs, _)| tabs)
                .any(|t| t.text.len() > 1 << 20)
    }

    pub(crate) fn close_workspace_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
            self.close_tab(index, cx);
        }
    }
}
