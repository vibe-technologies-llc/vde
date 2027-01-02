use std::{mem, time::Duration};

use vde_core::Rect;
use vde_protocol::server::{
    vde_film_v1::{self, VdeFilmV1},
    vde_films_v1::{self, Kind, VdeFilmsV1},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, WEnum, backend::ClientId};

use super::{
    Shell,
    controls::{Control, Hearing, Held, Leaving},
    filling::Stale,
    filmed::Around,
    sandbox::Visitor,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Clock {
    ran: Duration,
    since: Option<Duration>,
}

#[derive(Debug)]
pub(super) struct Film {
    pub raw: VdeFilmV1,
    pub clock: Option<Clock>,
    pub control: Option<Control>,
    pub kilobytes: Option<u32>,
    pub hearing: Hearing,
    pub is_measured: bool,
    client: ClientId,
    who: Who,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Origin {
    Process(i32),
    Client(ClientId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Who {
    origin: Origin,
    kind: Kind,
    program: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Listed {
    number: u32,
    who: Who,
    clock: Option<Clock>,
}

#[derive(Debug, Default)]
pub struct Films {
    pub(super) told: Vec<Film>,
    pub(super) held: Option<Held>,
    pub(super) leaving: Vec<Leaving>,
    pub(super) stale: Stale,
    active: Vec<ClientId>,
    pub(super) has_changed: bool,
    listed: Vec<Listed>,
    last: u32,
    watchers: Vec<VdeFilmsV1>,
}

impl Clock {
    pub fn at(self, now: Duration) -> Duration {
        self.ran
            + self
                .since
                .map_or(Duration::ZERO, |since| now.saturating_sub(since))
    }

    pub const fn is_running(self) -> bool {
        self.since.is_some()
    }

    fn tell(self, now: Duration, film: u32, to: &VdeFilmsV1) {
        to.time(
            film,
            self.at(now).as_millis() as u32,
            self.is_running().into(),
        );
    }
}

impl Listed {
    fn tell(&self, now: Duration, to: &VdeFilmsV1) {
        to.film(self.number, self.who.kind, self.who.program.clone());

        if let Some(clock) = self.clock {
            clock.tell(now, self.number, to);
        }
    }
}

impl Shell {
    pub(super) fn list_the_films(&mut self, active: Vec<ClientId>) {
        if !mem::take(&mut self.films.has_changed) && active == self.films.active {
            return;
        }

        self.films.active = active;

        let now = self.now;
        let found = self.found_filming();
        let (kept, gone): (Vec<_>, Vec<_>) = mem::take(&mut self.films.listed)
            .into_iter()
            .partition(|listed| found.iter().any(|(who, _)| *who == listed.who));
        let mut has_told = !gone.is_empty();

        for watcher in &self.films.watchers {
            for listed in &gone {
                watcher.over(listed.number);
            }
        }

        self.films.listed = kept;

        for (who, clock) in found {
            let known = self
                .films
                .listed
                .iter_mut()
                .find(|listed| listed.who == who);

            match known {
                Some(listed) if listed.clock == clock => {}

                Some(listed) => {
                    listed.clock = clock;
                    has_told = true;

                    if let Some(clock) = clock {
                        for watcher in &self.films.watchers {
                            clock.tell(now, listed.number, watcher);
                        }
                    }
                }

                None => {
                    self.films.last = self.films.last.wrapping_add(1);

                    let listed = Listed {
                        number: self.films.last,
                        who,
                        clock,
                    };

                    for watcher in &self.films.watchers {
                        listed.tell(now, watcher);
                    }

                    self.films.listed.push(listed);
                    has_told = true;
                }
            }
        }

        if has_told {
            for watcher in &self.films.watchers {
                watcher.done();
            }
        }
    }

    pub(super) fn list_the_films_if_one_went(&mut self) {
        if self.films.has_changed {
            self.count_the_films();
        }
    }

    fn found_filming(&self) -> Vec<(Who, Option<Clock>)> {
        let mut found: Vec<(Who, Option<Clock>)> = Vec::new();

        for film in &self.films.told {
            let is_on = match film.who.kind {
                Kind::Recording => film.clock.is_some(),
                _ => self.films.active.contains(&film.client),
            };
            let known = found.iter_mut().find(|(who, _)| *who == film.who);

            match known {
                Some((_, clock)) => *clock = clock.or(film.clock),
                None if is_on => found.push((film.who.clone(), film.clock)),
                None => {}
            }
        }

        for client in &self.films.active {
            if let Some(who) = self.who_says_nothing(client)
                && !found.iter().any(|(known, _)| *known == who)
            {
                found.push((who, None));
            }
        }

        found
    }

    fn who_says_nothing(&self, id: &ClientId) -> Option<Who> {
        if self.films.told.iter().any(|film| film.client == *id) {
            return None;
        }

        let client = self
            .handle
            .backend_handle()
            .get_client_data(id.clone())
            .ok();
        let program = client
            .and_then(|data| data.downcast_arc::<Visitor>().ok())
            .and_then(|visitor| visitor.program.clone())
            .unwrap_or_default();

        Some(Who {
            origin: self.origin_of_the_film(id),
            kind: Kind::Share,
            program,
        })
    }

    fn origin_of_the_film(&self, client: &ClientId) -> Origin {
        self.handle
            .backend_handle()
            .get_client_credentials(client.clone())
            .map_or_else(
                |_| Origin::Client(client.clone()),
                |known| Origin::Process(known.pid),
            )
    }

    fn stop_the_film(&mut self, number: u32) {
        let Some(who) = self
            .films
            .listed
            .iter()
            .find(|listed| listed.number == number)
            .map(|listed| listed.who.clone())
        else {
            return;
        };

        if who.kind == Kind::Recording {
            for film in self.films.told.iter().filter(|film| film.who == who) {
                film.raw.stop();
            }

            return;
        }

        let told = self
            .films
            .told
            .iter()
            .filter(|film| film.who == who)
            .map(|film| film.client.clone());
        let silent = self
            .films
            .active
            .iter()
            .filter(|client| self.who_says_nothing(client).as_ref() == Some(&who))
            .cloned();

        let clients: Vec<ClientId> = told.chain(silent).collect();

        self.stop_the_films_of(|client| clients.contains(client));
    }

    pub(super) fn let_watch_the_films(&mut self, raw: VdeFilmsV1) {
        for listed in &self.films.listed {
            listed.tell(self.now, &raw);
        }

        raw.done();
        self.films.watchers.push(raw);
    }

    pub(super) fn is_told_what_a_film_is_for(
        &mut self,
        raw: VdeFilmV1,
        client: &Client,
        (kind, program): (WEnum<Kind>, String),
    ) {
        self.films.told.push(Film {
            raw,
            clock: None,
            control: None,
            kilobytes: None,
            hearing: Hearing::default(),
            is_measured: false,
            client: client.id(),
            who: Who {
                origin: self.origin_of_the_film(&client.id()),
                kind: kind.into_result().unwrap_or(Kind::Share),
                program,
            },
        });
        self.films.has_changed = true;
        self.count_the_films();
    }

    fn the_film_is_timed(&mut self, raw: &VdeFilmV1, milliseconds: u32, runs: bool) {
        let now = self.now;

        if let Some(film) = self.films.told.iter_mut().find(|film| film.raw == *raw) {
            film.clock = Some(Clock {
                ran: Duration::from_millis(milliseconds.into()),
                since: runs.then_some(now),
            });
            self.films.has_changed = true;
        }

        self.the_control_was_stirred(raw);
        self.count_the_films();
    }
}

impl Dispatch<VdeFilmsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeFilmsV1,
        request: vde_films_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let vde_films_v1::Request::Stop { film } = request {
            shell.stop_the_film(film);
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeFilmsV1, (): &()) {
        shell.films.watchers.retain(|watcher| watcher != raw);
    }
}

impl Dispatch<VdeFilmV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeFilmV1,
        request: vde_film_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_film_v1::Request::LiesOnAScreen {
                screen,
                x,
                y,
                width,
                height,
            } => {
                let part = Rect::new(x, y, width, height);

                shell.a_control_floats_by(raw, Around::Part { screen, part });
            }

            vde_film_v1::Request::LiesInAWindow { window } => {
                let around = shell.around_the_window_called(&window);

                shell.a_control_floats_by(raw, around);
            }

            vde_film_v1::Request::Runs { milliseconds } => {
                shell.the_film_is_timed(raw, milliseconds, true);
            }

            vde_film_v1::Request::Rests { milliseconds } => {
                shell.the_film_is_timed(raw, milliseconds, false);
            }

            vde_film_v1::Request::Grows { kilobytes } => {
                if let Some(film) = shell.films.told.iter_mut().find(|film| film.raw == *raw) {
                    film.kilobytes = Some(kilobytes);
                }
            }

            vde_film_v1::Request::Hears {
                ear: WEnum::Value(ear),
                on,
            } => shell.a_film_hears(raw, ear, on != 0),

            vde_film_v1::Request::IsAsLoudAs { thousandths } => {
                shell.a_film_is_as_loud_as(raw, thousandths as f32 / 1000.0);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeFilmV1, (): &()) {
        shell.its_control_goes(raw);
        shell.films.told.retain(|film| film.raw != *raw);
        shell.films.has_changed = true;
    }
}
