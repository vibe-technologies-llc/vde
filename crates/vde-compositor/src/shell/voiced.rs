use vde_aloud::{Act, Asked, Bounds, Node, Role, State, Urgency};
use vde_core::{Point, Rect};
use vde_widgets::Part;
use vde_wm::WindowId;
use vde_words::common;

use super::{Shell, window::Toplevel};
use crate::words;

const LIST: u64 = 1;
const EACH_ITEM: u64 = 2;
const MENU: u64 = 1;
const MINIMIZE: u64 = 2;
const MAXIMIZE: u64 = 3;
const CLOSE: u64 = 4;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Voiced {
    Bar(WindowId),
    Switcher,
    Overview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Window(WindowId),
    CloseOf(WindowId),
}

impl Item {
    const fn node(self) -> u64 {
        match self {
            Self::Window(window) => EACH_ITEM * window.0 + EACH_ITEM,
            Self::CloseOf(window) => EACH_ITEM * window.0 + EACH_ITEM + 1,
        }
    }

    const fn of(node: u64) -> Option<Self> {
        let Some(at) = node.checked_sub(EACH_ITEM) else {
            return None;
        };
        let window = WindowId(at / EACH_ITEM);

        Some(if at % EACH_ITEM == 0 {
            Self::Window(window)
        } else {
            Self::CloseOf(window)
        })
    }
}

impl Shell {
    pub fn voiced(&self) -> Vec<(Voiced, Node)> {
        if self.is_locked() {
            return Vec::new();
        }

        let bars = self
            .desktop
            .all_here()
            .filter(|window| self.desktop.is_seen(window))
            .filter_map(|window| Some((Voiced::Bar(window.id), self.voiced_bar(window.id)?)));
        let switcher = self.voiced_switcher().map(|node| (Voiced::Switcher, node));
        let overview = self.voiced_overview().map(|node| (Voiced::Overview, node));

        bars.chain(switcher).chain(overview).collect()
    }

    pub fn does_what_was_asked(&mut self, of: Voiced, asked: &Asked) {
        if asked.act != Act::Press || self.is_locked() {
            return;
        }

        match of {
            Voiced::Bar(window) => {
                let part = match asked.node {
                    MENU => Part::Icon,
                    MINIMIZE => Part::Minimize,
                    MAXIMIZE => Part::Maximize,
                    CLOSE => Part::Close,
                    _ => return,
                };

                self.presses_on_the_bar(window, part);
            }

            Voiced::Switcher => {
                if let Some(Item::Window(window)) = Item::of(asked.node) {
                    self.takes_the_switched(window);
                }
            }

            Voiced::Overview => {
                let is_there = |window| {
                    self.windows_from_above()
                        .is_some_and(|(all, _)| all.iter().any(|(known, ..)| *known == window))
                };

                match Item::of(asked.node) {
                    Some(Item::Window(window)) if is_there(window) => self.take_from_above(window),
                    Some(Item::CloseOf(window)) if is_there(window) => self.ask_to_close(window),
                    _ => {}
                }
            }
        }
    }

    fn name_of_the_window(&self, window: WindowId) -> String {
        let named = |toplevel: &Toplevel| {
            [&toplevel.title, &toplevel.app_id]
                .into_iter()
                .find(|name| !name.is_empty())
                .cloned()
        };

        self.toplevels
            .get(&window)
            .and_then(named)
            .map(|name| self.says_how_it_stands(window, &name))
            .unwrap_or_else(|| words::a_program().to_owned())
    }

    fn voiced_bar(&self, window: WindowId) -> Option<Node> {
        let bar = self.bar_of_a_window(window)?;
        let maximize = if bar.is_maximized {
            words::restore()
        } else {
            words::maximize()
        };

        let mut buttons: Vec<(Rect, Node)> = [
            (Part::Icon, MENU, words::window_menu()),
            (Part::Minimize, MINIMIZE, words::minimize()),
            (Part::Maximize, MAXIMIZE, maximize),
            (Part::Close, CLOSE, common::close()),
        ]
        .into_iter()
        .filter_map(|(part, id, name)| {
            let (_, area) = bar.parts.iter().find(|(known, _)| *known == part)?;
            let mut button = Node::of(id, Role::Button)
                .named(name)
                .lying_at(bounds(*area));

            button.acts.press = true;
            Some((*area, button))
        })
        .collect();

        buttons.sort_by_key(|(area, _)| area.origin.x);

        let mut whole = Node::of(0, Role::Window)
            .named(self.name_of_the_window(window))
            .described(words::title_bar())
            .lying_at(bounds(bar.area))
            .holding(buttons.into_iter().map(|(_, button)| button).collect());

        whole.speaks = self.is_veiled(window).then_some(Urgency::Polite);
        Some(whole)
    }

    fn voiced_item(&self, window: WindowId, at: usize, of: usize, is_chosen: bool) -> Node {
        let mut item = Node::of(Item::Window(window).node(), Role::ListItem)
            .named(self.name_of_the_window(window))
            .in_state(State::Selectable)
            .in_state(State::Focusable);

        item.place = Some((at + 1, of));
        item.acts.press = true;
        item.states = item
            .states
            .with_if(is_chosen, State::Selected)
            .with_if(is_chosen, State::Focused);
        item
    }

    fn voiced_switcher(&self) -> Option<Node> {
        let (windows, chosen) = self.windows_switched()?;

        let items = windows
            .iter()
            .enumerate()
            .map(|(at, window)| self.voiced_item(*window, at, windows.len(), at == chosen))
            .collect();

        Some(listed(words::switch_windows(), items))
    }

    fn voiced_overview(&self) -> Option<Node> {
        let (windows, chosen) = self.windows_from_above()?;
        let count = windows.len();

        let items = windows
            .into_iter()
            .enumerate()
            .map(|(at, (window, area, is_put_away))| {
                let is_chosen = chosen == Some(window);
                let mut item = self
                    .voiced_item(window, at, count, is_chosen)
                    .lying_at(bounds(area));

                if is_put_away {
                    item = item.described(words::minimized());
                }

                if is_chosen {
                    let mut close =
                        Node::of(Item::CloseOf(window).node(), Role::Button).named(common::close());

                    close.acts.press = true;
                    item = item.holding(vec![close]);
                }

                item
            })
            .collect();
        let overview = listed(words::all_windows(), items);

        Some(match self.desk_in_use() {
            Some(desk) => overview.described(words::desktop_numbered(desk + 1)),
            None => overview,
        })
    }

    fn desk_in_use(&self) -> Option<u32> {
        (self.desktop.desks() > 1).then(|| self.desktop.shown_on(&self.name_of_the_screen_in_use()))
    }
}

fn listed(name: &str, items: Vec<Node>) -> Node {
    Node::of(0, Role::Window)
        .named(name)
        .in_state(State::Active)
        .holding(vec![Node::of(LIST, Role::List).named(name).holding(items)])
}

const fn bounds(area: Rect) -> Bounds {
    let Point { x, y } = area.origin;

    Bounds {
        x,
        y,
        width: area.size.width,
        height: area.size.height,
    }
}
