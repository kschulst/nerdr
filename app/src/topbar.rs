//! The bar along the top of the window: the traffic lights, the buttons for the list, a
//! new session and the grouping of the cards, the name, and the title of the terminal you are in.
//! On Linux it is the window's title bar too, with the buttons for the window.

use std::borrow::Cow;
use std::sync::OnceLock;

use gpui::{
    AssetSource, Context, Decorations, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div,
    prelude::*, svg,
};

use crate::scale::px;

use crate::terminal::TerminalView;
use crate::theme::{Theme, UI_FONT, hsla, mix};

pub const HEIGHT: f32 = 38.0;
pub const TITLE_HEIGHT: f32 = 30.0;
/// Clears the traffic lights at `traffic_light_position` in main.rs.
const LEFT: f32 = if cfg!(target_os = "macos") { 82.0 } else { 12.0 };
pub const RIGHT: f32 = 12.0;

/// The icons are built into the binary, so the app needs no files beside it.
pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "list-shown.svg" => include_bytes!("../icons/list-shown.svg"),
            "list-hidden.svg" => include_bytes!("../icons/list-hidden.svg"),
            "groups-two.svg" => include_bytes!("../icons/groups-two.svg"),
            "groups-three.svg" => include_bytes!("../icons/groups-three.svg"),
            "panes-all.svg" => include_bytes!("../icons/panes-all.svg"),
            "panes-one.svg" => include_bytes!("../icons/panes-one.svg"),
            "search.svg" => include_bytes!("../icons/search.svg"),
            "window-minimize.svg" => include_bytes!("../icons/window-minimize.svg"),
            "window-maximize.svg" => include_bytes!("../icons/window-maximize.svg"),
            "window-restore.svg" => include_bytes!("../icons/window-restore.svg"),
            "window-close.svg" => include_bytes!("../icons/window-close.svg"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Over the terminal in a card, with the title that terminal set.
pub fn title(view: &TerminalView, text: &str) -> Div {
    let theme = view.theme;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(TITLE_HEIGHT))
        .px(px(16.0))
        .border_b_1()
        .border_color(hsla(view.line()))
        .font_family(UI_FONT)
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(hsla(theme.dim()))
        .child(title_text(text))
}

fn title_text(text: &str) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.to_string())
}

pub fn render(view: &TerminalView, over_list: bool, window: &Window, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let dim = hsla(theme.subdued());
    let look = Button::look(view);
    let toggle = look
        .button("list", if view.list_hidden { "list-hidden.svg" } else { "list-shown.svg" })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.toggle_list(window);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    let groups = look.button("groups", if view.by_state { "groups-three.svg" } else { "groups-two.svg" }).on_mouse_down(
        MouseButton::Left,
        cx.listener(|view, _: &MouseDownEvent, _, cx| {
            view.toggle_groups();
            cx.stop_propagation();
            cx.notify();
        }),
    );
    // Shows only the card with the keys, or all of them again.
    let zoom = (view.split_panes()).then(|| {
        look.button("zoom", if view.zoomed() { "panes-one.svg" } else { "panes-all.svg" }).on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.toggle_zoom();
                cx.stop_propagation();
                cx.notify();
            }),
        )
    });
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(HEIGHT))
        .pl(px(LEFT))
        .pr(px(RIGHT))
        .gap(px(4.0))
        .font_family(UI_FONT)
        .text_size(px(12.5))
        .child(toggle)
        .child(groups)
        .children(zoom)
        .when(over_list, |d| d.pr(px(18.0)).child(div().flex_1()))
        .child(logo(theme))
        .when(over_list, |d| d.w(px(view.list_width)))
        .when(!over_list, |d| {
            d.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_center()
                    .px(px(12.0))
                    .text_color(dim)
                    .font_weight(FontWeight::MEDIUM)
                    .child(title_text(view.title())),
            )
            .children(build_tag(view))
            .children(window_buttons(view, window))
        })
}

/// The window draws its own frame, so the bar is the title bar.
pub fn own_frame(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// The ones GNOME puts in the frame of a window.
pub fn window_buttons(view: &TerminalView, window: &Window) -> Option<Div> {
    if !own_frame(window) {
        return None;
    }
    let controls = window.window_controls();
    let look = Button::look(view);
    let minimize = controls
        .minimize
        .then(|| look.button("minimize", "window-minimize.svg").on_click(|_, window, _| window.minimize_window()));
    let maximize = controls.maximize.then(|| {
        let icon = if window.is_maximized() { "window-restore.svg" } else { "window-maximize.svg" };
        look.button("maximize", icon).on_click(|_, window, _| window.zoom_window())
    });
    let close = look.button("close", "window-close.svg").on_click(|_, window, _| window.remove_window());
    let buttons = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        // A press in the bar moves the window, and one here must stay a click.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(minimize)
        .children(maximize)
        .child(close);
    Some(buttons)
}

#[derive(Clone, Copy)]
struct Button {
    icon: Hsla,
    bright: Hsla,
    hover: Hsla,
    pressed: Hsla,
}

impl Button {
    fn look(view: &TerminalView) -> Button {
        let theme = view.theme;
        let panel = view.panel();
        Button {
            icon: hsla(mix(theme.foreground, theme.background, 0.4)),
            bright: hsla(theme.foreground),
            hover: hsla(mix(panel, theme.foreground, 0.08)),
            pressed: hsla(mix(panel, theme.foreground, 0.14)),
        }
    }

    fn button(self, id: &'static str, icon: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .group(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.0))
            .rounded(px(7.0))
            .hover(|s| s.bg(self.hover))
            .active(|s| s.bg(self.pressed))
            .child(
                svg()
                    .path(icon)
                    .size(px(16.0))
                    .text_color(self.icon)
                    .group_hover(id, |s| s.text_color(self.bright)),
            )
    }
}

/// The name with the r in the orange of the tape in `app/ikon.svg`.
fn logo(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .pl(px(8.0))
        .text_size(px(13.5))
        .font_weight(FontWeight::BOLD)
        .text_color(hsla(mix(theme.foreground, theme.background, 0.15)))
        .child("nerd")
        .child(div().text_color(hsla(theme.accent)).child("r"))
}

/// Several builds of the app from different worktrees can run at once, and a debug build
/// is slow enough to be mistaken for a bug. Neither is true of the app in a bundle.
pub fn build_tag(view: &TerminalView) -> Option<Div> {
    static TEXT: OnceLock<Option<String>> = OnceLock::new();
    let text = TEXT
        .get_or_init(|| {
            let exe = std::env::current_exe().ok()?;
            if exe.to_string_lossy().contains(".app/Contents/MacOS/") {
                return None;
            }
            let branch = nerdr_kjerne::git::les(exe.parent()?).and_then(|r| r.branch);
            let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
            let parts = [Some(env!("CARGO_PKG_VERSION").to_string()), branch, Some(profile.to_string())];
            Some(parts.into_iter().flatten().collect::<Vec<_>>().join(" · "))
        })
        .as_ref()?;
    let theme = view.theme;
    let color = if cfg!(debug_assertions) { hsla(theme.accent) } else { hsla(mix(theme.foreground, theme.background, 0.55)) };
    let tag = div()
        .flex_none()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .px(px(7.0))
        .rounded_full()
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .bg(Hsla { a: 0.12, ..color })
        .child(SharedString::from(text.clone()));
    Some(tag)
}
