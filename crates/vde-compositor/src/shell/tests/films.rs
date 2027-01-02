use std::time::Duration;

use vde_core::{Rect, Size};
use vde_input::Input;
use vde_protocol::client::{
    vde_film_frames_v1::VdeFilmFramesV1,
    vde_film_v1::{self, Ear, VdeFilmV1},
    vde_films_v1::{self, Kind, VdeFilmsV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::ext::image_copy_capture::v1::client::{
    ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
    ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
};

use super::{
    Desk, Guest, Heard, LEFT, LETTER, Pointed, Program, Typed,
    capture::{Taken, take_what_is_due},
    parts::PART,
    screen,
};
use crate::shell::{ControlLayout, ControlPart, SeenControl, Stale, toplevels::identifier_of};

const SCREEN: (i32, i32) = (1000, 800);
const APART: i32 = 14;

#[derive(Debug, PartialEq, Eq)]
pub enum FilmNews {
    Begun(u32, Kind, String),
    Time(u32, u32, bool),
    Over(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Stop,
    Pause,
    Resume,
    Hear(Ear, bool),
    Measure(bool),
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
        heard.film_news.extend(match event {
            vde_films_v1::Event::Film {
                film,
                kind: WEnum::Value(kind),
                program,
            } => Some(FilmNews::Begun(film, kind, program)),
            vde_films_v1::Event::Time {
                film,
                milliseconds,
                runs,
            } => Some(FilmNews::Time(film, milliseconds, runs != 0)),
            vde_films_v1::Event::Over { film } => Some(FilmNews::Over(film)),
            _ => None,
        });
    }
}

impl Dispatch<VdeFilmV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFilmV1,
        event: vde_film_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.film_wishes.extend(match event {
            vde_film_v1::Event::Stop => Some(Wish::Stop),
            vde_film_v1::Event::Pause => Some(Wish::Pause),
            vde_film_v1::Event::Resume => Some(Wish::Resume),
            vde_film_v1::Event::Hear {
                ear: WEnum::Value(ear),
                on,
            } => Some(Wish::Hear(ear, on != 0)),
            vde_film_v1::Event::Measure { on } => Some(Wish::Measure(on != 0)),
            _ => None,
        });
    }
}

struct Filming {
    program: Program,
    session: ExtImageCopyCaptureSessionV1,
    film: VdeFilmV1,
    frame: Option<ExtImageCopyCaptureFrameV1>,
    size: (i32, i32),
}

impl Filming {
    fn of_the_screen(desk: &mut Desk, kind: Kind, app: &str) -> Self {
        Self::of(desk, (kind, app), SCREEN, Program::session_of_the_screen)
    }

    fn of(
        desk: &mut Desk,
        (kind, app): (Kind, &str),
        size: (i32, i32),
        session: impl FnOnce(&Program) -> ExtImageCopyCaptureSessionV1,
    ) -> Self {
        let mut program = desk.let_in(Guest::Helper);

        let film = told(&program, kind, app);
        let session = session(&program);

        desk.talk(&mut program);

        let mut filming = Self {
            program,
            session,
            film,
            frame: None,
            size,
        };

        filming.asks(desk);
        desk.shell.was_stale(Duration::ZERO);
        take_what_is_due(desk);
        filming.asks(desk);
        filming
    }

    fn asks(&mut self, desk: &mut Desk) {
        if let Some(taken) = self.frame.take() {
            taken.destroy();
        }

        self.frame = Some(self.program.capture(&self.session, self.size));

        desk.talk(&mut self.program);
    }

    fn is_stopped(&self) -> bool {
        self.program.heard.taken.contains(&Taken::Stopped)
    }

    fn pictures(&self) -> usize {
        self.program
            .heard
            .taken
            .iter()
            .filter(|taken| **taken == Taken::Ready)
            .count()
    }
}

fn told(program: &Program, kind: Kind, app: &str) -> VdeFilmV1 {
    program
        .global::<VdeFilmFramesV1>()
        .get_film(kind, app.to_owned(), &program.handle, ())
}

fn hearing_of_films(desk: &mut Desk) -> (Program, VdeFilmsV1) {
    let mut panel = desk.let_in(PART);

    let films = panel.global::<VdeShellV1>().get_films(&panel.handle, ());

    desk.talk(&mut panel);
    (panel, films)
}

fn recorded(desk: &mut Desk, part: Rect) -> (Program, VdeFilmV1) {
    let mut program = desk.let_in(Guest::Helper);

    let film = told(&program, Kind::Recording, "");

    film.lies_on_a_screen(
        "DP-1".to_owned(),
        part.origin.x,
        part.origin.y,
        part.size.width,
        part.size.height,
    );
    film.runs(0);
    desk.talk(&mut program);
    (program, film)
}

fn control(desk: &Desk) -> SeenControl {
    let controls = desk.shell.controls_on("DP-1");

    assert_eq!(controls.len(), 1);
    controls[0]
}

fn middle_of(seen: &SeenControl, part: ControlPart) -> (i32, i32) {
    let measure = vde_widgets::Measure::like(1.0, 7.0, 17.0);
    let layout = ControlLayout::of(&measure, &seen.look);
    let spot = match part {
        ControlPart::Body => layout.time,
        ControlPart::Pause => layout.pause,
        ControlPart::Computer => layout.computer.unwrap(),
        ControlPart::Microphone => layout.microphone.unwrap(),
        ControlPart::Stop => layout.stop,
    };

    (
        seen.area.origin.x + (spot.x + spot.width / 2.0) as i32,
        seen.area.origin.y + (spot.y + spot.height / 2.0) as i32,
    )
}

#[test]
fn a_recording_that_begins_leaves_a_share_as_it_is_and_each_is_stopped_alone() {
    let mut desk = Desk::new();

    let (mut panel, films) = hearing_of_films(&mut desk);
    let mut share = Filming::of_the_screen(&mut desk, Kind::Share, "Discord");
    let mut recording = Filming::of_the_screen(&mut desk, Kind::Recording, "");

    recording.film.runs(0);
    desk.talk(&mut recording.program);
    desk.talk(&mut share.program);
    desk.talk(&mut panel);

    assert!(!share.is_stopped() && !recording.is_stopped());
    assert_eq!(
        panel.heard.film_news,
        [
            FilmNews::Begun(1, Kind::Share, "Discord".to_owned()),
            FilmNews::Begun(2, Kind::Recording, String::new()),
            FilmNews::Time(2, 0, true),
        ]
    );

    let pictures = (share.pictures(), recording.pictures());
    let mut app = desk.enter();

    let _pane = app.opened(&mut desk, 100, 100);

    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 2);

    desk.talk(&mut share.program);
    desk.talk(&mut recording.program);

    assert_eq!(
        (share.pictures(), recording.pictures()),
        (pictures.0 + 1, pictures.1 + 1)
    );

    films.stop(2);
    desk.talk(&mut panel);
    desk.talk(&mut recording.program);
    desk.talk(&mut share.program);

    assert_eq!(recording.program.heard.film_wishes, [Wish::Stop]);
    assert!(!share.is_stopped() && !recording.is_stopped());

    recording.film.destroy();
    recording.session.destroy();
    desk.talk(&mut recording.program);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.film_news.last(), Some(&FilmNews::Over(2)));
    assert!(!share.is_stopped());

    films.stop(1);
    desk.talk(&mut panel);
    desk.talk(&mut share.program);
    desk.talk(&mut panel);

    assert!(share.is_stopped());
    assert_eq!(panel.heard.film_news.last(), Some(&FilmNews::Over(1)));
}

#[test]
fn a_share_that_is_stopped_ends_no_other_share_and_no_recording_of_a_part_beside_it() {
    const PARTLY: Rect = Rect::new(600, 100, 300, 200);

    let mut desk = Desk::new();

    let (mut panel, films) = hearing_of_films(&mut desk);
    let whole = Size {
        width: SCREEN.0,
        height: SCREEN.1,
    };
    let mut first = Filming::of_the_screen(&mut desk, Kind::Share, "Discord");
    let mut second = Filming::of_the_screen(&mut desk, Kind::Share, "OBS Studio");
    let mut recording = Filming::of(&mut desk, (Kind::Recording, ""), (300, 200), |program| {
        program.session_of(whole, PARTLY)
    });

    recording.film.runs(0);
    desk.talk(&mut recording.program);
    films.stop(1);
    desk.talk(&mut panel);

    for filming in [&mut first, &mut second, &mut recording] {
        desk.talk(&mut filming.program);
    }

    assert!(first.is_stopped());
    assert!(!second.is_stopped() && !recording.is_stopped());
    assert!(recording.program.heard.film_wishes.is_empty());

    let mut app = desk.enter();

    let _pane = app.opened(&mut desk, 1000, 800);

    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 2);
}

#[test]
fn what_an_older_panel_asks_for_still_ends_all_there_is() {
    let mut desk = Desk::new();

    let mut panel = desk.let_in(PART);
    let mut share = Filming::of_the_screen(&mut desk, Kind::Share, "Discord");
    let mut recording = Filming::of_the_screen(&mut desk, Kind::Recording, "");

    panel.global::<VdeShellV1>().stop_films();
    desk.talk(&mut panel);
    desk.talk(&mut share.program);
    desk.talk(&mut recording.program);

    assert!(share.is_stopped() && recording.is_stopped());
}

#[test]
fn who_films_without_a_word_is_a_share_of_its_own_and_is_stopped_as_one() {
    let mut desk = Desk::new();

    let (mut panel, films) = hearing_of_films(&mut desk);
    let mut told = Filming::of_the_screen(&mut desk, Kind::Share, "Discord");
    let mut silent = Filming::of_the_screen(&mut desk, Kind::Share, "");

    silent.film.destroy();
    desk.talk(&mut silent.program);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut panel);
    panel.heard.film_news.clear();
    films.stop(2);
    desk.talk(&mut panel);
    desk.talk(&mut silent.program);
    desk.talk(&mut told.program);

    assert!(silent.is_stopped() && !told.is_stopped());
}

#[test]
fn the_control_lies_below_what_is_recorded_or_inside_where_there_is_no_room() {
    for (part, top) in [
        (Rect::new(100, 100, 400, 300), 400 + APART),
        (Rect::new(100, 100, 400, 690), 790 - APART - 40),
        (Rect::new(100, 730, 400, 60), 730 - APART - 40),
    ] {
        let mut desk = Desk::new();

        let _recorded = recorded(&mut desk, part);

        let area = control(&desk).area;

        assert_eq!(area.origin.y, top, "{part:?}");
        assert_eq!(area.right(), part.right() + 6, "{part:?}");
    }

    let mut desk = Desk::new();

    let _recorded = recorded(&mut desk, Rect::new(0, 0, 1000, 800));
    let area = control(&desk).area;

    assert_eq!(area.origin.y, 8);
    assert!((area.origin.x + area.size.width / 2 - 500).abs() <= 1);

    let mut desk = Desk::new();

    let _recorded = recorded(&mut desk, Rect::new(0, 100, 60, 60));

    assert_eq!(control(&desk).area.origin.x, 8);
}

#[test]
fn the_control_follows_a_recorded_window_and_is_gone_with_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let window = desk.shell.desktop.lowest_first().next().unwrap().id;
    let mut recorder = desk.let_in(Guest::Helper);

    let film = told(&recorder, Kind::Recording, "");

    film.lies_in_a_window(identifier_of(window));
    film.runs(0);
    desk.talk(&mut recorder);

    let is_below = |desk: &Desk| {
        let (window, control) = (desk.areas()[0], control(desk).area);

        control.origin.y == window.bottom() + APART && control.right() == window.right() + 6
    };

    assert!(is_below(&desk));

    let from = desk.areas()[0];

    desk.shell.step_the_focused(vde_core::Edge::Left);
    desk.talk(&mut program);
    program.show(&pane, 500, 500);
    desk.talk(&mut program);

    assert_ne!(desk.areas()[0], from);

    pane.toplevel.set_minimized();
    desk.talk(&mut program);

    assert!(desk.shell.controls_on("DP-1").is_empty());

    film.destroy();
    desk.talk(&mut recorder);
    desk.shell.time_is(Duration::from_secs(9));

    assert!(desk.shell.controls_on("DP-1").is_empty());
}

#[test]
fn the_control_mutes_what_is_heard_and_asks_how_loud_it_is_only_while_that_is_seen() {
    let mut desk = Desk::new();

    let (mut recorder, film) = recorded(&mut desk, Rect::new(0, 0, 1000, 800));

    film.hears(Ear::Computer, 1);
    film.hears(Ear::Microphone, 1);
    film.grows(2_500);
    desk.talk(&mut recorder);

    assert_eq!(control(&desk).look.kilobytes, Some(2_500));
    assert_eq!(recorder.heard.film_wishes, [Wish::Measure(true)]);

    let (x, y) = middle_of(&control(&desk), ControlPart::Microphone);

    desk.point_at(x, y);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut recorder);

    assert_eq!(
        recorder.heard.film_wishes,
        [Wish::Measure(true), Wish::Hear(Ear::Microphone, false)]
    );

    film.hears(Ear::Microphone, 0);
    desk.talk(&mut recorder);

    let hearing = control(&desk).look.hearing;

    assert_eq!(
        (hearing.computer, hearing.microphone),
        (Some(true), Some(false))
    );
    assert_eq!(
        recorder.heard.film_wishes.last(),
        Some(&Wish::Measure(false))
    );
}

#[test]
fn a_press_on_the_control_pauses_and_stops_and_takes_neither_keys_nor_clicks_from_a_window() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _heard_through = program.seat();

    let _pane = program.opened(&mut desk, 1000, 800);
    let (mut recorder, film) = recorded(&mut desk, Rect::new(0, 0, 1000, 800));

    desk.talk(&mut program);
    program.heard.typed.clear();
    program.heard.pointed.clear();

    let (x, y) = middle_of(&control(&desk), ControlPart::Pause);

    desk.point_at(x, y);

    assert_eq!(control(&desk).look.pointed, Some(ControlPart::Pause));

    desk.press(LEFT);

    assert_eq!(control(&desk).look.held, Some(ControlPart::Pause));

    desk.release(LEFT);
    desk.talk(&mut recorder);

    assert_eq!(recorder.heard.film_wishes, [Wish::Pause]);

    film.rests(1500);
    desk.talk(&mut recorder);

    assert!(control(&desk).look.is_paused);

    desk.press(LEFT);
    desk.release(LEFT);

    let (x, y) = middle_of(&control(&desk), ControlPart::Stop);

    desk.point_at(x, y);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut recorder);

    assert_eq!(
        recorder.heard.film_wishes,
        [Wish::Pause, Wish::Resume, Wish::Stop]
    );

    desk.hear(Input::Key {
        code: LETTER,
        is_pressed: true,
    });
    desk.talk(&mut program);

    assert!(
        !program
            .heard
            .pointed
            .iter()
            .any(|pointed| matches!(pointed, Pointed::Button { .. }))
    );
    assert!(
        program
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Key { .. }))
    );
}

#[test]
fn the_control_is_dragged_away_and_stays_there() {
    let mut desk = Desk::new();

    let (mut recorder, _film) = recorded(&mut desk, Rect::new(100, 100, 400, 300));
    let before = control(&desk);
    let (x, y) = middle_of(&before, ControlPart::Stop);

    desk.point_at(x, y);
    desk.press(LEFT);
    desk.point_at(x + 200, y + 50);
    desk.release(LEFT);
    desk.talk(&mut recorder);

    let after = control(&desk).area;

    assert!(recorder.heard.film_wishes.is_empty());
    assert_eq!(after.origin.x, before.area.origin.x + 200);
    assert_eq!(after.origin.y, before.area.origin.y + 50);

    let (x, y) = middle_of(&control(&desk), ControlPart::Body);

    desk.point_at(x, y);
    desk.press(LEFT);
    desk.point_at(999, 799);
    desk.release(LEFT);

    let kept_on_the_screen = control(&desk).area;

    assert_eq!(kept_on_the_screen.right(), 992);
    assert_eq!(kept_on_the_screen.bottom(), 792);
}

#[test]
fn the_control_grows_calm_until_it_is_pointed_at() {
    let ms = Duration::from_millis;
    let mut desk = Desk::new();

    let _recorded = recorded(&mut desk, Rect::new(100, 100, 400, 300));

    desk.shell.time_is(ms(1000));

    let open = control(&desk);

    desk.shell.time_is(ms(3000));
    desk.shell.time_is(ms(4000));

    let calm = control(&desk);

    assert!(calm.area.size.width < open.area.size.width);
    assert!(calm.opacity < open.opacity);

    let (x, y) = middle_of(&calm, ControlPart::Body);

    desk.point_at(x, y);
    desk.shell.time_is(ms(5000));

    assert_eq!(control(&desk).area, open.area);

    desk.shell.time_is(ms(20_000));

    assert_eq!(control(&desk).area, open.area);
}

#[test]
fn a_button_of_the_control_that_comes_below_a_resting_pointer_is_lit() {
    let ms = Duration::from_millis;
    let mut desk = Desk::new();

    let _recorded = recorded(&mut desk, Rect::new(100, 100, 400, 300));
    let (x, y) = middle_of(&control(&desk), ControlPart::Stop);

    for now in [1000, 3000, 4000] {
        desk.shell.time_is(ms(now));
    }

    desk.point_at(x, y);

    assert_eq!(control(&desk).look.pointed, Some(ControlPart::Body));

    for now in [4100, 4300] {
        desk.shell.time_is(ms(now));
    }

    assert_eq!(control(&desk).look.pointed, Some(ControlPart::Stop));
}

#[test]
fn the_time_draws_its_screen_once_a_second_and_makes_nothing_new_for_who_films() {
    let ms = Duration::from_millis;
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let _recorded = recorded(&mut desk, Rect::new(100, 100, 400, 300));

    for now in [1000, 4000, 4500, 5000, 5100] {
        desk.shell.time_is(ms(now));
        desk.shell.was_stale(ms(now));
    }

    let version = desk.shell.captures.version;

    assert_eq!(desk.shell.has_to_look_at(), Some(ms(6000)));

    desk.shell.time_is(ms(5600));

    assert_eq!(desk.shell.was_stale(ms(5600)), Stale::Nowhere);

    desk.shell.time_is(ms(6000));

    let stale = desk.shell.was_stale(ms(6000));

    assert!(stale.is_on("DP-1") && !stale.is_on("DP-2"));
    assert_eq!(control(&desk).look.seconds, 6);
    assert_eq!(desk.shell.captures.version, version);

    desk.shell.time_is(ms(6100));

    assert!(!desk.shell.was_stale(ms(6100)).is_on("DP-1"));
}
