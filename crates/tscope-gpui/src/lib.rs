//! TrajScope desktop front end. It draws what `tscope-service` gives it and forwards keys; the
//! reading state lives in `tscope_service::nav::ReaderNav`, shared with the terminal front end.

pub mod app;
pub mod drop;
pub mod strip;
pub mod theme;
pub mod view;

pub use app::AppView;
pub use view::ReaderView;
