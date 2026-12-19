//! The menu a right click on a terminal opens.

use gpui::{ClipboardItem, Context, MouseButton, MouseDownEvent, Pixels, Point, anchored, deferred, div, prelude::*};

use crate::popup::Look;
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla};

pub struct Menu {
    at: Point<Pixels>,
    items: Vec<Item>,
}

#[derive(Clone)]
enum Item {
    Copy,
    Paste,
    OpenLink(String),
    CopyLink(String),
}

impl Item {
    fn label(&self) -> &'static str {
        match self {
            Item::Copy => "Kopier",
            Item::Paste => "Lim inn",
            Item::OpenLink(_) => "Åpne lenke",
            Item::CopyLink(_) => "Kopier lenke",
        }
    }

    fn keys(&self) -> &'static str {
        match self {
            Item::Copy => shortcuts::label(Command::Copy),
            Item::Paste => shortcuts::label(Command::Paste),
            Item::OpenLink(_) | Item::CopyLink(_) => "",
        }
    }
}

impl Menu {
    pub fn new(at: Point<Pixels>, selected: bool, link: Option<String>) -> Menu {
        let mut items = Vec::new();
        if let Some(url) = link {
            items.push(Item::OpenLink(url.clone()));
            items.push(Item::CopyLink(url));
        }
        if selected {
            items.push(Item::Copy);
        }
        items.push(Item::Paste);
        Menu { at, items }
    }
}

impl TerminalView {
    fn choose_in_menu(&mut self, item: Item, cx: &mut Context<Self>) {
        self.menu = None;
        match item {
            Item::Copy => self.copy(cx),
            Item::Paste => self.paste(cx),
            Item::OpenLink(url) => cx.open_url(&url),
            Item::CopyLink(url) => cx.write_to_clipboard(ClipboardItem::new_string(url)),
        }
    }
}

pub fn render(view: &TerminalView, menu: &Menu, cx: &mut Context<TerminalView>) -> impl IntoElement {
    let l = Look::new(view.theme);
    let close = |v: &mut TerminalView, _: &MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<TerminalView>| {
        v.menu = None;
        cx.notify();
    };
    // The room around the menu takes the click that closes it, so the card under it does not.
    let backdrop = div()
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(MouseButton::Left, cx.listener(close))
        .on_mouse_down(MouseButton::Right, cx.listener(close))
        .on_mouse_down(MouseButton::Middle, cx.listener(close));
    let rows = menu.items.iter().enumerate().map(|(n, item)| {
        let chosen = item.clone();
        div()
            .id(("menu-item", n))
            .flex()
            .items_center()
            .gap(px(18.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .hover(|d| d.bg(l.selected))
            .child(div().flex_1().child(item.label()))
            .child(div().text_color(l.dim).child(item.keys()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                v.choose_in_menu(chosen.clone(), cx);
                cx.notify();
            }))
    });
    let panel = div()
        .flex()
        .flex_col()
        .min_w(px(180.0))
        .p(px(4.0))
        .rounded(px(9.0))
        .bg(hsla(view.theme.raised))
        .border_1()
        .border_color(l.faint)
        .shadow_lg()
        .font_family(UI_FONT)
        .text_size(px(13.0))
        .text_color(l.fg)
        .occlude()
        .children(rows);
    deferred(div().absolute().inset_0().child(backdrop).child(anchored().position(menu.at).snap_to_window().child(panel))).with_priority(1)
}
