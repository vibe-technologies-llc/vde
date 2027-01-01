use std::{collections::HashMap, rc::Rc, thread};

use vde_core::{Chord, Key, Modifiers, Picture, Pixels, Size};
use vde_programs::Shelf;
use vde_toolkit::{
    App, Button, Command, Desk, Drawn, Element, Place, Plea, Post, Sight, Text, Tone,
    config::Settings,
    darkened,
    wayland::{ToCast, picture_of},
    widgets::{Icon, Rect, Size as Letters, Sketch},
};
use vde_words::common;
use vde_work::{Seen, Shared, Sharing, ToShare};

use crate::{dress_of, words};

pub struct Choosing {
    asked: Sharing,
    chosen: Vec<usize>,
    is_remembered: bool,
    is_controlled: bool,
    pictures: HashMap<usize, Picture>,
    signs: HashMap<String, Picture>,
    says: Box<dyn Fn(&Shared)>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Seen(usize, Picture),
    Known(HashMap<String, Picture>),
    Choose(usize),
    Remember(bool),
    Control(bool),
    Share,
    Deny,
}

impl Choosing {
    pub fn new(asked: Sharing, says: impl Fn(&Shared) + 'static) -> Self {
        let pictures = asked
            .all
            .iter()
            .enumerate()
            .filter(|(_, one)| one.seen == Seen::Screen)
            .filter_map(|(at, one)| Some((at, seen_small(one)?)))
            .collect();

        Self {
            chosen: if asked.all.len() == 1 {
                vec![0]
            } else {
                Vec::new()
            },
            asked,
            is_remembered: false,
            is_controlled: false,
            pictures,
            signs: HashMap::new(),
            says: Box::new(says),
        }
    }

    fn choose(&mut self, at: usize) {
        if !self.asked.takes_several {
            self.chosen = vec![at];
        } else if self.chosen.contains(&at) {
            self.chosen.retain(|chosen| *chosen != at);
        } else {
            self.chosen.push(at);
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

    fn all_of(&self, seen: Seen, heading: &str) -> Vec<Element<Message>> {
        let (in_a_row, tall) = match seen {
            Seen::Screen => (2, 198.0),
            Seen::Window => (4, 96.0),
        };
        let mut sights: Vec<_> = self
            .asked
            .all
            .iter()
            .enumerate()
            .filter(|(_, one)| one.seen == seen)
            .map(|(at, one)| {
                Element::Sight(Sight {
                    picture: self.pictures.get(&at).cloned(),
                    tall,
                    icon: match seen {
                        Seen::Screen => Icon::Screen,
                        Seen::Window => Icon::Window,
                    },
                    sign: self.signs.get(&one.program).cloned(),
                    name: one.name.clone(),
                    about: one.about.clone(),
                    is_chosen: self.chosen.contains(&at),
                    means: Some(Message::Choose(at)),
                })
            })
            .collect();

        if sights.is_empty() {
            return Vec::new();
        }

        while !sights.len().is_multiple_of(in_a_row) {
            sights.push(nothing());
        }

        let heading = Element::Text(Text {
            text: heading.to_owned(),
            size: Letters::Small,
            tone: Tone::Faint,
            is_bold: true,
        });

        [heading]
            .into_iter()
            .chain(
                sights
                    .chunks(in_a_row)
                    .map(|row| Element::row(row.to_vec())),
            )
            .collect()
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

    fn whether_to_remember(&self) -> Option<Element<Message>> {
        let words = if self.is_controlled || self.is_of_control_alone() {
            words::do_not_ask_again_even_for_control()
        } else {
            words::do_not_ask_again()
        };

        self.asked.can_be_remembered.then(|| {
            Element::switch(
                words,
                self.is_remembered,
                Message::Remember(!self.is_remembered),
            )
        })
    }

    fn asks_to_send(&self) -> Element<Message> {
        Plea {
            icon: Icon::Mouse,
            picture: self.signs.get(&self.asked.program).cloned(),
            title: self.asked.title.clone(),
            about: vec![
                words::sending_takes().to_owned(),
                words::sending_comes_back().to_owned(),
            ],
            within: self.whether_to_remember().into_iter().collect(),
            denies: (common::not_now().to_owned(), Message::Deny),
            also: None,
            grants: (words::allow_sending().to_owned(), Some(Message::Share)),
        }
        .into()
    }

    fn asks_for_control(&self) -> Element<Message> {
        Plea {
            icon: Icon::Mouse,
            picture: self.signs.get(&self.asked.program).cloned(),
            title: self.asked.title.clone(),
            about: vec![
                self.what_control_does().to_owned(),
                words::yours_come_first().to_owned(),
            ],
            within: self.whether_to_remember().into_iter().collect(),
            denies: (common::not_now().to_owned(), Message::Deny),
            also: None,
            grants: (words::allow_control().to_owned(), Some(Message::Share)),
        }
        .into()
    }

    fn asks(&self) -> Element<Message> {
        const MOST: f32 = 500.0;

        let mut all = self.all_of(Seen::Screen, words::screens());

        all.extend(self.all_of(Seen::Window, words::windows()));

        if all.is_empty() {
            all.push(Element::toned(words::nothing_to_share(), Tone::Faint));
        }

        let head = Element::asked(
            Icon::Screen,
            self.signs.get(&self.asked.program).cloned(),
            self.asked.title.clone(),
            vec![words::choose_what_it_may_see().to_owned()],
        );
        let control = (self.asked.controls != 0).then(|| {
            [
                Element::switch(
                    words::let_it_control(),
                    self.is_controlled,
                    Message::Control(!self.is_controlled),
                ),
                Element::prose(self.what_control_does(), Tone::Faint),
                Element::prose(words::yours_come_first(), Tone::Faint),
            ]
        });
        let remember = self
            .whether_to_remember()
            .map(|remember| Element::at_most(320.0, remember));
        let grants = if self.is_controlled {
            words::share_and_allow()
        } else {
            words::share()
        };
        let buttons = [
            Element::Spread,
            Element::button(common::not_now(), Message::Deny),
            Element::Button(Button {
                text: grants.to_owned(),
                icon: None,
                is_main: true,
                means: (!self.chosen.is_empty()).then_some(Message::Share),
            }),
        ];

        Element::column(
            [
                head,
                Element::no_taller_than(MOST, "all", Element::column(all)),
            ]
            .into_iter()
            .chain(control.into_iter().flatten())
            .chain([Element::row(remember.into_iter().chain(buttons).collect())])
            .collect(),
        )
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
        let windows = self
            .asked
            .all
            .iter()
            .enumerate()
            .filter(|(at, one)| one.seen == Seen::Window && !self.pictures.contains_key(at));

        for (at, one) in windows {
            let (one, post) = (one.clone(), desk.post());

            thread::spawn(move || {
                if let Some(picture) = seen_small(&one) {
                    post.send(Message::Seen(at, picture));
                }
            });
        }
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.look_for_the_signs(settings, desk.post());
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        darkened(whole, on);
    }

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 800.0;
        const OF_ONE_QUESTION: f32 = 420.0;

        let card = if self.asked.sends != 0 {
            Element::at_most(OF_ONE_QUESTION, Element::card(self.asks_to_send()))
        } else if self.is_of_control_alone() {
            Element::at_most(OF_ONE_QUESTION, Element::card(self.asks_for_control()))
        } else {
            Element::at_most(WIDE, Element::card(Element::around(6.0, 4.0, self.asks())))
        };

        Element::column(vec![
            Element::Spread,
            Element::row(vec![Element::Spread, card, Element::Spread]),
            Element::Spread,
        ])
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, common::not_now(), Message::Deny)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Seen(at, picture) => {
                self.pictures.insert(at, picture);
            }

            Message::Known(signs) => self.signs = signs,
            Message::Choose(at) => self.choose(at),
            Message::Remember(is_so) => self.is_remembered = is_so,
            Message::Control(is_so) => self.is_controlled = is_so,
            Message::Deny => desk.close(),

            Message::Share => {
                (self.says)(&Shared {
                    chosen: self.chosen.clone(),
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

fn nothing() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: 0.0,
        draw: Rc::new(|_, _| {}),
    })
}

fn seen_small(one: &ToShare) -> Option<Picture> {
    let (what, longest) = match one.seen {
        Seen::Screen => (ToCast::Screen(one.id.clone()), 720),
        Seen::Window => (ToCast::Window(one.id.clone()), 400),
    };

    picture_of(&what)
        .inspect_err(|error| eprintln!("vde-consent: {} is not seen: {error}", one.name))
        .ok()
        .flatten()
        .map(|pixels| Picture::from(no_longer_than(pixels, longest)))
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
        collections::HashMap,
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

    use super::{Choosing, Message, no_longer_than};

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
            let down = (at as i32 / wide * 90 / tall) as u8;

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
                window("Quarterly plan — Writer"),
                window("Mail"),
            ]
        } else {
            Vec::new()
        };
        let title = match (controls != 0, has_screens) {
            (true, true) => "Helping Hand wants to see your screen and control it",
            (true, false) => "Helping Hand wants to control this computer",
            _ => "Helping Hand wants to see your screen",
        };

        Choosing {
            pictures: all
                .iter()
                .enumerate()
                .map(|(at, _)| (at, made_up(320, 180, 60 + at as u8 * 30)))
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
            },
            is_remembered: false,
            is_controlled,
            signs: HashMap::new(),
            says: Box::new(|_| {}),
        }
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
            ("german", Appearance::Dark, Language::German, 1.0),
            ("polish", Appearance::Light, Language::Polish, 1.0),
            ("arabic", Appearance::Dark, Language::Arabic, 1.0),
        ] {
            vde_words::settle(Some(language));

            for (state, asked) in [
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
