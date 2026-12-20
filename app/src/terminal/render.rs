//! The terminal view, and the screen without a terminal.

use gpui::{
    Context, ExternalPaths, FileDropEvent, Focusable, Hsla, ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, ScrollEvent, Window, div,
    prelude::*, relative,
};
use nerdr_core_protocol::input::MouseAction;

use crate::agents;
use crate::frame;
use crate::picker;
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::popup::Look;
use crate::topbar;
use crate::element::TerminalElement;
use crate::theme::{UI_FONT, hsla};

use super::pane::Edge;
use super::{TerminalView, BORDER, PADDING_TOP, PADDING_SIDE, PADDING_BOTTOM, INSET};

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.link = (shortcuts::opens_links(&window.modifiers()) && !self.popup_open()).then(|| self.link_at(window.mouse_position())).flatten();
        if !cx.has_active_drag() {
            self.dragging = None;
            self.drop_target = None;
        }
        // With the list shown, the bar sits over the list only and the cards reach as high
        // as they do low, so the title moves into the card.
        let side = !self.list_hidden;
        let cards = div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .mr(px(INSET))
            .mb(px(INSET))
            // The buttons GNOME would put in the frame stand above the cards.
            .when(side, |d| d.mt(px(if topbar::own_frame(window) { topbar::HEIGHT } else { INSET })))
            .when(!side, |d| d.ml(px(INSET)));
        let lone = |view: &Self| view.card(hsla(view.terminal_bg()), false).when(side, |d| d.child(topbar::title(view, "")));
        let cards = if let Some(error) = &self.error {
            cards.child(lone(self).child(Self::padded(div().child(error.clone()))))
        } else if self.panes.is_empty() && !self.choosing {
            cards.child(lone(self).child(Self::padded(div().size_full().child(self.empty(cx)))))
        } else if self.panes.is_empty() {
            cards.child(lone(self))
        } else {
            let columns = self.columns();
            let two = columns.len() == 2;
            let mut cards = cards;
            for (n, column) in columns.iter().enumerate() {
                if n > 0 {
                    cards = cards.child(self.gap(two, cx));
                }
                let mut stack = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .gap(px(INSET))
                    .when(two && n == 0, |d| d.flex_none().flex_basis(relative(self.split)));
                for &i in column {
                    stack = stack.child(self.pane_card(i, side, window, cx));
                }
                cards = cards.child(stack);
            }
            cards
        };
        let body = div().flex().flex_1().min_h_0();
        let body = if side {
            body.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(self.list_width))
                        .child(topbar::render(self, true, window, cx))
                        .child(div().flex().flex_1().min_h_0().child(agents::render(self, window, cx)))
                        .children(topbar::build_tag(self).map(|tag| div().flex().px(px(12.0)).py(px(8.0)).child(tag.flex_shrink(1.0)))),
                )
                .child(cards)
        } else {
            body.flex_col().child(topbar::render(self, false, window, cx)).child(cards)
        };
        let root = div()
            .flex()
            .size_full()
            .relative()
            .bg(hsla(self.panel()))
            .when(self.colors > 0, |d| d.child(agents::backdrop(self, window)))
            .text_color(hsla(self.theme.foreground))
            .font_family(self.metrics.regular.family.clone())
            .text_size(self.metrics.size)
            .track_focus(&self.focus)
            .on_action(cx.listener(|v, _: &crate::CheckForUpdates, _, cx| {
                crate::update::check_now(v, cx);
                cx.notify();
            }))
            // jetdiff's keys have no Alt, so the diff would take Alt+D as d.
            .capture_key_down(cx.listener(Self::shortcut_key))
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(|v, e: &ModifiersChangedEvent, _, cx| {
                if !shortcuts::holds_list(&e.modifiers) {
                    v.leave_list();
                }
                cx.notify();
            }))
            .when(self.resizing || self.splitting, |d| d.cursor_col_resize())
            // The window covers the transparent title bar, so macOS sees neither the double
            // click nor the drag. What gets here is pressed on no button, row or terminal.
            .on_mouse_down(MouseButton::Left, cx.listener(|v, e: &MouseDownEvent, window, _| {
                let on_title = std::mem::take(&mut v.on_title);
                match e.click_count {
                    2 if on_title || v.in_bar(e, window) => {
                        if topbar::own_frame(window) {
                            // No desktop sees the click in a frame the window draws, so it
                            // maximizes here, as a double click on a title bar does in GNOME.
                            window.zoom_window();
                        } else {
                            // macOS does what the double click is set to in System Settings.
                            window.titlebar_double_click();
                        }
                    }
                    // The move starts in `on_mouse_move`, see `moving_window`.
                    1 if if on_title { !v.cards_move() } else { v.in_bar(e, window) } => v.moving_window = true,
                    _ => {}
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|v, e: &MouseDownEvent, window, _| {
                if v.in_bar(e, window) && topbar::own_frame(window) && window.window_controls().window_menu {
                    window.show_window_menu(e.position);
                }
            }))
            .on_mouse_move(cx.listener(|v, e: &MouseMoveEvent, window, cx| {
                if std::mem::take(&mut v.moving_window) && e.pressed_button == Some(MouseButton::Left) {
                    window.start_window_move();
                    return;
                }
                if let Some(i) = v.panes.iter().position(|p| p.selecting) {
                    match e.pressed_button {
                        Some(MouseButton::Left) => v.drag_selection(i, e.position),
                        _ => v.end_selection(i, cx),
                    }
                    cx.notify();
                    return;
                }
                if !v.resizing && !v.splitting {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    v.resizing = false;
                    v.splitting = false;
                } else if v.resizing {
                    let x = e.position.x - frame::inset(window).left;
                    v.list_width = (f32::from(x) / v.zoom()).clamp(agents::MIN_WIDTH, agents::MAX_WIDTH);
                } else {
                    v.drag_split(e.position.x);
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _: &MouseUpEvent, _, cx| {
                v.moving_window = false;
                if let Some(i) = v.panes.iter().position(|p| p.selecting) {
                    v.end_selection(i, cx);
                    cx.notify();
                }
                let was = v.dragging.take().is_some();
                if std::mem::take(&mut v.resizing) | std::mem::take(&mut v.splitting) | was {
                    cx.notify();
                }
            }))
            .relative()
            .flex_col()
            .child(body)
            // The bar ends at the list, and the buttons stand above the cards.
            .when(side, |d| {
                d.children(
                    topbar::window_buttons(self, window).map(|b| b.absolute().top_0().right(px(topbar::RIGHT)).h(px(topbar::HEIGHT))),
                )
            })
            .children(self.picker.as_ref().map(|v| picker::render(self, v, cx)))
            .children(self.task.as_ref().map(|t| crate::task::render_popup(self, t, cx)))
            .children(self.search.as_ref().map(|s| crate::search::render(self, s, window, cx)))
            .children(self.settings.as_ref().map(|p| crate::settings::render(self, p, cx)))
            .children(self.help.as_ref().map(|h| crate::help::render(self, h, cx)))
            .children(self.menu.as_ref().map(|m| crate::menu::render(self, m, cx)))
            .child(file_drag_ended());
        frame::render(root, hsla(self.theme.ink(self.panel(), 0.15)), window)
    }
}

impl TerminalView {
    fn in_bar(&self, e: &MouseDownEvent, window: &Window) -> bool {
        f32::from(e.position.y - frame::inset(window).top) < topbar::HEIGHT * self.zoom()
    }

    /// Whether holding a title moves the card. When not, it moves the window.
    fn cards_move(&self) -> bool {
        self.panes.len() > 1 && !self.zoomed
    }

    fn padded(d: gpui::Div) -> gpui::Div {
        d.flex_1().min_w_0().min_h_0().pt(px(PADDING_TOP)).px(px(PADDING_SIDE)).pb(px(PADDING_BOTTOM))
    }

    /// `strong` marks the one you type in.
    fn card(&self, bg: Hsla, strong: bool) -> gpui::Div {
        let edge = if strong { self.theme.ink(self.terminal_bg(), 0.42) } else { self.line() };
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(bg)
            .rounded(px(12.0))
            .border_1()
            .border_color(hsla(edge))
            .overflow_hidden()
    }

    fn pane_card(&self, i: usize, side: bool, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let pane = &self.panes[i];
        let diff = self.diff_of(&pane.id).cloned();
        let terminal = diff.is_none();
        let content = match diff {
            Some(diff) => self.diff_content(i, diff, window, cx),
            None => self.terminal_content(i, cx),
        };
        let moving = self.dragging == Some(i);
        // Alone too, so you see whether the keys are in the card or in the list.
        let card = self
            .card(hsla(pane.background(self.theme)), i == self.focused && !self.in_list)
            .group(pane_group(i))
            .when(side, |d| d.child(self.pane_title(i, cx)))
            .child(content)
            .children(terminal.then(|| self.fullscreen_hint(i, cx)).flatten())
            // The place it leaves stays, so the others do not jump while you move it.
            .when(moving, |d| d.opacity(0.25))
            .when(terminal, |d| d.child(self.file_drop(i, cx)));
        match self.dragging {
            Some(from) if from != i => card.child(self.drop_zones(i, cx)),
            _ => card,
        }
    }

    fn diff_content(&self, i: usize, diff: crate::diff::Diff, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let view = match diff {
            Ok(view) => view,
            Err(e) => return Self::padded(div().child(e)),
        };
        if i == self.focused {
            // The popups read their keys in `key_down`, which the diff would take first.
            if self.popup_open() {
                self.focus.focus(window, cx);
            } else if self.focus.is_focused(window) {
                window.focus(&view.focus_handle(cx), cx);
            }
        }
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                v.focus_pane(i, w);
                cx.notify();
            }))
            .on_action(cx.listener(|v, _: &jetdiff_ui::Quit, w, cx| {
                v.toggle_diff(w, cx);
                cx.notify();
            }))
            .child(view)
    }

    fn terminal_content(&self, i: usize, cx: &mut Context<Self>) -> gpui::Div {
        Self::padded(div())
            .when(self.link.as_ref().is_some_and(|(at, _)| *at == i), |d| d.cursor_pointer())
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                v.focus.focus(w, cx);
                v.leave_list();
                v.focus_pane(i, w);
                if shortcuts::opens_links(&e.modifiers) && let Some((_, link)) = v.link_at(e.position) {
                    cx.open_url(&link.url);
                    return;
                }
                for pane in &mut v.panes {
                    pane.selection = None;
                }
                if v.to_program(i, &e.modifiers) {
                    v.mouse(i, MouseAction::Press, Some(e.button), e.position, &e.modifiers);
                    // Word and line as in the shells. The program still gets the whole click,
                    // so its own selection and copy follow along.
                    if e.click_count >= 2 {
                        v.mouse(i, MouseAction::Release, Some(e.button), e.position, &e.modifiers);
                        v.select(i, e.position, e.click_count);
                    }
                } else {
                    v.select(i, e.position, e.click_count);
                }
                cx.notify();
            }))
            // Right and middle not to the program even when it tracks the mouse, as Claude Code
            // does nothing with them.
            .on_mouse_down(MouseButton::Right, cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                v.right_click(i, e.position, w, cx);
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                v.middle_click(i, w, cx);
                cx.notify();
            }))
            // The selection is dragged and let go in the whole window, so it is in `render`.
            // A file dropped from Finder comes as a mouse up too.
            .on_mouse_up(MouseButton::Left, cx.listener(move |v, e: &MouseUpEvent, _, cx| {
                if !cx.has_active_drag() && !v.panes.get(i).is_some_and(|p| p.selecting) {
                    v.mouse(i, MouseAction::Release, Some(e.button), e.position, &e.modifiers);
                }
            }))
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                if shortcuts::opens_links(&e.modifiers) || v.link.is_some() {
                    cx.notify();
                }
                if e.pressed_button.is_none() || v.splitting || cx.has_active_drag() {
                    return;
                }
                if !v.panes.get(i).is_some_and(|p| p.selecting) {
                    v.mouse(i, MouseAction::Motion, e.pressed_button, e.position, &e.modifiers);
                }
            }))
            .on_scroll(cx.listener(move |v, e: &ScrollEvent, _, cx| {
                v.scroll(i, e);
                cx.notify();
            }))
            .child(TerminalElement::new(cx.entity(), self.focus.clone(), i))
    }

    /// The title over pane `i`, which is what you take hold of to move the card.
    fn pane_title(&self, i: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let pane = &self.panes[i];
        let title = pane.title.clone();
        let z = self.zoom();
        let ghost = Ghost {
            title: title.clone(),
            width: pane.bounds.size.width + gpui::px(z * 2.0 * (PADDING_SIDE + BORDER)),
            height: pane.bounds.size.height + gpui::px(z * (PADDING_TOP + PADDING_BOTTOM + topbar::TITLE_HEIGHT + 2.0 * BORDER)),
            title_height: gpui::px(z * topbar::TITLE_HEIGHT),
            bg: hsla(pane.background(self.theme)),
            dim: hsla(self.theme.dim()),
            edge: hsla(self.theme.ink(self.terminal_bg(), 0.42)),
            line: hsla(self.line()),
            shadow: self.theme.shade(0.45),
        };
        let movable = self.cards_move();
        let view = cx.entity().downgrade();
        div()
            .id(("pane-title", i))
            .when(movable, |d| d.cursor_grab())
            .relative()
            .child(topbar::title(self, &title))
            .child(self.title_buttons(i, cx))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                v.on_title = true;
                v.focus.focus(w, cx);
                v.leave_list();
                v.focus_pane(i, w);
                cx.notify();
            }))
            .when(movable, |d| {
                d.on_drag(DraggedPane(i), move |_, _, _, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.dragging = Some(i);
                        cx.notify();
                    });
                    cx.new(|_| ghost.clone())
                })
            })
    }

    /// There while the mouse is on the card, as on the rows in the list.
    fn title_buttons(&self, i: usize, cx: &mut Context<Self>) -> gpui::Div {
        let id = self.panes[i].id.clone();
        let dim = hsla(self.theme.dim());
        let bright = hsla(self.theme.foreground);
        let hover = hsla(self.theme.ink(self.terminal_bg(), 0.12));
        let button = |name: &'static str, text: &'static str| {
            div()
                .id((name, i))
                .flex()
                .items_center()
                .justify_center()
                .size(px(18.0))
                .rounded(px(4.0))
                .font_family(UI_FONT)
                .text_size(px(14.0))
                .text_color(dim)
                .cursor_pointer()
                .hover(move |s| s.bg(hover).text_color(bright))
                .child(text)
        };
        let new = button("new-pane", "+").on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| {
            v.focus_pane(i, w);
            v.new_shell(w, cx);
            cx.stop_propagation();
            cx.notify();
        }));
        let whole = self.zoomed && i == self.focused;
        let square = div().size(px(9.0)).rounded(px(2.0)).border_1().border_color(dim).when(whole, |d| d.bg(dim));
        let zoom = self.split_panes().then(|| {
            button("zoom-pane", "").child(square).on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, w, cx| {
                v.zoom_pane(i, w);
                cx.stop_propagation();
                cx.notify();
            }))
        });
        let close = button("close-pane", "×").on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, _, cx| {
            v.close(&id);
            cx.stop_propagation();
            cx.notify();
        }));
        div()
            .absolute()
            .top(px(6.0))
            .right(px(8.0))
            .flex()
            .gap(px(2.0))
            .opacity(0.0)
            .group_hover(pane_group(i), |s| s.opacity(1.0))
            .child(new)
            .children(zoom)
            .child(close)
    }

    /// Where a card dropped on pane `i` goes: beside it in the third at each side, and over or
    /// under it in the middle. The half it gets is lit.
    fn drop_zones(&self, i: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let accent = hsla(self.theme.accent);
        let preview = self.drop_target.filter(|(at, _)| *at == i).map(|(_, edge)| {
            let d = div().absolute().rounded(px(10.0)).border_2().border_color(Hsla { a: 0.8, ..accent }).bg(Hsla { a: 0.14, ..accent });
            match edge {
                Edge::Left => d.top_0().bottom_0().left_0().w(relative(0.5)),
                Edge::Right => d.top_0().bottom_0().right_0().w(relative(0.5)),
                Edge::Top => d.top_0().left_0().right_0().h(relative(0.5)),
                Edge::Bottom => d.bottom_0().left_0().right_0().h(relative(0.5)),
            }
        });
        div()
            .id(("drop", i))
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .children(preview)
            .on_drag_move(cx.listener(move |v, e: &gpui::DragMoveEvent<DraggedPane>, _, cx| {
                let b = e.bounds;
                let here = if b.contains(&e.event.position) {
                    let x = f32::from(e.event.position.x - b.left()) / f32::from(b.size.width);
                    let y = f32::from(e.event.position.y - b.top()) / f32::from(b.size.height);
                    // The sides take a third each, or moving a card beside a wide one takes
                    // aiming at its very edge.
                    let edge = if x < 1.0 / 3.0 {
                        Edge::Left
                    } else if x > 2.0 / 3.0 {
                        Edge::Right
                    } else if y < 0.5 {
                        Edge::Top
                    } else {
                        Edge::Bottom
                    };
                    Some((i, edge))
                } else {
                    v.drop_target.filter(|(at, _)| *at != i)
                };
                if here.map(|(a, e)| (a, e.name())) != v.drop_target.map(|(a, e)| (a, e.name())) {
                    v.drop_target = here;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |v, from: &DraggedPane, w, cx| {
                if let Some((at, edge)) = v.drop_target.take().filter(|(at, _)| *at == i) {
                    v.drop_pane(from.0, at, edge, w);
                }
                v.dragging = None;
                cx.notify();
            }))
    }

    /// Under the screen and not over it, so it hides none of what Claude shows at the bottom.
    fn fullscreen_hint(&self, i: usize, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let pane = &self.panes[i];
        let badge = self.terminals.iter().find(|c| c.id == pane.id).and_then(|c| c.badge);
        if !self.fullscreen_hint || !super::pane::wants_fullscreen(badge, pane.main_screen_since, std::time::Instant::now()) {
            return None;
        }
        let dim = hsla(self.theme.dim());
        let bright = hsla(self.theme.foreground);
        let hover = hsla(self.theme.ink(self.terminal_bg(), 0.12));
        let close = div()
            .id(("fullscreen-hint-close", i))
            .px(px(4.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .hover(move |s| s.bg(hover).text_color(bright))
            .child("×")
            .on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _, cx| {
                v.fullscreen_hint = false;
                v.save_settings();
                cx.stop_propagation();
                cx.notify();
            }));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(PADDING_SIDE))
                .py(px(6.0))
                .border_t_1()
                .border_color(hsla(self.line()))
                .font_family(UI_FONT)
                .text_size(px(12.0))
                .text_color(dim)
                .child(div().flex_1().child("nerdr fungerer best med Claude Code i fullscreen-modus. Skriv /tui fullscreen for å slå det på."))
                .child(close),
        )
    }

    /// Over the whole card, and lit while a file from outside is held over it.
    fn file_drop(&self, i: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let accent = hsla(self.theme.accent);
        div()
            .id(("file-drop", i))
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .rounded(px(11.0))
            // On X11 text dragged from another program comes as a drop without paths.
            .drag_over::<ExternalPaths>(move |s, paths, _, _| {
                if paths.paths().is_empty() {
                    return s;
                }
                s.border_2().border_color(Hsla { a: 0.6, ..accent }).bg(Hsla { a: 0.08, ..accent })
            })
            .on_drop(cx.listener(move |v, paths: &ExternalPaths, w, cx| {
                v.drop_files(i, paths, w, cx);
                cx.notify();
            }))
    }

    /// The room between two columns, which is dragged to share the width between them.
    fn gap(&self, two: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let two = two && !self.zoomed;
        div()
            .id("gap")
            .flex_none()
            .w(px(INSET))
            .when(two, |d| d.cursor_col_resize())
            .when(two, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|v, _: &MouseDownEvent, _, cx| {
                v.splitting = true;
                cx.stop_propagation();
            })))
    }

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
                    .bg(hsla(self.theme.ink(self.theme.background, 0.08)))
                    .hover(|s| s.bg(hsla(self.theme.ink(self.theme.background, 0.14))))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child("Ny sesjon")
                    .child(Look::new(self.theme).key(shortcuts::label(Command::New)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, _: &MouseDownEvent, _, cx| {
                            view.open_picker(cx);
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
    }
}

/// A card being moved, by the place it had.
pub struct DraggedPane(usize);

/// The card as it follows the mouse: as big as it is, with its title, so it is the card
/// you hold and not a label for it.
#[derive(Clone)]
struct Ghost {
    title: String,
    width: gpui::Pixels,
    height: gpui::Pixels,
    title_height: gpui::Pixels,
    bg: Hsla,
    dim: Hsla,
    edge: Hsla,
    line: Hsla,
    shadow: Hsla,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(self.width)
            .h(self.height)
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .border_1()
            .border_color(self.edge)
            .bg(Hsla { a: 0.92, ..self.bg })
            .shadow(vec![gpui::BoxShadow {
                color: self.shadow,
                offset: gpui::point(gpui::px(0.0), gpui::px(10.0)),
                blur_radius: gpui::px(30.0),
                spread_radius: gpui::px(0.0),
                inset: false,
            }])
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(self.title_height)
                    .border_b_1()
                    .border_color(self.line)
                    .font_family(UI_FONT)
                    .text_size(px(12.0))
                    .text_color(self.dim)
                    .child(self.title.clone()),
            )
    }
}

fn pane_group(i: usize) -> gpui::SharedString {
    format!("pane-{i}").into()
}

/// GPUI draws nothing new when a file is dragged out of the window again, so the card would
/// stay lit.
fn file_drag_ended() -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|e: &FileDropEvent, _, window, _| {
                if matches!(e, FileDropEvent::Exited) {
                    window.refresh();
                }
            })
        },
    )
    .absolute()
}
