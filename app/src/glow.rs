//! The glows behind the list, as images made once. Shadows, which GPUI has instead of a
//! radial gradient, cost a blur for every pixel of the window on every frame.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{Div, Hsla, ObjectFit, RenderImage, Rgba, StyledImage, div, img, prelude::*};

use crate::scale::px;

/// The light is smooth, so a texel per 8 px is enough.
const TEXEL: f32 = 8.0;
/// Where the light has fallen to a thousandth of the middle.
const REACH: f32 = 3.0;

#[derive(Clone, Copy)]
pub struct Glow {
    pub color: Hsla,
    /// From the middle to where the light is an eighth, in px.
    pub radius: f32,
    /// The alpha in the middle.
    pub strength: f32,
}

/// Placed by its middle: the div has no size, and the light spreads around it.
pub fn glow(g: Glow) -> Div {
    let reach = REACH * g.radius;
    div().absolute().size_0().child(
        img(image(g))
            .absolute()
            .left(px(-reach))
            .top(px(-reach))
            .size(px(2.0 * reach))
            .object_fit(ObjectFit::Fill),
    )
}

fn image(g: Glow) -> Arc<RenderImage> {
    static IMAGES: OnceLock<Mutex<HashMap<[u32; 6], Arc<RenderImage>>>> = OnceLock::new();
    let c = g.color;
    let key = [c.h, c.s, c.l, c.a, g.radius, g.strength].map(f32::to_bits);
    let mut images = IMAGES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    images.entry(key).or_insert_with(|| Arc::new(render(g))).clone()
}

fn render(g: Glow) -> RenderImage {
    let rgb = Rgba::from(g.color);
    let side = (2.0 * REACH * g.radius / TEXEL).ceil().max(1.0) as u32;
    let step = 2.0 * REACH * g.radius / side as f32;
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for row in 0..side {
        for col in 0..side {
            let x = (col as f32 + 0.5) * step - REACH * g.radius;
            let y = (row as f32 + 0.5) * step - REACH * g.radius;
            let alpha = g.color.a * g.strength * light((x * x + y * y).sqrt() / g.radius);
            pixels.extend_from_slice(&[byte(rgb.b), byte(rgb.g), byte(rgb.r), byte(alpha)]);
        }
    }
    let buffer = image::RgbaImage::from_raw(side, side, pixels).expect("side * side pixels");
    RenderImage::new(vec![image::Frame::new(buffer)])
}

/// How much of the middle's light is left at `d` radii out: flat at the middle and with a
/// long, soft edge.
fn light(d: f32) -> f32 {
    (1.0 + d * d).powi(-3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_eighth_at_the_radius_and_gone_at_the_reach() {
        assert_eq!(light(0.0), 1.0);
        assert_eq!(light(1.0), 0.125);
        assert!(light(REACH) <= 0.001);
    }

    #[test]
    fn one_image_per_glow() {
        let g = Glow { color: Hsla { h: 0.7, s: 0.8, l: 0.6, a: 1.0 }, radius: 550.0, strength: 0.065 };
        assert!(Arc::ptr_eq(&image(g), &image(g)));
    }
}
