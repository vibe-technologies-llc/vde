use std::{env, io, process::Command as Process, rc::Rc, thread};

use vde_config::{Lock, Settings, Trial, repeated_by};
use vde_core::{Chord, Key, Modifiers};
use vde_status::is_built_in;
use vde_toolkit::{
    Alone, App, Command, Desk, Element, Place, Shown, Started, Tone,
    wayland::{ScreenHere, screens_here},
    widgets::{Icon, Ink, Rect, Size, Sketch, mixed},
};
use vde_words::common;

use crate::{error::Result, keeping, words};

pub const ASKED_BY: &str = "--second-screen";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    OnlyTheFirst,
    TheSame,
    SideBySide,
    OnlyTheOthers,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Here {
    names: Vec<String>,
    first: usize,
}

struct SecondScreen {
    alone: Option<Alone>,
    here: Here,
    chosen: usize,
    is_putting: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Message {
    Step(usize),
    Put(Shows),
    PutTheChosen,
    WasPut(Option<String>),
    Leave,
}

pub fn choose() -> Result<()> {
    let alone = match Started::as_the_only("vde-second-screen", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),
        Err(_) => None,
    };
    let settings = Settings::load()?;
    let screens = screens_here().map_err(vde_toolkit::Error::from)?;

    let here = Here::of(&screens, &settings);
    let shows = here.shows(&settings);

    Ok(vde_toolkit::run(SecondScreen {
        alone,
        chosen: Shows::ALL
            .iter()
            .position(|known| Some(*known) == shows)
            .unwrap_or(0),
        here,
        is_putting: false,
    })?)
}

impl Shows {
    const ALL: [Self; 4] = [
        Self::OnlyTheFirst,
        Self::TheSame,
        Self::SideBySide,
        Self::OnlyTheOthers,
    ];

    fn draw(self, (first, second): (&str, &str), within: Rect, on: &mut Sketch<'_>) {
        const FILLS: f32 = 0.7;
        const AS_WIDE_AS_TALL: f32 = 1.5;

        let gap = on.of(6.0);
        let wide = ((within.width * FILLS - gap) / 2.0).round();
        let tall = (wide / AS_WIDE_AS_TALL).round();

        let left = Rect::new(
            (within.x + (within.width - 2.0 * wide - gap) / 2.0).round(),
            (within.y + (within.height - tall) / 2.0).round(),
            wide,
            tall,
        );
        let right = left.moved(wide + gap, 0.0);

        let (on_the_first, on_the_second) = match self {
            Self::OnlyTheFirst => (Some(first), None),
            Self::TheSame => (Some(first), Some(first)),
            Self::SideBySide => (Some(first), Some(second)),
            Self::OnlyTheOthers => (None, Some(second)),
        };

        let island = on.island_within(within);

        draw_a_screen(on_the_first, left, on);
        draw_a_screen(on_the_second, right, on);
        on.island_to(island);
    }
}

impl Here {
    fn of(screens: &[ScreenHere], settings: &Settings) -> Self {
        let is_main = |screen: &ScreenHere| {
            settings
                .screens
                .get(&screen.name)
                .is_some_and(|known| known.is_main)
        };

        Self {
            names: screens.iter().map(|screen| screen.name.clone()).collect(),
            first: screens
                .iter()
                .position(|screen| is_built_in(&screen.name))
                .or_else(|| screens.iter().position(is_main))
                .unwrap_or(0),
        }
    }

    fn others(&self) -> impl Iterator<Item = (usize, &String)> {
        self.names
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != self.first)
    }

    fn shows(&self, settings: &Settings) -> Option<Shows> {
        let first = self.names.get(self.first)?;
        let is_on = |name: &str| settings.screens.get(name).is_none_or(|screen| screen.is_on);

        let repeats =
            |name: &str| repeated_by(&settings.screens, name, |name| is_on(name)) == Some(first);

        let is_any_other_on = self.others().any(|(_, name)| is_on(name));

        Some(match (is_on(first), is_any_other_on) {
            (_, false) => Shows::OnlyTheFirst,
            (false, true) => Shows::OnlyTheOthers,
            (true, true) if self.others().any(|(_, name)| repeats(name)) => Shows::TheSame,
            (true, true) => Shows::SideBySide,
        })
    }

    fn put(&self, shows: Shows, settings: &mut Settings) {
        let Some(first) = self.names.get(self.first) else {
            return;
        };

        for name in &self.names {
            let screen = settings.screens.entry(name.clone()).or_default();
            let is_first = name == first;

            screen.is_on = match shows {
                Shows::OnlyTheFirst => is_first,
                Shows::TheSame | Shows::SideBySide => true,
                Shows::OnlyTheOthers => !is_first,
            };
            screen.repeats = (shows == Shows::TheSame && !is_first).then(|| first.clone());
        }
    }

    fn keep(&self, shows: Shows, lock: &Lock) -> vde_config::Result<()> {
        let before = lock.read()?;
        let mut settings = before.clone();

        self.put(shows, &mut settings);

        if shows == Shows::OnlyTheOthers && settings.screens != before.screens {
            lock.trial().begin(&before.screens)?;
        }

        lock.write(&settings)
    }

    fn name_of(&self, shows: Shows) -> String {
        let number = |at: usize| words::second_screen_only(at + 1);
        let mut others = self.others();

        match (shows, others.next(), others.next()) {
            (Shows::OnlyTheFirst, ..) => number(self.first),
            (Shows::TheSame, ..) => words::second_screen_same().to_owned(),
            (Shows::SideBySide, ..) => words::second_screen_side_by_side().to_owned(),
            (Shows::OnlyTheOthers, Some((other, _)), None) => number(other),
            (Shows::OnlyTheOthers, ..) => words::second_screen_only_the_others().to_owned(),
        }
    }
}

impl SecondScreen {
    fn tiles(&self) -> Element<Message> {
        const TALL: f32 = 104.0;

        let number = |at: usize| vde_words::numbers().whole(at as u64 + 1);
        let first = number(self.here.first);
        let second = self
            .here
            .others()
            .next()
            .map(|(at, _)| number(at))
            .unwrap_or_default();

        let tiles = Shows::ALL.into_iter().enumerate().map(|(at, shows)| {
            let (first, second) = (first.clone(), second.clone());

            Element::Shown(Shown {
                name: self.here.name_of(shows),
                tall: TALL,
                draw: Rc::new(move |within, on| shows.draw((&first, &second), within, on)),
                is_chosen: at == self.chosen,
                is_open: false,
                means: Some(Message::Put(shows)),
                menu: None,
            })
        });

        Element::row(tiles.collect())
    }

    fn asked(&self) -> Element<Message> {
        let below = if self.here.names.len() > 1 {
            self.tiles()
        } else {
            Element::prose(words::screens_another_hint(), Tone::Faint)
        };

        Element::column(vec![Element::heading(words::second_screen()), below])
    }

    fn put(&mut self, shows: Shows, desk: &Desk<Message>) {
        let (here, post) = (self.here.clone(), desk.post());

        self.is_putting = true;
        thread::spawn(move || {
            let mut kept = Lock::on_settings().and_then(|lock| here.keep(shows, &lock));

            if kept.is_ok()
                && shows == Shows::OnlyTheOthers
                && let Err(error) = ask_whether_to_keep_it()
            {
                eprintln!("vde-settings: nobody asks about the screens: {error}");
                kept = Trial::here().and_then(|trial| trial.take_back());
            }

            post.send(Message::WasPut(kept.err().map(words::not_saved)))
        });
    }
}

impl App for SecondScreen {
    type Message = Message;

    fn title(&self) -> String {
        words::second_screen().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Some(alone) = self.alone.take() {
            let post = desk.post();

            alone.hears(move |_| post.send(Message::Step(1)));
        }
    }

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 760.0;

        Element::column(vec![
            Element::Spread,
            Element::row(vec![
                Element::Spread,
                Element::at_most(WIDE, Element::card(self.asked())),
                Element::Spread,
            ]),
            Element::Spread,
        ])
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let back = Shows::ALL.len() - 1;

        [
            (
                Icon::Left,
                words::does_previous(),
                Message::Step(back),
                Key::Left,
            ),
            (
                Icon::Right,
                words::does_next(),
                Message::Step(1),
                Key::Right,
            ),
            (
                Icon::Check,
                words::choose(),
                Message::PutTheChosen,
                Key::Enter,
            ),
            (Icon::Close, common::close(), Message::Leave, Key::Escape),
        ]
        .map(|(icon, name, means, key)| {
            Command::new(icon, name, means).on(Chord::new(Modifiers::NONE, key))
        })
        .into()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Leave | Message::WasPut(None) => desk.close(),

            Message::WasPut(Some(why)) => {
                self.is_putting = false;
                desk.say(why);
            }

            _ if self.is_putting => {}
            Message::Step(by) => self.chosen = (self.chosen + by) % Shows::ALL.len(),
            Message::Put(shows) => self.put(shows, desk),

            Message::PutTheChosen if self.here.names.len() > 1 => {
                self.put(Shows::ALL[self.chosen], desk);
            }

            Message::PutTheChosen => desk.close(),
        }
    }
}

fn ask_whether_to_keep_it() -> io::Result<()> {
    let own = env::current_exe()?;

    Process::new(own).arg(keeping::ASKED_BY).spawn()?;
    Ok(())
}

fn draw_a_screen(shown: Option<&str>, within: Rect, on: &mut Sketch<'_>) {
    const BAR: f32 = 5.0;

    let wear = *on.wear;
    let radius = on.of(5.0);
    let thick = on.of(1.5);
    let (ground, edge) = if shown.is_some() {
        (mixed(wear.ground, wear.accent, 0.24), wear.accent)
    } else {
        (wear.ground, wear.line)
    };

    on.fill(within, ground, radius);

    if let Some(number) = shown {
        let bar = on.of(BAR);
        let strip = Rect {
            x: within.x + thick,
            y: within.bottom() - bar,
            width: within.width - 2.0 * thick,
            height: bar - thick,
        };

        on.fill(strip, mixed(ground, wear.accent, 0.7), 0.0);
        on.middle(
            within,
            number,
            Ink::of(wear.text, ground).sized(Size::Large).bold(),
        );
    }

    on.border(within, edge, radius, thick);
}

#[cfg(test)]
mod tests {
    use std::{env, process};

    use vde_config::{Lock, Settings, Trial};
    use vde_toolkit::wayland::ScreenHere;

    use super::{Here, Shows};

    fn screens(names: &[&str]) -> Vec<ScreenHere> {
        names
            .iter()
            .map(|name| ScreenHere {
                name: (*name).to_owned(),
                ..ScreenHere::default()
            })
            .collect()
    }

    #[test]
    fn what_is_chosen_is_what_is_found_the_next_time() {
        for names in [&["HDMI-A-1", "eDP-1"][..], &["DP-1", "DP-2", "DP-3"]] {
            let mut settings = Settings::default();

            let here = Here::of(&screens(names), &settings);

            assert_eq!(here.shows(&settings), Some(Shows::SideBySide));

            for shows in Shows::ALL.into_iter().chain(Shows::ALL.into_iter().rev()) {
                here.put(shows, &mut settings);

                assert_eq!(here.shows(&settings), Some(shows));
            }
        }
    }

    #[test]
    fn the_first_screen_is_the_built_in_one_or_else_the_main_one() {
        let mut settings = Settings::default();

        settings
            .screens
            .entry("DP-2".to_owned())
            .or_default()
            .is_main = true;

        assert_eq!(Here::of(&screens(&["DP-2", "eDP-1"]), &settings).first, 1);
        assert_eq!(Here::of(&screens(&["DP-1", "DP-2"]), &settings).first, 1);
        assert_eq!(Here::of(&screens(&["DP-3", "DP-4"]), &settings).first, 0);
    }

    #[test]
    fn only_what_turns_the_first_screen_off_goes_back_by_itself() {
        let path = env::temp_dir()
            .join(format!("vde-second-screen-{}", process::id()))
            .join("settings.toml");

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();

        let lock = Lock::on(&path).unwrap();
        let here = Here::of(&screens(&["eDP-1", "HDMI-A-1"]), &Settings::default());

        for shows in [Shows::OnlyTheFirst, Shows::TheSame, Shows::SideBySide] {
            here.keep(shows, &lock).unwrap();

            assert!(!Trial::of(&path).is_on(), "{shows:?}");
        }

        here.keep(Shows::OnlyTheOthers, &lock).unwrap();
        drop(lock);

        assert!(Trial::of(&path).is_on());

        Trial::of(&path).take_back().unwrap();

        assert_eq!(
            here.shows(&Settings::read(&path).unwrap()),
            Some(Shows::SideBySide)
        );

        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
