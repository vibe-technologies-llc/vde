use std::{collections::HashMap, rc::Rc, time::Instant};

use vde_core::Modifiers;
use vde_status::Sound;
use vde_taskbar::{
    Own, clock, icon_of_an_own, name_of as name_of_an_item, name_of_an_own, own_tile, pressed,
    shows_the_title_of,
};
use vde_toolkit::{
    DeskTile, Desktops, Dock, Docked, Half, Knob, Menus, OnAMap, Ordered, Shuffle, Sign, Small,
    Tile, Told, Tone, Turned,
    config::{
        Console, Layout, OwnSign, Page, Panel as Taskbar, Part, Settings, Shows,
        taskbar::{DesksLook, MiddleClick},
    },
    wayland::{Desks, OpenWindow, StuckKeys},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    Message, Panel,
    emblems::Arrow,
    faces::{Drawing, Known},
    is_upright,
    menus::{Menu, NamedDesks, entry, menu_of, menu_of_an_item},
    missed, name_of,
    playing::music,
    stacks::Stack,
    start,
    staying_lit::{self, BY_THE_PERSON},
    thickness_of, title_of, words,
};

impl Panel {
    pub fn bar(&self) -> Dock<Message> {
        let menu = self.what_the_bar_offers();
        let parts = self
            .settings
            .panel
            .items()
            .into_iter()
            .flat_map(|part| self.item(part, &menu))
            .collect();

        Dock {
            thick: thickness_of(&self.settings) as f32,
            edge: self.settings.panel.edge,
            parts,
        }
    }

    fn item(&self, part: Part, of_the_bar: &Rc<Menu>) -> Vec<Docked<Message>> {
        let menu = || menu_of_an_item(part, of_the_bar);

        match part {
            Part::Start => vec![Docked::Knob(Knob {
                icon: Icon::Start,
                told: words::start_menu().to_owned(),
                leaf: start::NAME,
                menu: Some(menu()),
            })],

            Part::Desks => self.pager(menu()).into_iter().collect(),
            Part::Windows => self.tiles(),
            Part::Space | Part::SecondSpace | Part::Spacer(_) => vec![Docked::Space],
            Part::Line | Part::Separator(_) => vec![Docked::Parting],
            Part::Search => vec![pressed(
                part,
                "search",
                common::search(),
                Message::Search,
                Some(menu()),
            )],

            Part::ShowTheDesktop => vec![pressed(
                part,
                "show the desktop",
                words::show_the_desktop(),
                Message::ShowTheDesktop,
                Some(menu()),
            )],

            Part::AllWindows => vec![pressed(
                part,
                "all windows",
                words::show_all_windows(),
                Message::ShowAllWindows,
                Some(menu()),
            )],

            Part::StaysLit => vec![stays_lit(menu())],
            Part::Keyboard => self.keyboard(&menu()).into_iter().collect(),
            Part::Clipboard => self.clipboard(menu()).into_iter().collect(),

            Part::Progress => self
                .at_work
                .item(self.settings.panel.progress_look, menu())
                .into_iter()
                .collect(),

            Part::Player => self.music(menu()).into_iter().collect(),
            Part::Signs => self.tray(menu()),
            Part::Status => vec![Docked::Half(Box::new(self.status_signs(menu())))],

            Part::Day | Part::Time => {
                vec![Docked::Half(Box::new(self.clock_and_what_waits(menu())))]
            }

            Part::Own(number) => self.own_item(number, menu()).into_iter().collect(),
        }
    }

    pub fn taskbar(&self) -> &Taskbar {
        self.dragged
            .as_ref()
            .map_or(&self.settings.panel, |dragged| &dragged.taskbar)
    }

    pub fn arrow(&self) -> Arrow<'_> {
        let taskbar = self.taskbar();

        Arrow {
            taskbar,
            is_unfolded: self.is_unfolded,
            edge: self.settings.panel.edge,
            is_dragging: self.dragged.is_some(),
            has_own_signs_behind: !self.own_signs_behind().is_empty(),
        }
    }

    pub fn own_signs_behind(&self) -> Vec<OwnSign> {
        let taskbar = self.taskbar();

        OwnSign::ALL
            .into_iter()
            .filter(|sign| taskbar.shows(sign.id()) == Shows::BehindTheArrow)
            .filter(|sign| self.has_the_sign(*sign))
            .collect()
    }

    fn is_dragging(&self, sign: OwnSign) -> bool {
        self.dragged
            .as_ref()
            .is_some_and(|dragged| dragged.id == sign.id())
    }

    pub fn has_the_sign(&self, sign: OwnSign) -> bool {
        let parts = self.settings.panel.items();
        let has = |part| parts.contains(&part);

        match sign {
            OwnSign::Music => has(Part::Player) && self.quick.in_the_bar(&self.playing).is_some(),
            OwnSign::Clipboard => has(Part::Clipboard),
            OwnSign::Drives => has(Part::Signs) && self.plugged.is_there(),

            OwnSign::Microphone => {
                has(Part::Status) && self.status.sign_of_the_listener().is_some()
            }

            OwnSign::LitScreen => has(Part::Status) && self.what_keeps_the_screens_lit().is_some(),

            OwnSign::Bluetooth => has(Part::Status) && self.teeth.sign::<Message>().is_some(),
            OwnSign::Network => has(Part::Status) && self.status.network().is_some(),
            OwnSign::Power => has(Part::Status) && self.status.has_a_sign_of_power(),

            OwnSign::Sound => {
                has(Part::Status) && self.status.sound().and_then(Sound::output).is_some()
            }

            OwnSign::Notifications => {
                has(Part::Time) && !self.basket.signs(self.keeps_quiet()).is_empty()
            }
        }
    }

    fn tray(&self, menu: Menus<Message>) -> Vec<Docked<Message>> {
        let arrow = self.arrow();
        let signs = [self.what_is_filmed(), self.what_is_plugged_in(&menu)];
        let alerts = self
            .filming
            .signs(Instant::now())
            .into_iter()
            .chain(signs.into_iter().flatten())
            .chain(what_sticks(self.stuck, is_upright(&self.settings)))
            .map(|small| Docked::Small(Box::new(small)));
        let icons = self.shelf.signs(&arrow, menu.clone(), |drawing| {
            self.faces.as_ref()?.drawn(drawing)
        });

        alerts.chain(icons).collect()
    }

    fn keyboard(&self, menu: &Menus<Message>) -> Option<Docked<Message>> {
        (layouts_of(&self.settings).len() > 1).then(|| keyboard(&self.settings, self.layout, menu))
    }

    fn clipboard(&self, menu: Menus<Message>) -> Option<Docked<Message>> {
        let arrow = self.arrow();
        let has_a_tray = self.settings.panel.items().contains(&Part::Signs);

        if !has_a_tray && self.is_dragging(OwnSign::Clipboard) {
            return Some(arrow.sign(menu));
        }

        let is_shown = arrow.shows(OwnSign::Clipboard.id(), !has_a_tray);

        is_shown.then(|| {
            let sign = Sign {
                tone: Tone::Plain,
                means: Some(Message::ShowWhatWasCopied),
                menu: Some(menu),
                ..Sign::of(Icon::Paste)
            };

            Docked::Small(Box::new(Small {
                key: "clipboard".to_owned(),
                sign,
                told: words::what_you_copied().to_owned(),
                leaf: None,
                order: arrow.carries(OwnSign::Clipboard).map(Ordered::Apart),
            }))
        })
    }

    fn music(&self, menu: Menus<Message>) -> Option<Docked<Message>> {
        let arrow = self.arrow();
        let playing = self
            .quick
            .in_the_bar(&self.playing)
            .filter(|_| arrow.shows(OwnSign::Music.id(), false))?;
        let music = music(playing, &self.settings.panel.player, self.faces.as_ref());

        Some(Docked::Music(Box::new(vde_toolkit::Music {
            carried: arrow.carries(OwnSign::Music),
            menu: Some(menu),
            ..music
        })))
    }

    pub fn status_signs(&self, menu: Menus<Message>) -> Half<Message> {
        let arrow = self.arrow();

        Half {
            key: "status".to_owned(),
            leaf: crate::quick::NAME,
            parts: self.status.signs(
                self.teeth.sign(),
                self.what_keeps_the_screens_lit(),
                self.settings.panel.tray.tells_the_battery,
                |sign, asks| arrow.shows(sign.id(), asks),
                |sign, told| arrow.told(sign, told),
            ),
            menu: Some(menu),
        }
    }

    pub fn clock_and_what_waits(&self, menu: Menus<Message>) -> Half<Message> {
        let arrow = self.arrow();
        let waiting = self.basket.signs(self.keeps_quiet());
        let has_missed = waiting
            .iter()
            .any(|told| matches!(told, Told::Count { .. }));

        let is_shown = arrow.shows(
            OwnSign::Notifications.id(),
            has_missed && !self.keeps_quiet(),
        );
        let waiting = waiting
            .into_iter()
            .filter(|_| is_shown)
            .enumerate()
            .map(|(place, told)| match place {
                0 => arrow.told(OwnSign::Notifications, told),
                _ => told,
            });

        Half {
            key: "clock".to_owned(),
            leaf: missed::NAME,
            parts: std::iter::once(Told::Lines(Box::new(clock(
                &self.settings.panel,
                &self.dates,
                &self.now,
            ))))
            .chain(waiting)
            .collect(),
            menu: Some(menu),
        }
    }

    pub fn named_desks(&self) -> NamedDesks {
        NamedDesks {
            count: self.desks.count,
            names: Rc::clone(&self.names_of_desks),
        }
    }

    pub fn pager(&self, menu: Menus<Message>) -> Option<Docked<Message>> {
        let Desks {
            count,
            shown,
            asking,
            ..
        } = self.desks;

        let desks = (1..=count).map(|number| DeskTile {
            name: number.to_string(),
            windows: self.on_the_map_of(number),
            is_shown: number == shown,
            asks_to_be_seen: asking & 1_u32.unbounded_shl(number - 1) != 0,
            means: Message::Show(number),
        });

        (count > 1).then(|| {
            Docked::Desks(Box::new(Desktops {
                all: desks.collect(),
                are_maps: self.settings.panel.desks_look == DesksLook::Maps,
                menu: Some(menu),
            }))
        })
    }

    fn on_the_map_of(&self, desk: u32) -> Vec<OnAMap> {
        const WHOLE: f32 = 1000.0;

        let screen = &self.desks.screen;
        let is_there = |window: &&OpenWindow| {
            !window.is_minimized
                && window.desk.is_none_or(|on| on == desk)
                && (screen.is_empty() || window.screen == *screen)
        };
        let mut all: Vec<&OpenWindow> = self.open.iter().filter(is_there).collect();

        all.sort_by_key(|window| window.is_active);
        all.into_iter()
            .filter_map(|window| {
                let lies = window.lies?;
                let share = |length: i32| length as f32 / WHOLE;

                Some(OnAMap {
                    left: share(lies.origin.x),
                    top: share(lies.origin.y),
                    wide: share(lies.size.width),
                    tall: share(lies.size.height),
                    is_active: window.is_active,
                })
            })
            .collect()
    }

    pub fn tiles(&self) -> Vec<Docked<Message>> {
        let mut seen: HashMap<String, usize> = HashMap::new();

        self.stacks()
            .iter()
            .map(|stack| {
                let next = seen.entry(stack.program.clone()).or_default();
                let nth = std::mem::replace(next, *next + 1);

                Docked::Program(Box::new(self.tile_of(stack, nth)))
            })
            .collect()
    }

    fn tile_of(&self, stack: &Stack<OpenWindow>, nth: usize) -> Tile<Message> {
        let taskbar = &self.settings.panel;
        let known = self.known(stack);
        let entry = &known.entry;
        let windows = &stack.windows;
        let program = stack.program.clone();

        let own = taskbar.own_apps.get(&program);

        let means = match (windows.as_slice(), entry) {
            ([], Some(program)) => Some(Message::Begin(Box::new(program.clone()))),
            ([window], _) => Some(Message::Pressed(window.clone())),
            _ => None,
        };
        let tally = entry
            .as_ref()
            .and_then(|entry| self.tallies.get(&entry.id))
            .copied()
            .unwrap_or_default();
        let is_beginning = windows.is_empty()
            && entry
                .as_ref()
                .is_some_and(|entry| self.beginning.contains(&entry.id));

        let is_free = !taskbar.is_locked && !program.is_empty();
        let shuffled = is_free.then(|| {
            let program = program.clone();
            let said: Turned<Message, Shuffle> =
                Rc::new(move |shuffle| Message::Shuffled(program.clone(), nth, shuffle));

            said
        });

        let identifiers: Vec<String> = windows
            .iter()
            .map(|window| window.identifier.clone())
            .collect();

        let is_chosen = windows.iter().any(|window| window.is_active);
        let in_front = windows
            .iter()
            .find(|window| window.is_active)
            .or(windows.first());
        let named = own.and_then(|own| own.name.clone());
        let name = name_of(stack, &known);

        let title = named
            .clone()
            .or_else(|| in_front.map(|window| title_of(window).to_owned()))
            .unwrap_or_else(|| name.clone());
        let has_a_badge = own
            .and_then(|own| own.has_a_badge)
            .unwrap_or(taskbar.apps.has_badges);

        Tile {
            key: format!("{program}\n{nth}"),
            name: named.filter(|_| windows.len() != 1).unwrap_or(name),
            title,
            shows_its_name: !windows.is_empty()
                && !is_upright(&self.settings)
                && shows_the_title_of(taskbar, &program, is_chosen),
            icon: if self.is_awaited(stack) {
                Icon::Blank
            } else {
                Icon::Window
            },
            picture: own
                .and_then(|own| self.drawn_as(own.icon.as_deref()?))
                .or_else(|| self.picture_of(stack, &known)),
            peek: self.peek_at(&identifiers),
            windows: identifiers,
            is_chosen,
            is_put_away: !windows.is_empty() && windows.iter().all(|window| window.is_minimized),
            is_beginning,
            asks_to_be_seen: tally.is_urgent || windows.iter().any(|window| window.asks_to_be_seen),
            is_hung: windows.iter().any(|window| window.is_hung),
            count: tally.count.filter(|_| has_a_badge),
            percent: tally.percent.filter(|_| taskbar.apps.shows_progress),
            means,
            another: self.middle_click_of(stack, entry.as_ref()),
            menu: Some(menu_of(stack.clone(), entry.clone(), self.named_desks())),
            shuffled,
        }
    }

    fn middle_click_of(
        &self,
        stack: &Stack<OpenWindow>,
        entry: Option<&vde_programs::Entry>,
    ) -> Option<Message> {
        let taskbar = &self.settings.panel;
        let does = taskbar
            .own_apps
            .get(&stack.program)
            .and_then(|own| own.middle_click)
            .unwrap_or(taskbar.apps.middle_click);
        let windows = || (!stack.windows.is_empty()).then(|| stack.windows.clone());

        match does {
            MiddleClick::NewWindow => entry.map(|entry| Message::Begin(Box::new(entry.clone()))),
            MiddleClick::Close => windows().map(Message::Close),
            MiddleClick::Minimize => windows().map(Message::PutAway),
            MiddleClick::Nothing => None,
        }
    }

    pub fn drawn_as(&self, icon: &str) -> Option<vde_core::Picture> {
        self.faces.as_ref()?.drawn(&drawing_named(icon))
    }

    fn own_item(&self, number: u8, menu: Menus<Message>) -> Option<Docked<Message>> {
        let item = self.settings.panel.own_item(number)?;
        let known = self.faces.as_ref().and_then(|faces| faces.of(&item.opens));
        let own = Own {
            name: name_of_an_own(item, known.and_then(Known::name)),
            picture: self
                .drawn_as(icon_of_an_own(item))
                .or_else(|| known.and_then(|known| known.picture.clone())),
            means: if item.is_a_folder {
                Message::OpenTheFile(item.opens.clone().into())
            } else {
                Message::Run(item.opens.clone())
            },
            menu: Some(menu),
        };

        Some(own_tile(item, is_upright(&self.settings), own))
    }

    pub fn own_drawings(&self) -> Vec<Drawing> {
        let taskbar = &self.settings.panel;
        let of_apps = taskbar
            .own_apps
            .values()
            .filter_map(|own| own.icon.as_deref());

        taskbar
            .own
            .iter()
            .map(icon_of_an_own)
            .chain(of_apps)
            .filter(|icon| !icon.is_empty())
            .map(drawing_named)
            .collect()
    }

    fn what_is_filmed(&self) -> Option<Small<Message>> {
        let are_told_apart = self.filming.are_told_apart();
        let films = if are_told_apart { 0 } else { self.films };
        let (icon, told) = who_is_there(films, self.remotes, self.is_sent_elsewhere)?;
        let text = if self.is_sent_elsewhere {
            words::keys_elsewhere().to_owned()
        } else {
            String::new()
        };

        Some(Small {
            key: "filmed".to_owned(),
            sign: Sign {
                tone: Tone::Danger,
                text,
                means: Some(if are_told_apart {
                    Message::StopTheRemotes
                } else {
                    Message::StopWhatIsShared
                }),
                ..Sign::of(icon)
            },
            told: told.to_owned(),
            leaf: None,
            order: None,
        })
    }

    fn what_is_plugged_in(&self, menu: &Menus<Message>) -> Option<Small<Message>> {
        let is_awaited =
            self.plugged.is_letting_go() || self.open_leaf == Some(crate::plugged::NAME);

        let arrow = self.arrow();
        let sign = self
            .plugged
            .sign()
            .filter(|_| arrow.shows(OwnSign::Drives.id(), is_awaited))?;

        Some(Small {
            order: arrow.carries(OwnSign::Drives).map(Ordered::Apart),
            sign: Sign {
                menu: Some(Rc::clone(menu)),
                ..sign.sign
            },
            ..sign
        })
    }

    pub fn what_keeps_the_screens_lit(&self) -> Option<(Sign<Message>, String)> {
        let program = self.kept_lit_by.as_deref()?;
        let has_its_button = self.settings.panel.items().contains(&Part::StaysLit);

        if program == BY_THE_PERSON && has_its_button {
            return None;
        }

        let known = self.faces.as_ref().and_then(|faces| faces.of(program));

        let name = known.and_then(Known::name).unwrap_or(program);

        Some((
            Sign {
                tone: Tone::Faint,
                ..Sign::of(Icon::Sun)
            },
            if program == BY_THE_PERSON {
                words::you_keep_it_lit().to_owned()
            } else {
                words::keeps_lit(name)
            },
        ))
    }
}

fn stays_lit(menu: Menus<Message>) -> Docked<Message> {
    let is_on = staying_lit::is_on();

    Docked::Small(Box::new(Small {
        key: "stays lit".to_owned(),
        sign: Sign {
            tone: if is_on { Tone::Accent } else { Tone::Plain },
            means: Some(Message::StayLit(!is_on)),
            menu: Some(menu),
            ..Sign::of(Icon::Sun)
        },
        told: if is_on {
            words::you_keep_it_lit().to_owned()
        } else {
            words::part_stays_lit().to_owned()
        },
        leaf: None,
        order: None,
    }))
}

fn keyboard(settings: &Settings, used: u32, of_the_item: &Menus<Message>) -> Docked<Message> {
    let layouts = layouts_of(settings);
    let at = (used as usize).min(layouts.len().saturating_sub(1));

    let shown = layouts
        .get(at)
        .map_or_else(|| "US".to_owned(), |(layout, _)| layout.to_uppercase());

    let next = (layouts.len() > 1).then(|| Message::UseLayout(((at + 1) % layouts.len()) as u32));
    let of_the_item = Rc::clone(of_the_item);
    let menu: Menus<Message> = Rc::new(move || {
        let known = Layout::all();
        let offered = layouts
            .iter()
            .enumerate()
            .map(|(place, (layout, variant))| {
                let name = known
                    .iter()
                    .find(|known| known.layout == *layout && known.variant == *variant)
                    .map_or_else(|| layout.to_uppercase(), |known| known.name.clone());
                let icon = if place == at {
                    Icon::Check
                } else {
                    Icon::Blank
                };

                entry(icon, name, Message::UseLayout(place as u32))
            });
        let more = entry(
            Icon::Settings,
            words::keyboard_settings().to_owned(),
            Message::OpenTheSettings(Page::Keyboard.id()),
        );

        [offered.collect(), vec![more]]
            .into_iter()
            .chain(of_the_item())
            .collect()
    });

    Docked::Small(Box::new(Small {
        key: "keyboard".to_owned(),
        sign: Sign {
            tone: Tone::Plain,
            text: shown,
            means: Some(next.unwrap_or(Message::OpenTheSettings(Page::Keyboard.id()))),
            menu: Some(menu),
            ..Sign::of(Icon::Blank)
        },
        told: name_of_an_item(Part::Keyboard).to_owned(),
        leaf: None,
        order: None,
    }))
}

fn layouts_of(settings: &Settings) -> Vec<(String, String)> {
    let own = settings.keyboard.layouts();

    if own.is_empty() {
        Console::here().layouts()
    } else {
        own
    }
}

fn drawing_named(icon: &str) -> Drawing {
    Drawing {
        name: icon.to_owned(),
        folder: None,
    }
}

fn who_is_there(films: u32, remotes: u32, is_sent_elsewhere: bool) -> Option<(Icon, &'static str)> {
    if is_sent_elsewhere {
        return Some((Icon::Mouse, words::sent_elsewhere()));
    }

    match (films > 0, remotes > 0) {
        (false, false) => None,
        (true, false) => Some((Icon::Film, words::being_filmed())),
        (false, true) => Some((Icon::Mouse, words::being_controlled())),
        (true, true) => Some((Icon::Mouse, words::being_filmed_and_controlled())),
    }
}

fn what_sticks(stuck: StuckKeys, is_upright: bool) -> Vec<Small<Message>> {
    let kinds = [
        (false, Icon::Keys, names_of(stuck.once)),
        (true, Icon::Lock, names_of(stuck.until_struck_again)),
    ];

    kinds
        .into_iter()
        .filter(|(.., names)| !names.is_empty())
        .flat_map(|(is_locked, icon, names)| {
            if is_upright {
                names
                    .into_iter()
                    .map(|name| a_stuck_key(is_locked, Icon::Blank, name.to_owned()))
                    .collect()
            } else {
                vec![a_stuck_key(is_locked, icon, names.join("+"))]
            }
        })
        .collect()
}

fn a_stuck_key(is_locked: bool, icon: Icon, keys: String) -> Small<Message> {
    let told = if is_locked {
        words::sticks_locked(&keys)
    } else {
        words::sticks_once(&keys)
    };
    let key = if icon == Icon::Blank {
        format!("sticks {keys}")
    } else {
        format!("sticks {is_locked}")
    };

    Small {
        key,
        sign: Sign {
            tone: if is_locked { Tone::Accent } else { Tone::Plain },
            text: keys,
            means: Some(Message::OpenTheSettings(Page::Ease.id())),
            ..Sign::of(icon)
        },
        told,
        leaf: None,
        order: None,
    }
}

fn names_of(modifiers: Modifiers) -> Vec<&'static str> {
    const NAMES: [(Modifiers, &str); 4] = [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::SUPER, "Super"),
    ];

    NAMES
        .into_iter()
        .filter(|(modifier, _)| modifiers.has(*modifier))
        .map(|(_, name)| name)
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_core::Modifiers;
    use vde_toolkit::{wayland::StuckKeys, widgets::Icon};

    use super::{what_sticks, who_is_there};
    use crate::words;

    #[test]
    fn a_key_that_sticks_is_shown_and_one_that_is_locked_has_a_lock_before_it() {
        let shown = |stuck, is_upright| -> Vec<(Icon, String)> {
            what_sticks(stuck, is_upright)
                .into_iter()
                .map(|small| (small.sign.icon, small.sign.text))
                .collect()
        };
        let stuck = StuckKeys {
            once: Modifiers::SHIFT | Modifiers::CONTROL,
            until_struck_again: Modifiers::SUPER,
        };

        assert_eq!(shown(StuckKeys::default(), false), []);
        assert_eq!(
            shown(stuck, false),
            [
                (Icon::Keys, "Ctrl+Shift".to_owned()),
                (Icon::Lock, "Super".to_owned()),
            ]
        );
        assert_eq!(
            shown(stuck, true),
            ["Ctrl", "Shift", "Super"].map(|name| (Icon::Blank, name.to_owned()))
        );
    }

    #[test]
    fn the_mark_says_whether_somebody_sees_the_screen_or_also_controls_it() {
        assert_eq!(who_is_there(0, 0, false), None);
        assert_eq!(
            who_is_there(1, 0, false),
            Some((Icon::Film, words::being_filmed()))
        );
        assert_eq!(
            who_is_there(0, 1, false),
            Some((Icon::Mouse, words::being_controlled()))
        );
        assert_eq!(
            who_is_there(2, 1, false),
            Some((Icon::Mouse, words::being_filmed_and_controlled()))
        );
        assert_eq!(
            who_is_there(1, 1, true),
            Some((Icon::Mouse, words::sent_elsewhere()))
        );
    }
}
