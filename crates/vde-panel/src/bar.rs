use std::{collections::HashMap, rc::Rc, time::Instant};

use vde_core::Modifiers;
use vde_status::Sound;
use vde_toolkit::{
    DeskTile, Dock, Docked, Half, Knob, Menus, Music, Ordered, Shuffle, Sign, Small, Tile, Told,
    Tone, Turned,
    config::{Buttons, Console, Layout, OwnSign, Page, Panel as Taskbar, Part, Settings, Shows},
    wayland::{Desks, OpenWindow, StuckKeys},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    Message, Panel,
    emblems::Arrow,
    faces::Known,
    is_upright,
    menus::{entry, menu_of},
    missed, name_of,
    playing::music,
    stacks::Stack,
    start,
    staying_lit::{self, BY_THE_PERSON},
    thickness_of, words,
};

impl Panel {
    pub fn bar(&self) -> Dock<Message> {
        let parts = &self.settings.panel.parts;
        let mut docked: Vec<Docked<Message>> = Vec::new();
        let mut place = 0;

        while let Some(part) = parts.get(place) {
            let following = &parts[place + 1..];

            match part {
                Part::Start => docked.push(Docked::Knob(Knob {
                    icon: Icon::Start,
                    told: words::programs().to_owned(),
                    leaf: start::NAME,
                })),

                Part::Desks => docked.extend(self.pager()),

                Part::Windows => {
                    let tiles = self.tiles();

                    let is_beside_a_knob =
                        matches!(docked.last(), Some(Docked::Knob(_) | Docked::Desks(_)));

                    if is_beside_a_knob && !tiles.is_empty() {
                        docked.push(Docked::Parting);
                    }

                    docked.extend(tiles);
                }

                Part::Space | Part::SecondSpace => docked.push(Docked::Space),
                Part::Line => docked.push(Docked::Parting),
                Part::Search => docked.push(search()),
                Part::ShowTheDesktop => docked.push(show_the_desktop()),
                Part::AllWindows => docked.push(all_windows()),
                Part::StaysLit => docked.push(stays_lit()),

                Part::Keyboard | Part::Clipboard if stands_among_the_signs(following) => {}

                Part::Keyboard => docked.extend(self.keyboard()),

                Part::Clipboard => {
                    let arrow = self.arrow();
                    let is_behind =
                        arrow.taskbar.shows(OwnSign::Clipboard.id()) == Shows::BehindTheArrow;
                    let has_its_own_arrow = !parts.contains(&Part::Signs)
                        && (is_behind || self.is_dragging(OwnSign::Clipboard));

                    docked.extend(has_its_own_arrow.then(|| arrow.sign()));
                    docked.extend(clipboard_behind(&arrow));
                }

                Part::Signs => {
                    let clocks = how_many_clocks(following);
                    let clock = self.clock(&following[..clocks]);
                    let arrow = self.arrow();
                    let among = parts[..place]
                        .iter()
                        .rposition(|part| !is_a_small_one(*part))
                        .map_or(0, |last| last + 1);

                    docked.extend(self.alerts());
                    docked.extend(
                        self.shelf
                            .signs(&arrow, |drawing| self.faces.as_ref()?.drawn(drawing)),
                    );

                    for part in &parts[among..place] {
                        docked.extend(match part {
                            Part::Keyboard => self.keyboard(),
                            _ => clipboard_behind(&arrow),
                        });
                    }

                    docked.extend(self.music());
                    docked.push(Docked::Halves(self.halves(clock)));
                    place += clocks;
                }

                Part::Day | Part::Time => {
                    let clocks = how_many_clocks(&parts[place..]);

                    if let Some(clock) = self.clock(&parts[place..place + clocks]) {
                        docked.push(Docked::Halves(vec![Half {
                            leaf: missed::NAME,
                            parts: vec![clock],
                        }]));
                    }

                    place += clocks - 1;
                }
            }

            place += 1;
        }

        Dock {
            thick: thickness_of(&self.settings) as f32,
            edge: self.settings.panel.edge,
            parts: docked,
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
            is_upright: is_upright(&self.settings),
            is_dragging: self.dragged.is_some(),
            has_own_signs_behind: OwnSign::ALL.into_iter().any(|sign| {
                taskbar.shows(sign.id()) == Shows::BehindTheArrow && self.has_the_sign(sign)
            }),
        }
    }

    fn is_dragging(&self, sign: OwnSign) -> bool {
        self.dragged
            .as_ref()
            .is_some_and(|dragged| dragged.id == sign.id())
    }

    pub fn has_the_sign(&self, sign: OwnSign) -> bool {
        let parts = &self.settings.panel.parts;
        let has_signs = parts.contains(&Part::Signs);

        match sign {
            OwnSign::Music => has_signs && self.quick.in_the_bar(&self.playing).is_some(),
            OwnSign::Clipboard => parts.contains(&Part::Clipboard),
            OwnSign::Microphone => has_signs && self.status.sign_of_the_listener().is_some(),
            OwnSign::LitScreen => has_signs && self.what_keeps_the_screens_lit().is_some(),
            OwnSign::Bluetooth => has_signs && self.teeth.sign::<Message>().is_some(),
            OwnSign::Network => has_signs && self.status.network().is_some(),
            OwnSign::Sound => has_signs && self.status.sound().and_then(Sound::output).is_some(),
            OwnSign::Drives => has_signs && self.plugged.is_there(),
            OwnSign::Power => has_signs && self.status.has_a_sign_of_power(),

            OwnSign::Notifications => {
                has_signs && !self.basket.signs(self.keeps_quiet()).is_empty()
            }
        }
    }

    fn alerts(&self) -> impl Iterator<Item = Docked<Message>> {
        let signs = [
            self.what_is_filmed(),
            self.at_work.sign(),
            self.what_is_plugged_in(),
        ];

        self.filming
            .signs(Instant::now())
            .into_iter()
            .chain(signs.into_iter().flatten())
            .chain(what_sticks(self.stuck, is_upright(&self.settings)))
            .map(|small| Docked::Small(Box::new(small)))
    }

    fn keyboard(&self) -> Option<Docked<Message>> {
        (layouts_of(&self.settings).len() > 1).then(|| keyboard(&self.settings, self.layout))
    }

    fn music(&self) -> Option<Docked<Message>> {
        let arrow = self.arrow();
        let playing = self
            .quick
            .in_the_bar(&self.playing)
            .filter(|_| !is_upright(&self.settings))
            .filter(|_| arrow.shows(OwnSign::Music.id(), false))?;

        Some(Docked::Music(Box::new(Music {
            carried: arrow.carries(OwnSign::Music),
            ..music(playing, self.faces.as_ref())
        })))
    }

    pub fn halves(&self, clock: Option<Told<Message>>) -> Vec<Half<Message>> {
        let arrow = self.arrow();
        let status = Half {
            leaf: crate::quick::NAME,
            parts: self.status.signs(
                self.teeth.sign(),
                self.what_keeps_the_screens_lit(),
                |sign, asks| arrow.shows(sign.id(), asks),
                |sign, told| arrow.told(sign, told),
            ),
        };

        let waiting = self.basket.signs(self.keeps_quiet());
        let has_missed = waiting
            .iter()
            .any(|told| matches!(told, Told::Count { .. }));

        let waiting = waiting.into_iter().filter(|_| {
            arrow.shows(
                OwnSign::Notifications.id(),
                has_missed && !self.keeps_quiet(),
            )
        });
        let waiting = waiting.map(|told| match told {
            Told::Sign(..) => arrow.told(OwnSign::Notifications, told),
            _ => told,
        });
        let told: Vec<Told<Message>> = waiting.chain(clock).collect();
        let clock = (!told.is_empty()).then_some(Half {
            leaf: missed::NAME,
            parts: told,
        });

        [Some(status), clock].into_iter().flatten().collect()
    }

    pub fn clock(&self, of: &[Part]) -> Option<Told<Message>> {
        const ROOM_FOR_TWO_LINES: u32 = 46;

        let is_upright = is_upright(&self.settings);

        if is_upright && of.contains(&Part::Time) {
            return Some(self.upright_clock());
        }

        if is_upright && of.contains(&Part::Day) {
            let lines = self.dates.day_in_two_lines(self.now.date());

            return Some(Told::Lines(
                lines.map(|line| (line, Tone::Plain)).into(),
                self.dates.date(self.now.date()),
            ));
        }

        let day = self.dates.day_in_short(self.now.date());
        let time = self.dates.time(self.now.time());

        let has_the_time = of.contains(&Part::Time);
        let has_the_day = of.contains(&Part::Day)
            && !is_upright
            && (!has_the_time || self.settings.panel.thick() >= ROOM_FOR_TWO_LINES);

        let lines: Vec<(String, Tone)> = match (has_the_time, has_the_day) {
            (true, true) => vec![(time, Tone::Plain), (day, Tone::Faint)],
            (true, false) => vec![(time, Tone::Plain)],
            (false, true) => vec![(day, Tone::Plain)],
            (false, false) => return None,
        };

        Some(Told::Lines(lines, self.dates.date(self.now.date())))
    }

    fn upright_clock(&self) -> Told<Message> {
        let (hours, minutes, half) = self.dates.time_in_parts(self.now.time());

        let figures = [hours, minutes].map(|figures| (figures, Tone::Plain));
        let half = half.map(|half| (half.to_owned(), Tone::Faint));

        Told::Lines(
            figures.into_iter().chain(half).collect(),
            self.dates.date(self.now.date()),
        )
    }

    pub fn pager(&self) -> Option<Docked<Message>> {
        let Desks {
            count,
            shown,
            asking,
            ..
        } = self.desks;

        let desks = (1..=count).map(|number| DeskTile {
            name: number.to_string(),
            is_shown: number == shown,
            asks_to_be_seen: asking & 1_u32.unbounded_shl(number - 1) != 0,
            means: Message::Show(number),
        });

        (count > 1).then(|| Docked::Desks(desks.collect()))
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
        let known = self.known(stack);
        let entry = &known.entry;
        let windows = &stack.windows;
        let program = stack.program.clone();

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

        let is_free = !self.settings.panel.is_locked && !program.is_empty();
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

        Tile {
            key: format!("{program}\n{nth}"),
            name: name_of(stack, &known),
            shows_its_name: !windows.is_empty() && self.shows_names(),
            icon: if self.is_awaited(stack) {
                Icon::Blank
            } else {
                Icon::Window
            },
            picture: self.picture_of(stack, &known),
            peek: self.peek_at(&identifiers),
            windows: identifiers,
            is_chosen: windows.iter().any(|window| window.is_active),
            is_put_away: windows.iter().all(|window| window.is_minimized),
            is_beginning,
            asks_to_be_seen: tally.is_urgent || windows.iter().any(|window| window.asks_to_be_seen),
            is_hung: windows.iter().any(|window| window.is_hung),
            count: tally.count,
            percent: tally.percent,
            means,
            another: entry.clone().map(|entry| Message::Begin(Box::new(entry))),
            menu: Some(menu_of(stack.clone(), entry.clone(), self.desks.count)),
            shuffled,
        }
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

    fn what_is_plugged_in(&self) -> Option<Small<Message>> {
        let is_awaited =
            self.plugged.is_letting_go() || self.open_leaf == Some(crate::plugged::NAME);

        let arrow = self.arrow();
        let sign = self
            .plugged
            .sign()
            .filter(|_| arrow.shows(OwnSign::Drives.id(), is_awaited))?;

        Some(Small {
            order: arrow.carries(OwnSign::Drives).map(Ordered::Apart),
            ..sign
        })
    }

    fn what_keeps_the_screens_lit(&self) -> Option<(Sign<Message>, String)> {
        let program = self.kept_lit_by.as_deref()?;
        let has_its_button = self.settings.panel.parts.contains(&Part::StaysLit);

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

    fn shows_names(&self) -> bool {
        self.settings.panel.buttons == Buttons::Names && !is_upright(&self.settings)
    }
}

pub fn stays_lit() -> Docked<Message> {
    let is_on = staying_lit::is_on();

    Docked::Small(Box::new(Small {
        key: "stays lit".to_owned(),
        sign: Sign {
            tone: if is_on { Tone::Accent } else { Tone::Faint },
            means: Some(Message::StayLit(!is_on)),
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

pub fn search() -> Docked<Message> {
    pressed("search", Icon::Search, common::search(), Message::Search)
}

pub fn show_the_desktop() -> Docked<Message> {
    pressed(
        "show the desktop",
        Icon::Screen,
        words::show_the_desktop(),
        Message::ShowTheDesktop,
    )
}

pub fn all_windows() -> Docked<Message> {
    pressed(
        "all windows",
        Icon::Windows,
        words::show_all_windows(),
        Message::ShowAllWindows,
    )
}

fn clipboard_behind(arrow: &Arrow<'_>) -> Option<Docked<Message>> {
    let sign = arrow
        .shows(OwnSign::Clipboard.id(), false)
        .then(clipboard)?;

    Some(match sign {
        Docked::Small(small) => Docked::Small(Box::new(Small {
            order: arrow.carries(OwnSign::Clipboard).map(Ordered::Apart),
            ..*small
        })),
        sign => sign,
    })
}

pub fn clipboard() -> Docked<Message> {
    pressed(
        "clipboard",
        Icon::Paste,
        words::what_you_copied(),
        Message::ShowWhatWasCopied,
    )
}

pub fn keyboard(settings: &Settings, used: u32) -> Docked<Message> {
    let layouts = layouts_of(settings);
    let at = (used as usize).min(layouts.len().saturating_sub(1));

    let shown = layouts
        .get(at)
        .map_or_else(|| "US".to_owned(), |(layout, _)| layout.to_uppercase());

    let next = (layouts.len() > 1).then(|| Message::UseLayout(((at + 1) % layouts.len()) as u32));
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

        vec![offered.collect(), vec![more]]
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
        told: words::part_keyboard().to_owned(),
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

fn pressed(key: &str, icon: Icon, told: &str, means: Message) -> Docked<Message> {
    Docked::Small(Box::new(Small {
        key: key.to_owned(),
        sign: Sign {
            tone: Tone::Faint,
            means: Some(means),
            ..Sign::of(icon)
        },
        told: told.to_owned(),
        leaf: None,
        order: None,
    }))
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

const fn is_a_small_one(part: Part) -> bool {
    matches!(part, Part::Keyboard | Part::Clipboard)
}

fn stands_among_the_signs(following: &[Part]) -> bool {
    following.iter().find(|part| !is_a_small_one(**part)) == Some(&Part::Signs)
}

fn how_many_clocks(parts: &[Part]) -> usize {
    parts
        .iter()
        .take_while(|part| matches!(part, Part::Day | Part::Time))
        .count()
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
