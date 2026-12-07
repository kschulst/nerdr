//! The terminal view, and the screen without a terminal.

use gpui::{Context, Focusable, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, ScrollWheelEvent, Window, div, prelude::*};
use nerdr_core_protocol::input::MouseAction;

use crate::agents;
use crate::picker;
use crate::scale::px;
use crate::popup::Look;
use crate::topbar;
use crate::element::TerminalElement;
use crate::theme::{UI_FONT, hsla, mix};

use super::{TerminalView, PADDING_TOP, PADDING_SIDE, PADDING_BOTTOM, INSET};

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.link = (window.modifiers().platform && self.picker.is_none()).then(|| self.link_at(window.mouse_position())).flatten();
        let bg = hsla(self.terminal_bg());
        let area = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .pt(px(PADDING_TOP))
            .px(px(PADDING_SIDE))
            .pb(px(PADDING_BOTTOM));
        let area = if let Some(error) = &self.error {
            area.child(error.clone())
        } else if self.id.is_none() && !self.choosing {
            area.child(self.empty(cx))
        } else if let Some(diff) = self.diff() {
            match diff.clone() {
                Ok(view) => {
                    // The popups read their keys in `key_down`, which the diff would take first.
                    let popup = self.picker.is_some() || self.task.is_some();
                    if popup {
                        self.focus.focus(window);
                    } else if self.focus.is_focused(window) {
                        window.focus(&view.focus_handle(cx));
                    }
                    area.p_0()
                        .on_action(cx.listener(|v, _: &jetdiff_ui::Quit, w, cx| {
                            v.toggle_diff(w, cx);
                            cx.notify();
                        }))
                        .child(view)
                }
                Err(e) => area.child(e),
            }
        } else {
            area.when(self.link.is_some(), |d| d.cursor_pointer())
                .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, w, cx| {
                    v.focus.focus(w);
                    if e.modifiers.platform && let Some(link) = v.link_at(e.position) {
                        cx.open_url(&link.url);
                        return;
                    }
                    v.mouse(MouseAction::Press, Some(e.button), e.position, &e.modifiers);
                    cx.notify();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(|v, e: &MouseUpEvent, _, _| {
                    v.mouse(MouseAction::Release, Some(e.button), e.position, &e.modifiers);
                }))
                .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                    if e.modifiers.platform || v.link.is_some() {
                        cx.notify();
                    }
                    if e.pressed_button.is_some() {
                        v.mouse(MouseAction::Motion, e.pressed_button, e.position, &e.modifiers);
                    }
                }))
                .on_scroll_wheel(cx.listener(|v, e: &ScrollWheelEvent, _, _| v.scroll(e)))
                .child(TerminalElement::new(cx.entity(), self.focus.clone()))
        };
        let line = hsla(self.line());
        // With the list shown, the bar sits over the list only and the frame reaches as
        // high as it does low, so the title moves into the frame.
        let side = !self.list_hidden;
        let frame = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(bg)
            .rounded(px(12.0))
            .border_1()
            .border_color(line)
            .overflow_hidden()
            .mr(px(INSET))
            .mb(px(INSET))
            .when(side, |d| d.mt(px(INSET)).child(topbar::title(self)))
            .when(!side, |d| d.ml(px(INSET)))
            .child(area);
        let body = div().flex().flex_1().min_h_0();
        let body = if side {
            body.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .child(topbar::render(self, true, cx))
                        .child(div().flex().flex_1().min_h_0().child(agents::render(self, window, cx)))
                        .children(nerdr_kjerne::kobling::annen_versjon().map(|text| {
                            div().px(px(12.0)).pt(px(8.0)).text_size(px(11.5)).text_color(hsla(self.theme.accent)).child(text)
                        }))
                        .children(topbar::build_tag(self).map(|tag| div().px(px(12.0)).py(px(8.0)).child(tag))),
                )
                .child(frame)
        } else {
            body.flex_col().child(topbar::render(self, false, cx)).child(frame)
        };
        div()
            .flex()
            .size_full()
            .relative()
            .bg(hsla(self.panel()))
            .when(self.color, |d| d.child(agents::backdrop(self, window)))
            .text_color(hsla(self.theme.foreground))
            .font_family(self.metrics.regular.family.clone())
            .text_size(self.metrics.size)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(|_, _: &ModifiersChangedEvent, _, cx| cx.notify()))
            .when(self.resizing, |d| d.cursor_col_resize())
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, _, cx| {
                if !v.resizing {
                    return;
                }
                if e.pressed_button == Some(MouseButton::Left) {
                    v.list_width = (f32::from(e.position.x) / v.zoom()).clamp(agents::MIN_WIDTH, agents::MAX_WIDTH);
                } else {
                    v.resizing = false;
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _: &MouseUpEvent, _, cx| {
                if std::mem::take(&mut v.resizing) {
                    cx.notify();
                }
            }))
            .relative()
            .flex_col()
            .child(body)
            .children(self.picker.as_ref().map(|v| picker::render(self, v, cx)))
            .children(self.task.as_ref().map(|t| crate::task::render_popup(self, t, cx)))
    }
}

impl TerminalView {
    fn empty(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let dim = hsla(self.theme.subdued());
        div()
            .id("empty")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .font_family(UI_FONT)
            .text_size(px(13.0))
            .text_color(dim)
            .child("Ingen sesjoner")
            .child(
                div()
                    .id("new-session")
                    .px(px(14.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .text_color(hsla(self.theme.foreground))
                    .bg(hsla(mix(self.theme.background, self.theme.foreground, 0.08)))
                    .hover(|s| s.bg(hsla(mix(self.theme.background, self.theme.foreground, 0.14))))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child("Ny sesjon")
                    .child(Look::new(self.theme).key("⌘N"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, _: &MouseDownEvent, _, cx| {
                            view.open_picker(false, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
    }
}
