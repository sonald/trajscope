//! TrajScope desktop front end. It draws what `tscope-service` gives it and forwards keys; the
//! reading state lives in `tscope_service::nav::ReaderNav`, shared with the terminal front end.

pub mod theme;
pub mod view;

pub use view::ReaderView;
