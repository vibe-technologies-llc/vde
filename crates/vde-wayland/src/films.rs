use std::{
    thread,
    time::{Duration, Instant},
};

use vde_protocol::client::{
    vde_films_v1::{self, Kind, VdeFilmsV1},
    vde_shell_v1::{self, VdeShellV1},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilmTime {
    pub ran: Duration,
    pub since: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilmHere {
    pub number: u32,
    pub is_a_recording: bool,
    pub program: String,
    pub time: Option<FilmTime>,
}

#[derive(Debug)]
pub struct FilmsHere {
    queue: Queue<Heard>,
    raw: VdeFilmsV1,
}

#[derive(Clone, Debug)]
pub struct FilmEnder {
    raw: VdeFilmsV1,
    connection: Connection,
}

#[derive(Debug, Default)]
struct Heard {
    films: Vec<FilmHere>,
    is_all_said: bool,
}

impl FilmTime {
    pub fn at(&self, now: Instant) -> Duration {
        self.ran
            + self
                .since
                .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }
}

impl FilmsHere {
    pub fn watched() -> Result<Option<Self>> {
        let Reached { queue, shell, .. } = Reached::new()?;

        if shell.version() < vde_shell_v1::REQ_GET_FILMS_SINCE {
            return Ok(None);
        }

        let raw = shell.get_films(&queue.handle(), ());

        shell.destroy();
        Ok(Some(Self { queue, raw }))
    }

    pub fn ender(&self) -> FilmEnder {
        FilmEnder {
            raw: self.raw.clone(),
            connection: self.queue.connection().clone(),
        }
    }

    pub fn tell(self, told: impl Fn(Vec<FilmHere>) -> bool + Send + 'static) {
        let Self { mut queue, .. } = self;

        thread::spawn(move || {
            let mut heard = Heard::default();

            while queue.hear(&mut heard).is_ok() {
                if std::mem::take(&mut heard.is_all_said) && !told(heard.films.clone()) {
                    return;
                }
            }
        });
    }
}

impl FilmEnder {
    pub fn stop(&self, film: u32) {
        self.raw.stop(film);

        let _ = self.connection.flush();
    }
}

impl Dispatch<VdeFilmsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFilmsV1,
        event: vde_films_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_films_v1::Event::Film {
                film,
                kind,
                program,
            } => heard.films.push(FilmHere {
                number: film,
                is_a_recording: kind == WEnum::Value(Kind::Recording),
                program,
                time: None,
            }),

            vde_films_v1::Event::Time {
                film,
                milliseconds,
                runs,
            } => {
                let known = heard.films.iter_mut().find(|known| known.number == film);

                if let Some(known) = known {
                    known.time = Some(FilmTime {
                        ran: Duration::from_millis(milliseconds.into()),
                        since: (runs != 0).then(Instant::now),
                    });
                }
            }

            vde_films_v1::Event::Over { film } => heard.films.retain(|known| known.number != film),
            vde_films_v1::Event::Done => heard.is_all_said = true,
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, Offers> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Heard: VdeShellV1);
