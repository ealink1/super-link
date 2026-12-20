//! Native GPUI shell. Owns rendering and input only; all I/O goes through
//! application services.

mod caret_blink;
mod connection_form;
pub mod editor;
pub mod icons;
pub mod multiline_editor;
pub mod note_page;
mod query_page;
mod row_details;
mod schema_designer;
mod shell;
mod shell_workspace;
mod sql_highlight;
mod table_layout;
pub mod terminal_page;
mod text;
pub mod theme;
mod ui_typography;
mod vertical_scrollbar;
pub mod vt;
pub mod workbench;

pub use note_page::NotePage;
pub use query_page::QueryPage;
pub use shell::{HealthHandshake, SuperLinkApp, arg_value, run};
pub use terminal_page::TerminalPage;
pub use theme::Theme;

mod window_layout;
