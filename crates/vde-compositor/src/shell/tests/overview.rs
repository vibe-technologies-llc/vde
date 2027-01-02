use std::time::Duration;

use vde_core::Rect;
use vde_input::{Gesture, Input};

use super::{Desk, LEFT, LETTER, Typed, parts, watcher::watching};
use crate::shell::{Fill, Guest, Laid, Subject};

const RIGHT: u16 = 0x111;
const ESCAPE: u16 = 1;
const LEFT_ARROW: u16 = 105;
const ENTER: u16 = 28;
const TAB: u16 = 15;
const DELETE: u16 = 111;
const OPENED: Duration = Duration::from_secs(1);

impl Desk {
    pub fn pictures(&self) -> Vec<Rect> {
        self.shell
            .laid(Subject::AllAsItMoves)
            .into_iter()
            .filter_map(|laid| match laid {
                Laid::Picture(placed) => Some(placed.area),
                Laid::Plate(_) => None,
            })
            .collect()
    }

    fn seen_from_above(&self) -> Vec<Rect> {
        let desks = self.plates(|fill| fill == Fill::Desk);

        self.pictures()
            .into_iter()
            .filter(|picture| !desks.iter().any(|desk| desk.contains(picture)))
            .collect()
    }

    pub fn plates(&self, wanted: impl Fn(Fill) -> bool) -> Vec<Rect> {
        self.shell
            .laid(Subject::AllAsItMoves)
            .into_iter()
            .filter_map(|laid| match laid {
                Laid::Plate(plate) if wanted(plate.fill) => Some(plate.area),
                _ => None,
            })
            .collect()
    }

    pub fn strike(&mut self, code: u16) {
        for is_pressed in [true, false] {
            self.hear(Input::Key { code, is_pressed });
        }
    }

    pub fn turn_the_wheel(&mut self, down: i32) {
        self.hear(Input::Scrolled {
            right: 0,
            down,
            is_inverted: false,
        });
    }

    fn click_on(&mut self, area: Rect) {
        self.point_at(
            area.origin.x + area.size.width / 2,
            area.origin.y + area.size.height / 2,
        );
        self.press(LEFT);
        self.release(LEFT);
    }

    pub fn focused(&self) -> String {
        let focused = self.shell.desktop.focused().unwrap().id;

        self.shell.toplevels[&focused].title.clone()
    }
}

#[test]
fn all_windows_are_seen_beside_one_another_and_one_is_taken_by_a_click() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    for name in ["First", "Second"] {
        program
            .opened(&mut desk, 700, 600)
            .toplevel
            .set_title(name.to_owned());
        desk.talk(&mut program);
    }

    let lie = desk.areas();

    assert!(lie[0].meets(&lie[1]));
    assert_eq!(desk.focused(), "Second");

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let seen = desk.seen_from_above();

    assert_eq!(seen.len(), 2);
    assert!(!seen[0].meets(&seen[1]));
    assert!(seen.iter().all(|area| area.size.width < 500));
    assert_eq!(desk.areas(), lie);

    desk.click_on(seen[0]);

    assert_eq!(desk.focused(), "First");

    desk.shell.time_is(OPENED * 2);

    assert_eq!(desk.pictures(), desk.areas());
}

#[test]
fn many_desks_on_a_narrow_screen_do_not_panic_from_above() {
    let mut desk = Desk::new();
    let mut narrow = super::screen("DP-1", 1.0);

    narrow.size = vde_core::Size {
        width: 80,
        height: 80,
    };
    desk.shell.show_on(vec![narrow]);
    desk.shell.has_desks(9, false);
    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    assert!(!desk.shell.laid(Subject::AllAsItMoves).is_empty());
}

#[test]
fn what_moves_is_drawn_until_it_is_there() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.opened(&mut desk, 980, 780);
    desk.shell.was_stale(Duration::ZERO);
    desk.shell.show_all_windows_or_not();

    let from = desk.seen_from_above()[0];
    let stale = |desk: &mut Desk, at: Duration| {
        desk.shell.time_is(at);
        desk.shell.was_stale(at).is_on("DP-1")
    };

    assert_eq!(from, desk.areas()[0]);
    assert!(stale(&mut desk, Duration::from_millis(60)));

    let half_way = desk.seen_from_above()[0];

    assert!(half_way.size.width < from.size.width);
    assert!(stale(&mut desk, OPENED));
    assert!(desk.seen_from_above()[0].size.width < half_way.size.width);
    assert!(!stale(&mut desk, OPENED * 2));
}

#[test]
fn the_view_of_all_windows_goes_back_from_where_it_is_when_it_is_left_half_way() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.opened(&mut desk, 980, 780);
    desk.shell.was_stale(Duration::ZERO);
    desk.shell.show_all_windows_or_not();

    let small_after = |desk: &mut Desk, millis: u64| {
        let at = Duration::from_millis(millis);

        desk.shell.time_is(at);
        desk.shell.was_stale(at);
        desk.seen_from_above()[0].size.width
    };
    let half_way = small_after(&mut desk, 100);

    desk.shell.show_all_windows_or_not();

    assert_eq!(small_after(&mut desk, 100), half_way);

    let on_its_way_back = small_after(&mut desk, 108);

    assert!(
        (half_way - 10..half_way + 60).contains(&on_its_way_back),
        "{half_way} {on_its_way_back}"
    );

    desk.shell.show_all_windows_or_not();

    assert_eq!(small_after(&mut desk, 108), on_its_way_back);
    assert!(small_after(&mut desk, 400) < half_way);
}

#[test]
fn keys_choose_a_window_or_leave_everything_as_it_was() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    for name in ["First", "Second"] {
        program.named(&mut desk, name);
    }

    desk.shell.show_all_windows_or_not();
    desk.strike(ESCAPE);
    desk.shell.time_is(OPENED);

    assert_eq!(desk.focused(), "Second");

    desk.shell.show_all_windows_or_not();
    desk.strike(LEFT_ARROW);
    desk.strike(LEFT_ARROW);
    desk.strike(ENTER);

    assert_eq!(desk.focused(), "First");
}

#[test]
fn a_window_is_carried_to_another_desktop() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    desk.shell.has_desks(2, false);
    program.opened(&mut desk, 300, 200);
    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let plates = desk.plates(|fill| fill == Fill::Desk);
    let window = *desk.seen_from_above().last().unwrap();

    desk.point_at(window.origin.x + 20, window.origin.y + 20);
    desk.press(LEFT);
    desk.point_at(plates[1].origin.x + 30, plates[1].origin.y + 20);
    desk.release(LEFT);

    assert!(desk.areas().is_empty());

    desk.click_on(plates[1]);
    desk.shell.leave_the_overview();

    assert_eq!(desk.areas().len(), 1);
}

#[test]
fn four_fingers_up_show_all_windows_and_down_go_back() {
    let mut desk = Desk::new();
    let swipe = |desk: &mut Desk, down: f64| {
        for gesture in [
            Gesture::SwipeBegins { fingers: 4 },
            Gesture::Swiped { right: 0.0, down },
            Gesture::SwipeEnds {
                is_cancelled: false,
            },
        ] {
            desk.hear(Input::Gesture(gesture));
        }
    };

    swipe(&mut desk, -200.0);

    assert!(desk.shell.is_seen_from_above());

    swipe(&mut desk, 200.0);

    assert!(!desk.shell.is_seen_from_above());
}

#[test]
fn windows_put_away_are_seen_from_above_and_one_of_them_is_brought_back_by_a_click() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    for name in ["First", "Second"] {
        program.named(&mut desk, name);
    }

    desk.shell.minimize_the_focused();

    assert_eq!(desk.focused(), "First");
    assert_eq!(desk.areas().len(), 1);

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let titles = desk.plates(|fill| matches!(fill, Fill::Title(_)));

    assert_eq!(titles.len(), 2);

    desk.click_on(titles[1]);
    desk.shell.time_is(OPENED * 2);

    assert_eq!(desk.focused(), "Second");
    assert_eq!(desk.areas().len(), 2);
}

#[test]
fn the_window_pointed_at_is_asked_to_close_by_the_cross_on_its_corner() {
    let mut desk = Desk::new();
    let cross = |fill| matches!(fill, Fill::Close { .. });

    let mut program = desk.enter();

    program.opened(&mut desk, 300, 200);
    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let window = desk.seen_from_above()[0];

    desk.point_at(5, 700);
    desk.point_at(window.origin.x + 40, window.origin.y + 40);

    let crosses = desk.plates(cross);

    assert_eq!(crosses.len(), 1);

    desk.click_on(crosses[0]);
    desk.talk(&mut program);

    assert_eq!(program.heard.closed, 1);
    assert!(desk.shell.is_seen_from_above());
}

#[test]
fn those_that_stay_glide_together_when_a_window_goes() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.opened(&mut desk, 700, 600);

    let gone = program.opened(&mut desk, 700, 600);

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let before = desk.seen_from_above()[0];

    gone.toplevel.destroy();
    gone.shell.destroy();
    gone.surface.destroy();
    desk.talk(&mut program);
    desk.shell.time_is(OPENED);

    assert_eq!(desk.seen_from_above(), [before]);

    desk.shell.time_is(OPENED + Duration::from_millis(60));

    let on_the_way = desk.seen_from_above()[0];

    desk.shell.time_is(OPENED * 2);

    let there = desk.seen_from_above()[0];

    assert!(before.size.width < on_the_way.size.width);
    assert!(on_the_way.size.width < there.size.width);
}

#[test]
fn enter_from_above_goes_back_to_the_window_used_last() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _panes = ["First", "Second"].map(|name| program.named(&mut desk, name));

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);
    desk.strike(ENTER);

    assert!(!desk.shell.is_seen_from_above());
    assert_eq!(desk.focused(), "Second");
}

#[test]
fn the_key_that_leaves_the_overview_is_not_typed_into_the_window() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.seat();
    desk.talk(&mut program);

    let _pane = program.named(&mut desk, "First");

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);
    desk.talk(&mut program);
    program.heard.typed.clear();
    desk.strike(ENTER);
    desk.talk(&mut program);

    assert!(program.heard.typed.contains(&Typed::Enter));
    assert!(!program.heard.typed.contains(&Typed::Key {
        code: ENTER.into(),
        is_pressed: true,
    }));
}

#[test]
fn tab_goes_through_the_windows_seen_from_above_and_delete_closes_the_chosen_one() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let panes = ["First", "Second", "Third"].map(|name| program.named(&mut desk, name));

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let mut taken = Vec::new();

    for _ in 0..4 {
        desk.strike(TAB);
        taken.push(desk.shell.overview.as_ref().unwrap().chosen.unwrap());
    }

    assert_eq!(taken[3], taken[0]);
    assert!(taken[0] != taken[1] && taken[1] != taken[2] && taken[2] != taken[0]);

    let titles = |desk: &Desk| desk.shell.toplevels[&taken[0]].title.clone();
    let chosen = titles(&desk);

    desk.strike(DELETE);
    desk.talk(&mut program);

    let asked = program.heard.closed;

    assert!(desk.shell.is_seen_from_above(), "{chosen} {asked}");
    assert_eq!(asked, 1);

    drop(panes);
}

#[test]
fn a_letter_typed_from_above_goes_to_the_search() {
    let mut desk = Desk::new();

    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);
    desk.strike(LETTER);

    assert!(!desk.shell.is_seen_from_above());
}

#[test]
fn the_wheel_goes_through_the_desktops_from_above() {
    let mut desk = Desk::new();

    desk.shell.has_desks(3, false);
    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let shown = |desk: &Desk| desk.shell.desktop.shown_on("DP-1");

    desk.turn_the_wheel(60);

    assert_eq!(shown(&desk), 0);

    desk.turn_the_wheel(60);

    assert_eq!(shown(&desk), 1);

    desk.turn_the_wheel(120);
    desk.turn_the_wheel(120);

    assert_eq!(shown(&desk), 2);

    desk.turn_the_wheel(-120);

    assert_eq!(shown(&desk), 1);
    assert!(desk.shell.is_seen_from_above());
}

#[test]
fn another_desktop_is_added_by_the_plus_and_by_a_window_let_go_over_it() {
    let mut desk = Desk::new();

    let another = |desk: &Desk| {
        desk.plates(|fill| matches!(fill, Fill::AnotherDesk { .. }))
            .first()
            .copied()
    };

    let mut program = desk.enter();

    desk.shell.has_desks(2, false);
    program.opened(&mut desk, 300, 200);
    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let plus = another(&desk).unwrap();

    desk.click_on(plus);

    assert_eq!(desk.shell.desktop.desks(), 3);
    assert_eq!(desk.shell.take_the_wished_desks(), Some(3));
    assert_eq!(desk.shell.desktop.shown_on("DP-1"), 0);
    assert!(desk.shell.is_seen_from_above());

    let (window, plus) = (desk.seen_from_above()[0], another(&desk).unwrap());

    desk.point_at(window.origin.x + 20, window.origin.y + 20);
    desk.press(LEFT);
    desk.point_at(plus.origin.x + 9, plus.origin.y + 9);
    desk.release(LEFT);

    assert_eq!(desk.shell.desktop.desks(), 4);
    assert_eq!(desk.shell.desktop.on_the_desk(3).count(), 1);

    desk.shell.has_desks(vde_config::Desks::MOST, false);

    assert_eq!(another(&desk), None);
}

#[test]
fn desktops_are_called_by_the_names_they_were_given_or_by_their_numbers() {
    let mut desk = Desk::new();

    desk.shell.has_desks(3, false);
    desk.shell
        .names_the_desks(&["Festival", " ", "Skerry"].map(str::to_owned));

    assert_eq!(
        [0, 1, 2].map(|place| desk.shell.name_of_the_desk(place)),
        ["Festival", "Desktop 2", "Skerry"]
    );
}

#[test]
fn the_right_button_asks_for_the_menu_of_a_window_where_it_was_pressed() {
    let mut desk = Desk::new();

    let mut panel = desk.let_in(Guest::Part);

    let _bar = panel.shown_part(&mut desk, parts::panel);
    let mut watcher = watching(&mut desk);
    let mut program = desk.enter();

    program.opened(&mut desk, 300, 200);
    desk.shell.show_all_windows_or_not();
    desk.shell.time_is(OPENED);

    let window = desk.seen_from_above()[0];
    let (x, y) = (window.origin.x + 30, window.origin.y + 30);

    desk.point_at(x, y);
    desk.press(RIGHT);
    desk.release(RIGHT);
    desk.talk(&mut watcher);

    assert_eq!(watcher.heard.windows[0].menus.len(), 1);
    assert!(desk.shell.is_seen_from_above());
}
