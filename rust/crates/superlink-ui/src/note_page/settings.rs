use super::*;

pub(crate) struct Summary {
    pub loaded: bool,
    pub failed: bool,
    pub notes: usize,
    pub groups: usize,
    pub trash: usize,
}
#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Notes,
    Groups,
    Trash,
}

impl NotePage {
    pub(crate) fn settings_summary(&self) -> Summary {
        Summary {
            loaded: self.loaded,
            failed: self.error.is_some(),
            notes: self.notebook.notes.iter().filter(|n| !n.deleted).count(),
            groups: self.notebook.groups.len() + 1,
            trash: self.notebook.notes.iter().filter(|n| n.deleted).count(),
        }
    }
    pub(crate) fn open_from_settings(&mut self, destination: Destination, cx: &mut Context<Self>) {
        if !self.loaded {
            return;
        }
        let trash = matches!(destination, Destination::Trash);
        if (self.view == NoteView::Trash) != trash {
            self.toggle_trash(cx);
        }
        self.move_open = false;
        self.delete_confirm = None;
        if matches!(destination, Destination::Groups) {
            self.open_group_manager(cx);
        } else {
            self.close_group_manager(cx);
        }
    }
}
