mod agents;
mod core;
mod element;
mod glyphs;
mod grid;
mod keys;
mod links;
mod picker;
mod terminal;
mod theme;
mod topbar;

use gpui::{
    App, AppContext, Application, Bounds, Focusable, SharedString, TitlebarOptions, WindowBounds,
    WindowOptions, point, px, size,
};

use terminal::{Metrics, Target, TerminalView};

const FONT: &str = "JetBrains Mono NL";
const FALLBACK_FONT: &str = "Menlo";

fn main() {
    let target = match std::env::args().nth(1) {
        None => Target::New,
        Some(a) if a == "-h" || a == "--help" => {
            println!("nerdr-app [terminal-id]\n\nWithout an id, starts a shell in the current directory.");
            return;
        }
        Some(id) => Target::Existing(id),
    };
    let (core, messages) = match core::connect() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("nerdr-app: {e}");
            std::process::exit(1);
        }
    };

    Application::new().with_assets(topbar::Icons).run(move |cx: &mut App| {
        // `resolve_font` falls back without saying so, so the name is checked first.
        let wanted = std::env::var("NERDR_FONT").unwrap_or_else(|_| FONT.into());
        let family: SharedString = if cx.text_system().all_font_names().contains(&wanted) {
            wanted.into()
        } else {
            eprintln!("nerdr-app: font {wanted:?} is not installed, using {FALLBACK_FONT}");
            FALLBACK_FONT.into()
        };
        let bounds = Bounds::centered(None, size(px(1310.0), px(720.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("nerdr".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.0), px(12.0))),
            }),
            ..WindowOptions::default()
        };
        let mut setup = Some((core, messages, target));
        let window = cx.open_window(options, move |window, cx| {
            let (core, messages, target) = setup.take().expect("the window opens once");
            let metrics = Metrics::new(family, terminal::font_size(), window);
            cx.new(|cx| TerminalView::new(core, messages, target, metrics, window, cx))
        });
        let window = match window {
            Ok(w) => w,
            Err(e) => {
                eprintln!("nerdr-app: could not open a window: {e}");
                cx.quit();
                return;
            }
        };
        let _ = window.update(cx, |view, window, cx| {
            window.focus(&view.focus_handle(cx));
        });
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
