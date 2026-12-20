//! Multi-line SQL editor with line numbers, syntax coloring and IME support.
//!
//! The buffer is one string and the caret is a byte offset; only the visible
//! lines are laid out, so long scripts stay responsive while scrolling.

use std::ops::Range;

use gpui::{
    App, BorderStyle, Bounds, ClipboardItem, Context, Corners, CursorStyle, Edges, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable,
    GlobalElementId, InspectorElementId, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, PaintQuad, Pixels, Point, Render, ScrollDelta,
    ScrollWheelEvent, ShapedLine, SharedString, Style, Window, div, fill, point, prelude::*, px,
    relative, rgba, size,
};
use superlink_sql::lexer::tokenize;
use superlink_sql::{CompletionCandidate, CompletionTable, analyze_completion, complete};

mod actions;
mod formatting;
mod input_handler;
mod markdown;
mod note_tools;
mod sql_tools;
mod view;
mod wrapping;

use crate::sql_highlight::{line_of, line_range, line_runs, line_starts};
use crate::theme::Theme;

const GUTTER: f32 = 44.0;
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 6.0;

type RunHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;
type ChangeHandler = Box<dyn Fn(&str, &mut App) + 'static>;

mod state;
pub(crate) use state::EditorState;

pub struct SqlTextEditor {
    note_needle: String,
    note_hits: Vec<Range<usize>>,
    rich_markdown: bool,
    simple_wrap: bool,
    plain: bool,
    undo: Vec<(SharedString, Range<usize>)>,
    redo: Vec<(SharedString, Range<usize>)>,
    cached_starts: std::sync::Arc<Vec<usize>>,
    cached_tokens: std::sync::Arc<Vec<superlink_sql::Token>>,
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    enabled: bool,
    theme: Theme,
    /// First visible line.
    source_revision: u64,
    wrapped_rows: std::sync::Arc<Vec<wrapping::Row>>,
    wrap_key: Option<(u64, u32, u32, u32, bool)>,
    reveal_caret: bool,
    scroll_x: f32,
    scroll_line: usize,
    viewport_lines: usize,
    selecting: bool,
    last: Option<Layout>,
    on_run: Option<RunHandler>,
    on_change: Option<ChangeHandler>,
    completion: Option<Completion>,
    /// 上一帧补全弹窗的位置；点击用它判断是否选中了候选。
    completion_popup: Option<CompletionPopup>,
    /// 鼠标是否悬停在补全弹窗上；用于切换箭头光标并避免多余重绘。
    popup_hover: bool,
    /// 鼠标下的候选行（绝对下标）；绘制时该行显示悬停底色。
    popup_hover_row: Option<usize>,
    /// 光标闪烁：聚焦时由后台计时器驱动，失焦即停。
    blink: crate::caret_blink::CaretBlink,
    blink_running: bool,
    dialect: String,
    /// Cached metadata snapshot; empty until the object tree loads tables.
    tables: Vec<CompletionTable>,
}

/// Open completion popup: byte range to replace plus the ranked candidates.
struct Completion {
    items: Vec<CompletionCandidate>,
    selected: usize,
    start: usize,
    end: usize,
}

/// 上一帧补全弹窗的屏幕几何，用于把鼠标点击换算成候选项。
#[derive(Debug, Clone, Copy)]
pub(super) struct CompletionPopup {
    rect: Bounds<Pixels>,
    row_height: Pixels,
    first_row: usize,
    rows: usize,
}

impl CompletionPopup {
    pub(super) fn new(
        rect: Bounds<Pixels>,
        row_height: Pixels,
        first_row: usize,
        rows: usize,
    ) -> Self {
        Self {
            rect,
            row_height,
            first_row,
            rows,
        }
    }

    /// 点击落在第几行（相对可见窗口），不在弹窗内返回 None。
    pub(super) fn row_at(&self, position: Point<Pixels>) -> Option<usize> {
        if !self.rect.contains(&position) {
            return None;
        }
        let offset = position.y - self.rect.top() - px(4.0);
        if offset < px(0.0) {
            return None;
        }
        let row = (f32::from(offset) / f32::from(self.row_height)).floor() as usize;
        (row < self.rows).then_some(self.first_row + row)
    }
}

/// Geometry from the last frame, reused for hit testing and IME placement.
struct Layout {
    visual: Vec<wrapping::Row>,
    tops: Vec<(Pixels, Pixels)>,
    bounds: Bounds<Pixels>,
    starts: Vec<usize>,
    first: usize,
    line_height: Pixels,
    lines: Vec<ShapedLine>,
    mappings: Vec<Option<markdown::MarkdownLine>>,
}

impl SqlTextEditor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut focus_handle = cx.focus_handle();
        focus_handle.tab_stop = true;
        Self {
            rich_markdown: false,
            simple_wrap: false,
            source_revision: 0,
            wrapped_rows: Default::default(),
            wrap_key: None,
            reveal_caret: true,
            plain: false,
            note_needle: String::new(),
            note_hits: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            cached_starts: std::sync::Arc::new(vec![0]),
            cached_tokens: std::sync::Arc::new(Vec::new()),
            focus_handle,
            content: SharedString::default(),
            placeholder: "输入 SQL，例如 SELECT 1;".into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            enabled: true,
            theme: Theme::light(),
            scroll_line: 0,
            scroll_x: 0.,
            viewport_lines: 1,
            selecting: false,
            last: None,
            on_run: None,
            on_change: None,
            completion: None,
            completion_popup: None,
            popup_hover: false,
            popup_hover_row: None,
            blink: crate::caret_blink::CaretBlink::new(),
            blink_running: false,
            dialect: "postgresql".into(),
            tables: Vec::new(),
        }
    }

    pub fn set_on_change(
        &mut self,
        handler: impl Fn(&str, &mut App) + 'static,
        _cx: &mut Context<Self>,
    ) {
        self.on_change = Some(Box::new(handler));
    }

    pub fn set_on_run(
        &mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
        _cx: &mut Context<Self>,
    ) {
        self.on_run = Some(Box::new(handler));
    }

    pub fn execution_text(&self) -> String {
        if self.selected_range.is_empty() {
            self.content.to_string()
        } else {
            self.content[self.selected_range.clone()].to_string()
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.undo.clear();
        self.redo.clear();
        self.rebuild();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll_line = 0;
        self.scroll_x = 0.;
        self.reveal_caret = true;
        cx.notify();
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.enabled = enabled;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_dialect(&mut self, dialect: &str, _cx: &mut Context<Self>) {
        self.dialect = dialect.to_string();
    }

    /// Replaces the metadata snapshot used for table and column completion.
    ///
    /// 背景元数据预取会周期性回调这里。若每次都清空弹窗，用户停止输入后
    /// 补全列表会不断消失、必须再敲一个键才回来；所以只在候选真的变化时重算。
    pub fn set_tables(&mut self, tables: Vec<CompletionTable>, cx: &mut Context<Self>) {
        if self.tables == tables {
            return;
        }
        self.tables = tables;
        if self.completion.is_some() {
            self.refresh_completion(cx);
        } else {
            cx.notify();
        }
    }

    /// Recomputes the popup from the token under the caret. Metadata tables are
    /// not cached yet, so this offers keywords only.
    pub(crate) fn refresh_completion(&mut self, cx: &mut Context<Self>) {
        if !self.enabled || self.plain {
            self.completion = None;
            return;
        }
        let caret = self.cursor_offset();
        match candidates(&self.content, caret, &self.dialect, &self.tables) {
            Some((start, end, items)) => {
                self.completion = Some(Completion {
                    items,
                    selected: 0,
                    start,
                    end,
                });
            }
            None => {
                self.completion = None;
                self.popup_hover = false;
                self.popup_hover_row = None;
                self.completion_popup = None;
            }
        }
        cx.notify();
    }

    fn move_completion(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(completion) = self.completion.as_mut() {
            let last = completion.items.len().saturating_sub(1);
            let next = (completion.selected as isize + delta).clamp(0, last as isize) as usize;
            completion.selected = next;
            cx.notify();
        }
    }

    fn accept_completion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(completion) = self.completion.take() else {
            return false;
        };
        let Some(item) = completion.items.get(completion.selected) else {
            return false;
        };
        // 接受补全后光标停在标识符内或边界上，立即按新位置重算：
        // 继续输入时才不会出现「补全消失、再敲一个键才回来」。
        self.blink.reset();
        self.record_edit();
        self.content = (self.content[0..completion.start].to_owned()
            + &item.insert
            + &self.content[completion.end..])
            .into();
        // 必须重建缓存：行起点与词法 token 还指向旧文本，
        // 不重建会让插入的标识符渲染不出来，直到下一次按键。
        self.rebuild();
        let caret = completion.start + item.insert.len();
        self.selected_range = caret..caret;
        self.selection_reversed = false;
        self.ensure_caret_visible();
        self.refresh_completion(cx);
        cx.notify();
        self.emit_change(cx);
        true
    }

    fn close_completion(&mut self, cx: &mut Context<Self>) {
        if self.completion.take().is_some() {
            // 弹窗消失后光标样式要回到 IBeam，否则会卡在箭头。
            self.popup_hover = false;
            self.popup_hover_row = None;
            self.completion_popup = None;
            cx.notify();
        }
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.completion = None;
        self.blink.reset();
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.ensure_caret_visible();
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.completion = None;
        self.blink.reset();
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.ensure_caret_visible();
        cx.notify();
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.completion = None;
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    /// 双击选词、三击全选；单击只移光标。
    fn select_by_click(&mut self, offset: usize, click_count: usize, cx: &mut Context<Self>) {
        match click_count {
            n if n >= 3 => self.select_all(cx),
            2 => {
                let range = crate::text::word_range(&self.content, offset);
                if range.is_empty() {
                    self.move_to(offset, cx);
                } else {
                    self.completion = None;
                    self.selected_range = range;
                    self.selection_reversed = false;
                    self.ensure_caret_visible();
                    cx.notify();
                }
            }
            _ => self.move_to(offset, cx),
        }
    }

    fn caret_line(&self) -> usize {
        let starts = line_starts(&self.content);
        line_of(&starts, self.cursor_offset())
    }

    fn ensure_caret_visible(&mut self) {
        self.reveal_caret = true;
        if self.plain {
            self.reveal_caret = true;
            return;
        }
        let line = self.caret_line();
        let viewport = self.viewport_lines.max(1);
        if line < self.scroll_line {
            self.scroll_line = line;
        } else if line >= self.scroll_line + viewport {
            self.scroll_line = line + 1 - viewport;
        }
    }

    fn move_vertical(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.plain
            && let Some(offset) = wrapping::vertical(self, delta)
        {
            if extend {
                self.select_to(offset, cx);
            } else {
                self.move_to(offset, cx);
            }
            return;
        }
        let starts = line_starts(&self.content);
        let cursor = self.cursor_offset();
        let line = line_of(&starts, cursor);
        let current = line_range(&self.content, &starts, line);
        let column = self.content[current.start..cursor].chars().count();
        let target_line = (line as isize + delta).clamp(0, starts.len() as isize - 1) as usize;
        let target = line_range(&self.content, &starts, target_line);
        let text = &self.content[target.clone()];
        let offset = text
            .char_indices()
            .nth(column)
            .map(|(index, _)| target.start + index)
            .unwrap_or(target.end);
        if extend {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    fn move_line_edge(&mut self, start: bool, extend: bool, cx: &mut Context<Self>) {
        let starts = line_starts(&self.content);
        let line = line_of(&starts, self.cursor_offset());
        let target = if start {
            starts[line]
        } else {
            line_range(&self.content, &starts, line).end
        };
        if extend {
            self.select_to(target, cx);
        } else {
            self.move_to(target, cx);
        }
    }

    fn scroll_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.reveal_caret = false;
        let lines = if self.plain {
            self.wrapped_rows.len()
        } else {
            self.cached_starts.len()
        };
        let viewport = self.viewport_lines.max(1);
        let max_first = if self.plain {
            wrapping::max_scroll(&self.wrapped_rows, viewport)
        } else {
            lines.saturating_sub(viewport)
        };
        self.scroll_line =
            (self.scroll_line as isize + delta).clamp(0, max_first as isize) as usize;
        cx.notify();
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn emit_change(&self, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_change.as_ref() {
            handler(&self.content, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.enabled {
            return;
        }
        if self.marked_range.is_some() {
            cx.stop_propagation();
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if modifiers.secondary()
            && matches!(key, "enter" | "r")
            && let Some(handler) = self.on_run.as_ref()
        {
            cx.stop_propagation();
            handler(key == "enter" && modifiers.shift, window, cx);
            return;
        }
        let extend = modifiers.shift;
        if self.completion.is_some() {
            match key {
                "escape" => {
                    self.close_completion(cx);
                    return;
                }
                "down" => {
                    self.move_completion(1, cx);
                    return;
                }
                "up" => {
                    self.move_completion(-1, cx);
                    return;
                }
                "enter" | "tab" if self.accept_completion(cx) => return,
                _ => {}
            }
        }
        match key {
            "enter" => self.replace_text_in_range(None, "\n", window, cx),
            "tab" => {
                // 代码编辑器里 Tab 用于缩进，阻止根节点把焦点移走。
                cx.stop_propagation();
                self.replace_text_in_range(None, "  ", window, cx)
            }
            "backspace" => {
                if self.selected_range.is_empty() {
                    let target = self.previous_boundary(self.cursor_offset());
                    self.selected_range = target..self.cursor_offset();
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "delete" => {
                if self.selected_range.is_empty() {
                    let target = self.next_boundary(self.cursor_offset());
                    self.selected_range = self.cursor_offset()..target;
                }
                self.replace_text_in_range(None, "", window, cx);
            }
            "left" | "right" | "home" | "end" if cfg!(windows) && modifiers.control => {
                let offset = match key {
                    "home" => 0,
                    "end" => self.content.len(),
                    _ => {
                        crate::text::word_step(&self.content, self.cursor_offset(), key == "right")
                    }
                };
                if extend {
                    self.select_to(offset, cx);
                } else {
                    self.move_to(offset, cx);
                }
            }
            "left" if modifiers.secondary() => self.move_to(0, cx),
            "right" if modifiers.secondary() => self.move_to(self.content.len(), cx),
            "up" if modifiers.platform => self.move_to(0, cx),
            "down" if modifiers.platform => self.move_to(self.content.len(), cx),
            "left" => {
                let target = self.previous_boundary(self.cursor_offset());
                if extend {
                    self.select_to(target, cx);
                } else {
                    self.move_to(target, cx);
                }
            }
            "right" => {
                let target = self.next_boundary(self.cursor_offset());
                if extend {
                    self.select_to(target, cx);
                } else {
                    self.move_to(target, cx);
                }
            }
            "up" => self.move_vertical(-1, extend, cx),
            "down" => self.move_vertical(1, extend, cx),
            "home" => self.move_line_edge(true, extend, cx),
            "end" => self.move_line_edge(false, extend, cx),
            "pageup" => {
                let step = self.viewport_lines.saturating_sub(1).max(1) as isize;
                self.move_vertical(-step, extend, cx);
            }
            "pagedown" => {
                let step = self.viewport_lines.saturating_sub(1).max(1) as isize;
                self.move_vertical(step, extend, cx);
            }
            "y" if cfg!(windows) && modifiers.control => self.redo(cx),
            "z" if modifiers.secondary() => {
                if modifiers.shift {
                    self.redo(cx);
                } else {
                    self.undo(cx);
                }
            }
            "a" if modifiers.secondary() => self.select_all(cx),
            "c" if modifiers.secondary() => self.copy(cx),
            // ⇧⌘X 留给上层（笔记页的删除线），剪切只响应 ⌘X。
            "x" if modifiers.secondary() && !modifiers.shift => {
                self.copy(cx);
                self.replace_text_in_range(None, "", window, cx);
            }
            "v" if modifiers.secondary() => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_text_in_range(None, &text.replace("\r\n", "\n"), window, cx);
                }
            }
            _ => {}
        }
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content[..offset]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content[offset..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| offset + index)
            .unwrap_or(self.content.len())
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.content.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.content.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn index_for_position(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.last.as_ref()?;
        let local = layout.bounds.localize(&position)?;
        if !layout.visual.is_empty() {
            let y = local.y - px(PAD_Y);
            let index = layout
                .tops
                .iter()
                .rposition(|(top, _)| *top <= y)
                .unwrap_or(0);
            let row = layout.visual.get(index)?;
            let shaped = layout.lines.get(index)?;
            return Some(
                row.source(
                    shaped
                        .index_for_x(local.x - px(PAD_X))
                        .unwrap_or(shaped.len()),
                )
                .min(row.range.end),
            );
        }
        let row = ((local.y - px(PAD_Y)) / layout.line_height).floor();
        let index = (row.max(0.0) as usize).min(layout.lines.len().saturating_sub(1));
        let line = layout.first + index;
        let shaped = layout.lines.get(index)?;
        let range = line_range(&self.content, &layout.starts, line);
        let offset = shaped
            .index_for_x(local.x - px(self.gutter() + PAD_X) + px(self.scroll_x))
            .map(|display| {
                (range.start
                    + layout
                        .mappings
                        .get(index)
                        .and_then(|m| m.as_ref())
                        .map(|m| m.source_offset(display))
                        .unwrap_or(display))
                .min(range.end)
            })
            // 点击落在文字右侧空白处时行内边界没有命中，光标应到本行末尾。
            .unwrap_or(range.end);
        Some(offset)
    }
}

/// Candidates for the token under the caret plus the byte range to replace.
fn candidates(
    content: &str,
    caret: usize,
    dialect: &str,
    tables: &[CompletionTable],
) -> Option<(usize, usize, Vec<CompletionCandidate>)> {
    let chars = content[..caret].chars().count();
    let query = analyze_completion(content, chars);
    if !query.active || (query.prefix.is_empty() && query.qualifier.is_empty()) {
        return None;
    }
    let items = complete(&query, tables, dialect);
    if items.is_empty() {
        return None;
    }
    Some((
        char_to_byte(content, query.start),
        char_to_byte(content, query.end),
        items,
    ))
}

/// Converts a character offset (used by the completion analyzer) to bytes.
fn char_to_byte(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

impl Focusable for SqlTextEditor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests;
