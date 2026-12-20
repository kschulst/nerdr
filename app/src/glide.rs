//! Cards that change place in the list glide there, so the eye can follow where one went.
//! The offset is worked out in prepaint, where the new place is known, so the first frame
//! after the change already shows the card where it was.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SpringConfig, SpringState, Window, point, px};

/// Critically damped, so a card never overshoots, and mostly there in about 0.1 s as the
/// curve before it. A spring keeps its speed when a card is sent on again while it moves.
const SPRING: SpringConfig = SpringConfig::new(1225.0, 70.0, 1.0);
/// Closer than this in pixels, and slower than this in pixels per second, it is there.
const SETTLED: f32 = 0.5;

/// Shared by the view, which tells the order of the cards, and the elements that move them.
pub type Shared = Rc<RefCell<Motion>>;

#[derive(Default)]
pub struct Motion {
    order: Vec<String>,
    /// Only a new order moves the cards, so scrolling and a line that grows do not.
    reordered: bool,
    tops: HashMap<String, f32>,
    slides: HashMap<String, Slide>,
}

struct Slide {
    state: SpringState,
    at: Instant,
}

impl Motion {
    /// The cards top to bottom in the list that is about to be drawn.
    pub fn begin(&mut self, order: Vec<String>) {
        self.reordered = !self.order.is_empty() && order != self.order;
        self.tops.retain(|id, _| order.contains(id));
        self.slides.retain(|id, _| order.contains(id));
        self.order = order;
    }

    /// How far from its place the card is at `now`, and how fast it moves.
    fn advance(&mut self, id: &str, now: Instant) -> SpringState {
        let Some(s) = self.slides.get_mut(id) else { return SpringState { position: 0.0, velocity: 0.0 } };
        s.state = SPRING.step(s.state, 0.0, now.duration_since(s.at).as_secs_f32());
        s.at = now;
        if s.state.position.abs() < SETTLED && s.state.velocity.abs() < SETTLED {
            self.slides.remove(id);
            return SpringState { position: 0.0, velocity: 0.0 };
        }
        s.state
    }

    /// Where the card is drawn now, given where the layout put it.
    fn place(&mut self, id: &str, top: f32, on: bool) -> f32 {
        let now = Instant::now();
        let mut state = self.advance(id, now);
        if on && self.reordered
            && let Some(before) = self.tops.get(id)
        {
            state.position += before - top;
            if state.position.abs() > SETTLED {
                self.slides.insert(id.to_string(), Slide { state, at: now });
            }
        }
        self.tops.insert(id.to_string(), top);
        if self.slides.contains_key(id) { state.position } else { 0.0 }
    }
}

pub struct Glide {
    id: String,
    motion: Shared,
    on: bool,
    child: AnyElement,
}

pub fn glide(id: impl Into<String>, motion: &Shared, on: bool, child: impl IntoElement) -> Glide {
    Glide { id: id.into(), motion: motion.clone(), on, child: child.into_any_element() }
}

impl Element for Glide {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let on = self.on && !cx.reduce_motion();
        let offset = self.motion.borrow_mut().place(&self.id, f32::from(bounds.origin.y), on);
        if offset != 0.0 {
            window.request_animation_frame();
        }
        window.with_element_offset(point(px(0.0), px(offset)), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_card_starts_where_it_was_and_ends_where_it_is() {
        let mut m = Motion::default();
        m.begin(vec!["a".into(), "b".into()]);
        assert_eq!(m.place("a", 0.0, true), 0.0);
        assert_eq!(m.place("b", 50.0, true), 0.0);
        m.begin(vec!["b".into(), "a".into()]);
        assert_eq!(m.place("b", 0.0, true), 50.0);
        assert_eq!(m.place("a", 50.0, true), -50.0);
        m.slides.values_mut().for_each(|s| s.at -= Duration::from_secs(1));
        assert_eq!(m.place("b", 0.0, true), 0.0);
    }

    #[test]
    fn a_card_sent_on_while_it_moves_keeps_its_speed() {
        let mut m = Motion::default();
        m.begin(vec!["a".into(), "b".into()]);
        m.place("a", 0.0, true);
        m.begin(vec!["b".into(), "a".into()]);
        m.place("a", 50.0, true);
        m.slides.values_mut().for_each(|s| s.at -= Duration::from_millis(30));
        let moving = m.advance("a", Instant::now()).velocity;
        assert!(moving > 0.0, "on its way down to 0");
        m.begin(vec!["a".into(), "b".into()]);
        m.place("a", 0.0, true);
        // Not from standing still, as a new curve would start.
        assert!(m.slides["a"].state.velocity > moving * 0.9);
    }

    #[test]
    fn scrolling_and_the_setting_off_move_nothing() {
        let mut m = Motion::default();
        m.begin(vec!["a".into(), "b".into()]);
        m.place("a", 0.0, true);
        m.place("b", 50.0, true);
        m.begin(vec!["a".into(), "b".into()]);
        assert_eq!(m.place("a", -30.0, true), 0.0);
        m.begin(vec!["b".into(), "a".into()]);
        assert_eq!(m.place("b", 0.0, false), 0.0);
    }
}
