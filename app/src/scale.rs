//! Sizes outside the terminal are in rem, so Cmd+/- zooms them with the terminal through
//! the window's rem size.

use gpui::{Rems, rems};

/// GPUI's own rem size, so `px` here is the same as `gpui::px` before any zoom.
pub const REM: f32 = 16.0;

pub fn px(v: f32) -> Rems {
    rems(v / REM)
}
