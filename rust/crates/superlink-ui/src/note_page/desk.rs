use super::*;
use std::collections::VecDeque;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Panel {
    Tools,
    History,
    Outline,
    Tags,
    Conflict,
    Restore,
    Draft,
}
#[derive(Default)]
pub(super) struct Desk {
    pub editors: VecDeque<(
        String,
        crate::multiline_editor::EditorState,
        gpui::ScrollHandle,
    )>,
    pub bound: Option<String>,
    pub scroll: gpui::ScrollHandle,
    pub section_y: std::collections::HashMap<String, f32>,
    pub pages: std::collections::HashMap<String, usize>,
    pub recent: Vec<String>,
    pub tag: Option<String>,
    pub remove_tag: Option<String>,
    pub favorites: bool,
    pub sort: usize,
    pub panel: Option<Panel>,
    pub finding: bool,
    pub collapsed: bool,
    pub focus: bool,
    pub compact: bool,
    pub read_job: Option<gpui::Task<()>>,
    pub search_job: Option<(Arc<()>, gpui::Task<()>)>,
    pub save_view: Option<gpui::Task<()>>,
    pub position: (std::ops::Range<usize>, u32),
    pub checkpoint: Option<gpui::Task<()>>,
    pub versions: Vec<Note>,
    pub incoming: Option<Notebook>,
    pub index: usize,
    pub conflict: bool,
    pub restoring: bool,
    pub transfer: Option<super::transfer::Transfer>,
}
