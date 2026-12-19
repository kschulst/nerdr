//! The edge of a window that draws its own frame, as on GNOME: a line, and a shadow outside
//! it to pull the edges and corners in, with none of it on a side against the screen. The
//! corners are square, as GPUI clips to rectangles and the glow of the color look would show past round ones.

use gpui::{
    BoxShadow, CursorStyle, Decorations, Div, Edges, Hsla, MouseButton, Pixels, ResizeEdge, Size, Tiling, Window, div,
    point, prelude::*, px, size,
};

/// In pixels of the window, not rem, so the edge stays the same as Cmd+/- zooms.
const SHADOW: Pixels = px(10.0);
const BORDER: Pixels = px(1.0);
/// A corner is small to hit, so it reaches as far again into the window, which has nothing there.
const CORNER: Pixels = px(20.0);

/// How far in from the edge of the window the content starts, past the shadow and the line.
pub fn inset(window: &Window) -> Edges<Pixels> {
    match window.window_decorations() {
        Decorations::Client { tiling } => sides(tiling, SHADOW + BORDER),
        Decorations::Server => Edges::default(),
    }
}

/// The room for the content, which is the window without the shadow and the line.
pub fn inner_size(window: &Window) -> Size<Pixels> {
    let (viewport, inset) = (window.viewport_size(), inset(window));
    size(viewport.width - inset.left - inset.right, viewport.height - inset.top - inset.bottom)
}

pub fn render(content: Div, line: Hsla, window: &mut Window) -> Div {
    let Decorations::Client { tiling } = window.window_decorations() else {
        return content;
    };
    window.set_client_inset(SHADOW);
    let border = sides(tiling, BORDER);
    let shadow = BoxShadow { color: crate::theme::outside(0.4), offset: point(px(0.0), px(0.0)), blur_radius: SHADOW / 2.0, spread_radius: px(0.0) };
    let content = content
        .border_color(line)
        .border_t(border.top)
        .border_r(border.right)
        .border_b(border.bottom)
        .border_l(border.left)
        .when(!tiling.is_tiled(), |d| d.shadow(vec![shadow]));
    let (top, right, bottom, left) = (!tiling.top, !tiling.right, !tiling.bottom, !tiling.left);
    // The corners come last, so they are on top of the edges they cross.
    let handles = [
        top.then(|| handle(ResizeEdge::Top).top_0().left_0().right_0().h(SHADOW)),
        bottom.then(|| handle(ResizeEdge::Bottom).bottom_0().left_0().right_0().h(SHADOW)),
        left.then(|| handle(ResizeEdge::Left).top_0().bottom_0().left_0().w(SHADOW)),
        right.then(|| handle(ResizeEdge::Right).top_0().bottom_0().right_0().w(SHADOW)),
        (top && left).then(|| handle(ResizeEdge::TopLeft).top_0().left_0().size(CORNER)),
        (top && right).then(|| handle(ResizeEdge::TopRight).top_0().right_0().size(CORNER)),
        (bottom && left).then(|| handle(ResizeEdge::BottomLeft).bottom_0().left_0().size(CORNER)),
        (bottom && right).then(|| handle(ResizeEdge::BottomRight).bottom_0().right_0().size(CORNER)),
    ];
    let pad = sides(tiling, SHADOW);
    div()
        .size_full()
        .pt(pad.top)
        .pr(pad.right)
        .pb(pad.bottom)
        .pl(pad.left)
        .child(content)
        .children(handles.into_iter().flatten())
}

fn handle(edge: ResizeEdge) -> Div {
    let cursor = match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    };
    // Occluded, so a corner over the content takes the press alone.
    div()
        .absolute()
        .occlude()
        .cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, _| window.start_window_resize(edge))
}

fn sides(tiling: Tiling, width: Pixels) -> Edges<Pixels> {
    let side = |tiled: bool| if tiled { px(0.0) } else { width };
    Edges { top: side(tiling.top), right: side(tiling.right), bottom: side(tiling.bottom), left: side(tiling.left) }
}

/// GPUI 0.2 moves a window only on Linux. On macOS the window is not movable, or macOS would
/// take every drag in the top strip, also the title you move a card by.
#[cfg(target_os = "macos")]
// objc 0.2's macros test for a `cargo-clippy` feature.
#[allow(unexpected_cfgs)]
pub fn start_move(_: &Window) {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    // SAFETY: called from inside GPUI's handler for the mouse event, on the main thread, so
    // the current event is that one and belongs to this window.
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        let event: *mut Object = msg_send![app, currentEvent];
        if event.is_null() {
            return;
        }
        let window: *mut Object = msg_send![event, window];
        if !window.is_null() {
            let _: () = msg_send![window, performWindowDragWithEvent: event];
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn start_move(window: &Window) {
    window.start_window_move();
}
