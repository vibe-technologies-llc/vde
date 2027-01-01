use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs::File,
    io::Write,
    ops::Range,
    os::{fd::OwnedFd, unix::net::UnixStream},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use vde_core::{DmaBuf, Size};
use vde_render::Reader;
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
    image_capture_source::v1::client::ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
        ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
    },
};

use super::{Desk, Pane, Program, screen};
use crate::{
    across::{
        Copied, FromOthers, Kind, Lacking, Parcels, Party, Sent, Ships, Turn, carry_over,
        look_across,
    },
    error::{Error, Result},
    shell::{Attached, Drawn, Rows, Shell, Stale, SurfaceId, Unread},
};

const WHOLE: Range<u32> = 0..u32::MAX;
const SIZE: Size = Size {
    width: 10,
    height: 10,
};

#[derive(Default)]
struct Workshop {
    taken: RefCell<Vec<(Reader, Range<u32>)>>,
    drawing: RefCell<Vec<UnixStream>>,
    parcels: Rc<()>,
    is_slow: Cell<bool>,
    lends_nothing: Cell<bool>,
}

struct Crate {
    kind: Kind,
    reader: Reader,
    workshop: Rc<Workshop>,
    _counted: Rc<()>,
}

struct Shown {
    attached: Rc<Attached>,
    copy: Option<Rc<Copied<Crate>>>,
}

struct Gpu {
    workshop: Rc<Workshop>,
    parcels: Parcels<Rc<Workshop>>,
    of_others: FromOthers<Crate>,
    kept: HashMap<SurfaceId, Shown>,
    shows: Vec<&'static str>,
    reads: bool,
    takes_what_is_lent: bool,
}

struct Film {
    program: Program,
    session: ExtImageCopyCaptureSessionV1,
    size: (i32, i32),
}

struct Two {
    desk: Desk,
    program: Program,
    pane: Pane,
    gpus: Vec<Gpu>,
}

impl Ships for Rc<Workshop> {
    type Original = ();
    type Parcel = Crate;

    fn original(&self, _: &DmaBuf) -> Result<()> {
        Ok(())
    }

    fn parcel(&self, kind: Kind, reader: Reader) -> Result<Crate> {
        if self.lends_nothing.get() && matches!(reader, Reader::AnotherGpu) {
            return Err(Error::CopyLendsNothing);
        }

        Ok(Crate {
            kind,
            reader,
            workshop: Self::clone(self),
            _counted: Rc::clone(&self.parcels),
        })
    }

    fn fits(parcel: &Crate, kind: Kind, reader: Reader) -> bool {
        parcel.kind == kind && parcel.reader == reader
    }

    fn is_done(_: &Crate) -> bool {
        true
    }

    fn takes(parcel: &Crate, (): &(), rows: Range<u32>) -> Result<Option<OwnedFd>> {
        let workshop = &parcel.workshop;

        workshop.taken.borrow_mut().push((parcel.reader, rows));

        Ok(workshop.is_slow.get().then(|| {
            let (fence, draws) = UnixStream::pair().unwrap();

            workshop.drawing.borrow_mut().push(draws);
            fence.into()
        }))
    }

    fn lent(parcel: &Crate, Kind { size, format }: Kind) -> Result<Option<DmaBuf>> {
        Ok(matches!(parcel.reader, Reader::AnotherGpu).then(|| DmaBuf {
            memory: File::open("/dev/null").unwrap().into(),
            memory_of_colour: None,
            size,
            format,
            modifier: DmaBuf::LINEAR,
            planes: Vec::new(),
        }))
    }
}

impl Gpu {
    fn that(reads: bool, shows: &[&'static str]) -> Self {
        Self {
            workshop: Rc::default(),
            parcels: Parcels::default(),
            of_others: FromOthers::default(),
            kept: HashMap::new(),
            shows: shows.to_vec(),
            reads,
            takes_what_is_lent: true,
        }
    }

    fn keep(
        &mut self,
        surface: SurfaceId,
        (attached, copy): (&Rc<Attached>, Option<Rc<Copied<Crate>>>),
        rows: &Rows,
    ) {
        self.of_others.has_another(surface);

        if self.reads || copy.is_some() {
            let shown = Shown {
                attached: Rc::clone(attached),
                copy: copy.filter(|_| !self.reads),
            };

            self.kept.insert(surface, shown);
        } else {
            let lacking = Lacking {
                attached: Rc::clone(attached),
                rows: rows.clone(),
                why: None,
            };

            self.of_others.lacks(surface, lacking);
        }
    }

    fn taken(&self) -> Vec<Range<u32>> {
        let taken = self.workshop.taken.take();

        taken.into_iter().map(|(_, rows)| rows).collect()
    }

    fn many_parcels(&self) -> usize {
        Rc::strong_count(&self.workshop.parcels) - 1
    }

    fn shows_a_copy(&self) -> bool {
        self.kept.values().any(|shown| shown.copy.is_some())
    }
}

fn carried(kept: &HashMap<SurfaceId, Shown>) -> impl Iterator<Item = (SurfaceId, &Rc<Attached>)> {
    kept.iter()
        .filter(|(_, shown)| shown.copy.is_some())
        .map(|(surface, shown)| (*surface, &shown.attached))
}

impl Party for Gpu {
    type Parcel = Crate;

    fn of_others(&self) -> &FromOthers<Crate> {
        &self.of_others
    }

    fn of_others_mut(&mut self) -> &mut FromOthers<Crate> {
        &mut self.of_others
    }

    fn reads(&mut self, _: &Drawn) -> bool {
        self.reads
    }

    fn carries(
        &mut self,
        surface: SurfaceId,
        drawn: &Arc<Drawn>,
        turn: Turn<'_>,
    ) -> Result<Option<Sent<Crate>>> {
        self.parcels.carry(&self.workshop, surface, drawn, turn)
    }

    fn carries_by_hand(&mut self) {
        self.parcels.goes_by_hand();
    }

    fn takes(&mut self, copy: &Rc<Copied<Crate>>) -> bool {
        self.takes_what_is_lent || copy.memory.is_none()
    }

    fn has_any_from_others(&self) -> bool {
        self.of_others.lacks_any() || self.shows_a_copy()
    }

    fn looks_across(&mut self, shell: &Shell) -> Vec<(SurfaceId, Rc<Attached>)> {
        let mut shown = shell.shown_on(self.shows.iter().copied());

        shown.extend(shell.captured_on(self.shows.iter().copied()));

        let lacking = self.of_others.looks(carried(&self.kept), &shown);

        self.kept
            .retain(|surface, _| self.of_others.still_shows(*surface, &shown));
        lacking
    }

    fn keeps_parcels_only_of(&mut self, surfaces: &HashSet<SurfaceId>) {
        self.parcels.keeps_only(surfaces);
    }

    fn takes_what_came_over(&mut self) -> bool {
        let arrived = self.of_others.arrived();
        let has_come = !arrived.is_empty();

        for (surface, coming) in arrived {
            self.keep(surface, (&coming.attached, Some(coming.copy)), &Rows::ALL);
        }

        has_come
    }

    fn goes_without(&mut self, surface: SurfaceId, copying: Option<&Error>) {
        self.of_others.goes_without(surface, copying);
        self.of_others.lets_go_of(surface);
        self.kept.remove(&surface);
    }
}

impl Two {
    fn with(second_reads: bool, second_shows: &[&'static str]) -> Self {
        let mut desk = Desk::with_a_gpu(None);

        desk.shell
            .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

        let mut program = desk.enter();

        let pane = program.opened(&mut desk, SIZE.width, SIZE.height);

        drop(desk.shell.unread());

        let mut two = Self {
            desk,
            program,
            pane,
            gpus: vec![
                Gpu::that(true, &["DP-1"]),
                Gpu::that(second_reads, second_shows),
            ],
        };

        two.draws(0..10);
        two
    }

    fn commits(&mut self, rows: Range<i32>) {
        let (width, height) = (SIZE.width, SIZE.height);
        let Pane { surface, .. } = &self.pane;

        surface.attach(Some(&self.program.drawn(width, height)), 0, 0);
        surface.damage_buffer(0, rows.start, width, rows.end - rows.start);
        surface.commit();
        self.desk.talk(&mut self.program);
    }

    fn turns(&mut self) {
        let shell = &mut self.desk.shell;

        shell.let_through_what_is_drawn();
        carry_over(&mut self.gpus, shell);

        for (surface, Unread { mut attached, rows }) in shell.unread() {
            let copy: Option<Rc<Copied<Crate>>> =
                attached.copy.take().and_then(|copy| copy.downcast().ok());
            let attached = Rc::new(attached);

            for gpu in &mut self.gpus {
                gpu.keep(surface, (&attached, copy.clone()), &rows);
            }
        }

        if shell.was_stale(Duration::ZERO) == Stale::Everywhere {
            for gpu in &mut self.gpus {
                gpu.of_others.looks_again();
            }
        }

        look_across(&mut self.gpus, shell);
        look_across(&mut self.gpus, shell);
        self.desk.talk(&mut self.program);
    }

    fn draws(&mut self, rows: Range<i32>) {
        self.commits(rows);
        self.turns();
    }

    fn second_shows(&mut self, screens: &[&'static str]) {
        self.gpus[1].shows = screens.to_vec();
        self.gpus[1].of_others.looks_again();
        self.turns();
    }

    fn puts_the_window_away(&mut self) {
        self.desk.shell.minimize_the_focused();
        self.turns();
    }

    fn films_the_window(&mut self) -> Film {
        let mut program = self.desk.enter();

        let _list: ExtForeignToplevelListV1 = program.global();

        self.desk.talk(&mut program);

        let source = program
            .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
            .create_source(&program.heard.listed[0], &program.handle, ());
        let session = program.session(&source);

        self.desk.talk(&mut program);
        self.turns();

        Film {
            program,
            session,
            size: (SIZE.width, SIZE.height),
        }
    }

    fn films_the_screen(&mut self) -> Film {
        let mut program = self.desk.enter();

        let session = program.session_of_the_screen();

        self.desk.talk(&mut program);

        Film {
            program,
            session,
            size: (1000, 800),
        }
    }

    fn asks_for_a_picture(&mut self, film: &mut Film) -> ExtImageCopyCaptureFrameV1 {
        let frame = film.program.capture(&film.session, film.size);

        self.desk.talk(&mut film.program);
        self.turns();
        frame
    }

    fn captures_on_the_second(&mut self) -> usize {
        let Gpu {
            of_others, kept, ..
        } = &self.gpus[1];

        let on_their_way = of_others.on_their_way(|surface| kept.contains_key(&surface));
        let due = self.desk.shell.captures_due("DP-1", &on_their_way);
        let many = due.len();

        for capture in due {
            capture.was_taken(Duration::ZERO, None);
        }

        many
    }

    fn lets_go_of(&mut self, film: &mut Film, frame: &ExtImageCopyCaptureFrameV1) {
        frame.destroy();
        self.desk.talk(&mut film.program);
    }

    fn is_copied(&self) {
        for mut draws in self.gpus[0].workshop.drawing.take() {
            draws.write_all(b"copied").unwrap();
        }
    }
}

#[test]
fn a_window_on_the_screens_of_its_own_card_is_never_copied() {
    let mut two = Two::with(false, &["DP-2"]);

    two.draws(0..10);
    two.draws(2..4);

    assert_eq!(two.gpus[0].taken(), []);
    assert_eq!(two.gpus[0].many_parcels(), 0);
    assert!(two.gpus[1].kept.is_empty());
    assert!(two.desk.shell.carries_nothing_over());
}

#[test]
fn a_picture_that_both_cards_read_is_never_copied() {
    let mut two = Two::with(true, &["DP-1"]);

    two.draws(2..4);

    assert_eq!(two.gpus[0].taken(), []);
    assert_eq!(two.gpus[1].kept.len(), 1);
    assert!(!two.gpus[1].shows_a_copy());
}

#[test]
fn a_window_on_the_other_cards_screen_is_copied_once_for_each_commit_and_then_only_what_changed() {
    let mut two = Two::with(false, &["DP-1"]);

    assert_eq!(two.gpus[0].taken(), [WHOLE]);
    assert!(two.gpus[1].shows_a_copy());

    two.draws(0..1);
    two.draws(0..1);
    two.gpus[0].taken();

    two.draws(2..4);
    two.draws(5..6);
    two.draws(7..9);

    assert_eq!(two.gpus[0].taken(), [0..4, 2..6, 5..9]);
    assert!(two.gpus[0].many_parcels() <= 3);
}

#[test]
fn the_screen_shows_what_it_showed_until_the_copy_is_made_and_the_buffer_comes_back_after_it() {
    let mut two = Two::with(false, &["DP-1"]);

    two.draws(0..10);
    two.gpus[0].workshop.is_slow.set(true);

    let released = two.program.heard.released;
    let shown = |two: &Two| {
        two.gpus[1]
            .kept
            .values()
            .next()
            .unwrap()
            .attached
            .raw
            .clone()
    };
    let before = shown(&two);

    two.draws(0..10);

    assert_eq!(shown(&two), before);
    assert_eq!(two.program.heard.released, released);
    assert_eq!(two.desk.shell.fences().count(), 1);

    two.is_copied();
    two.turns();

    assert_ne!(shown(&two), before);
    assert_eq!(two.program.heard.released, released + 1);
}

#[test]
fn a_window_that_comes_to_the_other_cards_screen_is_shown_there_once_its_copy_is_made() {
    let mut two = Two::with(false, &["DP-2"]);

    two.gpus[0].workshop.is_slow.set(true);
    two.second_shows(&["DP-1"]);

    assert!(!two.gpus[1].shows_a_copy());
    assert_eq!(two.gpus[1].of_others.fences().count(), 1);

    two.is_copied();
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.gpus[1].of_others.fences().count(), 0);
    assert_eq!(two.gpus[0].taken(), [WHOLE]);
}

#[test]
fn the_memory_of_the_copies_is_let_go_of_once_the_window_leaves_the_other_cards_screens() {
    let mut two = Two::with(false, &["DP-1"]);

    for _ in 0..4 {
        two.draws(0..10);
    }

    assert!(two.gpus[0].many_parcels() > 0);

    two.second_shows(&["DP-2"]);

    assert_eq!(two.gpus[0].many_parcels(), 0);
    assert!(two.gpus[1].kept.is_empty());
    assert!(two.desk.shell.carries_nothing_over());

    two.gpus[0].taken();
    two.draws(0..10);

    assert_eq!(two.gpus[0].taken(), []);
}

#[test]
fn a_copy_that_the_other_card_cannot_take_goes_through_the_processor() {
    let mut two = Two::with(false, &["DP-2"]);

    two.gpus[1].takes_what_is_lent = false;
    two.second_shows(&["DP-1"]);
    two.draws(0..10);

    assert_eq!(
        two.gpus[0].workshop.taken.take(),
        [
            (Reader::AnotherGpu, WHOLE),
            (Reader::TheProcessor, WHOLE),
            (Reader::TheProcessor, WHOLE),
        ]
    );
    assert!(two.gpus[1].shows_a_copy());
}

#[test]
fn a_card_that_lends_no_memory_hands_its_copies_through_the_processor() {
    let mut two = Two::with(false, &["DP-2"]);

    two.gpus[0].workshop.lends_nothing.set(true);
    two.second_shows(&["DP-1"]);

    assert_eq!(
        two.gpus[0].workshop.taken.take(),
        [(Reader::TheProcessor, WHOLE)]
    );
    assert!(two.gpus[1].shows_a_copy());
}

#[test]
fn a_picture_that_no_card_reads_is_left_out_and_holds_no_commit_up() {
    let mut two = Two::with(false, &["DP-1"]);

    two.gpus[0].reads = false;
    two.draws(0..10);
    two.draws(0..10);

    assert!(two.gpus.iter().all(|gpu| gpu.kept.is_empty()));
    assert!(
        two.desk
            .shell
            .surfaces
            .values()
            .all(|surface| surface.queued.is_empty())
    );
}

#[test]
fn after_a_card_was_lost_its_pictures_are_copied_wholly_while_what_there_was_stays() {
    let mut two = Two::with(false, &["DP-1"]);

    two.draws(0..10);
    two.gpus[0].taken();
    two.gpus[0].parcels = Parcels::default();
    two.gpus[0].workshop.is_slow.set(true);

    let Gpu {
        of_others, kept, ..
    } = &mut two.gpus[1];

    of_others.asks_anew(carried(kept));
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.gpus[0].taken(), [WHOLE]);

    two.is_copied();
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert!(!two.gpus[1].of_others.lacks_any());
}

#[test]
fn no_more_than_a_few_copies_of_a_window_are_kept_and_a_commit_goes_on_without_one() {
    let mut two = Two::with(false, &["DP-2"]);

    two.commits(0..10);
    two.desk.shell.let_through_what_is_drawn();

    let unread = two.desk.shell.unread();
    let (surface, Unread { attached, .. }) = &unread[0];
    let drawn = attached.drawn().unwrap();
    let workshop = Rc::<Workshop>::default();
    let mut parcels = Parcels::default();

    let mut carry = || {
        parcels
            .carry(&workshop, *surface, drawn, Turn::InOrder(&Rows::ALL))
            .unwrap()
            .map(|sent| sent.copy)
    };

    let held: Vec<_> = std::iter::from_fn(&mut carry).take(100).collect();

    assert_eq!(held.len(), 5);

    drop(held);

    assert!(carry().is_some());
    assert_eq!(Rc::strong_count(&workshop.parcels), 6);
}

#[test]
fn a_window_is_shown_on_the_screens_it_lies_on_and_on_no_other() {
    let two = Two::with(true, &["DP-2"]);

    let window = *two.gpus[0].kept.keys().next().unwrap();
    let shown_on = |screens: &[&'static str]| two.desk.shell.shown_on(screens.iter().copied());

    assert_eq!(shown_on(&["DP-1"]), HashSet::from([window]));
    assert_eq!(shown_on(&["DP-1", "DP-2"]), HashSet::from([window]));
    assert_eq!(shown_on(&["DP-2"]), HashSet::new());
    assert_eq!(shown_on(&[]), HashSet::new());
}

#[test]
fn a_commit_that_lays_its_picture_otherwise_is_copied_wholly() {
    let mut two = Two::with(false, &["DP-1"]);

    for _ in 0..4 {
        two.draws(0..1);
    }

    two.gpus[0].taken();
    two.pane.surface.set_buffer_scale(2);
    two.pane.surface.damage(0, 0, 1, 1);
    two.draws(0..1);

    assert_eq!(two.gpus[0].taken(), [WHOLE]);
}

#[test]
fn a_window_on_no_screen_of_the_other_card_is_copied_as_long_as_it_is_captured_there() {
    let mut two = Two::with(false, &["DP-1"]);

    two.puts_the_window_away();
    two.gpus[0].taken();
    two.draws(0..10);

    assert_eq!(two.gpus[0].taken(), []);
    assert_eq!(two.gpus[0].many_parcels(), 0);

    let mut film = two.films_the_window();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.gpus[0].taken(), [WHOLE]);

    two.draws(0..10);

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.gpus[0].taken(), [WHOLE]);

    film.session.destroy();
    two.desk.talk(&mut film.program);
    two.turns();

    assert_eq!(two.gpus[0].many_parcels(), 0);
    assert!(two.gpus[1].kept.is_empty());
    assert!(two.desk.shell.carries_nothing_over());

    two.draws(0..10);

    assert_eq!(two.gpus[0].taken(), []);
}

#[test]
fn a_window_captured_on_a_screen_of_its_own_card_is_not_copied_for_the_other() {
    let mut two = Two::with(false, &["DP-2"]);

    two.puts_the_window_away();
    two.films_the_window();
    two.draws(0..10);

    assert_eq!(two.gpus[0].taken(), []);
    assert!(two.gpus[1].kept.is_empty());
}

#[test]
fn a_picture_of_a_window_waits_for_its_copy_and_then_shows_it() {
    let mut two = Two::with(false, &["DP-1"]);

    two.puts_the_window_away();
    two.gpus[0].workshop.is_slow.set(true);

    let mut film = two.films_the_window();

    let frame = two.asks_for_a_picture(&mut film);

    assert_eq!(two.captures_on_the_second(), 0);

    two.is_copied();
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.captures_on_the_second(), 1);

    two.lets_go_of(&mut film, &frame);
    two.asks_for_a_picture(&mut film);

    assert_eq!(two.captures_on_the_second(), 0);

    two.draws(0..10);

    assert_eq!(two.captures_on_the_second(), 0);

    two.is_copied();
    two.turns();

    assert_eq!(two.captures_on_the_second(), 1);
}

#[test]
fn a_picture_asked_for_by_a_session_that_is_gone_is_still_copied_and_the_copy_let_go_of_after_it() {
    let mut two = Two::with(false, &["DP-1"]);

    two.puts_the_window_away();
    two.gpus[0].workshop.is_slow.set(true);

    let mut film = two.films_the_window();

    two.asks_for_a_picture(&mut film);
    film.session.destroy();
    two.desk.talk(&mut film.program);
    two.turns();

    assert_eq!(two.captures_on_the_second(), 0);

    two.is_copied();
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.captures_on_the_second(), 1);

    two.turns();

    assert_eq!(two.gpus[0].many_parcels(), 0);
    assert!(two.gpus[1].kept.is_empty());
}

#[test]
fn a_window_whose_picture_no_card_reads_does_not_hold_its_capture_up() {
    let mut two = Two::with(false, &["DP-1"]);

    two.gpus[0].reads = false;
    two.puts_the_window_away();
    two.draws(0..10);

    let mut film = two.films_the_window();

    two.asks_for_a_picture(&mut film);

    assert!(two.gpus[1].kept.is_empty());
    assert_eq!(two.captures_on_the_second(), 1);
}

#[test]
fn nothing_is_copied_for_a_capture_where_both_cards_read_the_picture_or_there_is_one() {
    let mut two = Two::with(true, &["DP-1"]);

    two.puts_the_window_away();

    let mut film = two.films_the_window();

    two.asks_for_a_picture(&mut film);

    assert_eq!(two.captures_on_the_second(), 1);
    assert_eq!(two.gpus[0].taken(), []);
    assert!(two.desk.shell.carries_nothing_over());

    let mut alone = Two::with(true, &["DP-1"]);

    alone.gpus.truncate(1);
    alone.puts_the_window_away();

    let mut film = alone.films_the_window();

    alone.asks_for_a_picture(&mut film);
    alone.draws(0..10);

    assert_eq!(alone.gpus[0].taken(), []);
    assert!(alone.desk.shell.carries_nothing_over());
    assert!(
        alone
            .desk
            .shell
            .captured_on(["DP-1"].into_iter())
            .is_empty()
    );
}

#[test]
fn the_first_picture_of_a_screen_waits_for_a_window_that_comes_to_it() {
    let mut two = Two::with(false, &["DP-2"]);

    two.gpus[0].workshop.is_slow.set(true);
    two.second_shows(&["DP-1"]);

    let mut film = two.films_the_screen();

    two.asks_for_a_picture(&mut film);

    assert_eq!(two.captures_on_the_second(), 0);

    two.is_copied();
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.captures_on_the_second(), 1);
}

#[test]
fn a_film_of_a_screen_goes_on_without_a_copy_and_has_another_picture_once_it_is_there() {
    let mut two = Two::with(false, &["DP-1"]);

    let mut film = two.films_the_screen();

    let first = two.asks_for_a_picture(&mut film);

    assert_eq!(two.captures_on_the_second(), 1);

    two.lets_go_of(&mut film, &first);
    two.second_shows(&["DP-2"]);
    two.draws(0..10);
    two.gpus[0].workshop.is_slow.set(true);
    two.second_shows(&["DP-1"]);

    let second = two.asks_for_a_picture(&mut film);

    assert!(two.gpus[1].kept.is_empty());
    assert_eq!(two.captures_on_the_second(), 1);

    two.lets_go_of(&mut film, &second);
    two.asks_for_a_picture(&mut film);

    assert_eq!(two.captures_on_the_second(), 0);

    two.is_copied();
    two.turns();

    assert!(two.gpus[1].shows_a_copy());
    assert_eq!(two.captures_on_the_second(), 1);
}
