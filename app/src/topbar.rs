//! The bar along the top of the window: the traffic lights, the buttons for the list, a new
//! Claude, zoom, the settings and the help, the name, and the title of the terminal you are in.
//! Over the list it keeps only what is used all the time, and the rest is in the `footer`.
//! On Linux it is the window's title bar too, with the buttons for the window.

use std::borrow::Cow;
use std::sync::OnceLock;

use gpui::{
    AnyView, App, AssetSource, Context, Decorations, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, SharedString, Stateful, Window, div,
    prelude::*, svg,
};

use crate::popup::{Look, Tab};
use crate::scale::px;
use crate::shortcuts::{self, Command};

use crate::terminal::TerminalView;
use crate::theme::{Theme, UI_FONT, hsla};

pub const HEIGHT: f32 = 38.0;
pub const TITLE_HEIGHT: f32 = 30.0;
pub const RIGHT: f32 = 12.0;
/// Clears the traffic lights at `traffic_light_position` in main.rs. They keep their size
/// when the text is zoomed, so this does too.
const LIGHTS_WIDTH: f32 = 82.0;
/// Where the middle of the traffic lights is, the line the buttons beside them are put on.
const LIGHTS_MIDDLE: f32 = 19.0;
const BUTTON: f32 = 28.0;
const GAP: f32 = 4.0;

/// The icons are built into the binary, so the app needs no files beside it.
pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "list-shown.svg" => include_bytes!("../icons/list-shown.svg"),
            "list-hidden.svg" => include_bytes!("../icons/list-hidden.svg"),
            "new.svg" => include_bytes!("../icons/new.svg"),
            "settings.svg" => include_bytes!("../icons/settings.svg"),
            "help.svg" => include_bytes!("../icons/help.svg"),
            "panes-all.svg" => include_bytes!("../icons/panes-all.svg"),
            "panes-one.svg" => include_bytes!("../icons/panes-one.svg"),
            "search.svg" => include_bytes!("../icons/search.svg"),
            "pencil.svg" => include_bytes!("../icons/pencil.svg"),
            "list.svg" => include_bytes!("../icons/list.svg"),
            "marks.svg" => include_bytes!("../icons/marks.svg"),
            "terminal.svg" => include_bytes!("../icons/terminal.svg"),
            "window.svg" => include_bytes!("../icons/window.svg"),
            "diff.svg" => include_bytes!("../icons/diff.svg"),
            "claude.svg" => include_bytes!("../icons/claude.svg"),
            "appearance.svg" => include_bytes!("../icons/appearance.svg"),
            "pane-zoom.svg" => include_bytes!("../icons/pane-zoom.svg"),
            "pane-unzoom.svg" => include_bytes!("../icons/pane-unzoom.svg"),
            "window-minimize.svg" => include_bytes!("../icons/window-minimize.svg"),
            "window-maximize.svg" => include_bytes!("../icons/window-maximize.svg"),
            "window-restore.svg" => include_bytes!("../icons/window-restore.svg"),
            "window-close.svg" => include_bytes!("../icons/window-close.svg"),
            "glasses.svg" => include_bytes!("../icons/glasses.svg"),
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

fn settings_button(view: &TerminalView, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    Button::look(view).button("settings", "settings.svg").tooltip(tip(view.theme, "Innstillinger", Command::Settings)).on_mouse_down(
        MouseButton::Left,
        cx.listener(|view, _: &MouseDownEvent, _, cx| {
            view.toggle_settings(cx);
            cx.stop_propagation();
            cx.notify();
        }),
    )
}

fn help_button(view: &TerminalView, cx: &mut Context<TerminalView>) -> Stateful<Div> {
    Button::look(view).button("help", "help.svg").tooltip(tip(view.theme, "Tastatursnarveier", Command::Help)).on_mouse_down(
        MouseButton::Left,
        cx.listener(|view, _: &MouseDownEvent, _, cx| {
            view.toggle_help();
            cx.stop_propagation();
            cx.notify();
        }),
    )
}

pub fn render(view: &TerminalView, over_list: bool, window: &Window, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let dim = hsla(theme.subdued());
    let look = Button::look(view);
    let toggle = look
        .button("list", if view.list_hidden { "list-hidden.svg" } else { "list-shown.svg" })
        .tooltip(tip(theme, if view.list_hidden { "Vis lista" } else { "Skjul lista" }, Command::ToggleList))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.toggle_list(window, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        );
    let new = look.button("new", "new.svg").tooltip(tip(theme, "Ny Claude", Command::New)).on_mouse_down(
        MouseButton::Left,
        cx.listener(|view, _: &MouseDownEvent, window, cx| {
            match &view.picker {
                Some(_) => view.picker = None,
                _ => view.open_tab(Tab::New, window, cx),
            }
            cx.stop_propagation();
            cx.notify();
        }),
    );
    // The field over the list was the way into the sessions for those who do not know ⌘E.
    let search = over_list.then(|| {
        look.button("search", "search.svg").tooltip(tip(theme, "Søk eller start", Command::Sessions)).on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, window, cx| {
                view.workspaces.menu = false;
                view.open_tab(Tab::Sessions, window, cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
    });
    let (settings, help) = if over_list { (None, None) } else { (Some(settings_button(view, cx)), Some(help_button(view, cx))) };
    // Shows only the card with the keys, or all of them again.
    let zoom = (view.split_panes()).then(|| {
        let text = if view.zoomed() { "Alle kortene" } else { "Bare dette kortet" };
        look.button("zoom", if view.zoomed() { "panes-one.svg" } else { "panes-all.svg" }).tooltip(tip(theme, text, Command::Zoom)).on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, _: &MouseDownEvent, _, cx| {
                view.toggle_zoom();
                cx.stop_propagation();
                cx.notify();
            }),
        )
    });
    let lights = lights(window);
    let z = view.zoom();
    let left = if lights { LIGHTS_WIDTH / z } else { RIGHT };
    let logo = (!over_list).then(|| logo(theme));
    // The bar grows with the text, and its middle moves away from the traffic lights.
    let off_middle = HEIGHT * z / 2.0 - LIGHTS_MIDDLE;
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(px(HEIGHT))
        .when(lights && off_middle > 0.0, |d| d.pb(gpui::px(2.0 * off_middle)))
        .when(lights && off_middle < 0.0, |d| d.pt(gpui::px(-2.0 * off_middle)))
        .pl(px(left))
        .pr(px(RIGHT))
        .gap(px(GAP))
        .font_family(UI_FONT)
        .text_size(px(12.5))
        .child(toggle)
        .children(zoom)
        .when(over_list, |d| d.child(div().flex_1()).children(search))
        .child(new)
        .children(settings)
        .children(help)
        .children(logo)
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

/// Under the list: the glasses from the icon, the version, the settings and the help. It has
/// no line over it, since the one under the bar at the top is enough to frame the list.
pub fn footer(view: &TerminalView, cx: &mut Context<TerminalView>) -> Div {
    let theme = view.theme;
    let quiet = hsla(theme.on_list(0.35));
    let version = build_tag(view).unwrap_or_else(|| {
        div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(11.0)).child(concat!("nerdr ", env!("CARGO_PKG_VERSION")))
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(GAP))
        .pl(px(14.0))
        .pr(px(RIGHT))
        .py(px(6.0))
        .font_family(UI_FONT)
        .text_color(quiet)
        .child(svg().path("glasses.svg").flex_none().w(px(22.0)).h(px(13.0)).text_color(quiet))
        .child(div().flex_1().min_w_0().pl(px(6.0)).flex().child(version.flex_shrink(1.0)))
        .child(settings_button(view, cx))
        .child(help_button(view, cx))
}

/// What a button does and its keys, so the keys are learned from the button.
fn tip(theme: &'static Theme, text: &'static str, command: Command) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| cx.new(|_| Tip { theme, text, command }).into()
}

struct Tip {
    theme: &'static Theme,
    text: &'static str,
    command: Command,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = Look::new(self.theme);
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .py(px(5.0))
            .pl(px(10.0))
            .pr(px(6.0))
            .rounded(px(8.0))
            .bg(hsla(self.theme.raised))
            .border_1()
            .border_color(look.faint)
            .shadow_md()
            .font_family(UI_FONT)
            .text_size(px(12.0))
            .text_color(look.fg)
            .child(self.text)
            .child(
                div()
                    .flex()
                    .gap(px(3.0))
                    .text_color(look.dim)
                    .children(shortcuts::keys(self.command).iter().map(|k| look.key(k))),
            )
    }
}

/// macOS hides them in full screen, and Linux has its buttons on the right.
fn lights(window: &Window) -> bool {
    cfg!(target_os = "macos") && !window.is_fullscreen()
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
            icon: hsla(theme.on_list(0.6)),
            bright: hsla(theme.foreground),
            hover: hsla(theme.ink(panel, 0.08)),
            pressed: hsla(theme.ink(panel, 0.14)),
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
            .size(px(BUTTON))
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
        .text_color(hsla(theme.on_list(0.85)))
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
            if crate::update::installed() {
                return None;
            }
            let branch = nerdr_client::repo::Repo::read(exe.parent()?).and_then(|r| r.branch);
            let profile = if cfg!(debug_assertions) { "debug" } else { "release" };
            let parts = [Some(env!("CARGO_PKG_VERSION").to_string()), branch, Some(profile.to_string())];
            Some(parts.into_iter().flatten().collect::<Vec<_>>().join(" · "))
        })
        .as_ref()?;
    let theme = view.theme;
    let color = if cfg!(debug_assertions) { hsla(theme.accent) } else { hsla(theme.on_list(0.45)) };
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
