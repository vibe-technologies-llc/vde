mod holders;
mod places;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use vde_programs::own_icons;
use vde_status::{Crossing, Quotas};
use vde_wayland::GraphicsMemory;
use vde_words::sized;
use zbus::{Connection, Message, Variant, block_on};

use self::{
    holders::{Holder, most_drawn_by, most_kept_in},
    places::{Kind, Place, Places},
};
use crate::{
    error::Result,
    notification::{DEFAULT, SERVICE, SERVICE_AT, listens_to_notices, posted},
    words,
};

const MAKES_ROOM: &str = "makes-room";

#[derive(Debug)]
enum News {
    Quotas(Vec<Crossing>),
    Graphics(bool),
    Said(Message),
}

#[derive(Debug, Default)]
struct Notice {
    number: u32,
    service: Option<String>,
    token: Option<String>,
    folder: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Tell(Kind),
    TakeBack(Kind),
}

#[derive(Debug, Default)]
struct Told {
    full_since: HashMap<Kind, Instant>,
    last: HashMap<Kind, Instant>,
    shown: Vec<Kind>,
}

struct Room {
    bus: Connection,
    places: Places,
    told: Told,
    notices: HashMap<Kind, Notice>,
    is_graphics_full: bool,
}

pub fn watches(bus: &Connection) -> Result<()> {
    let (tells, news) = channel();
    let of_notices = tells.clone();

    listens_to_notices(bus, move |message| {
        let _ = of_notices.send(News::Said(message.clone()));
    })?;

    let of_graphics = tells.clone();

    GraphicsMemory::watched(move |is_full| of_graphics.send(News::Graphics(is_full)).is_ok());

    let room = Room {
        bus: bus.clone(),
        places: Places::here(),
        told: Told::default(),
        notices: HashMap::new(),
        is_graphics_full: false,
    };

    thread::spawn(move || hears_of_quotas(&tells));
    thread::spawn(move || room.goes_on(&news));
    Ok(())
}

fn hears_of_quotas(tells: &Sender<News>) {
    let heard = Quotas::heard().and_then(|quotas| {
        loop {
            if tells.send(News::Quotas(quotas.wait()?)).is_err() {
                return Ok(());
            }
        }
    });

    if let Err(errno) = heard {
        eprintln!("vde-portal: a quota that is used up is not told of: {errno}");
    }
}

impl Told {
    const UNTIL_IT_IS_SURE: Duration = Duration::from_millis(1500);

    fn steps(&mut self, full: &[Kind], now: Instant) -> Vec<Step> {
        const NOT_TWICE_WITHIN: Duration = Duration::from_secs(60);

        self.full_since.retain(|kind, _| full.contains(kind));

        for kind in full {
            self.full_since.entry(*kind).or_insert(now);
        }

        let gone = self.shown.extract_if(.., |kind| !full.contains(kind));
        let mut steps: Vec<Step> = gone.map(Step::TakeBack).collect();

        for kind in full {
            let has_lasted = kind.is_sure_at_once()
                || now.saturating_duration_since(self.full_since[kind]) >= Self::UNTIL_IT_IS_SURE;
            let was_just_told = self
                .last
                .get(kind)
                .is_some_and(|last| now.saturating_duration_since(*last) < NOT_TWICE_WITHIN);

            if has_lasted && !was_just_told && !self.shown.contains(kind) {
                self.shown.push(*kind);
                self.last.insert(*kind, now);
                steps.push(Step::Tell(*kind));
            }
        }

        steps
    }

    fn is_unsure(&self) -> bool {
        self.full_since
            .keys()
            .any(|kind| !self.shown.contains(kind) && !self.last.contains_key(kind))
    }
}

impl Room {
    fn goes_on(mut self, news: &Receiver<News>) {
        loop {
            self.places.are_measured();
            self.tells_what_changed();

            match news.recv_timeout(self.until_the_next_look()) {
                Ok(first) => {
                    self.hears(first);

                    for more in news.try_iter() {
                        self.hears(more);
                    }
                }

                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn until_the_next_look(&self) -> Duration {
        const WHILE_SOMETHING_IS_FULL: Duration = Duration::from_secs(5);
        const WHILE_LITTLE_IS_LEFT: Duration = Duration::from_secs(10);

        if self.told.is_unsure() {
            Told::UNTIL_IT_IS_SURE
        } else if self.places.is_any_full() {
            WHILE_SOMETHING_IS_FULL
        } else if self.places.is_little_left() {
            WHILE_LITTLE_IS_LEFT
        } else {
            until_the_clock_wakes_anyway(SystemTime::now())
        }
    }

    fn hears(&mut self, news: News) {
        match news {
            News::Quotas(crossings) => self.places.hear_of_quotas(&crossings),
            News::Graphics(is_full) => self.is_graphics_full = is_full,
            News::Said(message) => self.is_answered(&message),
        }
    }

    fn tells_what_changed(&mut self) {
        let mut full = self.places.full();

        full.extend(self.is_graphics_full.then_some(Kind::GraphicsMemory));

        for step in self.told.steps(&full, Instant::now()) {
            match step {
                Step::Tell(kind) => self.tells_of(kind),
                Step::TakeBack(kind) => self.takes_back(kind),
            }
        }
    }

    fn tells_of(&mut self, kind: Kind) {
        let place = self.places.full_one(kind).cloned();

        let holder = match (kind, &place) {
            (Kind::GraphicsMemory, _) => most_drawn_by(),
            (Kind::SharedMemory | Kind::Temporary, Some(place)) => most_kept_in(&place.at),
            _ => None,
        };
        let folder = opens_the_folder(kind, place.as_ref(), holder.as_ref());

        eprintln!(
            "vde-portal: {}{}",
            title_of(kind),
            place.as_ref().map_or_else(String::new, |place| format!(
                " ({}, {} bytes left)",
                place.at.display(),
                place.left
            ))
        );

        let posted = block_on(self.posts(kind, place.as_ref(), holder.as_ref(), folder.is_some()));

        match posted {
            Ok((number, service)) => {
                self.notices.insert(
                    kind,
                    Notice {
                        number,
                        service,
                        token: None,
                        folder,
                    },
                );
            }

            Err(error) => eprintln!("vde-portal: nobody was told that room ran out: {error}"),
        }
    }

    async fn posts(
        &self,
        kind: Kind,
        place: Option<&Place>,
        holder: Option<&Holder>,
        opens_a_folder: bool,
    ) -> zbus::Result<(u32, Option<String>)> {
        const AS_USUAL: i32 = -1;
        const URGENT: u8 = 2;

        let (icon, does) = if opens_a_folder {
            (own_icons::SPACE, words::free_up_space())
        } else {
            (own_icons::TASKS, words::open_task_manager())
        };
        let program = vde_programs::own(icon).map_or_else(String::new, |own| own.name);

        let hints = HashMap::from([
            ("urgency", Variant::from(URGENT)),
            ("desktop-entry", Variant::from(icon)),
        ]);
        let actions = [DEFAULT, does, MAKES_ROOM, does];

        let notice = (
            program,
            0_u32,
            icon,
            title_of(kind),
            body_of(kind, place, holder),
            actions.as_slice(),
            hints,
            AS_USUAL,
        );

        let reply = self
            .bus
            .call_method(Some(SERVICE), SERVICE_AT, Some(SERVICE), "Notify", &notice)
            .await?;

        posted(&reply)
    }

    fn takes_back(&mut self, kind: Kind) {
        let Some(notice) = self.notices.remove(&kind) else {
            return;
        };

        let closed = block_on(self.bus.call_method(
            notice.service.as_deref(),
            SERVICE_AT,
            Some(SERVICE),
            "CloseNotification",
            &notice.number,
        ));

        if let Err(error) = closed {
            eprintln!("vde-portal: the notice of what was full stays: {error}");
        }
    }

    fn is_answered(&mut self, message: &Message) {
        let header = message.header();
        let from = header.sender().map(|sender| sender.as_str());
        let member = header.member().map_or("", |member| member.as_str());
        let Ok((number, said)) = message.body().deserialize::<(u32, String)>() else {
            return;
        };

        let asked = self
            .notices
            .iter_mut()
            .find(|(_, notice)| notice.number == number && notice.service.as_deref() == from);
        let Some((&kind, notice)) = asked else {
            return;
        };

        match (member, &*said) {
            ("ActivationToken", _) => notice.token = Some(said),

            ("ActionInvoked", DEFAULT | MAKES_ROOM) => {
                if let Some(notice) = self.notices.remove(&kind) {
                    opens(notice);
                }
            }

            _ => {}
        }
    }
}

fn opens_the_folder(kind: Kind, place: Option<&Place>, holder: Option<&Holder>) -> Option<PathBuf> {
    let is_held_by_an_app = matches!(holder, Some(Holder::App { .. }));

    match kind {
        Kind::GraphicsMemory => None,
        Kind::SharedMemory | Kind::Temporary if is_held_by_an_app => None,
        _ => place.map(|place| place.at.clone()),
    }
}

fn title_of(kind: Kind) -> &'static str {
    match kind {
        Kind::SharedMemory => words::shared_memory_is_full(),
        Kind::Temporary => words::temporary_storage_is_full(),
        Kind::Disk => words::disk_is_full(),
        Kind::GraphicsMemory => words::graphics_memory_is_full(),
    }
}

fn body_of(kind: Kind, place: Option<&Place>, holder: Option<&Holder>) -> String {
    match (holder, place) {
        (Some(Holder::App { name, size }), _) => words::app_uses_most(name, sized(*size)),
        (Some(Holder::Files { name, size }), _) => words::files_use_most(name, sized(*size)),

        (None, Some(place)) if kind == Kind::Disk => words::disk_has_left(sized(place.left)),
        (None, _) => words::apps_may_stop_working().to_owned(),
    }
}

fn opens(notice: Notice) {
    let Notice { token, folder, .. } = notice;

    let environment: Vec<_> = token
        .map(|token| ("XDG_ACTIVATION_TOKEN", token))
        .into_iter()
        .collect();

    let opened = match folder {
        Some(folder) => shows_what_fills(&folder, &environment),
        None => vde_programs::own(own_icons::TASKS)
            .map_or(Ok(()), |tasks| vde_programs::start(&tasks, &environment)),
    };

    if let Err(error) = opened {
        eprintln!("vde-portal: what makes room is not opened: {error}");
    }
}

fn shows_what_fills(folder: &Path, environment: &[(&str, String)]) -> vde_programs::Result<()> {
    vde_programs::own(own_icons::SPACE).map_or(Ok(()), |space| {
        vde_programs::open(&space, &[folder.to_owned()], environment)
    })
}

fn until_the_clock_wakes_anyway(now: SystemTime) -> Duration {
    const A_MINUTE: u64 = 60;
    const A_LITTLE_AFTER: Duration = Duration::from_millis(20);

    let gone = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let within = Duration::new(gone.as_secs() % A_MINUTE, gone.subsec_nanos());

    Duration::from_secs(A_MINUTE).saturating_sub(within) + A_LITTLE_AFTER
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        time::{Duration, Instant, UNIX_EPOCH},
    };

    use super::{
        Holder, Kind, Place, Step, Told, body_of, opens_the_folder, until_the_clock_wakes_anyway,
    };

    fn shared_memory() -> Place {
        Place::at(Kind::SharedMemory, PathBuf::from("/dev/shm"), 7)
    }

    #[test]
    fn what_is_full_is_told_of_once_and_taken_back_as_there_is_room_again() {
        let mut told = Told::default();
        let now = Instant::now();
        let soon = now + Duration::from_secs(5);

        assert_eq!(
            told.steps(&[Kind::SharedMemory], now),
            [Step::Tell(Kind::SharedMemory)]
        );
        assert_eq!(told.steps(&[Kind::SharedMemory], soon), []);
        assert_eq!(told.steps(&[], soon), [Step::TakeBack(Kind::SharedMemory)]);
        assert_eq!(told.steps(&[], soon), []);
    }

    #[test]
    fn what_fills_again_and_again_is_told_of_once_a_minute_at_most() {
        let mut told = Told::default();
        let now = Instant::now();
        let after = |seconds| now + Duration::from_secs(seconds);

        told.steps(&[Kind::Disk], now);
        told.steps(&[], after(10));

        assert_eq!(told.steps(&[Kind::Disk], after(20)), []);
        assert_eq!(
            told.steps(&[Kind::Disk], after(61)),
            [Step::Tell(Kind::Disk)]
        );
    }

    #[test]
    fn graphics_memory_that_is_short_for_a_moment_is_not_told_of() {
        let mut told = Told::default();
        let now = Instant::now();
        let after = |milliseconds| now + Duration::from_millis(milliseconds);

        assert_eq!(told.steps(&[Kind::GraphicsMemory], now), []);
        assert!(told.is_unsure());
        assert_eq!(told.steps(&[], after(200)), []);
        assert!(!told.is_unsure());

        assert_eq!(told.steps(&[Kind::GraphicsMemory], after(300)), []);
        assert_eq!(
            told.steps(&[Kind::GraphicsMemory], after(1800)),
            [Step::Tell(Kind::GraphicsMemory)]
        );
    }

    #[test]
    fn an_app_is_closed_in_the_task_manager_and_files_are_found_in_disk_usage() {
        let place = shared_memory();
        let app = Holder::App {
            name: "Firefox".to_owned(),
            size: 2_000_000_000,
        };
        let files = Holder::Files {
            name: "build".to_owned(),
            size: 9_000_000_000,
        };
        let opened =
            |holder: Option<&Holder>| opens_the_folder(Kind::SharedMemory, Some(&place), holder);

        assert_eq!(opened(Some(&app)), None);
        assert_eq!(opened(Some(&files)), Some(PathBuf::from("/dev/shm")));
        assert_eq!(opened(None), Some(PathBuf::from("/dev/shm")));
        assert!(body_of(Kind::SharedMemory, Some(&place), Some(&app)).contains("Firefox"));
        assert!(body_of(Kind::SharedMemory, Some(&place), Some(&files)).contains("build"));
        assert!(!body_of(Kind::SharedMemory, Some(&place), None).is_empty());
    }

    #[test]
    fn the_drives_are_looked_at_as_the_clock_goes_on_and_not_in_between() {
        let at = |seconds, milliseconds| {
            until_the_clock_wakes_anyway(
                UNIX_EPOCH + Duration::from_secs(seconds) + Duration::from_millis(milliseconds),
            )
        };

        assert_eq!(at(3600, 0), Duration::from_millis(60_020));
        assert_eq!(at(3659, 500), Duration::from_millis(520));
    }
}
