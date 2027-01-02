use std::{os::unix::net::UnixStream, time::Duration};

use vde_aloud::Urgency;
use vde_config::Motion;
use vde_core::{Point, Rect, Size};
use vde_input::Input;
use vde_protocol::client::{
    vde_asking_v1::VdeAskingV1,
    vde_shell_v1::VdeShellV1,
    vde_unanswering_v1::{self, VdeUnansweringV1},
};
use vde_wm::{Placement, WindowId};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_pointer::WlPointer},
};
use wayland_protocols::wp::pointer_constraints::zv1::client::zwp_pointer_constraints_v1::{
    Lifetime, ZwpPointerConstraintsV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer,
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity},
};

use super::{
    Desk, Guest, Heard, LEFT, LETTER, Pane, Program, Typed,
    clipboard::dragging,
    frames::with_bars,
    parts::{PART, Part, bottom_panel, free_overlay},
    watcher::watching,
};
use crate::shell::{Look, Piece, Placed, Shape, Stands, buffer::Fence, toplevels::identifier_of};

const HIGH: i32 = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedAbout {
    window: String,
    title: String,
    is_paused: bool,
}

struct Stuck {
    desk: Desk,
    program: Program,
    pane: Pane,
    pointer: WlPointer,
    window: WindowId,
    ours: Program,
    asker: VdeUnansweringV1,
}

impl Dispatch<VdeUnansweringV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeUnansweringV1,
        event: vde_unanswering_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_unanswering_v1::Event::Asks {
            window,
            title,
            is_paused,
            ..
        } = event
        {
            heard.asked_about.push(AskedAbout {
                window,
                title,
                is_paused: is_paused != 0,
            });
        }
    }
}

impl Desk {
    pub fn goes_on_for(&mut self, milliseconds: u64) {
        let until = self.shell.now + Duration::from_millis(milliseconds);

        while let Some(due) = self.shell.has_to_look_at().filter(|due| *due <= until) {
            self.shell.time_is(due.max(self.shell.now));
            self.shell.was_stale(due);
        }

        self.shell.time_is(until);
        self.shell.was_stale(until);
    }

    fn presses_now(&mut self, code: u16) {
        let now = self.shell.now;

        for is_pressed in [true, false] {
            self.shell.hear(Input::Button { code, is_pressed }, now);
        }
    }

    fn strikes_now(&mut self, code: u16) {
        let now = self.shell.now;

        for is_pressed in [true, false] {
            self.shell.hear(Input::Key { code, is_pressed }, now);
        }
    }
}

impl Stuck {
    fn new() -> Self {
        let (mut desk, _) = with_bars();

        let mut ours = desk.let_in(PART);
        let mut program = desk.enter();

        let _seat = ours.seat();
        let asker = ours
            .global::<VdeShellV1>()
            .get_unanswering(&ours.handle, ());
        let (_, pointer) = program.seat();
        let pane = program.named(&mut desk, "Notes");

        desk.talk(&mut ours);
        desk.goes_on_for(1000);

        let window = desk.shell.desktop.focused().unwrap().id;

        Self {
            desk,
            program,
            pane,
            pointer,
            window,
            ours,
            asker,
        }
    }

    fn that_hangs() -> Self {
        let mut stuck = Self::new();

        stuck.is_typed_into_in_vain();
        stuck
    }

    fn is_typed_into_in_vain(&mut self) {
        self.desk.strikes_now(LETTER);
        self.desk.talk(&mut self.program);
        self.desk.goes_on_for(5200);
        self.hears();
    }

    fn hears(&mut self) {
        self.desk.talk(&mut self.program);
        self.desk.talk(&mut self.ours);
    }

    fn answers(&mut self) {
        self.hears();
        self.program.answers(&mut self.desk);
        self.desk.goes_on_for(1);
        self.hears();
    }

    fn lies(&self) -> Rect {
        let known = self.desk.shell.desktop.window(self.window).unwrap();

        self.desk
            .shell
            .where_a_window_lies(&self.desk.shell.as_it_is_shown(known))
            .unwrap()
    }

    fn all(&self, piece: Piece) -> Vec<Placed> {
        let mut placed = self.desk.shell.placed();

        placed.retain(|placed| placed.piece == piece);
        placed
    }

    fn veil(&self) -> Option<f32> {
        self.all(Piece::Veil).first().map(|veil| veil.opacity)
    }

    fn middle(&self) -> Point {
        let Rect { origin, size } = self.lies();

        Point {
            x: origin.x + size.width / 2,
            y: origin.y + size.height / 2,
        }
    }

    fn points_into_it(&mut self) {
        let Point { x, y } = self.middle();

        self.desk.point_at(x, y);
    }

    fn is_asked_to_close(&mut self) {
        self.desk.shell.ask_to_close(self.window);
        self.hears();
    }

    fn puts_the_question(&mut self) -> Part {
        let prompt = self.ours.part(free_overlay);

        self.desk.talk(&mut self.ours);

        let (serial, ..) = *self.ours.heard.told_sizes.last().unwrap();
        let asking = self.ours.global::<VdeAskingV1>();

        asking.wait(&prompt.surface);
        asking.hang(&prompt.surface, identifier_of(self.window));
        self.ours.show_part(&prompt, serial, (200, 100));
        self.desk.talk(&mut self.ours);
        self.desk.shell.was_stale(self.desk.shell.now);
        prompt
    }

    fn question(&self) -> Option<Rect> {
        self.all(Piece::Picture)
            .into_iter()
            .map(|placed| placed.area)
            .find(|area| (area.size.width, area.size.height) == (200, 100))
    }
}

#[test]
fn a_window_that_hangs_fades_below_a_veil_and_clears_as_soon_as_it_answers() {
    let mut stuck = Stuck::new();

    let picture = stuck.all(Piece::Picture);

    stuck.desk.shell.moves_as(Motion::default());
    stuck.is_typed_into_in_vain();
    stuck.desk.goes_on_for(50);

    let began = stuck.veil().unwrap();

    stuck.desk.goes_on_for(250);

    assert!(began < 1.0, "{began}");
    assert_eq!(stuck.veil(), Some(1.0));
    assert_eq!(stuck.all(Piece::Picture), picture);

    stuck.answers();

    assert!(stuck.veil().is_some());
    assert!(!stuck.desk.shell.is_veiled(stuck.window));

    stuck.desk.goes_on_for(300);

    assert_eq!(stuck.veil(), None);
    assert_eq!(stuck.desk.shell.has_to_look_at(), None);
}

#[test]
fn only_the_window_somebody_tries_to_use_is_veiled_though_the_whole_program_hangs() {
    let mut stuck = Stuck::new();

    let _other = stuck.program.opened(&mut stuck.desk, 120, 90);
    let other = stuck.desk.shell.desktop.focused().unwrap().id;

    stuck.is_typed_into_in_vain();

    assert!(stuck.desk.shell.is_unanswering(stuck.window));
    assert!(stuck.desk.shell.is_veiled(other));
    assert!(!stuck.desk.shell.is_veiled(stuck.window));

    stuck.is_asked_to_close();

    assert!(stuck.desk.shell.is_veiled(stuck.window));
}

#[test]
fn what_is_typed_and_pointed_at_a_veiled_window_goes_nowhere_and_the_pointer_is_busy() {
    let mut stuck = Stuck::that_hangs();

    stuck.points_into_it();
    stuck.hears();

    assert_eq!(
        stuck.desk.shell.pointer().unwrap().look,
        Look::Shape(Shape::Wait)
    );
    assert_eq!(stuck.program.heard.typed.last(), Some(&Typed::Leave));

    stuck.program.heard.typed.clear();
    stuck.program.heard.pointed.clear();
    stuck.desk.strikes_now(LETTER);
    stuck.desk.presses_now(LEFT);
    stuck.hears();

    assert!(stuck.program.heard.typed.is_empty());
    assert!(stuck.program.heard.pointed.is_empty());

    stuck.answers();

    assert_eq!(stuck.program.heard.typed.first(), Some(&Typed::Enter));
    assert!(!stuck.program.heard.pointed.is_empty());
}

#[test]
fn a_veiled_window_says_so_on_a_bar_of_ours_even_where_it_draws_its_own() {
    let stuck = Stuck::that_hangs();

    let bar = stuck.all(Piece::Bar)[0];
    let frame = stuck.desk.shell.frame_of(bar.surface).unwrap();
    let named = stuck.desk.shell.voiced().remove(0).1;
    let bar_of_it = stuck.desk.shell.bar_of_a_window(stuck.window).unwrap();

    assert_eq!(bar.area.origin, stuck.lies().origin);
    assert!((HIGH - 8..HIGH + 8).contains(&bar.area.size.height));
    assert_eq!(frame.stands, Stands::Hangs);
    assert_eq!(named.name, "Notes (Not responding)");
    assert_eq!(named.speaks, Some(Urgency::Polite));
    assert!(
        bar_of_it
            .parts
            .iter()
            .any(|(part, _)| *part == vde_widgets::Part::Close)
    );
}

#[test]
fn closing_a_window_that_hangs_asks_at_once_and_closing_one_that_will_hang_asks_once_it_does() {
    let mut stuck = Stuck::that_hangs();

    assert!(stuck.ours.heard.asked_about.is_empty());

    stuck.is_asked_to_close();

    assert_eq!(
        stuck.ours.heard.asked_about,
        [AskedAbout {
            window: identifier_of(stuck.window),
            title: "Notes".to_owned(),
            is_paused: false,
        }]
    );
    assert_eq!(stuck.program.heard.closed, 0);

    let mut later = Stuck::new();

    later.is_asked_to_close();

    assert_eq!(later.program.heard.closed, 1);
    assert!(later.ours.heard.asked_about.is_empty());

    later.desk.goes_on_for(5200);
    later.hears();

    assert_eq!(later.ours.heard.asked_about.len(), 1);
}

#[test]
fn a_program_that_answers_and_stays_open_is_never_asked_about() {
    let mut stuck = Stuck::new();

    stuck.is_asked_to_close();
    stuck.answers();
    stuck.desk.goes_on_for(20_000);
    stuck.hears();

    assert!(stuck.ours.heard.asked_about.is_empty());
    assert_eq!(stuck.veil(), None);
}

#[test]
fn pressing_into_a_veiled_window_again_and_again_asks() {
    let mut stuck = Stuck::that_hangs();

    stuck.points_into_it();

    for _ in 0..2 {
        stuck.desk.presses_now(LEFT);
    }

    stuck.hears();

    assert!(stuck.ours.heard.asked_about.is_empty());

    stuck.desk.presses_now(LEFT);
    stuck.hears();

    assert_eq!(stuck.ours.heard.asked_about.len(), 1);
}

#[test]
fn the_question_hangs_at_its_window_and_leaves_all_else_usable() {
    let mut stuck = Stuck::that_hangs();

    stuck.is_asked_to_close();

    let _prompt = stuck.puts_the_question();
    let question = stuck.question().unwrap();
    let before = stuck.middle();

    assert!((question.origin.x + 100 - before.x).abs() <= 1);
    assert!((question.origin.y + 50 - before.y).abs() <= 1);
    assert!(stuck.desk.shell.prompt_that_has_the_keys().is_some());

    let lies = stuck.lies();

    stuck.desk.shell.desktop.lies_at(
        stuck.window,
        Rect {
            origin: Point {
                x: lies.origin.x - 60,
                y: lies.origin.y - 40,
            },
            ..lies
        },
    );

    assert_eq!(stuck.question().unwrap().origin.x, question.origin.x - 60);

    let mut another = stuck.desk.enter();

    let _seat = another.seat();
    let _over = another.opened(&mut stuck.desk, 600, 500);

    assert!(stuck.desk.shell.prompt_that_has_the_keys().is_none());
    assert_eq!(
        stuck.all(Piece::Picture).last().unwrap().area.size,
        Size {
            width: 600,
            height: 500,
        }
    );

    stuck.desk.strikes_now(LETTER);
    stuck.desk.talk(&mut another);

    assert!(
        another
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Key { .. }))
    );

    stuck.desk.shell.put_away_or_bring(stuck.window);

    assert!(stuck.desk.shell.prompt_that_has_the_keys().is_some());

    stuck.desk.shell.put_away_or_bring(stuck.window);

    assert_eq!(stuck.question(), None);
}

#[test]
fn a_question_that_covers_the_screen_hangs_at_its_window_too_and_lets_others_have_the_keys() {
    let mut stuck = Stuck::that_hangs();

    let mut helper = stuck.desk.let_in(Guest::Helper);

    let prompt = helper.layered(Layer::Overlay);
    let card = helper
        .global::<WlCompositor>()
        .create_region(&helper.handle, ());
    let asking = helper.global::<VdeAskingV1>();

    asking.wait(&prompt.surface);
    asking.hang(&prompt.surface, identifier_of(stuck.window));
    card.add(400, 350, 200, 100);
    prompt.raw.set_anchor(Anchor::all());
    prompt.raw.set_exclusive_zone(-1);
    prompt
        .raw
        .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    prompt.surface.set_input_region(Some(&card));
    helper.show_layered(&mut stuck.desk, &prompt);

    let lies_at = |stuck: &Stuck| {
        stuck
            .all(Piece::Picture)
            .into_iter()
            .map(|placed| placed.area)
            .find(|area| area.size.width == 1000)
            .unwrap()
            .origin
    };

    let (before, lies) = (lies_at(&stuck), stuck.lies());

    assert!(stuck.desk.shell.prompt_that_has_the_keys().is_some());

    stuck.desk.shell.desktop.lies_at(
        stuck.window,
        Rect {
            origin: Point {
                x: lies.origin.x - 60,
                y: lies.origin.y - 40,
            },
            ..lies
        },
    );

    let after = lies_at(&stuck);

    assert_eq!((after.x, after.y), (before.x - 60, before.y - 40));

    let mut another = stuck.desk.enter();

    let _seat = another.seat();
    let _over = another.opened(&mut stuck.desk, 600, 500);

    assert!(stuck.desk.shell.prompt_that_has_the_keys().is_none());

    stuck.answers();

    assert_eq!(stuck.all(Piece::Picture).len(), 2);
}

#[test]
fn the_question_goes_by_itself_once_the_program_answers_or_is_gone_and_comes_to_nothing_after() {
    let mut stuck = Stuck::that_hangs();

    stuck.is_asked_to_close();

    let _prompt = stuck.puts_the_question();

    stuck.answers();

    assert_eq!(stuck.question(), None);
    assert_eq!(stuck.ours.heard.closed, 1);

    let _late = stuck.puts_the_question();

    assert_eq!(stuck.question(), None);

    let mut gone = Stuck::that_hangs();

    gone.is_asked_to_close();

    let _prompt = gone.puts_the_question();

    gone.asker.end(identifier_of(gone.window));
    gone.desk.talk(&mut gone.ours);

    assert_eq!(gone.question(), None);
    assert!(gone.desk.shell.desktop.window(gone.window).is_none());
}

#[test]
fn who_waits_is_asked_again_only_after_closing_it_again() {
    let mut stuck = Stuck::that_hangs();

    stuck.is_asked_to_close();

    let prompt = stuck.puts_the_question();

    prompt.raw.destroy();
    prompt.surface.destroy();
    stuck.hears();
    stuck.desk.goes_on_for(10_000);
    stuck.hears();

    assert_eq!(stuck.ours.heard.asked_about.len(), 1);

    stuck.is_asked_to_close();

    assert_eq!(stuck.ours.heard.asked_about.len(), 2);
}

#[test]
fn a_veiled_window_is_resized_at_once_and_its_picture_stays_as_it_was() {
    let mut stuck = Stuck::new();

    let before = stuck.all(Piece::Picture)[0];
    let told = stuck.program.heard.configured.len();

    stuck.is_typed_into_in_vain();

    let lies = stuck.lies();

    stuck.desk.shell.bring(stuck.window);
    stuck.desk.point_at(lies.right() + 2, lies.bottom() + 2);
    stuck.desk.press(LEFT);

    let from = stuck.desk.shell.pointer().unwrap().at;

    stuck.desk.point_at(lies.right() + 52, lies.bottom() + 42);

    let to = stuck.desk.shell.pointer().unwrap().at;

    let larger = stuck.lies();
    let picture = stuck.all(Piece::Picture)[0];

    assert_eq!(larger.origin, lies.origin);
    assert_eq!(
        (larger.size.width, larger.size.height),
        (
            lies.size.width + to.x - from.x,
            lies.size.height + to.y - from.y
        )
    );
    assert_eq!(picture.area, before.area);
    assert_eq!(stuck.all(Piece::Empty)[0].area, larger);

    stuck.desk.release(LEFT);
    stuck.hears();

    let since = |stuck: &Stuck| {
        stuck.program.heard.configured[told..]
            .iter()
            .map(|(width, height, _)| (*width, *height))
            .collect::<Vec<_>>()
    };

    assert!(!since(&stuck).contains(&(larger.size.width, larger.size.height)));

    stuck.answers();

    assert_eq!(
        since(&stuck).last(),
        Some(&(larger.size.width, larger.size.height))
    );
}

#[test]
fn a_veiled_window_is_grasped_at_its_edge_though_its_shadow_lies_there() {
    let mut stuck = Stuck::new();

    stuck.pane.shell.set_window_geometry(20, 20, 300, 200);
    stuck.program.show(&stuck.pane, 340, 240);
    stuck.hears();
    stuck.is_typed_into_in_vain();

    let lies = stuck.lies();

    assert_eq!((lies.size.width, lies.size.height), (300, 200));

    stuck.desk.point_at(lies.right() + 2, lies.origin.y + 100);
    stuck.desk.press(LEFT);
    stuck.desk.point_at(lies.right() + 52, lies.origin.y + 100);
    stuck.desk.release(LEFT);

    assert!(stuck.lies().size.width > lies.size.width + 40);
}

#[test]
fn a_program_that_stops_while_it_is_resized_follows_the_hand_once_that_is_known() {
    let mut stuck = Stuck::new();

    let lies = stuck.lies();
    let serial = 0;

    stuck.points_into_it();
    stuck.desk.press(LEFT);
    stuck.pane.toplevel.resize(
        &stuck.program.global(),
        serial,
        wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge::BottomRight,
    );
    stuck.hears();

    let Point { x, y } = stuck.middle();

    stuck.desk.point_at(x + 30, y + 20);

    assert_eq!(stuck.lies(), lies);

    stuck.desk.goes_on_for(5200);

    assert_eq!(stuck.lies().size.width, lies.size.width + 30);

    stuck.desk.point_at(x + 70, y + 50);

    assert_eq!(stuck.lies().size.width, lies.size.width + 70);

    stuck.desk.release(LEFT);
}

#[test]
fn a_veiled_window_is_moved_maximized_and_minimized_without_its_program() {
    let mut stuck = Stuck::that_hangs();

    stuck
        .desk
        .shell
        .desktop
        .lies_at(stuck.window, Rect::new(300, 200, 400, 300));

    let lies = stuck.lies();
    let picture = stuck.all(Piece::Picture)[0].area.size;

    stuck.desk.point_at(lies.origin.x + 60, lies.origin.y + 10);
    stuck.desk.press(LEFT);
    stuck.desk.point_at(lies.origin.x + 100, lies.origin.y + 40);
    stuck.desk.release(LEFT);

    assert_eq!(
        stuck.lies().origin,
        Point {
            x: lies.origin.x + 40,
            y: lies.origin.y + 30,
        }
    );

    stuck.desk.shell.turn(stuck.window, Placement::Maximized);

    assert_eq!(stuck.lies(), Rect::new(0, 0, 1000, 800));
    assert_eq!(stuck.all(Piece::Picture)[0].area.size, picture);

    stuck.desk.shell.minimize(stuck.window);

    assert_eq!(stuck.veil(), None);
}

#[test]
fn a_program_that_hangs_over_the_whole_screen_leaves_the_taskbar_and_a_bar_to_close_it_by() {
    let mut stuck = Stuck::new();

    let _panel = stuck.ours.shown_part(&mut stuck.desk, bottom_panel);

    stuck.pane.toplevel.set_fullscreen(None);
    stuck.hears();
    stuck.program.show(&stuck.pane, 1000, 800);
    stuck.hears();
    stuck.desk.goes_on_for(1000);

    assert!(stuck.desk.shell.are_panels_covered_on("DP-1"));

    let picture = stuck.all(Piece::Picture).last().unwrap().area.origin;

    stuck.is_typed_into_in_vain();

    let bar = stuck.all(Piece::Bar)[0].area;
    let pictures = stuck.all(Piece::Picture);
    let of_the_window = pictures
        .iter()
        .find(|placed| placed.area.size.width == 1000 && placed.area.size.height > 100)
        .unwrap();

    assert!(!stuck.desk.shell.are_panels_covered_on("DP-1"));
    assert_eq!(of_the_window.area.origin, picture);
    assert!(stuck.lies().bottom() < 800);
    assert_eq!(bar.origin, stuck.lies().origin);

    stuck.answers();
    stuck.desk.goes_on_for(400);

    assert!(stuck.desk.shell.are_panels_covered_on("DP-1"));
}

#[test]
fn a_pointer_that_was_locked_is_free_once_its_program_hangs() {
    let mut stuck = Stuck::new();

    stuck.points_into_it();

    let holds: ZwpPointerConstraintsV1 = stuck.program.global();
    let _lock = holds.lock_pointer(
        &stuck.pane.surface,
        &stuck.pointer,
        None,
        Lifetime::Persistent,
        &stuck.program.handle,
        (),
    );

    stuck.hears();

    assert!(stuck.desk.shell.is_the_pointer_locked());

    stuck.is_typed_into_in_vain();

    assert!(!stuck.desk.shell.is_the_pointer_locked());

    stuck.desk.point_at(5, 5);

    assert_eq!(stuck.desk.shell.pointer().unwrap().at, Point { x: 5, y: 5 });
}

#[test]
fn an_open_menu_of_a_program_that_hangs_goes_and_gives_back_the_keys() {
    let mut stuck = Stuck::new();

    let shell = stuck.pane.shell.clone();
    let _menu = stuck.program.opened_menu(&mut stuck.desk, &shell, true);

    assert!(stuck.desk.shell.menu().is_some());

    stuck.is_typed_into_in_vain();

    assert!(stuck.desk.shell.menu().is_none());
    assert_eq!(stuck.desk.shell.typed_into(), None);
    assert!(stuck.veil().is_some());
}

#[test]
fn what_a_program_drags_is_let_go_of_once_it_hangs() {
    let mut drag = dragging();

    assert!(drag.desk.shell.is_dragging());

    drag.desk.goes_on_for(1000);

    let window = drag.desk.shell.desktop.focused().unwrap().id;
    let surface = drag.desk.shell.toplevels[&window].surface;

    drag.desk.shell.feel_the_pulse_of(surface);
    drag.desk.talk(&mut drag.gives);
    drag.desk.goes_on_for(5200);

    assert!(drag.desk.shell.is_veiled(window));
    assert!(!drag.desk.shell.is_dragging());
}

#[test]
fn a_window_something_is_dragged_over_may_hang_without_holding_up_the_drag() {
    let mut drag = dragging();

    let below = drag.desk.shell.desktop.lowest_first().next().unwrap().id;
    let surface = drag.desk.shell.toplevels[&below].surface;

    drag.gives.answers(&mut drag.desk);
    drag.desk.goes_on_for(1000);
    drag.desk.shell.feel_the_pulse_of(surface);
    drag.desk.goes_on_for(5200);

    assert!(drag.desk.shell.is_veiled(below));
    assert!(drag.desk.shell.is_dragging());

    drag.desk.point_at(320, 220);
    drag.desk.release(LEFT);

    assert!(!drag.desk.shell.is_dragging());
}

#[test]
fn a_program_that_reads_nothing_is_not_cut_off_however_far_the_pointer_moves_over_it() {
    const MOVES: i32 = 60_000;

    let mut stuck = Stuck::new();

    stuck.points_into_it();
    stuck.hears();

    let Point { x, y } = stuck.middle();

    for step in 0..MOVES {
        stuck.desk.point_at(x + step % 9, y);

        if step % 8 == 0 {
            let now = stuck.desk.shell.now + Duration::from_millis(1);

            stuck.desk.shell.time_is(now);
            stuck.desk.display.flush_clients().unwrap();
            stuck
                .desk
                .display
                .dispatch_clients(&mut stuck.desk.shell)
                .unwrap();
        }
    }

    assert!(stuck.desk.shell.is_unanswering(stuck.window));
    assert_eq!(stuck.veil(), None);

    stuck.desk.talk(&mut stuck.program);
    stuck.answers();

    assert!(stuck.desk.shell.desktop.window(stuck.window).is_some());
    assert!(!stuck.desk.shell.is_unanswering(stuck.window));
}

#[test]
fn a_picture_whose_fence_never_comes_leaves_the_last_one_and_wakes_nobody() {
    let mut stuck = Stuck::new();

    let before = stuck.all(Piece::Picture);
    let surface = before[0].surface;
    let (never, _draws) = UnixStream::pair().unwrap();

    stuck
        .desk
        .shell
        .surfaces
        .get_mut(&surface)
        .unwrap()
        .queued
        .push_back(crate::shell::surface::Queued {
            number: 0,
            change: crate::shell::surface::Change::default(),
            fences: vec![Fence(never.into())],
            crossing: crate::shell::across::Crossing::default(),
        });
    stuck.program.show(&stuck.pane, 50, 50);
    stuck.is_typed_into_in_vain();
    stuck.desk.shell.let_through_what_is_drawn();
    stuck.desk.goes_on_for(1000);

    assert_eq!(stuck.all(Piece::Picture), before);
    assert_eq!(stuck.veil(), Some(1.0));
    assert_eq!(stuck.desk.shell.has_to_look_at(), None);
}

#[test]
fn time_that_this_computer_lost_itself_counts_against_no_program() {
    let mut stuck = Stuck::new();

    stuck.desk.strikes_now(LETTER);

    let now = stuck.desk.shell.now;

    stuck.desk.shell.time_is(now + Duration::from_secs(9));

    assert!(!stuck.desk.shell.is_unanswering(stuck.window));

    stuck.desk.goes_on_for(4000);

    let now = stuck.desk.shell.now;

    stuck
        .desk
        .shell
        .was_busy_until(now + Duration::from_millis(900));
    stuck.desk.goes_on_for(3000);

    assert!(!stuck.desk.shell.is_unanswering(stuck.window));

    stuck.desk.goes_on_for(3000);

    assert!(stuck.desk.shell.is_unanswering(stuck.window));

    stuck.answers();
    stuck.desk.goes_on_for(2000);
    stuck.desk.strikes_now(LETTER);
    stuck.desk.goes_on_for(4000);
    stuck.desk.shell.sleep();
    stuck.desk.shell.wake();
    stuck.desk.goes_on_for(3000);

    assert!(!stuck.desk.shell.is_unanswering(stuck.window));
}

#[test]
fn a_very_busy_computer_gives_a_program_more_time() {
    let mut stuck = Stuck::new();

    stuck.desk.shell.learns_how_busy_the_computer_is(|| true);
    stuck.is_typed_into_in_vain();
    stuck.desk.goes_on_for(8000);

    assert_eq!(stuck.veil(), None);

    stuck.desk.goes_on_for(3000);

    assert_eq!(stuck.veil(), Some(1.0));
}

#[test]
fn a_game_that_loads_is_given_half_a_minute() {
    let mut stuck = Stuck::new();

    stuck
        .desk
        .shell
        .toplevels
        .get_mut(&stuck.window)
        .unwrap()
        .is_named_like_a_game = true;
    stuck.is_typed_into_in_vain();
    stuck.desk.goes_on_for(20_000);

    assert_eq!(stuck.veil(), None);

    stuck.desk.goes_on_for(10_000);

    assert_eq!(stuck.veil(), Some(1.0));
}

#[test]
fn a_program_that_still_draws_is_alive_though_it_answers_nothing() {
    let mut stuck = Stuck::new();

    let Size { width, height } = stuck.lies().size;

    stuck.desk.strikes_now(LETTER);

    for _ in 0..40 {
        stuck.program.show(&stuck.pane, width, height);
        stuck.desk.talk(&mut stuck.program);
        stuck.desk.goes_on_for(300);
    }

    assert_eq!(stuck.veil(), None);

    stuck.desk.goes_on_for(6000);

    assert_eq!(stuck.veil(), Some(1.0));

    for _ in 0..3 {
        stuck.program.show(&stuck.pane, width, height);
        stuck.desk.talk(&mut stuck.program);
    }

    assert!(!stuck.desk.shell.is_veiled(stuck.window));
}

#[test]
fn a_program_that_was_paused_is_called_so_and_keeps_its_colours() {
    let mut stuck = Stuck::new();

    let mut panel = watching(&mut stuck.desk);

    stuck.desk.shell.pulses.is_stopped = |_| true;
    stuck.is_typed_into_in_vain();
    stuck.desk.talk(&mut panel);

    assert_eq!(stuck.desk.shell.stands(stuck.window), Stands::IsPaused);
    assert_eq!(stuck.veil(), Some(0.0));
    assert_eq!(stuck.all(Piece::Bar).len(), 1);
    assert_eq!(panel.told()[0].0, "Notes (Paused)");
    assert!(!super::answering::are_hung(&panel).contains(&true));

    stuck.is_asked_to_close();

    assert!(stuck.ours.heard.asked_about[0].is_paused);

    stuck.desk.shell.pulses.is_stopped = |_| false;
    stuck.desk.goes_on_for(2000);
    stuck.points_into_it();
    stuck.desk.presses_now(LEFT);

    assert_eq!(stuck.desk.shell.stands(stuck.window), Stands::Answers);

    stuck.desk.goes_on_for(5200);

    assert_eq!(stuck.desk.shell.stands(stuck.window), Stands::Hangs);

    stuck.answers();

    assert_eq!(stuck.desk.shell.stands(stuck.window), Stands::Answers);
}

#[test]
fn a_program_is_looked_at_only_while_it_owes_an_answer() {
    let mut stuck = Stuck::new();

    assert_eq!(stuck.desk.shell.has_to_look_at(), None);

    stuck.desk.strikes_now(LETTER);
    stuck.hears();

    assert!(stuck.desk.shell.has_to_look_at().is_some());

    stuck.answers();

    assert_eq!(stuck.desk.shell.has_to_look_at(), None);
    assert_eq!(stuck.program.heard.pings.len(), 0);
}
