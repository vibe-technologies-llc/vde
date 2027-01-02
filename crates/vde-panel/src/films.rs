use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use vde_toolkit::{
    Menus, Post, Sign, Small, Tone,
    wayland::{FilmEnder, FilmHere, FilmTime, FilmsHere},
    widgets::Icon,
};

use crate::{Message, menus::entry, playing::clock, words};

#[derive(Clone, Debug)]
pub enum Asked {
    Told(Vec<FilmHere>),
    Stop(Vec<u32>),
    ASecondWentBy,
}

#[derive(Debug, Default)]
pub struct Films {
    all: Vec<FilmHere>,
    ender: Option<FilmEnder>,
    ticks: Option<(FilmTime, Arc<AtomicBool>)>,
}

impl Films {
    pub fn watch(&mut self, post: &Post<Message>) {
        let watched = match FilmsHere::watched() {
            Ok(watched) => watched,

            Err(error) => {
                eprintln!("vde-panel: nobody says who records the screen: {error}");
                return;
            }
        };
        let Some(watched) = watched else {
            return;
        };
        let post = post.clone();

        self.ender = Some(watched.ender());
        watched.tell(move |films| post.send(Message::Films(Asked::Told(named(films)))));
    }

    pub const fn are_told_apart(&self) -> bool {
        self.ender.is_some() || !self.all.is_empty()
    }

    pub fn take(&mut self, asked: Asked) {
        match asked {
            Asked::Told(all) => self.all = all,

            Asked::Stop(films) => {
                for film in films {
                    self.ender.iter().for_each(|ender| ender.stop(film));
                }
            }

            Asked::ASecondWentBy => {}
        }
    }

    pub fn keep_time(&mut self, is_seen: bool, post: &Post<Message>) {
        let time = self
            .all
            .iter()
            .filter_map(|film| film.time)
            .find(|time| time.since.is_some() && is_seen);

        if self.ticks.as_ref().map(|(time, _)| *time) == time {
            return;
        }

        if let Some((_, goes_on)) = self.ticks.take() {
            goes_on.store(false, Ordering::Relaxed);
        }

        self.ticks = time.map(|time| {
            let goes_on = Arc::new(AtomicBool::new(true));

            tick_with(time, post.clone(), Arc::clone(&goes_on));
            (time, goes_on)
        });
    }

    pub fn signs(&self, now: Instant) -> Vec<Small<Message>> {
        let recordings = self
            .all
            .iter()
            .filter(|film| film.is_a_recording)
            .map(|film| sign_of_a_recording(film, now));
        let mut shares: Vec<(&str, Vec<u32>)> = Vec::new();

        for film in self.all.iter().filter(|film| !film.is_a_recording) {
            match shares.iter_mut().find(|(known, _)| *known == film.program) {
                Some((_, films)) => films.push(film.number),
                None => shares.push((&film.program, vec![film.number])),
            }
        }

        let shares = shares
            .into_iter()
            .map(|(program, films)| sign_of_a_share(program, films));

        recordings.chain(shares).collect()
    }
}

fn sign_of_a_recording(film: &FilmHere, now: Instant) -> Small<Message> {
    let time = film.time.map(|time| time.at(now)).unwrap_or_default();
    let is_running = film.time.is_none_or(|time| time.since.is_some());
    let (icon, tone, told) = if is_running {
        (Icon::Film, Tone::Danger, words::being_recorded())
    } else {
        (Icon::Pause, Tone::Plain, words::recording_paused())
    };

    Small {
        key: format!("recorded {}", film.number),
        sign: Sign {
            tone,
            text: clock(time),
            ..ends(icon, words::stop_recording(), vec![film.number])
        },
        told: told.to_owned(),
        leaf: None,
        order: None,
    }
}

fn sign_of_a_share(program: &str, films: Vec<u32>) -> Small<Message> {
    Small {
        key: format!("shared {program}"),
        sign: Sign {
            tone: Tone::Danger,
            ..ends(Icon::Screen, words::stop_sharing(), films)
        },
        told: if program.is_empty() {
            words::being_filmed().to_owned()
        } else {
            words::named_shares_the_screen(program)
        },
        leaf: None,
        order: None,
    }
}

fn ends(icon: Icon, name: &'static str, films: Vec<u32>) -> Sign<Message> {
    let means = Message::Films(Asked::Stop(films));
    let chosen = means.clone();
    let menu: Menus<Message> =
        Rc::new(move || vec![vec![entry(Icon::Close, name.to_owned(), chosen.clone())]]);

    Sign {
        means: Some(means),
        menu: Some(menu),
        ..Sign::of(icon)
    }
}

fn named(films: Vec<FilmHere>) -> Vec<FilmHere> {
    let is_of_an_app = films.iter().any(|film| !film.program.is_empty());
    let entries = if is_of_an_app {
        vde_programs::all()
    } else {
        Vec::new()
    };

    films
        .into_iter()
        .map(|film| {
            let name = (!film.program.is_empty())
                .then(|| vde_programs::kept_by(&entries, &film.program).1)
                .flatten();

            FilmHere {
                program: name.unwrap_or_default(),
                ..film
            }
        })
        .collect()
}

fn tick_with(time: FilmTime, post: Post<Message>, goes_on: Arc<AtomicBool>) {
    const A_SECOND: Duration = Duration::from_secs(1);

    thread::spawn(move || {
        while goes_on.load(Ordering::Relaxed) {
            let part = Duration::from_nanos(time.at(Instant::now()).subsec_nanos().into());

            thread::sleep(A_SECOND - part);

            let is_wanted = goes_on.load(Ordering::Relaxed);

            if !is_wanted || !post.send(Message::Films(Asked::ASecondWentBy)) {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_toolkit::{
        Tone,
        wayland::{FilmHere, FilmTime},
        widgets::Icon,
    };

    use super::{Asked, Films};
    use crate::{Message, words};

    fn recording(number: u32, since: Option<Instant>) -> FilmHere {
        FilmHere {
            number,
            is_a_recording: true,
            program: String::new(),
            time: Some(FilmTime {
                ran: Duration::from_secs(61),
                since,
            }),
        }
    }

    fn share(number: u32, program: &str) -> FilmHere {
        FilmHere {
            number,
            is_a_recording: false,
            program: program.to_owned(),
            time: None,
        }
    }

    fn stops(films: &Films, now: Instant) -> Vec<(Icon, String, String, Vec<u32>)> {
        films
            .signs(now)
            .into_iter()
            .map(|small| {
                let Some(Message::Films(Asked::Stop(ends))) = small.sign.means else {
                    panic!("{} ends nothing", small.key);
                };

                (small.sign.icon, small.sign.text, small.told, ends)
            })
            .collect()
    }

    #[test]
    fn a_recording_and_each_app_that_shares_have_signs_of_their_own_that_end_nothing_else() {
        let now = Instant::now();
        let mut films = Films::default();

        films.take(Asked::Told(vec![
            share(1, "Discord"),
            recording(2, Some(now)),
            share(3, ""),
            share(4, "Discord"),
        ]));

        assert_eq!(
            stops(&films, now + Duration::from_secs(4)),
            [
                (
                    Icon::Film,
                    "1:05".to_owned(),
                    words::being_recorded().to_owned(),
                    vec![2]
                ),
                (
                    Icon::Screen,
                    String::new(),
                    words::named_shares_the_screen("Discord"),
                    vec![1, 4]
                ),
                (
                    Icon::Screen,
                    String::new(),
                    words::being_filmed().to_owned(),
                    vec![3]
                ),
            ]
        );
    }

    #[test]
    fn the_time_of_a_recording_stands_still_while_it_is_paused() {
        let now = Instant::now();
        let mut films = Films::default();

        films.take(Asked::Told(vec![recording(2, None)]));

        let signs = films.signs(now + Duration::from_secs(90));

        assert_eq!(signs[0].sign.text, "1:01");
        assert_eq!(signs[0].sign.tone, Tone::Plain);
        assert_eq!(signs[0].told, words::recording_paused());
    }
}
