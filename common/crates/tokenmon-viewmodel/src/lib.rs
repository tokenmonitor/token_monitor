//! Plain Rust, display-ready data for TokenMon's panels: every string, number
//! format and state is decided here, and a UI only lays out what it is given.
//! No UI toolkit is linked, so the desktop apps and the iPhone app share it.

pub mod daily;
pub mod kit;
pub mod panels;
