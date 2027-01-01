use std::{collections::HashMap, path::PathBuf, sync::Arc, thread};

use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture};
use vde_drives::{Deed, Disk, Error, Image, Kind, Move, Part, Piece, Readings, Speed, Verdict};
use vde_programs::{Dress, own_icons};
use vde_toolkit::{
    About, App, Command, Desk, Dialog, Element, Heeded, Input, Post, Stepping, Visited,
    config::Settings,
    own_name,
    widgets::{Icon, Measure, Rect},
};
use vde_work::{Asked, Choosing, Rule, Sort, Wanted};

use crate::{
    asking::{Asks, Erase, Erasing},
    bench::{BENCH, Errand, Finished, Outcome, Seen, Underway},
    history::History,
    moves,
    naming::{part_called, told_of_an_errand, told_of_an_error, told_of_the_end},
    view, words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Drive,
    Health,
}

type Visit = (Option<String>, Page);

#[derive(Clone, Debug)]
pub enum Source {
    Disk(Box<Disk>),
    Part(Box<Part>),
}

#[derive(Clone, Debug)]
pub enum Message {
    Icons(Option<Picture>, Option<Picture>),
    Seen(Arc<Seen>),
    Underway(Vec<Underway>),
    Finished(Finished),
    Measured(String, Speed),
    Readings(String, Readings),
    Remembered(History),
    MovesLeft(Vec<Move>),
    Chooses(String),
    ChoosesPiece(u64),
    Goes(Page),
    Steps(Stepping),
    Asks(Box<Asks>),
    ShowsPassphrases,
    Does,
    NotNow,
    Begins(Box<Errand>),
    Stops(u64),
    SavesAnImage(Box<Source>),
    WritesAnImage(Box<Disk>),
    OpensAnImage,
    OpensInFiles(Box<Part>),
    Copies(String),
    Failed(String),
    TakesOutWhatIsChosen,
}

#[derive(Default)]
pub struct Disks {
    pub seen: Arc<Seen>,
    pub page: Page,
    visited: Visited<Visit>,
    pub width: f32,
    pub height: f32,
    pub asking: Option<Asks>,
    shows_passphrases: bool,
    pub history: History,
    pub moves_left: Vec<Move>,
    chosen: Option<String>,
    piece: Option<u64>,
    underway: Vec<Underway>,
    readings: HashMap<String, (u64, Readings)>,
    speeds: HashMap<String, Speed>,
    pub text_share: f32,
    icons: (Option<Picture>, Option<Picture>),
}

impl Disks {
    fn place(&self) -> Visit {
        (self.disk().map(|disk| disk.id().to_owned()), self.page)
    }

    pub fn disk(&self) -> Option<&Disk> {
        self.chosen
            .as_deref()
            .and_then(|chosen| self.seen.disk(chosen))
            .or_else(|| self.seen.disks.first())
    }

    pub fn piece<'a>(&self, disk: &'a Disk) -> Option<&'a Piece> {
        let shown = view::shown_pieces(&disk.pieces);

        shown
            .iter()
            .find(|piece| Some(view::start_of(piece)) == self.piece)
            .or_else(|| {
                shown.iter().max_by_key(|piece| match piece {
                    Piece::Part(part) => part.size,
                    Piece::Free(_) => 0,
                })
            })
            .copied()
    }

    pub fn grown(&self, wide: f32) -> f32 {
        const GROWS_BY: f32 = 0.5;

        (wide * (1.0 + (self.text_share - 1.0).max(0.0) * GROWS_BY)).round()
    }

    pub fn room(&self) -> f32 {
        let sidebar = if view::is_folded(self.width) {
            view::FOLDED
        } else {
            self.grown(view::SIDEBAR)
        };

        self.width - sidebar - 2.0 * view::AROUND
    }

    pub fn underway_on(&self, disk: &Disk) -> impl Iterator<Item = &Underway> {
        self.underway
            .iter()
            .filter(|underway| underway.disk == disk.id())
    }

    pub fn is_busy(&self, disk: &Disk) -> bool {
        self.underway_on(disk).next().is_some()
    }

    pub fn move_left_on(&self, disk: &Disk) -> Option<&Move> {
        self.moves_left
            .iter()
            .find(|left| left.is_on(disk))
            .filter(|_| !self.is_busy(disk) && !disk.is_of_the_machine())
    }

    pub fn turns_what_begins_at_start(&self, disk: &Disk, part: &Part, wanted: bool) -> bool {
        let asked = told_of_an_errand(&Errand::Does(Deed::BeginsAtStart(
            Box::new(part.clone()),
            wanted,
        )));

        self.underway_on(disk)
            .any(|underway| underway.what == asked)
    }

    pub fn is_an_image(&self, disk: &Disk) -> bool {
        matches!(disk.kind, Kind::Image(_))
    }

    pub fn measures(&self, disk: &Disk) -> Option<u64> {
        let named = words::doing_measures(&disk.name);

        self.underway_on(disk)
            .find(|underway| underway.what == named)
            .map(|underway| underway.number)
    }

    pub fn readings_of(&self, disk: &Disk) -> Option<&Readings> {
        self.readings.get(disk.id()).map(|(_, readings)| readings)
    }

    pub fn speed_of(&self, disk: &Disk) -> Option<&Speed> {
        self.speeds.get(disk.id())
    }

    pub fn used_of(&self, disk: &Disk) -> Option<(u64, u64)> {
        let used: Vec<u64> = disk
            .parts()
            .iter()
            .filter_map(|part| Some(self.seen.used.get(&part.device)?.0))
            .collect();

        (!used.is_empty()).then(|| (used.iter().sum(), disk.size))
    }

    pub fn verdict(&self, disk: &Disk) -> Option<Verdict> {
        let verdict = disk.health.as_ref()?.verdict;
        let is_worth_watching = self
            .readings_of(disk)
            .is_some_and(Readings::are_worth_watching);

        Some(if is_worth_watching {
            verdict.max(Verdict::Watch)
        } else {
            verdict
        })
    }

    fn reads_the_health(&mut self) {
        for disk in &self.seen.disks {
            let Some(health) = &disk.health else {
                continue;
            };
            let is_known = self
                .readings
                .get(disk.id())
                .is_some_and(|(looked_at, _)| *looked_at == health.looked_at);

            if !is_known {
                let before = self
                    .readings
                    .remove(disk.id())
                    .map(|(_, readings)| readings)
                    .unwrap_or_default();

                self.readings
                    .insert(disk.id().to_owned(), (health.looked_at, before));
                BENCH.reads_the_health_of(disk);
            }
        }
    }

    fn hears_of_the_end(&mut self, finished: &Finished, desk: &mut Desk<Message>) {
        match (&*finished.outcome, &finished.errand) {
            (Outcome::Failed(Error::WrongPassphrase), Errand::Does(Deed::Unlock(part, secret))) => {
                self.asking = Some(Asks::Unlocks {
                    part: part.clone(),
                    secret: secret.clone(),
                    is_wrong: true,
                });
            }

            (Outcome::Measured(speed), Errand::Measures(disk)) => {
                self.speeds.insert(disk.id().to_owned(), speed.clone());
            }

            _ => {
                if let Some((title, body)) = told_of_the_end(finished) {
                    desk.say(if body.is_empty() {
                        title
                    } else {
                        format!("{title}. {body}")
                    });
                }
            }
        }
    }

    fn steps(&mut self, by: isize) -> Heeded {
        let Some(chosen) = self.disk().map(|disk| disk.id().to_owned()) else {
            return Heeded::Not;
        };
        let at = self
            .seen
            .disks
            .iter()
            .position(|disk| disk.id() == chosen)
            .unwrap_or_default();
        let next = at.saturating_add_signed(by).min(self.seen.disks.len() - 1);

        self.chosen = Some(self.seen.disks[next].id().to_owned());
        self.piece = None;
        Heeded::Anew
    }

    fn steps_along_the_map(&mut self, by: isize) -> Heeded {
        let Some(disk) = self.disk().filter(|_| self.page == Page::Drive) else {
            return Heeded::Not;
        };
        let shown = view::shown_pieces(&disk.pieces);
        let chosen = self.piece(disk).map(view::start_of);

        let at = shown
            .iter()
            .position(|piece| Some(view::start_of(piece)) == chosen)
            .unwrap_or_default();
        let next = at
            .saturating_add_signed(by)
            .min(shown.len().saturating_sub(1));

        self.piece = shown.get(next).map(|piece| view::start_of(piece));
        Heeded::Anew
    }

    fn hears_a_key(&mut self, event: &KeyEvent) -> Heeded {
        if self.asking.is_some() || !event.modifiers.without_locks().is_empty() {
            return Heeded::Not;
        }

        let onwards = if vde_words::spoken().is_leftward() {
            -1
        } else {
            1
        };

        match event.key {
            Key::Up => self.steps(-1),
            Key::Down => self.steps(1),
            Key::Left => self.steps_along_the_map(-onwards),
            Key::Right => self.steps_along_the_map(onwards),

            Key::Escape if self.page == Page::Health => {
                self.page = Page::Drive;
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }
}

impl App for Disks {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn title(&self) -> String {
        words::disks().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::disks(),
            sentence: words::disks_about(),
            picture: self.icons.1.clone(),
        })
    }

    fn size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 980,
            height: 680,
        }
    }

    fn least_size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 560,
            height: 440,
        }
    }

    fn page(&self) -> String {
        format!(
            "{}:{:?}",
            self.disk().map(Disk::id).unwrap_or_default(),
            self.page
        )
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        Some(
            self.asking
                .as_ref()?
                .dialog(&self.seen, self.shows_passphrases),
        )
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        self.seen = BENCH.joined_by(desk.post(), desk.door().cloned());
        self.reads_the_health();
        reads_the_history(desk.post());
        reads_the_moves(desk.post());
        thread::spawn(move || {
            const SMALL: u32 = 20;
            const LARGE: u32 = 96;

            let drawn = |side| vde_programs::icon_of(own_icons::DISKS, &Dress::default(), side);

            post.send(Message::Icons(drawn(SMALL), drawn(LARGE)))
        });
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.text_share = settings.text_of(&own_name()).share() as f32;
    }

    fn is_fitted(&mut self, width: f32, height: f32) -> bool {
        let has_changed = (self.width, self.height) != (width, height);

        (self.width, self.height) = (width, height);
        has_changed
    }

    fn hears(&mut self, input: Input<'_>, _: Rect, _: &Measure, _: &mut Desk<Message>) -> Heeded {
        match input {
            Input::Key(event) => self.hears_a_key(event),
            _ => Heeded::Not,
        }
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        Some(Message::Steps(stepping))
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let is_plugged_in = self.disk().is_some_and(|disk| disk.is_plugged_in);
        let takes_out = is_plugged_in.then(|| {
            Command::new(
                Icon::Eject,
                words::take_out(),
                Message::TakesOutWhatIsChosen,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('e')))
        });

        takes_out
            .into_iter()
            .chain([
                Command::new(Icon::Open, words::open_an_image(), Message::OpensAnImage)
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
            ])
            .collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Icons(small, large) => self.icons = (small, large),

            Message::Seen(seen) => {
                self.seen = seen;
                self.reads_the_health();
                desk.renew_the_commands();
            }

            Message::Underway(underway) => self.underway = underway,

            Message::Finished(finished) => {
                self.hears_of_the_end(&finished, desk);
                reads_the_moves(desk.post());
            }

            Message::Measured(disk, speed) => {
                self.speeds.insert(disk, speed);
            }

            Message::Readings(disk, readings) => {
                if let Some(known) = self.readings.get_mut(&disk) {
                    known.1 = readings;
                }
            }

            Message::Remembered(history) => self.history = history,
            Message::MovesLeft(left) => self.moves_left = left,

            Message::Chooses(disk) => {
                self.visited.leaves(self.place());
                self.chosen = Some(disk);
                self.piece = None;
                self.page = Page::Drive;
                desk.renew_the_commands();
            }

            Message::Steps(stepping) => {
                let is_there = |(disk, _): &Visit| {
                    self.seen
                        .disks
                        .iter()
                        .any(|known| Some(known.id()) == disk.as_deref())
                };

                if let Some((disk, page)) = self.visited.steps(stepping, self.place(), is_there) {
                    self.chosen = disk;
                    self.piece = None;
                    self.page = page;
                    desk.renew_the_commands();
                }
            }

            Message::ChoosesPiece(start) => self.piece = Some(start),

            Message::Goes(page) => {
                self.visited.leaves(self.place());
                self.page = page;
                reads_the_history(desk.post());
            }

            Message::Asks(asks) => {
                self.shows_passphrases &= self.asking.is_some();
                self.asking = Some(*asks);
            }

            Message::NotNow => self.asking = None,
            Message::ShowsPassphrases => self.shows_passphrases = !self.shows_passphrases,

            Message::Does => {
                let can_be_done = self
                    .asking
                    .as_ref()
                    .is_some_and(|asks| asks.can_be_done(&self.seen));

                if let Some(errand) = self
                    .asking
                    .take_if(|_| can_be_done)
                    .and_then(|asks| asks.errand())
                {
                    BENCH.begins(errand);
                }
            }

            Message::Begins(errand) => BENCH.begins(*errand),
            Message::Stops(number) => BENCH.stops(number),

            Message::SavesAnImage(source) => {
                let name = match &*source {
                    Source::Disk(disk) => disk.name.clone(),
                    Source::Part(part) => part_called(part),
                };

                saves_an_image(*source, format!("{}.img", name.replace('/', "-")), desk);
            }

            Message::WritesAnImage(disk) => writes_an_image(disk, desk),
            Message::OpensAnImage => opens_an_image(desk),

            Message::OpensInFiles(part) => {
                let post = desk.post();

                thread::spawn(move || {
                    let opened = vde_programs::open_the_drive(
                        &part.device,
                        &vde_toolkit::said_to_a_new_program(),
                    );

                    if let Err(error) = opened {
                        post.send(Message::Failed(error.to_string()));
                    }
                });
            }

            Message::Copies(text) => {
                desk.copy(text);
                desk.say(words::is_copied());
            }

            Message::Failed(why) => desk.say(why),

            Message::TakesOutWhatIsChosen => {
                if let Some(disk) = self
                    .disk()
                    .filter(|disk| disk.is_plugged_in && !self.is_busy(disk))
                {
                    let disk = Box::new(disk.clone());

                    BENCH.begins(Errand::Does(if matches!(disk.kind, Kind::Image(_)) {
                        Deed::CloseTheImage(disk)
                    } else {
                        Deed::TakeOut(disk)
                    }));
                }
            }
        }
    }
}

fn reads_the_history(post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || post.send(Message::Remembered(History::read())));
}

fn reads_the_moves(post: Post<Message>) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || post.send(Message::MovesLeft(moves::left())));
}

fn chosen(
    choosing: Choosing,
    desk: &Desk<Message>,
    told: impl FnOnce(PathBuf) -> Message + Send + 'static,
) {
    let post: Post<Message> = desk.post();

    thread::spawn(move || {
        let choosing = Choosing {
            parent: post.name_of_the_window(),
            ..choosing
        };

        match choosing.put(&Asked::default()) {
            Ok(chosen) => {
                if let Some(path) = chosen.and_then(|chosen| chosen.paths.into_iter().next()) {
                    post.send(told(path));
                }
            }

            Err(error) => {
                post.send(Message::Failed(error.to_string()));
            }
        }
    });
}

fn images_of(endings: &[&str]) -> Vec<Sort> {
    vec![
        Sort {
            name: words::images().to_owned(),
            rules: endings
                .iter()
                .map(|ending| Rule::Named((*ending).to_owned()))
                .collect(),
        },
        Sort {
            name: words::every_file().to_owned(),
            rules: vec![Rule::Named("*".to_owned())],
        },
    ]
}

fn saves_an_image(source: Source, name: String, desk: &Desk<Message>) {
    chosen(
        Choosing {
            title: words::save_an_image().to_owned(),
            wanted: Wanted::ANewFile { name },
            ..Choosing::default()
        },
        desk,
        move |path| {
            Message::Begins(Box::new(match source {
                Source::Disk(disk) => Errand::SavesADisk(disk, path),
                Source::Part(part) => Errand::SavesAPart(part, path),
            }))
        },
    );
}

fn writes_an_image(disk: Box<Disk>, desk: &Desk<Message>) {
    chosen(
        Choosing {
            title: words::choose_what_to_write().to_owned(),
            sorts: images_of(&[
                "*.iso",
                "*.img",
                "*.raw",
                "*.img.xz",
                "*.img.gz",
                "*.img.zst",
                "*.img.bz2",
                "*.iso.xz",
                "*.iso.gz",
                "*.raw.xz",
                "*.raw.zst",
            ]),
            ..Choosing::default()
        },
        desk,
        move |path| match Image::of(&path) {
            Ok(image) => Message::Asks(Box::new(Asks::Erases(Erasing {
                what: Erase::Image(disk, path, image),
                typed: String::new(),
            }))),
            Err(error) => Message::Failed(told_of_an_error(&error)),
        },
    );
}

fn opens_an_image(desk: &Desk<Message>) {
    chosen(
        Choosing {
            title: words::open_an_image().to_owned(),
            sorts: images_of(&["*.iso", "*.img", "*.raw"]),
            ..Choosing::default()
        },
        desk,
        |path| Message::Begins(Box::new(Errand::Does(Deed::OpenAnImage(path)))),
    );
}
