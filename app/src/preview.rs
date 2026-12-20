//! The image a link goes to, shown by the mouse while it is over the link.

use std::path::Path;

use gpui::{App, ImageAssetLoader, Pixels, Point, Resource, Window, anchored, deferred, div, img, point, prelude::*};

use crate::popup::Look;
use crate::scale::px;
use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla};

const MAX_WIDTH: f32 = 420.0;
const MAX_HEIGHT: f32 = 320.0;

/// Fitted in the box without growing past its own size, so the frame is the image's. On
/// a small screen the box is a third of the window.
fn fitted(width: f32, height: f32, window: f32) -> (f32, f32) {
    let scale = (MAX_WIDTH.min(window / 3.0) / width).min(MAX_HEIGHT / height).min(1.0);
    (width * scale, height * scale)
}

pub fn render(view: &TerminalView, path: &Path, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Option<impl IntoElement> {
    let l = Look::new(view.theme);
    let caption = |text: String| {
        div().font_family(UI_FONT).text_size(px(12.0)).text_color(l.dim).overflow_hidden().text_ellipsis().whitespace_nowrap().child(text)
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let content = match window.use_asset::<ImageAssetLoader>(&Resource::Path(path.into()), cx)? {
        Ok(image) => {
            let size = image.size(0);
            let scale = window.scale_factor();
            let room = f32::from(window.viewport_size().width) / view.zoom();
            let (w, h) = fitted(size.width.0 as f32 / scale, size.height.0 as f32 / scale, room);
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .w(px(w))
                .child(img(image).w(px(w)).h(px(h)).rounded(px(5.0)))
                .child(caption(format!("{name} · {}×{}", size.width.0, size.height.0)))
        }
        Err(_) => div().px(px(4.0)).child(caption(format!("{name} finnes ikke lenger"))),
    };
    let panel = div()
        .p(px(4.0))
        .rounded(px(8.0))
        .bg(hsla(view.theme.raised))
        .border_1()
        .border_color(l.faint)
        .shadow_lg()
        .child(content);
    // Below and to the right of the pointer, so it covers neither the pointer nor the link.
    Some(deferred(anchored().position(at + point(gpui::px(12.0), gpui::px(18.0))).snap_to_window().child(panel)).with_priority(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_image_keeps_its_shape_and_a_small_one_its_size() {
        assert_eq!(fitted(1440.0, 900.0, 2000.0), (420.0, 262.5));
        assert_eq!(fitted(200.0, 1280.0, 2000.0), (50.0, 320.0));
        assert_eq!(fitted(200.0, 100.0, 2000.0), (200.0, 100.0));
        assert_eq!(fitted(1440.0, 900.0, 900.0), (300.0, 187.5));
    }
}
