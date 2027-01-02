use std::time::Duration;

use vde_config::Switcher;
use vde_core::{Edge, Point, Rect};
use vde_input::Input;
use wayland_protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1;

use super::{Desk, LEFT, LETTER, Pane, Program, Typed, watcher::watching};
use crate::shell::{Fill, Laid, SeenSwitcher, Stride, Subject};

const MIDDLE: u16 = 0x112;

fn names(panel: &Program) -> Vec<String> {
    panel
        .told()
        .into_iter()
        .filter(|(_, state)| *state == vde_protocol::client::vde_window_v1::State::Active)
        .map(|(name, _)| name.to_owned())
        .collect()
}

impl Desk {
    pub fn active(&mut self, panel: &mut Program) -> Vec<String> {
        self.talk(panel);
        names(panel)
    }

    fn strike_a_letter(&mut self) {
        for is_pressed in [true, false] {
            self.shell.hear(
                Input::Key {
                    code: LETTER,
                    is_pressed,
                },
                Duration::ZERO,
            );
        }
    }
}

#[test]
fn windows_are_gone_through_from_the_one_used_last_and_only_the_taken_one_comes_forward() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    desk.shell.switch_windows(false);
    desk.shell.switch_windows(false);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["First"]);

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.switch_windows(true);
    desk.shell.stop_switching(false);

    assert_eq!(desk.active(&mut panel), ["Third"]);

    desk.shell.switch_windows(true);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["Second"]);
}

#[test]
fn a_minimized_window_stays_put_away_until_it_is_taken() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);
    let mut program = desk.enter();

    let first = program.named(&mut desk, "First");
    let _second = program.named(&mut desk, "Second");

    first.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(false);

    assert_eq!(desk.active(&mut panel), ["Second"]);
    assert_eq!(desk.areas().len(), 1);

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.active(&mut panel), ["First"]);
    assert_eq!(desk.areas().len(), 2);
}

#[test]
fn nobody_is_typed_into_until_a_window_is_taken() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();
    desk.talk(&mut program);

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));

    desk.shell.switch_windows(false);
    desk.strike_a_letter();
    desk.talk(&mut program);

    assert_eq!(program.heard.typed.last(), Some(&Typed::Leave));

    desk.shell.stop_switching(true);
    desk.talk(&mut program);

    assert!(program.heard.typed.contains(&Typed::Enter));
    assert_ne!(program.heard.typed.last(), Some(&Typed::Leave));
}

#[test]
fn switching_without_windows_does_nothing() {
    let mut desk = Desk::new();

    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);
    desk.shell.close_the_focused();

    assert!(desk.areas().is_empty());
}

struct Listing {
    desk: Desk,
    program: Program,
    panes: Vec<Pane>,
}

impl Listing {
    fn of(names: &[&str]) -> Self {
        let mut desk = Desk::new();

        let mut program = desk.enter();

        let panes = names
            .iter()
            .map(|name| program.named(&mut desk, name))
            .collect();

        desk.shell.switch_windows(false);

        Self {
            desk,
            program,
            panes,
        }
    }

    fn of_icons(count: usize) -> Self {
        let names: Vec<String> = (1..=count).map(|name| name.to_string()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut listing = Self::of(&names);

        listing.desk.shell.switches_by(Switcher::Icons);
        listing
    }

    fn seen(&self) -> SeenSwitcher {
        self.desk.shell.switcher().unwrap()
    }

    fn chosen(&self) -> String {
        let seen = self.seen();

        seen.windows[seen.chosen].title.clone()
    }

    fn all(&self) -> Vec<String> {
        self.seen()
            .windows
            .into_iter()
            .map(|window| window.title)
            .collect()
    }

    fn tile(&self, at: usize) -> Rect {
        self.seen()
            .board
            .seen()
            .find(|tile| tile.at == at)
            .unwrap()
            .area
    }

    fn cross(&self, at: usize) -> Rect {
        let seen = self.seen();
        let tile = seen.board.seen().find(|tile| tile.at == at).unwrap();

        tile.shows.unwrap().close
    }

    fn points_into(&mut self, area: Rect) {
        let Point { x, y } = middle_of(area);

        self.desk.point_at(x, y);
    }

    fn clicks(&mut self, code: u16) {
        self.desk.press(code);
        self.desk.release(code);
    }
}

const fn middle_of(area: Rect) -> Point {
    Point {
        x: area.origin.x + area.size.width / 2,
        y: area.origin.y + area.size.height / 2,
    }
}

fn small_ones(desk: &Desk) -> Vec<Rect> {
    desk.shell
        .laid(Subject::AllAsItMoves)
        .into_iter()
        .filter_map(|laid| match laid {
            Laid::Picture(placed) if placed.is_a_miniature => Some(placed.area),
            _ => None,
        })
        .collect()
}

#[test]
fn the_mouse_chooses_once_it_moved_since_the_list_is_there() {
    let mut listing = Listing::of(&["First", "Second", "Third"]);

    let third = listing.tile(2);

    listing.desk.shell.stop_switching(false);
    listing.points_into(third);
    listing.desk.shell.switch_windows(false);

    assert_eq!(listing.chosen(), "Second");
    assert_eq!(listing.seen().pointed, None);

    listing
        .desk
        .point_at(third.origin.x + 9, third.origin.y + 9);

    assert_eq!(listing.chosen(), "First");
    assert_eq!(listing.seen().pointed, Some(2));
    assert_eq!(listing.desk.focused(), "Third");

    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "First");
}

#[test]
fn windows_are_seen_small_with_the_first_press_and_leave_with_the_keys() {
    let mut listing = Listing::of(&["First", "Second"]);

    let seen = listing.seen();
    let pictures: Vec<Rect> = seen
        .board
        .seen()
        .map(|tile| tile.shows.unwrap().picture)
        .collect();

    let small = small_ones(&listing.desk);

    assert_eq!(small.len(), 2);

    for (small, picture) in small.iter().zip(&pictures) {
        assert!(picture.contains(small), "{small:?} {picture:?}");
        assert_eq!(small.size.width, picture.size.width);
    }

    listing.desk.shell.time_is(Duration::from_secs(1));
    listing.desk.shell.stop_switching(true);

    assert!(listing.desk.shell.switcher().is_none());
    assert!(small_ones(&listing.desk).is_empty());
    assert!(
        listing
            .desk
            .plates(|fill| fill == Fill::Switcher)
            .is_empty()
    );
    assert_eq!(listing.desk.shell.lingers_until(), None);
}

#[test]
fn a_quick_tap_switches_at_once_and_shows_the_list_for_a_moment() {
    let mut listing = Listing::of(&["First", "Second"]);

    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "First");
    assert!(!listing.desk.shell.is_switching());
    assert_eq!(listing.chosen(), "First");

    let until = listing.desk.shell.lingers_until().unwrap();

    assert!(listing.desk.shell.has_to_look_at().unwrap() <= until);

    listing
        .desk
        .shell
        .time_is(until.saturating_sub(Duration::from_millis(1)));

    assert!(listing.desk.shell.switcher().is_some());

    listing.desk.shell.time_is(until);

    assert!(listing.desk.shell.switcher().is_none());
    assert_eq!(listing.desk.shell.lingers_until(), None);
}

#[test]
fn what_is_given_up_is_gone_at_once_however_quick_it_was() {
    let mut listing = Listing::of(&["First", "Second"]);

    listing.desk.shell.stop_switching(false);

    assert!(listing.desk.shell.switcher().is_none());
}

#[test]
fn a_minimized_window_shows_its_icon_in_place_of_a_picture() {
    let mut listing = Listing::of(&["First", "Second"]);

    listing.desk.shell.stop_switching(false);
    listing.panes[0].toplevel.set_minimized();
    listing.desk.talk(&mut listing.program);
    listing.desk.shell.switch_windows(false);

    let put_away: Vec<bool> = listing
        .seen()
        .windows
        .iter()
        .map(|window| window.is_put_away)
        .collect();

    assert_eq!(put_away, [false, true]);
    assert_eq!(small_ones(&listing.desk).len(), 1);
}

#[test]
fn no_window_is_shown_alone_on_the_screen_while_the_list_is_there() {
    let mut listing = Listing::of(&["First"]);

    assert!(!listing.desk.shell.is_at_rest_on("DP-1"));

    listing.desk.shell.stop_switching(false);

    assert!(listing.desk.shell.is_at_rest_on("DP-1"));
}

#[test]
fn the_cross_closes_a_window_out_of_the_list_and_the_list_stays() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let cross = listing.cross(2);

    listing.points_into(cross);

    assert!(listing.seen().is_cross_pointed);

    listing.clicks(LEFT);
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.program.heard.closed, 1);
    assert!(listing.desk.shell.is_switching());
}

#[test]
fn a_window_below_the_list_hears_nothing_of_the_mouse_over_it() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let tile = listing.tile(1);

    listing.points_into(tile);

    assert_eq!(listing.desk.shell.seat.pointed_at, None);
}

#[test]
fn the_arrows_go_along_the_rows_of_the_list_and_between_them() {
    let mut listing = Listing::of_icons(15);

    let went: Vec<usize> = [
        Edge::Bottom,
        Edge::Bottom,
        Edge::Right,
        Edge::Left,
        Edge::Top,
        Edge::Left,
    ]
    .into_iter()
    .map(|edge| {
        listing.desk.shell.stride(Stride::Toward(edge));
        listing.seen().chosen
    })
    .collect();

    assert_eq!(went, [12, 12, 13, 12, 1, 0]);
}

#[test]
fn a_key_that_stays_held_goes_on_through_the_list_until_it_is_let_go() {
    let mut listing = Listing::of(&["1", "2", "3", "4", "5"]);
    let forwards = Stride::Along {
        is_backwards: false,
    };
    let at = Duration::from_millis;

    listing.desk.shell.time_is(at(0));
    listing.desk.shell.strides_on_while_held(forwards);

    let first = listing.desk.shell.strides_again_at().unwrap();

    listing.desk.shell.time_is(first - at(1));

    assert_eq!(listing.seen().chosen, 1);

    listing.desk.shell.time_is(first);

    assert_eq!(listing.seen().chosen, 2);

    listing.desk.shell.time_is(first + at(1000));

    assert_eq!(listing.seen().chosen, 3);

    listing.desk.hear(Input::Key {
        code: LETTER,
        is_pressed: false,
    });
    listing.desk.shell.time_is(first + at(9000));

    assert_eq!(listing.seen().chosen, 3);
}

#[test]
fn the_wheel_goes_through_the_list_and_not_through_the_window_below() {
    let mut listing = Listing::of(&["1", "2", "3", "4"]);

    let went = [120, 60, 60, -120].map(|by| {
        listing.desk.turn_the_wheel(by);
        listing.seen().chosen
    });

    assert_eq!(went, [2, 2, 3, 2]);
}

#[test]
fn a_window_that_closes_leaves_the_list_and_what_was_chosen_stays_chosen() {
    let mut listing = Listing::of(&["1", "2", "3", "4"]);

    listing.desk.shell.switch_windows(false);
    listing.panes.remove(3).toplevel.destroy();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.all(), ["3", "2", "1"]);
    assert_eq!(listing.chosen(), "2");

    listing.panes.remove(1).toplevel.destroy();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.all(), ["3", "1"]);
    assert_eq!(listing.chosen(), "1");

    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "1");
}

#[test]
fn the_list_goes_with_its_last_window() {
    let mut listing = Listing::of(&["1"]);

    listing.panes.remove(0).toplevel.destroy();
    listing.desk.talk(&mut listing.program);

    assert!(listing.desk.shell.switcher().is_none());
    assert!(!listing.desk.shell.is_switching());
}

#[test]
fn a_window_that_opens_meanwhile_is_last_in_the_list_and_first_afterwards() {
    let mut listing = Listing::of(&["1", "2"]);

    let _third = listing.program.named(&mut listing.desk, "3");

    assert_eq!(listing.all(), ["2", "1", "3"]);
    assert_eq!(listing.chosen(), "1");

    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "1");

    listing.desk.shell.switch_windows(false);
    listing.desk.shell.stop_switching(true);

    assert_eq!(listing.desk.focused(), "3");
}

#[test]
fn only_the_windows_of_the_program_that_is_used_are_gone_through() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _first = program.named(&mut desk, "First");
    let other = program.named(&mut desk, "Other");

    other.toplevel.set_app_id("another".to_owned());
    desk.talk(&mut program);

    let _second = program.named(&mut desk, "Second");

    desk.shell.switch_windows_of_the_program(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "First");

    desk.shell.switch_windows_of_the_program(false);
    desk.shell.switch_windows_of_the_program(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "First");
}

#[test]
fn a_click_takes_what_lies_below_the_pointer_even_if_it_never_moved() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let last = listing.tile(2);

    listing.desk.shell.stop_switching(false);
    listing.points_into(last);
    listing.desk.shell.switch_windows(false);
    listing.clicks(LEFT);

    assert_eq!(listing.desk.focused(), "1");
}

#[test]
fn a_click_beside_the_list_closes_it_and_reaches_no_window() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let card = listing.seen().board.card;

    listing
        .desk
        .point_at(card.origin.x - 5, card.origin.y + card.size.height / 2);
    listing.clicks(LEFT);

    assert!(!listing.desk.shell.is_switching());
    assert_eq!(listing.desk.focused(), "3");
}

#[test]
fn the_middle_button_and_delete_close_a_window_out_of_the_list() {
    let mut listing = Listing::of(&["1", "2", "3"]);

    let last = listing.tile(2);

    listing.points_into(last);
    listing.clicks(MIDDLE);
    listing.desk.shell.close_the_switched();
    listing.desk.talk(&mut listing.program);

    assert_eq!(listing.program.heard.closed, 2);
    assert!(listing.desk.shell.is_switching());
}

#[test]
fn a_window_sent_behind_gives_way_to_the_one_below_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    desk.shell.send_the_focused_behind();

    assert_eq!(desk.focused(), "Second");

    desk.shell.send_the_focused_behind();

    assert_eq!(desk.focused(), "First");
}

#[test]
fn a_window_that_waits_for_its_dialog_is_passed_over_for_the_next_one() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _other = program.named(&mut desk, "Other");
    let page = program.named(&mut desk, "Page");
    let dialog = program.pane();
    let asks =
        program
            .global::<XdgWmDialogV1>()
            .get_xdg_dialog(&dialog.toplevel, &program.handle, ());

    asks.set_modal();
    dialog.toplevel.set_title("Dialog".to_owned());
    dialog.toplevel.set_parent(Some(&page.toplevel));
    desk.talk(&mut program);
    program.show(&dialog, 50, 50);
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "Other");

    page.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.shell.switch_windows(false);
    desk.shell.stop_switching(true);

    assert_eq!(desk.focused(), "Dialog");
    assert_eq!(desk.areas().len(), 3);
}
