use std::{
    collections::{HashMap, HashSet},
    thread,
    time::Duration,
};

use vde_core::{Chord, Key, Modifiers, Picture, Pixels, Size};
use vde_programs::Shelf;
use vde_toolkit::{
    Answer, Answered, App, Command, Desk, Element, Part, Place, Plea, Post, Prompt, Room, Setting,
    Sight, Tick, Ticked, Tone,
    config::Settings,
    spaced,
    wayland::{ToCast, picture_of, windows_here},
    widgets::Icon,
};
use vde_words::common;
use vde_work::{Seen, Shared, Sharing, ToShare};

use crate::{
    dress_of,
    parts::emblem_of,
    region::{self, Region},
    words,
};

const LONGEST_OF_A_REGION: i32 = 1440;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Of(Seen),
    Region,
}

pub struct Choosing {
    asked: Sharing,
    shown: Tab,
    region: Option<Region>,
    chosen: Vec<usize>,
    gone: HashSet<usize>,
    has_lost_its_choice: bool,
    is_remembered: bool,
    is_controlled: bool,
    has_the_clipboard: bool,
    pictures: HashMap<usize, Picture>,
    signs: HashMap<String, Picture>,
    says: Box<dyn Fn(&Shared)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Seen(usize, Picture),
    Gone(usize),
    Turn(Tab),
    Region(region::Told),
    Known(HashMap<String, Picture>),
    Choose(usize),
    Remember(bool),
    Control(bool),
    Clipboard(bool),
    Share,
    Deny,
}

impl Choosing {
    pub fn new(asked: Sharing, says: impl Fn(&Shared) + 'static) -> Self {
        let (mut pictures, mut screens) = (HashMap::new(), HashMap::new());
        let all = asked.all.iter().enumerate();

        for (at, one) in all.filter(|(_, one)| one.seen == Seen::Screen) {
            let Some(pixels) = looked_at(one).ok().flatten() else {
                continue;
            };
            let size = pixels.size;
            let large = no_longer_than(pixels, LONGEST_OF_A_REGION);
            let small = Picture::from(no_longer_than(large.clone(), longest_of(one.seen)));

            pictures.insert(at, small.clone());

            if asked.offers_a_region {
                let halvings = vec![Picture::from(large), small];

                screens.insert(at, region::Seen::of(one.name.clone(), size, halvings));
            }
        }

        Self {
            chosen: chosen_from_the_start(&asked),
            region: Region::among(screens),
            shown: if asked.all.iter().any(|one| one.seen == Seen::Screen) {
                Tab::Of(Seen::Screen)
            } else {
                Tab::Of(Seen::Window)
            },
            gone: HashSet::new(),
            has_lost_its_choice: false,
            asked,
            is_remembered: false,
            is_controlled: false,
            has_the_clipboard: false,
            pictures,
            signs: HashMap::new(),
            says: Box::new(says),
        }
    }

    fn choose(&mut self, at: usize) {
        self.has_lost_its_choice = false;

        if !self.asked.takes_several {
            self.chosen = vec![at];
        } else if self.chosen.contains(&at) {
            self.chosen.retain(|chosen| *chosen != at);
        } else {
            self.chosen.push(at);
        }
    }

    fn turns_to(&mut self, tab: Tab) {
        let lets_go = !self.asked.takes_several || tab == Tab::Region || self.shown == Tab::Region;

        if self.shown != tab && lets_go {
            self.chosen = if tab == Tab::Region {
                Vec::new()
            } else {
                chosen_from_the_start(&self.asked)
            };
        }

        self.shown = tab;
        self.has_lost_its_choice = false;
    }

    fn is_gone(&mut self, at: usize) {
        self.gone.insert(at);
        self.pictures.remove(&at);

        if self.chosen.contains(&at) {
            self.chosen.retain(|chosen| *chosen != at);
            self.has_lost_its_choice = true;
        }
    }

    fn look_for_the_signs(&self, settings: &Settings, post: Post<Message>) {
        const SIDE: u32 = 76;

        let dress = dress_of(settings);
        let programs: Vec<String> = self
            .asked
            .all
            .iter()
            .map(|one| one.program.clone())
            .chain([self.asked.program.clone()])
            .filter(|program| !program.is_empty())
            .collect();

        thread::spawn(move || {
            let entries = vde_programs::all();
            let mut shelf = Shelf::default();

            let icons = shelf.icons(&dress);
            let signs = programs
                .into_iter()
                .filter_map(|program| {
                    let icon = vde_programs::of_a_window(&entries, &program)?
                        .icon
                        .as_deref()?;

                    Some((program, icons.drawn(icon, SIDE)?))
                })
                .collect();

            post.send(Message::Known(signs));
        });
    }

    fn count_of(&self, seen: Seen) -> usize {
        self.asked
            .all
            .iter()
            .enumerate()
            .filter(|(at, one)| one.seen == seen && !self.gone.contains(at))
            .count()
    }

    fn all_of(&self, seen: Seen) -> Element<Message> {
        const TALLEST: f32 = 382.0;
        const PAST_THE_EDGES: f32 = 12.0;
        const UP_TO_THE_BAR: f32 = 16.0;
        const WITHIN: f32 = 6.0;
        const BEFORE_THE_BAR: f32 = 10.0;

        let (in_a_row, least, key) = match seen {
            Seen::Screen => (2, 300.0, "screens"),
            Seen::Window => (4, 150.0, "windows"),
        };
        let sights = self
            .asked
            .all
            .iter()
            .enumerate()
            .filter(|(_, one)| one.seen == seen)
            .map(|(at, one)| {
                let is_gone = self.gone.contains(&at);

                Element::Sight(Sight {
                    picture: self.pictures.get(&at).cloned(),
                    icon: match seen {
                        _ if is_gone => Icon::Prohibited,
                        Seen::Screen => Icon::Screen,
                        Seen::Window => Icon::Window,
                    },
                    sign: self.signs.get(&one.program).cloned(),
                    name: one.name.clone(),
                    about: if is_gone {
                        words::closed().to_owned()
                    } else {
                        one.about.clone()
                    },
                    is_chosen: self.chosen.contains(&at),
                    means: (!is_gone).then_some(Message::Choose(at)),
                })
            })
            .collect();

        let inner = Element::Around(
            Room {
                before: WITHIN,
                after: BEFORE_THE_BAR,
                ..Room::default()
            },
            Box::new(Element::Wrapped(in_a_row, least, sights)),
        );

        Element::Around(
            Room {
                before: -PAST_THE_EDGES,
                after: -UP_TO_THE_BAR,
                ..Room::default()
            },
            Box::new(Element::no_taller_than(TALLEST, key, inner)),
        )
    }

    fn kinds(&self) -> Option<Element<Message>> {
        let region = self.region.as_ref().map(|_| Part {
            icon: Some(Icon::Crop),
            text: words::region().to_owned(),
            count: None,
            means: Message::Turn(Tab::Region),
        });
        let parts: Vec<Part<Message>> = [
            (Seen::Screen, Icon::Screen, words::screens()),
            (Seen::Window, Icon::Window, words::windows()),
        ]
        .into_iter()
        .filter(|(seen, ..)| self.asked.all.iter().any(|one| one.seen == *seen))
        .map(|(seen, icon, text)| Part {
            icon: Some(icon),
            text: text.to_owned(),
            count: Some(self.count_of(seen)),
            means: Message::Turn(Tab::Of(seen)),
        })
        .chain(region)
        .collect();
        let chosen = parts
            .iter()
            .position(|part| part.means == Message::Turn(self.shown));

        (parts.len() > 1).then_some(Element::Parts(parts, chosen))
    }

    fn is_of_control_alone(&self) -> bool {
        self.asked.controls != 0 && self.asked.all.is_empty()
    }

    fn what_control_does(&self) -> &'static str {
        match self.asked.controls {
            Sharing::POINTER => words::control_moves_and_clicks(),
            Sharing::KEYBOARD => words::control_types(),
            Sharing::TOUCH => words::control_touches(),
            _ => words::control_moves_clicks_and_types(),
        }
    }

    fn gives_the_clipboard(&self) -> bool {
        let gives_control =
            self.is_controlled || self.is_of_control_alone() || self.asked.sends != 0;

        self.has_the_clipboard && self.asked.wants_the_clipboard && gives_control
    }

    fn whether_to_share_the_clipboard(&self) -> Option<Element<Message>> {
        self.asked.wants_the_clipboard.then(|| {
            Element::setting(
                words::share_clipboard(),
                words::clipboard_goes_both_ways(),
                Setting::Switch {
                    is_on: self.has_the_clipboard,
                    turned: Message::Clipboard(!self.has_the_clipboard),
                },
                None,
            )
        })
    }

    fn is_something_chosen(&self) -> bool {
        match self.shown {
            Tab::Of(_) => !self.chosen.is_empty(),
            Tab::Region => self.region.is_some(),
        }
    }

    fn whether_to_remember(&self) -> Option<Tick<Message>> {
        let text = if self.is_controlled || self.is_of_control_alone() {
            words::do_not_ask_again_even_for_control()
        } else {
            words::do_not_ask_again()
        };

        self.asked.can_be_remembered.then(|| Tick {
            ticked: if self.is_remembered {
                Ticked::Yes
            } else {
                Ticked::No
            },
            text: text.to_owned(),
            means: Some(Message::Remember(!self.is_remembered)),
        })
    }

    fn asks_for_its_input(&self, about: [&str; 2], allows: &str) -> Element<Message> {
        Plea {
            icon: Icon::Mouse,
            heading: words::remote_control().to_owned(),
            emblem: emblem_of(self.signs.get(&self.asked.program).cloned(), Icon::Mouse),
            title: self.asked.title.clone(),
            about: about.map(str::to_owned).to_vec(),
            within: self.whether_to_share_the_clipboard().into_iter().collect(),
            tick: self.whether_to_remember(),
            answers: vec![
                Answer::quiet(common::cancel(), Message::Deny),
                Answer::main(allows, Some(Message::Share)),
            ],
            closes: Message::Deny,
        }
        .into()
    }

    fn asks(&self) -> Element<Message> {
        const WIDE: f32 = 760.0;
        const USUAL: f32 = 570.0;

        let (shown, view) = match (self.shown, &self.region) {
            (Tab::Region, Some(region)) => (
                (2, "a region"),
                spaced(region.view(Message::Region)),
            ),
            (Tab::Of(Seen::Window), _) => ((1, "all windows"), self.all_of(Seen::Window)),
            (Tab::Of(Seen::Screen) | Tab::Region, _) => {
                ((0, "all screens"), self.all_of(Seen::Screen))
            }
        };

        let all = if self.asked.all.is_empty() {
            Element::toned(words::nothing_to_share(), Tone::Faint)
        } else {
            Element::tab_of("what can be shared", shown, view)
        };
        let head = Element::asked(
            emblem_of(self.signs.get(&self.asked.program).cloned(), Icon::Screen),
            self.asked.title.clone(),
            vec![words::an_icon_is_shown().to_owned()],
        );
        let control = (self.asked.controls != 0).then(|| {
            Element::setting(
                words::let_it_control(),
                self.what_control_does(),
                Setting::Switch {
                    is_on: self.is_controlled,
                    turned: Message::Control(!self.is_controlled),
                },
                None,
            )
        });
        let priority = self
            .is_controlled
            .then(|| Element::prose(words::yours_come_first(), Tone::Faint));
        let clipboard = self
            .whether_to_share_the_clipboard()
            .filter(|_| self.is_controlled);
        let lost = self
            .has_lost_its_choice
            .then(|| Element::went_wrong(words::window_was_closed()));
        let grants = if self.is_controlled {
            words::share_and_allow()
        } else {
            words::share()
        };

        let body = spaced(
            [head]
                .into_iter()
                .chain(self.kinds())
                .chain([all])
                .chain(control)
                .chain(clipboard)
                .chain(priority)
                .chain(lost)
                .collect(),
        );
        let view = Answered::by(
            body,
            vec![
                Answer::quiet(common::cancel(), Message::Deny),
                Answer::main(grants, self.is_something_chosen().then_some(Message::Share)),
            ],
        )
        .with_a_tick(self.whether_to_remember());

        Prompt {
            wide: WIDE,
            usual_height: USUAL,
            ..Prompt::of(
                Icon::Screen,
                words::share_screen(),
                view.into(),
                Message::Deny,
            )
        }
        .into()
    }
}

impl App for Choosing {
    type Message = Message;

    fn title(&self) -> String {
        words::consent().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn is_a_question(&self) -> bool {
        true
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        false
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(250);

        let windows: Vec<(usize, ToShare)> = self
            .asked
            .all
            .iter()
            .enumerate()
            .filter(|(_, one)| one.seen == Seen::Window)
            .map(|(at, one)| (at, one.clone()))
            .collect();

        for (at, one) in windows.clone() {
            let post = desk.post();

            thread::spawn(move || tells_how_it_looks(at, &one, &post));
        }

        let post = desk.post();

        thread::spawn(move || {
            for (at, one) in windows.iter().cycle() {
                thread::sleep(LOOKS_AGAIN_AFTER);

                if !tells_how_it_looks(*at, one, &post) {
                    return;
                }
            }
        });
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.look_for_the_signs(settings, desk.post());
    }

    fn view(&self) -> Element<Message> {
        if self.asked.sends != 0 {
            self.asks_for_its_input(
                [words::sending_takes(), words::sending_comes_back()],
                words::allow_sending(),
            )
        } else if self.is_of_control_alone() {
            self.asks_for_its_input(
                [self.what_control_does(), words::yours_come_first()],
                words::allow_control(),
            )
        } else {
            self.asks()
        }
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let leaves = Command::new(Icon::Close, common::cancel(), Message::Deny)
            .on(Chord::new(Modifiers::NONE, Key::Escape));
        let steers = if self.shown == Tab::Region {
            region::steered(Message::Region)
        } else {
            Vec::new()
        };

        [leaves].into_iter().chain(steers).collect()
    }

    fn pointer(&self) -> &'static str {
        self.region.as_ref().map_or("default", Region::pointer)
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Seen(at, picture) => {
                self.pictures.insert(at, picture);
            }

            Message::Gone(at) => self.is_gone(at),
            Message::Turn(tab) => self.turns_to(tab),

            Message::Region(told) => {
                if let Some(region) = &mut self.region {
                    region.hears(&told);
                }
            }

            Message::Known(signs) => self.signs = signs,
            Message::Choose(at) => self.choose(at),
            Message::Remember(is_so) => self.is_remembered = is_so,
            Message::Control(is_so) => self.is_controlled = is_so,
            Message::Clipboard(is_so) => self.has_the_clipboard = is_so,
            Message::Deny => desk.close(),

            Message::Share => {
                (self.says)(&Shared {
                    chosen: self.chosen.clone(),
                    region: self
                        .region
                        .as_ref()
                        .filter(|_| self.shown == Tab::Region)
                        .map(Region::shared),
                    has_the_clipboard: self.gives_the_clipboard(),
                    is_remembered: self.is_remembered,
                    is_controlled: self.is_controlled
                        || self.is_of_control_alone()
                        || self.asked.sends != 0,
                });
                desk.close();
            }
        }
    }
}

fn tells_how_it_looks(at: usize, one: &ToShare, post: &Post<Message>) -> bool {
    let seen = looked_at(one);
    let small = |pixels: Pixels| Picture::from(no_longer_than(pixels, longest_of(one.seen)));

    match seen {
        Ok(Some(pixels)) => post.send(Message::Seen(at, small(pixels))),
        Ok(None) if is_closed(one) => post.send(Message::Gone(at)),
        _ => true,
    }
}

fn is_closed(one: &ToShare) -> bool {
    windows_here()
        .is_ok_and(|here| !here.is_empty() && here.iter().all(|window| window.identifier != one.id))
}

fn chosen_from_the_start(asked: &Sharing) -> Vec<usize> {
    if asked.all.len() == 1 {
        vec![0]
    } else {
        Vec::new()
    }
}

const fn longest_of(seen: Seen) -> i32 {
    match seen {
        Seen::Screen => 720,
        Seen::Window => 400,
    }
}

fn looked_at(one: &ToShare) -> Result<Option<Pixels>, vde_toolkit::wayland::Error> {
    let what = match one.seen {
        Seen::Screen => ToCast::Screen(one.id.clone()),
        Seen::Window => ToCast::Window(one.id.clone()),
    };

    picture_of(&what)
        .inspect_err(|error| eprintln!("vde-consent: {} is not seen: {error}", one.name))
}

fn no_longer_than(pixels: Pixels, most: i32) -> Pixels {
    let Size { width, height } = pixels.size;

    let longest = width.max(height);

    if longest <= most {
        return pixels;
    }

    let fits = |length: i32| (length * most / longest).max(1);

    vde_core::scaled(
        &pixels,
        Size {
            width: fits(width),
            height: fits(height),
        },
    )
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{HashMap, HashSet},
        fs::{self, File},
        sync::mpsc::channel,
    };

    use vde_core::{Picture, Pixels, Size};
    use vde_picture::write_a_png;
    use vde_toolkit::{
        App, Desk, Offscreen, config::Settings, render::Renderer, theme::Appearance,
    };
    use vde_words::Language;
    use vde_work::{Seen, Shared, Sharing, ToShare};

    use super::{Choosing, Message, Tab, no_longer_than};
    use crate::region::{self, Region};

    fn window(id: &str) -> ToShare {
        ToShare {
            seen: Seen::Window,
            id: id.to_owned(),
            name: id.to_owned(),
            about: String::new(),
            program: String::new(),
        }
    }

    #[test]
    fn one_is_shared_or_several_where_a_program_takes_them() {
        for (takes_several, shared) in [(false, vec![2]), (true, vec![0, 2])] {
            let (sender, said) = channel();
            let asked = Sharing {
                all: ["first", "second", "third"].map(window).to_vec(),
                takes_several,
                ..Sharing::default()
            };

            let mut choosing = Choosing::new(asked, move |shared: &Shared| {
                sender.send(shared.clone()).unwrap();
            });
            let mut desk = Desk::default();

            for at in [0, 1, 1, 2] {
                choosing.update(Message::Choose(at), &mut desk);
            }

            choosing.update(Message::Share, &mut desk);

            assert_eq!(said.try_recv().unwrap().chosen, shared);
        }
    }

    fn answered(asked: Sharing, says: &[Message]) -> Vec<Shared> {
        let (sender, said) = channel();

        let mut choosing = Choosing::new(asked, move |shared: &Shared| {
            sender.send(shared.clone()).unwrap();
        });
        let mut desk = Desk::default();

        for message in says {
            choosing.update(message.clone(), &mut desk);
        }

        said.try_iter().collect()
    }

    #[test]
    fn a_screen_is_given_without_control_unless_that_is_turned_on() {
        let asked = || Sharing {
            all: vec![window("only")],
            controls: Sharing::KEYBOARD | Sharing::POINTER,
            ..Sharing::default()
        };

        let [seen] = <[Shared; 1]>::try_from(answered(asked(), &[Message::Share])).unwrap();
        let says = [Message::Control(true), Message::Share];
        let [controlled] = <[Shared; 1]>::try_from(answered(asked(), &says)).unwrap();

        assert!(!seen.is_controlled && !seen.is_remembered);
        assert!(controlled.is_controlled && !controlled.is_remembered);
        assert_eq!(controlled.chosen, [0]);
    }

    #[test]
    fn control_alone_is_given_by_the_button_that_says_so_and_saying_no_gives_nothing() {
        let asked = || Sharing {
            controls: Sharing::POINTER,
            ..Sharing::default()
        };

        let [given] = <[Shared; 1]>::try_from(answered(asked(), &[Message::Share])).unwrap();

        assert!(given.is_controlled && given.chosen.is_empty());
        assert_eq!(answered(asked(), &[Message::Deny]), []);
    }

    #[test]
    fn sending_the_input_elsewhere_is_given_by_the_button_and_may_be_remembered() {
        let asked = || Sharing {
            sends: Sharing::KEYBOARD | Sharing::POINTER,
            can_be_remembered: true,
            ..Sharing::default()
        };

        let says = [Message::Remember(true), Message::Share];
        let [given] = <[Shared; 1]>::try_from(answered(asked(), &says)).unwrap();

        assert!(given.is_controlled && given.is_remembered && given.chosen.is_empty());
        assert_eq!(answered(asked(), &[Message::Deny]), []);
    }

    #[test]
    fn a_region_is_shared_alone_and_only_while_its_tab_is_shown() {
        let screen = ToShare {
            seen: Seen::Screen,
            id: "DP-1".to_owned(),
            name: "DP-1".to_owned(),
            about: String::new(),
            program: String::new(),
        };
        let asked = || Sharing {
            all: vec![screen.clone(), window("only")],
            offers_a_region: true,
            ..Sharing::default()
        };
        let shared = |says: &[Message]| {
            let (sender, said) = channel();
            let mut choosing = Choosing::new(asked(), move |shared: &Shared| {
                sender.send(shared.clone()).unwrap();
            });
            let size = Size {
                width: 1000,
                height: 800,
            };
            let seen = region::Seen::of("DP-1".to_owned(), size, vec![made_up(500, 400, 40)]);
            let mut desk = Desk::default();

            choosing.region = Region::among(HashMap::from([(0, seen)]));

            for message in says {
                choosing.update(message.clone(), &mut desk);
            }

            said.try_recv().unwrap()
        };

        let of_a_region = shared(&[
            Message::Choose(0),
            Message::Turn(Tab::Region),
            Message::Share,
        ]);
        let region = of_a_region.region.unwrap();

        assert!(of_a_region.chosen.is_empty());
        assert_eq!((region.screen, region.of), (0, (1000, 800)));
        assert!(region.size.0 < 1000 && region.size.1 < 800);

        let of_a_window = shared(&[
            Message::Turn(Tab::Region),
            Message::Turn(Tab::Of(Seen::Window)),
            Message::Choose(1),
            Message::Share,
        ]);

        assert_eq!((of_a_window.chosen, of_a_window.region), (vec![1], None));
    }

    #[test]
    fn the_clipboard_is_given_only_when_it_is_ticked_and_only_with_the_control() {
        let of_control = || Sharing {
            all: vec![window("only")],
            controls: Sharing::KEYBOARD,
            wants_the_clipboard: true,
            ..Sharing::default()
        };
        let of_input = || Sharing {
            sends: Sharing::KEYBOARD,
            wants_the_clipboard: true,
            ..Sharing::default()
        };
        let unasked = || Sharing {
            wants_the_clipboard: false,
            ..of_control()
        };
        let gives = |asked: Sharing, says: &[Message]| {
            let says = [says, &[Message::Share]].concat();
            let [given] = <[Shared; 1]>::try_from(answered(asked, &says)).unwrap();

            given.has_the_clipboard
        };
        let (controls, copies) = (Message::Control(true), Message::Clipboard(true));

        let both = [controls.clone(), copies.clone()];

        assert!(!gives(of_control(), &[controls]));
        assert!(!gives(of_control(), std::slice::from_ref(&copies)));
        assert!(gives(of_control(), &both));
        assert!(!gives(unasked(), &both));
        assert!(!gives(of_input(), &[]));
        assert!(gives(of_input(), &[copies]));
    }

    #[test]
    fn a_picture_is_made_small_and_keeps_its_shape() {
        let whole = |width, height| Pixels::clear(Size { width, height });

        assert_eq!(
            no_longer_than(whole(320, 160), 100).size,
            Size {
                width: 100,
                height: 50
            }
        );
        assert_eq!(
            no_longer_than(whole(80, 60), 100).size,
            Size {
                width: 80,
                height: 60
            }
        );
    }

    fn made_up(wide: i32, tall: i32, shade: u8) -> Picture {
        let mut pixels = Pixels::clear(Size {
            width: wide,
            height: tall,
        });

        for (at, pixel) in pixels.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let down = (at as i32 / wide * 60 / tall) as u8;

            *pixel = [shade + down, shade / 2 + down, 40 + down / 2, 255];
        }

        Picture::from(pixels)
    }

    fn asking_about(controls: u32, has_screens: bool, is_controlled: bool) -> Choosing {
        let screen = |id: &str, name: &str, about: &str| ToShare {
            seen: Seen::Screen,
            id: id.to_owned(),
            name: name.to_owned(),
            about: about.to_owned(),
            program: String::new(),
        };
        let all = if has_screens {
            vec![
                screen("DP-1", "Lumen 27", "DP-1 · 2560 × 1440"),
                screen("HDMI-1", "Northwind Wide", "HDMI-1 · 1920 × 1080"),
                window("Ferry timetable for the whole harbour, winter and spring"),
                window("Harbour notes.txt"),
                window("~/Projects/lantern"),
                window("Pictures"),
                window("Rowing club budget 2027, second draft.ods"),
                window("Rowing club"),
                window("Boat building, part 4.mp4"),
                window("Lighthouse at dusk.jpg"),
                window("Mail"),
                window("Calendar"),
                window("Notes"),
            ]
        } else {
            Vec::new()
        };
        let title = match (controls != 0, has_screens) {
            (true, true) => "Helping Hand wants to share and control your screen",
            (true, false) => "Helping Hand wants to control your keyboard and mouse",
            _ => "Helping Hand wants to share your screen",
        };

        let screens = all
            .iter()
            .enumerate()
            .filter(|(_, one)| one.seen == Seen::Screen)
            .map(|(at, one)| {
                let size = Size {
                    width: 2560,
                    height: 1440,
                };
                let halvings = vec![made_up(1440, 810, 40 + at as u8 * 10)];

                (at, region::Seen::of(one.name.clone(), size, halvings))
            })
            .collect();

        Choosing {
            shown: Tab::Of(Seen::Screen),
            region: Region::among(screens),
            has_the_clipboard: false,
            gone: HashSet::new(),
            has_lost_its_choice: false,
            pictures: all
                .iter()
                .enumerate()
                .map(|(at, _)| (at, made_up(320, 180, 40 + at as u8 * 10)))
                .collect(),
            chosen: if has_screens { vec![0] } else { Vec::new() },
            asked: Sharing {
                title: title.to_owned(),
                program: "org.example.HelpingHand".to_owned(),
                all,
                takes_several: false,
                can_be_remembered: true,
                controls,
                sends: 0,
                offers_a_region: true,
                wants_the_clipboard: controls != 0,
            },
            is_remembered: false,
            is_controlled,
            signs: HashMap::new(),
            says: Box::new(|_| {}),
        }
    }

    #[test]
    fn another_tab_lets_go_of_a_choice_that_would_no_longer_be_seen() {
        let mut choosing = asking_about(0, true, false);

        choosing.turns_to(Tab::Of(Seen::Window));

        assert!(choosing.chosen.is_empty());

        choosing.choose(3);
        choosing.is_gone(3);

        assert!(choosing.chosen.is_empty() && choosing.has_lost_its_choice);

        choosing.choose(4);

        assert_eq!(choosing.chosen, [4]);
        assert!(!choosing.has_lost_its_choice);
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn the_question_about_a_screen_is_drawn_to_look_at() {
        const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/share");
        const BEHIND: [u8; 3] = [0x6b, 0x55, 0x47];
        const BOTH: u32 = Sharing::KEYBOARD | Sharing::POINTER;

        let renderer = Renderer::open_to_draw().unwrap();

        fs::create_dir_all(INTO).unwrap();

        for (look, appearance, language, text) in [
            ("dark", Appearance::Dark, Language::English, 1.0),
            ("light", Appearance::Light, Language::English, 1.0),
            ("large", Appearance::Dark, Language::English, 1.5),
            ("right-to-left", Appearance::Dark, Language::Arabic, 1.0),
        ] {
            vde_words::settle(Some(language));

            let mut of_windows = asking_about(0, true, false);

            of_windows.turns_to(Tab::Of(Seen::Window));
            of_windows.choose(2);

            let mut of_a_closed_one = asking_about(0, true, false);

            of_a_closed_one.turns_to(Tab::Of(Seen::Window));
            of_a_closed_one.choose(3);
            of_a_closed_one.is_gone(3);

            let mut of_a_region = asking_about(0, true, false);

            of_a_region.turns_to(Tab::Region);

            let mut with_the_clipboard = asking_about(BOTH, true, true);

            with_the_clipboard.has_the_clipboard = true;

            for (state, asked) in [
                ("region", of_a_region),
                ("clipboard", with_the_clipboard),
                ("windows", of_windows),
                ("closed", of_a_closed_one),
                ("see-only", asking_about(0, true, false)),
                ("control-offered", asking_about(BOTH, true, false)),
                ("control-turned-on", asking_about(BOTH, true, true)),
                ("control-alone", asking_about(BOTH, false, false)),
            ] {
                let mut settings = Settings {
                    appearance,
                    language: Some(language),
                    ..Settings::default()
                };

                settings.text.size = text;

                let measure = Offscreen::<Choosing>::measure_of(&renderer, &settings);
                let mut window = Offscreen::of(asked, &settings, measure);

                window.is_sized(880, 860);

                let mut pixels = window.pictured(&renderer).unwrap();

                for pixel in pixels.bytes.as_chunks_mut::<4>().0 {
                    let through = 255 - u32::from(pixel[3]);

                    for (part, behind) in pixel.iter_mut().zip(BEHIND) {
                        *part =
                            (u32::from(*part) + u32::from(behind) * through / 255).min(255) as u8;
                    }

                    pixel[3] = 255;
                }

                let file = File::create(format!("{INTO}/{look}-{state}.png")).unwrap();

                write_a_png(&pixels, file).unwrap();
            }
        }

        vde_words::settle(Some(Language::English));
    }
}
