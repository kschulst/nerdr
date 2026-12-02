//! The bar along the top of the window: the traffic lights, the buttons for the list, a
//! new session and the layout of the cards, the name, and the title of the terminal you are in.

use std::borrow::Cow;
use std::sync::OnceLock;

use gpui::{
    AssetSource, Context, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, div, prelude::*,
    px, svg,
};

use crate::terminal::TerminalView;
use crate::theme::{Theme, UI_FONT, hsla, mix};

pub const HEIGHT: f32 = 38.0;
pub const TITLE_HEIGHT: f32 = 30.0;
/// Clears the traffic lights at `traffic_light_position` in main.rs.
const LEFT: f32 = 82.0;

/// The icons are built into the binary, so the app needs no files beside it.
pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "list-shown.svg" => include_bytes!("../icons/list-shown.svg"),
            "list-hidden.svg" => include_bytes!("../icons/list-hidden.svg"),
            "new.svg" => include_bytes!("../icons/new.svg"),
            "list-full.svg" => include_bytes!("../icons/list-full.svg"),
            "list-compact.svg" => include_bytes!("../icons/list-compact.svg"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn title(view: &TerminalView) -> Div {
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
        .child(title_text(view))
}

fn title_text(view: &TerminalView) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(view.title().to_string())
}

pub fn render(view: &TerminalView, over_list: bool, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let panel = view.panel();
    let dim = hsla(theme.subdued());
    let look = Button {
        icon: hsla(mix(theme.foreground, theme.background, 0.4)),
        bright: hsla(theme.foreground),
        hover: hsla(mix(panel, theme.foreground, 0.08)),
        pressed: hsla(mix(panel, theme.foreground, 0.14)),
    };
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
    let new = look.button("new", "new.svg").on_mouse_down(
        MouseButton::Left,
        cx.listener(|view, _: &MouseDownEvent, _, cx| {
            view.open_picker(false, cx);
            cx.stop_propagation();
            cx.notify();
        }),
    );
    let layout = look.button("layout", if view.two_lines { "list-full.svg" } else { "list-compact.svg" }).on_mouse_down(
        MouseButton::Left,
        cx.listener(|view, _: &MouseDownEvent, _, cx| {
            view.toggle_lines();
            cx.stop_propagation();
            cx.notify();
        }),
    );
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(HEIGHT))
        .pl(px(LEFT))
        .pr(px(12.0))
        .gap(px(4.0))
        .font_family(UI_FONT)
        .text_size(px(12.5))
        .child(toggle)
        .child(new)
        .child(layout)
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
                    .child(title_text(view)),
            )
            .children(build_tag(view))
        })
}

#[derive(Clone, Copy)]
struct Button {
    icon: Hsla,
    bright: Hsla,
    hover: Hsla,
    pressed: Hsla,
}

impl Button {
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
        .px(px(7.0))
        .rounded_full()
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .bg(Hsla { a: 0.12, ..color })
        .child(SharedString::from(text.clone()));
    Some(tag)
}
