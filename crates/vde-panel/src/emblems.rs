use std::{rc::Rc, thread};

use vde_core::{Edge, Picture};
use vde_status::{Emblem, Emblems, MenuLine, OfEmblems};
use vde_taskbar::icon_of_the_arrow;
use vde_toolkit::{
    CarriedSign, Docked, Menus, Ordered, Shuffle, Sign, Small, Told, Tone, Turned,
    config::{OwnSign, Panel as Taskbar, Shows},
    widgets::{Entry, Icon},
};

use crate::{Message, faces::Drawing, hidden, missed::picture_of, words};

type Pictured = (Emblem, Option<Picture>);

#[derive(Clone, Debug)]
pub enum Asked {
    Press(String),
    Turn(String, i32),
    Choose(String, i32),
    GoBelow(String, Vec<MenuLine>),
}

pub struct Arrow<'a> {
    pub taskbar: &'a Taskbar,
    pub is_unfolded: bool,
    pub edge: Edge,
    pub is_dragging: bool,
    pub has_own_signs_behind: bool,
}

pub struct Shelf {
    source: Option<Emblems>,
    all: Vec<Pictured>,
}

impl Arrow<'_> {
    pub fn shows(&self, id: &str, asks_to_be_seen: bool) -> bool {
        match self.taskbar.shows(id) {
            Shows::Always => true,
            Shows::BehindTheArrow => self.is_unfolded || asks_to_be_seen,
            Shows::Never => false,
        }
    }

    pub fn carries(&self, sign: OwnSign) -> Option<Turned<Message, Shuffle>> {
        (!self.taskbar.is_locked).then(|| -> Turned<Message, Shuffle> {
            Rc::new(move |shuffle| Message::DraggedAnIcon(sign.id().to_owned(), shuffle))
        })
    }

    pub fn told(&self, sign: OwnSign, told: Told<Message>) -> Told<Message> {
        match self.carries(sign) {
            Some(said) => Told::Carried(Box::new(CarriedSign {
                key: sign.id().to_owned(),
                told,
                said,
            })),

            None => told,
        }
    }

    pub fn sign(&self, menu: Menus<Message>) -> Docked<Message> {
        let unfolds = self.taskbar.tray.unfolds_in_the_bar;
        let is_open = self.is_unfolded && (unfolds || self.is_dragging);
        let told = if is_open {
            words::put_away_again()
        } else {
            words::show_what_is_put_away()
        };

        Docked::Small(Box::new(Small {
            key: "arrow".to_owned(),
            sign: Sign {
                tone: Tone::Plain,
                means: Some(Message::Unfold(!self.is_unfolded)),
                menu: Some(menu),
                ..Sign::of(icon_of_the_arrow(self.edge, unfolds, is_open))
            },
            told: told.to_owned(),
            leaf: (!unfolds).then_some(hidden::NAME),
            order: (!self.taskbar.is_locked).then_some(Ordered::Passed),
        }))
    }
}

impl Shelf {
    pub const fn of(source: Option<Emblems>) -> Self {
        Self {
            all: Vec::new(),
            source,
        }
    }

    pub fn look(&mut self) {
        let known = self.source.as_ref().map(Emblems::all).unwrap_or_default();

        self.learn(known);
    }

    pub fn learn(&mut self, all: Vec<Emblem>) {
        let mut before = std::mem::take(&mut self.all);

        self.all = all
            .into_iter()
            .map(|emblem| {
                let known = before
                    .iter_mut()
                    .find(|(known, _)| known.key == emblem.key && known.image == emblem.image)
                    .and_then(|(_, picture)| picture.take());
                let picture = known.or_else(|| emblem.image.clone().and_then(picture_of));

                (emblem, picture)
            })
            .collect();
    }

    pub fn drawings(&self) -> impl Iterator<Item = Drawing> {
        self.all.iter().filter_map(|(emblem, _)| drawing_of(emblem))
    }

    pub fn take(&self, asked: Asked) -> Option<Vec<Vec<Entry<Message>>>> {
        let source = self.source.as_ref()?;

        match asked {
            Asked::Press(key) => {
                let source = source.clone();

                thread::spawn(move || source.press(key, token()));
            }

            Asked::Turn(key, down) => source.turn(key, down),

            Asked::Choose(key, line) => {
                let source = source.clone();

                thread::spawn(move || source.choose(key, line, token()));
            }

            Asked::GoBelow(key, lines) => return Some(entries(&key, &lines)),
        }

        None
    }

    pub fn menu_of(&self, key: &str, taskbar: &Taskbar) -> Vec<Vec<Entry<Message>>> {
        self.all
            .iter()
            .find(|(emblem, _)| emblem.key == key)
            .map(|(emblem, _)| {
                let mut all = entries(key, &emblem.menu);

                all.extend(where_it_shows(emblem, taskbar));
                all
            })
            .unwrap_or_default()
    }

    pub fn all(&self) -> impl Iterator<Item = (&Emblem, Option<&Picture>)> {
        self.all
            .iter()
            .map(|(emblem, picture)| (emblem, picture.as_ref()))
    }

    pub fn signs(
        &self,
        arrow: &Arrow<'_>,
        menu: Menus<Message>,
        drawn: impl Fn(&Drawing) -> Option<Picture>,
    ) -> Vec<Docked<Message>> {
        let (behind, kept) = self.either_side(arrow.taskbar);
        let has_some = !behind.is_empty() || arrow.has_own_signs_behind || arrow.is_dragging;
        let sign = |(emblem, picture): &&Pictured| {
            let picture = drawing_of(emblem)
                .and_then(|drawing| drawn(&drawing))
                .or_else(|| picture.clone());

            self.sign_of(emblem, arrow.taskbar, picture)
        };

        behind
            .iter()
            .filter(|(emblem, _)| arrow.is_unfolded || emblem.asks_to_be_seen)
            .map(sign)
            .chain(has_some.then(|| arrow.sign(menu)))
            .chain(kept.iter().map(sign))
            .collect()
    }

    pub fn behind(&self, taskbar: &Taskbar) -> Vec<(&Emblem, Option<&Picture>)> {
        self.either_side(taskbar)
            .0
            .into_iter()
            .map(|(emblem, picture)| (emblem, picture.as_ref()))
            .collect()
    }

    pub fn menu_at(&self, emblem: &Emblem, taskbar: &Taskbar) -> Menus<Message> {
        let (key, lines, source) = (emblem.key.clone(), emblem.menu.clone(), self.source.clone());
        let place = where_it_shows(emblem, taskbar);

        Rc::new(move || {
            if let Some(source) = &source {
                source.look_at_the_menu(key.clone());
            }

            entries(&key, &lines)
                .into_iter()
                .chain(place.clone())
                .collect()
        })
    }

    pub fn dragged_to(&self, taskbar: &mut Taskbar, id: &str, place: usize, is_unfolded: bool) {
        let (behind, kept) = self.either_side(taskbar);
        let others = |side: &[&Pictured]| -> Vec<String> {
            side.iter()
                .map(|(emblem, _)| emblem.id.clone())
                .filter(|other| other != id && !other.is_empty())
                .collect()
        };
        let seen: Vec<String> = behind
            .iter()
            .filter(|(emblem, _)| is_unfolded || emblem.asks_to_be_seen)
            .map(|(emblem, _)| emblem.id.clone())
            .filter(|other| other != id)
            .collect();

        let (mut behind, mut kept) = (others(&behind), others(&kept));

        let shows = if place <= seen.len() {
            let at = seen
                .get(place)
                .and_then(|next| behind.iter().position(|known| known == next))
                .unwrap_or(behind.len());

            behind.insert(at, id.to_owned());
            Shows::BehindTheArrow
        } else {
            let at = (place - seen.len() - 1).min(kept.len());

            kept.insert(at, id.to_owned());
            Shows::Always
        };
        let mut order = behind;

        order.extend(kept);

        let gone: Vec<String> = taskbar
            .icon_order
            .iter()
            .filter(|known| !order.contains(known))
            .cloned()
            .collect();

        order.extend(gone);
        taskbar.icon_order = order;
        taskbar.show(id, shows);
    }

    pub fn seen_behind(&self, taskbar: &Taskbar, is_unfolded: bool) -> usize {
        self.either_side(taskbar)
            .0
            .iter()
            .filter(|(emblem, _)| is_unfolded || emblem.asks_to_be_seen)
            .count()
    }

    fn either_side(&self, taskbar: &Taskbar) -> (Vec<&Pictured>, Vec<&Pictured>) {
        let place_of = |id: &str| {
            taskbar
                .icon_order
                .iter()
                .position(|known| known == id)
                .unwrap_or(taskbar.icon_order.len())
        };
        let mut there: Vec<&Pictured> = self
            .all
            .iter()
            .filter(|(emblem, _)| !emblem.is_hidden && taskbar.shows(&emblem.id) != Shows::Never)
            .collect();

        there.sort_by_key(|(emblem, _)| place_of(&emblem.id));

        let (mut behind, mut kept): (Vec<_>, Vec<_>) = there
            .into_iter()
            .partition(|(emblem, _)| taskbar.shows(&emblem.id) == Shows::BehindTheArrow);
        let most = taskbar
            .tray
            .icons_at_most
            .map_or(kept.len(), |most| usize::from(most).min(kept.len()));

        behind.extend(kept.split_off(most));
        (behind, kept)
    }

    fn sign_of(
        &self,
        emblem: &Emblem,
        taskbar: &Taskbar,
        picture: Option<Picture>,
    ) -> Docked<Message> {
        let menu = self.menu_at(emblem, taskbar);
        let turned = emblem.key.clone();
        let is_free = !taskbar.is_locked && !emblem.id.is_empty();
        let order = is_free.then(|| {
            let id = emblem.id.clone();

            Ordered::Taken(Rc::new(move |shuffle| {
                Message::DraggedAnIcon(id.clone(), shuffle)
            }))
        });

        let sign = Sign {
            picture,
            tone: if emblem.asks_to_be_seen {
                Tone::Warning
            } else {
                Tone::Plain
            },
            means: (!emblem.is_a_menu).then(|| Message::Emblem(Asked::Press(emblem.key.clone()))),
            menu: Some(menu),
            wheeled: Some(Rc::new(move |down| {
                Message::Emblem(Asked::Turn(turned.clone(), down))
            })),
            ..Sign::of(Icon::Window)
        };

        Docked::Small(Box::new(Small {
            key: emblem.key.clone(),
            sign,
            told: emblem.name.clone(),
            leaf: None,
            order,
        }))
    }
}

impl From<OfEmblems> for Message {
    fn from(of: OfEmblems) -> Self {
        Self::Emblems(of)
    }
}

fn token() -> Option<String> {
    vde_toolkit::said_to_a_new_program()
        .into_iter()
        .find(|(name, _)| *name == "XDG_ACTIVATION_TOKEN")
        .map(|(_, token)| token)
}

pub fn drawing_of(emblem: &Emblem) -> Option<Drawing> {
    Some(Drawing {
        name: emblem.icon.clone()?,
        folder: emblem.icons_at.clone(),
    })
}

fn where_it_shows(emblem: &Emblem, taskbar: &Taskbar) -> Option<Vec<Entry<Message>>> {
    (!emblem.id.is_empty()).then(|| vec![moved_by_its_menu(&emblem.id, taskbar.shows(&emblem.id))])
}

pub fn moved_by_its_menu(id: &str, shows: Shows) -> Entry<Message> {
    let (icon, text, then) = if shows == Shows::Always {
        (Icon::EyeShut, words::hide_an_icon(), Shows::BehindTheArrow)
    } else {
        (
            Icon::Pin,
            words::show_an_icon_on_the_taskbar(),
            Shows::Always,
        )
    };

    Entry {
        means: Message::ShowAnIcon(id.to_owned(), then),
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn entries(key: &str, lines: &[MenuLine]) -> Vec<Vec<Entry<Message>>> {
    lines
        .split(|line| line.is_a_parting)
        .map(|group| group.iter().map(|line| entry_of(key, line)).collect())
        .filter(|group: &Vec<Entry<Message>>| !group.is_empty())
        .collect()
}

fn entry_of(key: &str, line: &MenuLine) -> Entry<Message> {
    let (text, about) = if line.can_be_chosen {
        (line.text.clone(), String::new())
    } else {
        (String::new(), line.text.clone())
    };
    let has_more = !line.below.is_empty();

    Entry {
        means: Message::Emblem(if has_more {
            Asked::GoBelow(key.to_owned(), line.below.clone())
        } else {
            Asked::Choose(key.to_owned(), line.id)
        }),
        icon: match line.is_on {
            Some(true) => Icon::Check,
            _ if has_more => Icon::Right,
            _ => Icon::Blank,
        },
        text,
        about,
        chords: has_more
            .then(|| Entry::<Message>::LEADS_ON.to_owned())
            .into_iter()
            .collect(),
        marked: None,
    }
}

#[cfg(test)]
mod tests {
    use vde_status::{Emblem, MenuLine};
    use vde_toolkit::{
        Docked,
        config::{Panel as Taskbar, Shows},
        widgets::Icon,
    };

    use super::{Arrow, Asked, Shelf, entries};
    use crate::Message;

    fn emblem(id: &str) -> Emblem {
        Emblem {
            key: id.to_owned(),
            id: id.to_owned(),
            ..Emblem::default()
        }
    }

    fn shelf_of(ids: &[&str]) -> Shelf {
        let mut shelf = Shelf::of(None);

        shelf.learn(ids.iter().map(|id| emblem(id)).collect());
        shelf
    }

    fn shown(shelf: &Shelf, taskbar: &Taskbar, is_unfolded: bool) -> Vec<String> {
        let arrow = Arrow {
            taskbar,
            is_unfolded,
            edge: vde_core::Edge::Bottom,
            is_dragging: false,
            has_own_signs_behind: false,
        };

        shelf
            .signs(&arrow, std::rc::Rc::new(Vec::new), |_| None)
            .into_iter()
            .map(|docked| match docked {
                Docked::Small(small) => small.key,
                _ => String::new(),
            })
            .collect()
    }

    #[test]
    fn a_right_click_on_an_icon_opens_what_its_own_app_offers() {
        let taskbar = Taskbar::default();
        let mut shelf = Shelf::of(None);

        shelf.learn(vec![Emblem {
            menu: vec![MenuLine {
                text: "Pause syncing".to_owned(),
                can_be_chosen: true,
                ..MenuLine::default()
            }],
            ..emblem("sync")
        }]);

        let arrow = Arrow {
            taskbar: &taskbar,
            is_unfolded: false,
            edge: vde_core::Edge::Bottom,
            is_dragging: false,
            has_own_signs_behind: false,
        };
        let of_the_bar = || {
            vec![vec![crate::menus::entry(
                Icon::Settings,
                "Taskbar settings".to_owned(),
                Message::OpenTheSettings("Panel"),
            )]]
        };

        let menus: Vec<Vec<String>> = shelf
            .signs(&arrow, std::rc::Rc::new(of_the_bar), |_| None)
            .into_iter()
            .filter_map(|docked| match docked {
                Docked::Small(small) => small.sign.menu,
                _ => None,
            })
            .map(|menu| {
                menu()
                    .into_iter()
                    .flatten()
                    .map(|entry| entry.text)
                    .collect()
            })
            .collect();

        assert_eq!(menus, [["Pause syncing", "Hide icon"]]);
    }

    #[test]
    fn what_is_put_away_is_behind_the_arrow_unless_it_asks_to_be_seen() {
        let mut taskbar = Taskbar::default();

        taskbar.show("mail", Shows::BehindTheArrow);

        let mut shelf = shelf_of(&["chat"]);

        assert_eq!(shown(&shelf, &taskbar, false), ["chat"]);

        shelf.learn(vec![emblem("chat"), emblem("mail")]);

        assert_eq!(shown(&shelf, &taskbar, false), ["arrow", "chat"]);
        assert_eq!(shown(&shelf, &taskbar, true), ["mail", "arrow", "chat"]);

        shelf.learn(vec![
            emblem("chat"),
            Emblem {
                asks_to_be_seen: true,
                ..emblem("mail")
            },
        ]);

        assert_eq!(shown(&shelf, &taskbar, false), ["mail", "arrow", "chat"]);
    }

    #[test]
    fn icons_beyond_the_most_that_are_wished_for_go_behind_the_arrow() {
        let mut taskbar = Taskbar::default();
        let shelf = shelf_of(&["chat", "sync", "mail", "music"]);

        taskbar.icon_order = ["chat", "sync", "mail", "music"].map(str::to_owned).into();

        assert_eq!(
            shown(&shelf, &taskbar, false),
            ["chat", "sync", "mail", "music"]
        );

        taskbar.tray.icons_at_most = Some(2);

        assert_eq!(shown(&shelf, &taskbar, false), ["arrow", "chat", "sync"]);
        assert_eq!(
            shown(&shelf, &taskbar, true),
            ["mail", "music", "arrow", "chat", "sync"]
        );

        taskbar.puts_the_icon_first("music");

        assert_eq!(shown(&shelf, &taskbar, false), ["arrow", "music", "chat"]);
    }

    #[test]
    fn the_menu_of_an_icon_hides_it_and_brings_it_back_to_the_taskbar() {
        let mut taskbar = Taskbar::default();
        let shelf = shelf_of(&["sync"]);

        taskbar.show("sync", Shows::Always);

        for (text, then) in [
            ("Hide icon", Shows::BehindTheArrow),
            ("Show on taskbar", Shows::Always),
        ] {
            let menu = shelf.menu_of(shelf.all().next().unwrap().0.key.as_str(), &taskbar);
            let entry = menu.last().unwrap().last().unwrap().clone();

            let Message::ShowAnIcon(id, shows) = entry.means else {
                panic!("{:?}", entry.text);
            };

            assert_eq!((entry.text.as_str(), shows), (text, then));

            taskbar.show(&id, shows);
        }

        assert_eq!(shown(&shelf, &taskbar, false), ["sync"]);
    }

    #[test]
    fn what_is_never_shown_is_not_even_when_it_asks_and_takes_no_arrow() {
        let mut taskbar = Taskbar::default();
        let mut shelf = Shelf::of(None);

        taskbar.show("mail", Shows::Never);
        shelf.learn(vec![Emblem {
            asks_to_be_seen: true,
            ..emblem("mail")
        }]);

        assert!(shown(&shelf, &taskbar, true).is_empty());
    }

    #[test]
    fn an_icon_is_dragged_behind_the_arrow_out_of_it_and_among_the_others() {
        let shelf = shelf_of(&["chat", "sync", "music"]);
        let mut taskbar = Taskbar {
            put_away: Vec::new(),
            ..Taskbar::default()
        };

        shelf.dragged_to(&mut taskbar, "sync", 0, false);

        assert_eq!(taskbar.put_away, ["sync"]);
        assert_eq!(
            shown(&shelf, &taskbar, true),
            ["sync", "arrow", "chat", "music"]
        );

        shelf.dragged_to(&mut taskbar, "music", 0, true);

        assert_eq!(
            shown(&shelf, &taskbar, true),
            ["music", "sync", "arrow", "chat"]
        );

        shelf.dragged_to(&mut taskbar, "sync", 3, true);

        assert_eq!(taskbar.put_away, ["music"]);
        assert_eq!(
            shown(&shelf, &taskbar, true),
            ["music", "arrow", "chat", "sync"]
        );

        shelf.dragged_to(&mut taskbar, "sync", 2, true);

        assert_eq!(
            shown(&shelf, &taskbar, true),
            ["music", "arrow", "sync", "chat"]
        );
        assert_eq!(taskbar.icon_order, ["music", "sync", "chat"]);
    }

    #[test]
    fn the_order_of_a_program_that_is_not_running_is_kept() {
        let shelf = shelf_of(&["chat", "sync"]);
        let mut taskbar = Taskbar {
            icon_order: vec!["gone".to_owned(), "sync".to_owned(), "chat".to_owned()],
            ..Taskbar::default()
        };

        assert_eq!(shown(&shelf, &taskbar, false), ["sync", "chat"]);

        shelf.dragged_to(&mut taskbar, "chat", 1, false);

        assert_eq!(taskbar.icon_order, ["chat", "sync", "gone"]);
    }

    #[test]
    fn a_menu_of_a_program_is_parted_marked_and_goes_on_below() {
        let line = |id: i32, text: &str| MenuLine {
            id,
            text: text.to_owned(),
            can_be_chosen: true,
            ..MenuLine::default()
        };
        let lines = [
            MenuLine {
                can_be_chosen: false,
                ..line(1, "Joined")
            },
            MenuLine {
                is_a_parting: true,
                ..line(2, "")
            },
            MenuLine {
                is_on: Some(true),
                ..line(3, "Stay quiet")
            },
            MenuLine {
                below: vec![line(5, "Italy")],
                ..line(4, "Exit nodes")
            },
        ];
        let menu = entries("mail", &lines);
        let shown: Vec<Vec<(Icon, &str, &str)>> = menu
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|entry| (entry.icon, entry.text.as_str(), entry.about.as_str()))
                    .collect()
            })
            .collect();

        assert_eq!(
            shown,
            [
                vec![(Icon::Blank, "", "Joined")],
                vec![
                    (Icon::Check, "Stay quiet", ""),
                    (Icon::Right, "Exit nodes", "")
                ]
            ]
        );
        assert!(matches!(
            &menu[1][0].means,
            Message::Emblem(Asked::Choose(key, 3)) if key == "mail"
        ));
        assert!(matches!(
            &menu[1][1].means,
            Message::Emblem(Asked::GoBelow(_, below)) if below[0].id == 5
        ));
    }
}
