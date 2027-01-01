use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use vde_core::Rect;
use vde_input::Input;
use vde_protocol::x11::client::vde_x11_window_v1::{Manner, VdeX11WindowV1};
use wayland_client::protocol::{wl_pointer::WlPointer, wl_surface::WlSurface};
use wayland_protocols::wp::{
    fifo::v1::client::wp_fifo_manager_v1::WpFifoManagerV1,
    pointer_constraints::zv1::client::{
        zwp_confined_pointer_v1::ZwpConfinedPointerV1,
        zwp_locked_pointer_v1::ZwpLockedPointerV1,
        zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
    },
    relative_pointer::zv1::client::zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
};

use super::{
    BUTTON, Desk, LEFT, Look, MENU, Pane, Pointed, Program, Stale,
    locking::Locker,
    parts::{PART, Part, bottom_panel, notices, overlay},
    pointers::Held,
    screen,
    x11::Old,
};

const FIRST: Rect = Rect::new(0, 0, 1000, 800);
const MIDDLE: [f64; 2] = [500.0, 400.0];
const ON_THE_SECOND: [f64; 2] = [1500.0, 300.0];

struct Game {
    desk: Desk,
    other: Program,
    shell: Program,
    program: Program,
    pane: Pane,
    pointer: WlPointer,
    holds: ZwpPointerConstraintsV1,
}

fn with_two_screens() -> Desk {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);
    desk
}

fn place_in(desk: &Desk) -> [f64; 2] {
    desk.shell.seat.place().unwrap().into()
}

fn point_at_the_second(desk: &mut Desk) {
    desk.point_at(ON_THE_SECOND[0] as i32, ON_THE_SECOND[1] as i32);

    assert_eq!(place_in(desk), ON_THE_SECOND);
}

impl Game {
    fn new() -> Self {
        let mut desk = with_two_screens();

        let mut shell = desk.let_in(PART);
        let mut other = desk.enter();
        let mut program = desk.enter();

        let _seats = (shell.seat(), other.seat());
        let (_, pointer) = program.seat();
        let holds = program.global();

        program
            .global::<ZwpRelativePointerManagerV1>()
            .get_relative_pointer(&pointer, &program.handle, ());
        desk.point_at(MIDDLE[0] as i32, MIDDLE[1] as i32);
        desk.talk(&mut shell);
        other.opened(&mut desk, 300, 200);

        let pane = program.opened(&mut desk, 400, 400);

        let mut game = Self {
            desk,
            other,
            shell,
            program,
            pane,
            pointer,
            holds,
        };

        game.fills_the_screen();
        game.takes_its_turn();

        assert_eq!(game.desk.areas().last(), Some(&FIRST));

        game
    }

    fn fills_the_screen(&mut self) {
        self.pane.toplevel.set_fullscreen(None);
        self.desk.talk(&mut self.program);
        self.program
            .show(&self.pane, FIRST.size.width, FIRST.size.height);
        self.takes_its_turn();
    }

    fn takes_its_turn(&mut self) {
        self.desk.talk(&mut self.shell);
        self.desk.talk(&mut self.other);
        self.desk.talk(&mut self.program);
        self.desk.shell.was_stale(Duration::ZERO);
        self.desk.talk(&mut self.shell);
        self.desk.talk(&mut self.program);
    }

    fn locks(&self) -> ZwpLockedPointerV1 {
        self.holds.lock_pointer(
            &self.pane.surface,
            &self.pointer,
            None,
            Lifetime::Persistent,
            &self.program.handle,
            (),
        )
    }

    fn moves(&mut self, right: f64, down: f64) {
        self.desk.hear(Input::moved(right, down));
        self.takes_its_turn();
    }

    fn holds_it(&self) -> bool {
        self.desk.shell.is_the_pointer_held()
    }

    fn began_and_ended(&self) -> Vec<Held> {
        self.program
            .heard
            .held
            .iter()
            .copied()
            .filter(|held| !matches!(held, Held::By(..)))
            .collect()
    }

    fn opens_the_overlay(&mut self) -> Part {
        let part = self.shell.part(overlay);

        self.desk.talk(&mut self.shell);

        let (serial, ..) = *self.shell.heard.told_sizes.last().unwrap();

        self.shell.show_part(&part, serial, (200, 100));
        self.takes_its_turn();
        part
    }
}

fn is_free_until_the_game_has_the_keys_again<T>(
    takes_the_keys: impl FnOnce(&mut Game) -> T,
    gives_them_back: impl FnOnce(&mut Game, T),
) {
    let mut game = Game::new();

    let _lock = game.locks();

    game.takes_its_turn();

    assert!(game.holds_it());

    let taken = takes_the_keys(&mut game);

    game.takes_its_turn();

    assert!(!game.holds_it());

    game.moves(40.0, 0.0);

    assert_ne!(place_in(&game.desk), MIDDLE);

    gives_them_back(&mut game, taken);
    game.takes_its_turn();

    let stands = place_in(&game.desk);

    game.moves(5.0, 6.0);

    assert!(game.holds_it());
    assert_eq!(place_in(&game.desk), stands);
    assert_eq!(game.program.heard.held.last(), Some(&Held::By(5.0, 6.0)));
    assert_eq!(
        game.began_and_ended(),
        [Held::Begins, Held::Ends, Held::Begins]
    );
}

#[test]
fn a_lock_rests_while_an_overlay_has_the_keys() {
    is_free_until_the_game_has_the_keys_again(Game::opens_the_overlay, |_, part| {
        part.raw.destroy();
        part.surface.destroy();
    });
}

#[test]
fn a_lock_rests_while_all_windows_are_seen_from_above() {
    is_free_until_the_game_has_the_keys_again(
        |game| game.desk.shell.show_all_windows_or_not(),
        |game, ()| game.desk.shell.show_all_windows_or_not(),
    );
}

#[test]
fn a_lock_rests_while_windows_are_switched_and_comes_back_with_the_game() {
    is_free_until_the_game_has_the_keys_again(
        |game| game.desk.shell.switch_windows(false),
        |game, ()| {
            game.desk.shell.switch_windows(false);
            game.desk.shell.stop_switching(true);
        },
    );
}

#[test]
fn a_lock_rests_while_the_session_is_locked() {
    is_free_until_the_game_has_the_keys_again(
        |game| {
            let mut locker = Locker::enters(&mut game.desk);

            game.desk.shell.ask_to_lock();

            let _cover = locker.covers_the_screen(&mut game.desk);

            locker
        },
        |game, mut locker| locker.unlock(&mut game.desk),
    );
}

#[test]
fn a_lock_rests_while_another_console_is_shown() {
    is_free_until_the_game_has_the_keys_again(
        |game| game.desk.shell.sleep(),
        |game, ()| game.desk.shell.wake(),
    );
}

#[test]
fn a_lock_asked_for_while_an_overlay_is_open_begins_once_it_is_closed() {
    let mut game = Game::new();

    let overlay = game.opens_the_overlay();
    let _lock = game.locks();

    game.takes_its_turn();

    assert_eq!(game.began_and_ended(), []);

    overlay.raw.destroy();
    overlay.surface.destroy();
    game.takes_its_turn();

    assert_eq!(game.began_and_ended(), [Held::Begins]);
}

#[test]
fn a_lock_asked_for_before_the_game_is_shown_begins_with_it_though_the_pointer_is_elsewhere() {
    let mut desk = with_two_screens();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let holds: ZwpPointerConstraintsV1 = program.global();
    let pane = program.pane();

    point_at_the_second(&mut desk);
    pane.toplevel.set_app_id("steam_app_730".to_owned());
    pane.toplevel.set_fullscreen(None);

    let _lock = holds.lock_pointer(
        &pane.surface,
        &pointer,
        None,
        Lifetime::Persistent,
        &program.handle,
        (),
    );

    desk.talk(&mut program);

    assert_eq!(place_in(&desk), ON_THE_SECOND);
    assert_eq!(program.heard.held, []);

    program.show(&pane, FIRST.size.width, FIRST.size.height);
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut program);

    assert_eq!(program.heard.held, [Held::Begins]);
    assert_eq!(place_in(&desk), MIDDLE);
}

#[test]
fn a_lock_asked_for_while_the_pointer_lies_on_a_card_over_the_game_begins_at_once() {
    let mut game = Game::new();

    let _card = game.shell.shown_part(&mut game.desk, notices);

    let card = *game.desk.areas().last().unwrap();
    let at = (card.origin.x + 5, card.origin.y + 5);

    game.desk.point_at(at.0, at.1);
    game.takes_its_turn();

    assert_eq!(
        game.program.heard.pointed.last(),
        Some(&Pointed::Leave),
        "the card lies between"
    );

    let _lock = game.locks();

    game.takes_its_turn();

    assert_eq!(game.began_and_ended(), [Held::Begins]);
    assert_eq!(
        place_in(&game.desk),
        [f64::from(at.0), f64::from(at.1)],
        "within the game already"
    );
}

#[test]
fn a_game_that_has_its_window_back_has_the_pointer_back_from_another_screen() {
    let mut game = Game::new();

    let _lock = game.locks();

    game.takes_its_turn();
    game.desk.shell.switch_windows(false);
    game.desk.shell.stop_switching(true);
    game.takes_its_turn();

    assert!(!game.holds_it());

    point_at_the_second(&mut game.desk);
    game.desk.shell.switch_windows(false);
    game.desk.shell.stop_switching(true);
    game.takes_its_turn();

    assert!(game.holds_it());
    assert_eq!(place_in(&game.desk), MIDDLE);
}

#[test]
fn a_game_that_paused_as_it_lost_the_keys_leaves_the_pointer_where_it_is() {
    let mut game = Game::new();

    let lock = game.locks();

    game.takes_its_turn();
    game.desk.shell.switch_windows(false);
    game.desk.shell.stop_switching(true);
    game.takes_its_turn();
    lock.destroy();
    game.takes_its_turn();
    point_at_the_second(&mut game.desk);
    game.desk.shell.switch_windows(false);
    game.desk.shell.stop_switching(true);
    game.takes_its_turn();

    assert_eq!(place_in(&game.desk), ON_THE_SECOND);
}

#[test]
fn a_pointer_that_a_game_hides_is_seen_while_the_game_may_not_lock_it() {
    let mut game = Game::new();

    game.desk.point_at(100, 100);

    let _lock = game.locks();

    game.pointer.set_cursor(0, None, 0, 0);
    game.takes_its_turn();

    let look = |game: &Game| game.desk.shell.pointer().unwrap().look;

    assert_eq!(look(&game), Look::Nothing);

    let overlay = game.opens_the_overlay();

    assert_eq!(look(&game), Look::ARROW);

    overlay.raw.destroy();
    overlay.surface.destroy();
    game.takes_its_turn();

    assert_eq!(look(&game), Look::Nothing);
}

#[test]
fn a_game_that_leaves_the_full_screen_as_it_loses_the_keys_has_the_pointer_when_it_fills_it_again()
{
    let mut game = Game::new();

    let _lock = game.locks();

    game.takes_its_turn();

    let overlay = game.opens_the_overlay();

    game.pane.toplevel.unset_fullscreen();
    game.desk.talk(&mut game.program);
    game.program.show(&game.pane, 400, 400);
    game.takes_its_turn();
    game.desk.point_at(20, 20);
    game.takes_its_turn();

    assert!(!game.holds_it());

    overlay.raw.destroy();
    overlay.surface.destroy();
    game.fills_the_screen();

    assert!(game.holds_it());

    game.moves(5.0, 6.0);

    assert_eq!(game.program.heard.held.last(), Some(&Held::By(5.0, 6.0)));
}

#[test]
fn a_game_that_changes_its_size_keeps_the_pointer_it_locked() {
    let mut game = Game::new();

    game.desk.point_at(950, 50);

    let lock = game.locks();

    game.takes_its_turn();
    game.pane.toplevel.unset_fullscreen();
    game.desk.talk(&mut game.program);
    game.program.show(&game.pane, 300, 200);
    game.takes_its_turn();
    game.moves(5.0, 6.0);

    assert_eq!(game.began_and_ended(), [Held::Begins]);
    assert_eq!(game.program.heard.held.last(), Some(&Held::By(5.0, 6.0)));

    let window = *game.desk.areas().last().unwrap();

    lock.set_cursor_position_hint(10.0, 20.0);
    lock.destroy();
    game.takes_its_turn();

    assert_eq!(
        place_in(&game.desk),
        [
            f64::from(window.origin.x) + 10.0,
            f64::from(window.origin.y) + 20.0
        ]
    );
}

#[test]
fn a_panel_over_a_game_that_locked_the_pointer_is_pointed_at_and_clicked_while_its_menu_is_open() {
    let mut game = Game::new();

    let panel = game.shell.shown_part(&mut game.desk, bottom_panel);
    let _lock = game.locks();

    game.takes_its_turn();

    assert!(game.holds_it());

    let positioner = game.shell.positioner(BUTTON, MENU);
    let menu = game.shell.menu_of_a_part(&panel.raw, &positioner);

    game.desk.talk(&mut game.shell);
    game.shell.show_the_menu(&menu);
    game.desk.talk(&mut game.shell);
    game.takes_its_turn();

    assert!(!game.holds_it());
    assert_eq!(place_in(&game.desk), MIDDLE);

    game.shell.heard.pointed.clear();
    game.program.heard.pointed.clear();
    game.moves(0.0, 380.0);
    game.moves(3.0, 0.0);
    game.desk.press(LEFT);
    game.desk.release(LEFT);
    game.takes_its_turn();

    let button = |is_pressed| Pointed::Button {
        code: LEFT.into(),
        is_pressed,
    };

    assert!(
        game.shell
            .heard
            .pointed
            .contains(&Pointed::Motion { x: 503.0, y: 12.0 })
    );
    assert!(game.shell.heard.pointed.contains(&button(true)));
    assert!(game.shell.heard.pointed.contains(&button(false)));
    assert!(!game.program.heard.pointed.contains(&button(true)));
}

struct OldGame {
    old: Old,
    _window: VdeX11WindowV1,
    surface: WlSurface,
    pointer: WlPointer,
    holds: ZwpPointerConstraintsV1,
}

impl OldGame {
    fn new() -> Self {
        let mut old = Old::on(with_two_screens());

        let (_, pointer) = old.server.seat();
        let holds = old.server.global();

        old.server
            .global::<ZwpRelativePointerManagerV1>()
            .get_relative_pointer(&pointer, &old.server.handle, ());
        old.talk();

        let (window, surface) = old.opened(FIRST, Manner::Bare);

        let mut game = Self {
            old,
            _window: window,
            surface,
            pointer,
            holds,
        };

        game.takes_its_turn();
        game
    }

    fn takes_its_turn(&mut self) {
        self.old.talk();
        self.old.desk.shell.was_stale(Duration::ZERO);
        self.old.talk();
    }

    fn locks(&self) -> ZwpLockedPointerV1 {
        self.holds.lock_pointer(
            &self.surface,
            &self.pointer,
            None,
            Lifetime::Persistent,
            &self.old.server.handle,
            (),
        )
    }

    fn confines(&self) -> ZwpConfinedPointerV1 {
        self.holds.confine_pointer(
            &self.surface,
            &self.pointer,
            None,
            Lifetime::Persistent,
            &self.old.server.handle,
            (),
        )
    }
}

#[test]
fn the_x_server_is_pointed_at_when_a_game_grabs_from_afar_and_has_the_pointer_if_it_locks_it() {
    let mut game = OldGame::new();

    point_at_the_second(&mut game.old.desk);
    game.takes_its_turn();
    game.old.server.heard.pointed.clear();

    let confined = game.confines();

    game.takes_its_turn();

    assert_eq!(
        game.old.server.heard.pointed.first(),
        Some(&Pointed::Enter {
            x: MIDDLE[0],
            y: MIDDLE[1]
        })
    );
    assert_eq!(place_in(&game.old.desk), ON_THE_SECOND);
    assert_eq!(game.old.server.heard.held, []);

    confined.destroy();

    let _lock = game.locks();

    game.takes_its_turn();

    assert_eq!(game.old.server.heard.held, [Held::Begins]);
    assert_eq!(place_in(&game.old.desk), MIDDLE);

    let long_after = Duration::from_secs(1);

    game.old.desk.shell.time_is(long_after);
    game.takes_its_turn();

    assert!(game.old.desk.shell.is_the_pointer_held());
}

#[test]
fn a_game_of_x11_that_shows_its_pointer_leaves_it_on_the_other_screen() {
    let mut game = OldGame::new();

    point_at_the_second(&mut game.old.desk);
    game.takes_its_turn();

    let _confined = game.confines();

    game.takes_its_turn();
    game.old.desk.hear(Input::moved(10.0, 0.0));
    game.takes_its_turn();

    assert_eq!(
        place_in(&game.old.desk),
        [ON_THE_SECOND[0] + 10.0, ON_THE_SECOND[1]]
    );

    game.old.desk.shell.time_is(Duration::from_secs(1));
    game.takes_its_turn();

    assert_eq!(
        game.old.server.heard.pointed.last(),
        Some(&Pointed::Leave),
        "the game is pointed at no longer"
    );
    assert_eq!(game.old.server.heard.held, []);
}

#[test]
fn an_x_server_that_says_where_its_pointer_is_with_each_movement_is_not_cut_off_while_a_picture_waits()
 {
    const MOVEMENTS: usize = 1100;

    let mut game = OldGame::new();

    game.old.desk.point_at(MIDDLE[0] as i32, MIDDLE[1] as i32);

    let fifo = game.old.server.global::<WpFifoManagerV1>().get_fifo(
        &game.surface,
        &game.old.server.handle,
        (),
    );
    let lock = game.locks();

    fifo.set_barrier();
    game.old
        .shows(&game.surface, FIRST.size.width, FIRST.size.height);
    fifo.wait_barrier();
    game.old.shows(&game.surface, 900, 700);
    game.takes_its_turn();

    for _ in 0..MOVEMENTS {
        lock.set_cursor_position_hint(10.0, 20.0);
        game.surface.commit();
    }

    game.takes_its_turn();

    assert_eq!(game.old.desk.sizes(), [(1000, 800)]);

    game.old.desk.shell.due_on("DP-1");
    game.old.desk.shell.let_through_what_is_drawn();

    assert_eq!(game.old.desk.sizes(), [(900, 700)]);

    game.old.desk.shell.was_stale(Duration::ZERO);
    game.surface.commit();
    game.old.talk();

    assert_eq!(
        game.old.desk.shell.was_stale(Duration::ZERO),
        Stale::Nowhere
    );
}

#[test]
#[ignore = "measures how long a movement in a game of X11 takes"]
fn what_a_movement_in_a_game_of_x11_costs() {
    const MOVEMENTS: usize = 20_000;
    const READ_AFTER: usize = 50;

    let mut game = OldGame::new();
    let mut others: Vec<(Program, Pane)> = Vec::new();

    for side in 0..10 {
        let mut other = game.old.desk.enter();

        let pane = other.opened(&mut game.old.desk, 300 + side, 200);

        pane.toplevel.set_minimized();
        game.old.desk.talk(&mut other);
        others.push((other, pane));
    }

    game.old.desk.point_at(MIDDLE[0] as i32, MIDDLE[1] as i32);

    let lock = game.locks();

    game.takes_its_turn();

    assert!(game.old.desk.shell.is_the_pointer_held());

    let [mut told, mut hints, mut turns] = [(); 3].map(|()| Vec::with_capacity(MOVEMENTS));

    for step in 0..MOVEMENTS {
        let at = Duration::from_micros(step as u64 * 125);
        let desk = &mut game.old.desk;

        let began = Instant::now();

        desk.shell.the_person_acts();
        desk.shell.hear(Input::moved(1.0, 1.0), at);
        desk.display.flush_clients().unwrap();
        told.push(began.elapsed());

        lock.set_cursor_position_hint(10.0, 20.0);
        game.surface.commit();
        game.old.server.connection.flush().unwrap();

        let began = Instant::now();

        desk.display.dispatch_clients(&mut desk.shell).unwrap();
        hints.push(began.elapsed());

        let began = Instant::now();

        desk.shell.time_is(at);
        desk.shell.let_through_what_is_drawn();
        black_box(desk.shell.was_stale(at));
        turns.push(began.elapsed());

        if step % READ_AFTER == 0 {
            desk.talk(&mut game.old.server);
        }
    }

    for (name, mut spent) in [("told", told), ("hint", hints), ("turn", turns)] {
        spent.sort_unstable();
        println!(
            "{name}: {:?}, 99 of 100 {:?}",
            spent[MOVEMENTS / 2],
            spent[MOVEMENTS * 99 / 100]
        );
    }
}
