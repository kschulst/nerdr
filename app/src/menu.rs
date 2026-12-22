//! The menu a right click on a terminal, or in the list beside the cards, opens.

use gpui::{ClipboardItem, Context, MouseButton, MouseDownEvent, Pixels, Point, anchored, deferred, div, prelude::*};

use crate::popup::Look;
use crate::scale::px;
use crate::shortcuts::{self, Command};
use crate::terminal::TerminalView;
use crate::theme::{UI_FONT, hsla};

pub struct Menu {
    at: Point<Pixels>,
    /// With a line between them.
    groups: Vec<Vec<Item>>,
}

#[derive(Clone)]
enum Item {
    OpenLink(String),
    CopyLink(String),
    Copy,
    Paste,
    Shell,
    Diff,
    Help,
    Settings,
    New,
    Task,
    Sessions,
    Resume,
    NewSpace,
}

impl Item {
    fn label(&self) -> &'static str {
        match self {
            Item::OpenLink(_) => "Åpne lenke",
            Item::CopyLink(_) => "Kopier lenke",
            Item::Copy => "Kopier",
            Item::Paste => "Lim inn",
            Item::Shell => "Nytt skall",
            Item::Diff => "Vis diff",
            Item::Help => "Tastatursnarveier …",
            Item::Settings => "Innstillinger …",
            Item::New => "Ny Claude …",
            Item::Task => "Ny chat …",
            Item::Sessions => "Sesjoner …",
            Item::Resume => "Søk i samtaler …",
            Item::NewSpace => "Nytt område …",
        }
    }

    fn keys(&self) -> &'static str {
        let command = match self {
            Item::OpenLink(_) | Item::CopyLink(_) | Item::NewSpace => return "",
            Item::Copy => Command::Copy,
            Item::Paste => Command::Paste,
            Item::Shell => Command::Shell,
            Item::Diff => Command::Diff,
            Item::Help => Command::Help,
            Item::Settings => Command::Settings,
            Item::New => Command::New,
            Item::Task => Command::Task,
            Item::Sessions => Command::Sessions,
            Item::Resume => Command::Resume,
        };
        shortcuts::label(command)
    }
}

impl Menu {
    /// Only a Claude has a diff, as Cmd+D.
    pub fn new(at: Point<Pixels>, selected: bool, link: Option<String>, claude: bool) -> Menu {
        let mut groups = Vec::new();
        if let Some(url) = link {
            groups.push(vec![Item::OpenLink(url.clone()), Item::CopyLink(url)]);
        }
        groups.push(if selected { vec![Item::Copy, Item::Paste] } else { vec![Item::Paste] });
        groups.push(if claude { vec![Item::Shell, Item::Diff] } else { vec![Item::Shell] });
        groups.push(vec![Item::Help, Item::Settings]);
        Menu { at, groups }
    }

    /// For the room in the list that no card takes.
    pub fn list(at: Point<Pixels>) -> Menu {
        let groups = vec![vec![Item::New, Item::Task, Item::Sessions, Item::Resume], vec![Item::NewSpace], vec![Item::Help, Item::Settings]];
        Menu { at, groups }
    }
}

impl TerminalView {
    fn choose_in_menu(&mut self, item: Item, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.menu = None;
        match item {
            Item::OpenLink(url) => cx.open_url(&url),
            Item::CopyLink(url) => cx.write_to_clipboard(ClipboardItem::new_string(url)),
            Item::Copy => self.copy(cx),
            Item::Paste => self.paste(cx),
            Item::Shell => self.new_shell(window, cx),
            Item::Diff => self.toggle_diff(window, cx),
            Item::Help => self.toggle_help(),
            Item::Settings => self.toggle_settings(cx),
            Item::New => self.open_tab(crate::popup::Tab::New, window, cx),
            Item::Task => self.open_task(),
            Item::Sessions => self.open_tab(crate::popup::Tab::Sessions, window, cx),
            Item::Resume => self.open_tab(crate::popup::Tab::Resume, window, cx),
            Item::NewSpace => {
                self.workspaces.naming = Some(crate::workspace::Naming { text: String::new(), space: None });
                self.workspaces.menu = true;
            }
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
    let row = |n: usize, item: &Item| {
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
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                v.choose_in_menu(chosen.clone(), window, cx);
                cx.notify();
            }))
            .into_any_element()
    };
    let mut rows = Vec::new();
    for (g, group) in menu.groups.iter().enumerate() {
        if g > 0 {
            rows.push(div().h(px(1.0)).mx(px(6.0)).my(px(4.0)).bg(l.line).into_any_element());
        }
        for item in group {
            let n = rows.len();
            rows.push(row(n, item));
        }
    }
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
