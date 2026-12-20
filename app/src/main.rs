mod agents;
mod core;
mod diff;
mod element;
mod field;
mod frame;
mod glow;
mod glyphs;
mod grid;
mod help;
mod keys;
mod links;
mod menu;
mod picker;
mod popup;
mod release;
mod scale;
mod search;
mod settings;
mod shortcuts;
mod task;
mod shell_env;
mod terminal;
mod text_field;
mod theme;
mod topbar;
mod update;

use std::borrow::Cow;

use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, AppContext, Application, Bounds, Focusable, KeyBinding, Menu, MenuItem, SharedString, TitlebarOptions,
    WindowBounds, WindowDecorations, WindowOptions, actions, point, px, size,
};
use nerdr_client::link::Message;

use terminal::{Metrics, Target, TerminalView};

/// Bundled from `app/fonts/`, so the app looks the same without it installed.
const FONT: &str = "JetBrains Mono NL";
const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../fonts/JetBrainsMonoNL-Regular.ttf"),
    include_bytes!("../fonts/JetBrainsMonoNL-SemiBold.ttf"),
    include_bytes!("../fonts/JetBrainsMonoNL-Italic.ttf"),
    include_bytes!("../fonts/JetBrainsMonoNL-SemiBoldItalic.ttf"),
];

actions!(nerdr, [Quit, CheckForUpdates]);

type Link = (core::Core, UnboundedReceiver<Vec<Message>>);

fn main() {
    leave_root();
    warm_up_metal();
    shell_env::read_in_background();
    let target = match std::env::args().nth(1) {
        None => Target::New,
        Some(a) if a == "-h" || a == "--help" => {
            println!("nerdr-app [terminal-id]\n\nWithout an id, starts a shell in the current directory.");
            return;
        }
        Some(id) => Target::Existing(id.into()),
    };
    let link = match core::connect() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("nerdr-app: {e}");
            std::process::exit(1);
        }
    };

    let app = Application::new();
    // The app stays when the window closes, so the Dock opens the next one at once.
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_window(cx, Target::New, None);
        }
    });
    app.with_assets(diff::Assets).run(move |cx: &mut App| {
        if let Err(e) = cx.text_system().add_fonts(FONT_FILES.map(Cow::Borrowed).to_vec()) {
            eprintln!("nerdr-app: could not load {FONT}: {e}");
        }
        let saved = settings::Saved::load();
        diff::setup(saved.font_size(), theme::named(saved.get("theme"), cx.window_appearance()), cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        // Without a Dock to open the next window, a process with none left is lost.
        #[cfg(not(target_os = "macos"))]
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus(vec![Menu {
            name: "nerdr".into(),
            items: vec![
                MenuItem::action("Se etter oppdateringer …", CheckForUpdates),
                MenuItem::separator(),
                MenuItem::action("Avslutt nerdr", Quit),
            ],
        }]);
        if !open_window(cx, target, Some(link)) {
            cx.quit();
            return;
        }
        cx.activate(true);
    });
}

fn open_window(cx: &mut App, target: Target, link: Option<Link>) -> bool {
    let link = match link.map_or_else(core::connect, Ok) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("nerdr-app: {e}");
            return false;
        }
    };
    let saved = settings::Saved::load();
    let family = font_family(&saved, cx);
    let bounds = Bounds::centered(None, size(px(1310.0), px(720.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("nerdr".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.0), px(12.0))),
        }),
        // The app moves it, see `frame::start_move`.
        is_movable: !cfg!(target_os = "macos"),
        // GNOME gives no frame on Wayland, and GPUI says there is one when not asked for this.
        window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
        // The desktop finds nerdr.desktop, and with it the icon, by this name.
        app_id: Some("nerdr".into()),
        ..WindowOptions::default()
    };
    let mut setup = Some((link, target));
    let window = cx.open_window(options, move |window, cx| {
        let ((core, messages), target) = setup.take().expect("the window opens once");
        let metrics = Metrics::new(family, saved.font_size(), window);
        cx.new(|cx| TerminalView::new(core, messages, target, metrics, &saved, window, cx))
    });
    let window = match window {
        Ok(w) => w,
        Err(e) => {
            eprintln!("nerdr-app: could not open a window: {e}");
            return false;
        }
    };
    let _ = window.update(cx, |view, window, cx| {
        window.focus(&view.focus_handle(cx));
    });
    true
}

fn font_family(saved: &settings::Saved, cx: &App) -> SharedString {
    let wanted = saved.font().unwrap_or_else(|| FONT.into());
    // `resolve_font` falls back without saying so. Listing every font to look for the
    // name takes tens of milliseconds at each start.
    let text = cx.text_system();
    let found = text.get_font_for_id(text.resolve_font(&gpui::font(wanted.clone())));
    if found.is_some_and(|f| f.family.as_ref() == wanted) {
        wanted.into()
    } else {
        eprintln!("nerdr-app: font {wanted:?} is not installed, using {FONT}");
        FONT.into()
    }
}

/// Finder and the Dock start apps in `/`, where nobody wants a new shell.
fn leave_root() {
    if std::env::current_dir().is_ok_and(|d| d == std::path::Path::new("/"))
        && let Some(home) = std::env::var_os("HOME")
    {
        let _ = std::env::set_current_dir(home);
    }
}

/// GPUI looks for the GPU when the window opens, on the main thread, and the first
/// lookup in a process takes tens of milliseconds. Done here, it runs while GPUI starts.
#[cfg(target_os = "macos")]
fn warm_up_metal() {
    #[link(name = "Metal", kind = "framework")]
    unsafe extern "C" {
        fn MTLCreateSystemDefaultDevice() -> *mut std::ffi::c_void;
    }
    // GPUI holds the same device for as long as the app runs, so it is not released.
    let _ = std::thread::Builder::new().name("metal-warm-up".into()).spawn(|| unsafe {
        MTLCreateSystemDefaultDevice();
    });
}

#[cfg(not(target_os = "macos"))]
fn warm_up_metal() {}
