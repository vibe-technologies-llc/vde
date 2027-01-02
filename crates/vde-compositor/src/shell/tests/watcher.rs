use std::{fs::File, os::unix::fs::FileExt, time::Duration};

use vde_core::{Modifiers, Pixels, Rect, Size};
use vde_input::{Input, Keys, Stuck};
use vde_protocol::client::{
    vde_graphics_memory_v1::{self, VdeGraphicsMemoryV1},
    vde_lookout_v1::VdeLookoutV1,
    vde_shell_v1::VdeShellV1,
    vde_stuck_keys_v1::{self, VdeStuckKeysV1},
    vde_window_v1::{self, State, VdeWindowV1},
    vde_windows_seen_v1::{self, VdeWindowsSeenV1},
    vde_windows_v1::{self, VdeWindowsV1},
};
use vde_wm::{Placement, Tile};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols::xdg::{
    activation::v1::client::xdg_activation_v1::XdgActivationV1,
    system_bell::v1::client::xdg_system_bell_v1::XdgSystemBellV1,
};

use super::{
    Desk, Guest, Heard, LEFT, LETTER, Pane, Program, Typed,
    parts::{PART, bottom_panel, wallpaper},
    screen,
    seen_panels::SeenPanel,
};
use crate::shell::Haste;

const SUPER: u16 = 125;

pub struct Told {
    raw: VdeWindowV1,
    title: String,
    app_id: String,
    icon_name: Option<String>,
    icon: Option<Pixels>,
    screen: String,
    desk: (u32, bool),
    state: State,
    size: (i32, i32),
    lies: [i32; 4],
    is_hung: bool,
    asks_to_be_seen: bool,
    is_maximized: bool,
    stays_on_top: bool,
    is_kept_from_captures: bool,
    process: Option<u32>,
    pub menus: Vec<(String, i32, i32)>,
}

impl Told {
    pub const fn raw(&self) -> &VdeWindowV1 {
        &self.raw
    }

    pub const fn desk(&self) -> (u32, bool) {
        self.desk
    }

    pub const fn is_hung(&self) -> bool {
        self.is_hung
    }

    pub fn icon_name(&self) -> Option<&str> {
        self.icon_name.as_deref()
    }

    pub const fn icon(&self) -> Option<&Pixels> {
        self.icon.as_ref()
    }
}

delegate_noop!(Heard: XdgSystemBellV1);

impl Dispatch<VdeStuckKeysV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeStuckKeysV1,
        event: vde_stuck_keys_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_stuck_keys_v1::Event::Stuck {
            once,
            until_struck_again,
        } = event
        {
            heard.told_stuck.push((once, until_struck_again));
        }
    }
}

impl Dispatch<VdeGraphicsMemoryV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeGraphicsMemoryV1,
        event: vde_graphics_memory_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let vde_graphics_memory_v1::Event::State { is_full } = event {
            heard.told_full.push(is_full != 0);
        }
    }
}

impl Dispatch<VdeWindowsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeWindowsV1,
        event: vde_windows_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_windows_v1::Event::Window { id } => heard.windows.push(Told {
                raw: id,
                title: String::new(),
                app_id: String::new(),
                icon_name: None,
                icon: None,
                screen: String::new(),
                desk: (0, true),
                state: State::Behind,
                size: (0, 0),
                lies: [0; 4],
                is_hung: false,
                asks_to_be_seen: false,
                is_maximized: false,
                stays_on_top: false,
                is_kept_from_captures: false,
                process: None,
                menus: Vec::new(),
            }),

            vde_windows_v1::Event::Desks {
                screen,
                count,
                shown,
                asking,
            } => {
                heard.desks = [count, shown, asking];
                heard.desks_of.insert(screen, [count, shown, asking]);
            }

            vde_windows_v1::Event::Menu { output, x, y } => {
                heard.menus_of_the_desktop.push((output, x, y));
            }

            vde_windows_v1::Event::Locked { state } => heard.told_locked.push(state != 0),
            vde_windows_v1::Event::Remotes { count } => heard.told_remotes.push(count),
            vde_windows_v1::Event::Layout { layout } => heard.told_layouts.push(layout),
            vde_windows_v1::Event::Elsewhere { is_sent } => heard.told_elsewhere.push(is_sent),
            vde_windows_v1::Event::Done => heard.news += 1,
            _ => {}
        }
    }

    event_created_child!(Self, VdeWindowsV1, [
        vde_windows_v1::EVT_WINDOW_OPCODE => (VdeWindowV1, ()),
    ]);
}

impl Dispatch<VdeWindowV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &VdeWindowV1,
        event: vde_window_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let at = heard
            .windows
            .iter()
            .position(|told| told.raw == *raw)
            .unwrap();
        let told = &mut heard.windows[at];

        match event {
            vde_window_v1::Event::Title { title } => told.title = title,
            vde_window_v1::Event::AppId { app_id } => told.app_id = app_id,

            vde_window_v1::Event::IconName { name } => {
                told.icon_name = (!name.is_empty()).then_some(name);
            }

            vde_window_v1::Event::Icon {
                width,
                height,
                pixels,
            } => {
                let mut read = Pixels::clear(Size { width, height });

                File::from(pixels)
                    .read_exact_at(&mut read.bytes, 0)
                    .unwrap();
                told.icon = Some(read);
            }

            vde_window_v1::Event::NoIcon => told.icon = None,
            vde_window_v1::Event::Screen { name } => told.screen = name,
            vde_window_v1::Event::State {
                state: WEnum::Value(state),
            } => told.state = state,
            vde_window_v1::Event::Desk { number, is_here } => told.desk = (number, is_here == 1),
            vde_window_v1::Event::Answers { is_answering } => told.is_hung = is_answering == 0,
            vde_window_v1::Event::Asks { is_asking } => told.asks_to_be_seen = is_asking == 1,
            vde_window_v1::Event::OnTop { stays_on_top } => told.stays_on_top = stays_on_top == 1,

            vde_window_v1::Event::KeptFromCaptures { is_kept } => {
                told.is_kept_from_captures = is_kept == 1;
            }

            vde_window_v1::Event::Process { number } => told.process = Some(number),
            vde_window_v1::Event::Size { width, height } => told.size = (width, height),

            vde_window_v1::Event::Lies {
                x,
                y,
                width,
                height,
            } => told.lies = [x, y, width, height],

            vde_window_v1::Event::Maximized { is_maximized } => {
                told.is_maximized = is_maximized == 1;
            }

            vde_window_v1::Event::Menu { output, x, y } => told.menus.push((output, x, y)),

            vde_window_v1::Event::Closed => {
                heard.windows.remove(at);
            }

            _ => {}
        }
    }
}

impl Dispatch<VdeWindowsSeenV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeWindowsSeenV1,
        event: vde_windows_seen_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_windows_seen_v1::Event::Window {
                screen,
                x,
                y,
                width,
                height,
                is_active,
                program,
                ..
            } => heard
                .seen
                .push((screen, [x, y, width, height], is_active == 1, program)),
            vde_windows_seen_v1::Event::Panel {
                x,
                y,
                width,
                height,
                is_one,
                window,
                identifier,
                ..
            } => heard.seen_panels.push(SeenPanel {
                area: Rect::new(x, y, width, height),
                pieces: Vec::new(),
                is_one: is_one == 1,
                is_of_a_window: !window.is_empty(),
                windows_above: heard.seen.len(),
                identifier,
            }),
            vde_windows_seen_v1::Event::Piece {
                x,
                y,
                width,
                height,
                corner,
            } => heard
                .seen_panels
                .last_mut()
                .unwrap()
                .pieces
                .push((Rect::new(x, y, width, height), corner)),
            vde_windows_seen_v1::Event::InUse { screen } => heard.screen_in_use = Some(screen),
            vde_windows_seen_v1::Event::Done => heard.news += 1,
            _ => {}
        }
    }
}

impl Program {
    pub fn told(&self) -> Vec<(&str, State)> {
        self.heard
            .windows
            .iter()
            .map(|told| (told.title.as_str(), told.state))
            .collect()
    }

    pub fn named(&mut self, desk: &mut Desk, name: &str) -> Pane {
        let pane = self.pane();

        pane.toplevel.set_title(name.to_owned());
        pane.toplevel.set_app_id("program".to_owned());
        desk.talk(self);
        self.show(&pane, 100, 100);
        desk.talk(self);
        pane
    }
}

pub fn watching(desk: &mut Desk) -> Program {
    let mut panel = desk.let_in(PART);

    panel.global::<VdeShellV1>().get_windows(&panel.handle, ());
    desk.talk(&mut panel);
    panel
}

#[test]
fn a_panel_hears_of_windows_that_are_open_that_open_and_that_close() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let first = program.named(&mut desk, "First");
    let mut panel = watching(&mut desk);

    assert_eq!(panel.told(), [("First", State::Active)]);
    assert_eq!(panel.heard.windows[0].app_id, "program");
    assert_eq!(panel.heard.news, 1);

    let _second = program.named(&mut desk, "Second");

    desk.talk(&mut panel);

    assert_eq!(
        panel.told(),
        [("First", State::Behind), ("Second", State::Active)]
    );

    first.toplevel.destroy();
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(panel.told(), [("Second", State::Active)]);
}

#[test]
fn a_right_click_beside_all_windows_asks_the_panel_for_the_menu_of_the_desktop() {
    const RIGHT: u16 = 0x111;

    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);

    panel.shown_part(&mut desk, bottom_panel);
    panel.shown_part(&mut desk, wallpaper);

    let mut program = desk.enter();

    let _pane = program.named(&mut desk, "First");
    let Rect { origin, .. } = desk.areas()[1];

    desk.point_at(5, 5);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.press(RIGHT);
    desk.release(RIGHT);
    desk.talk(&mut panel);

    assert_eq!(
        panel.heard.menus_of_the_desktop,
        [("DP-1".to_owned(), 5, 5 - 768)]
    );

    desk.point_at(origin.x + 20, origin.y + 20);
    desk.press(RIGHT);
    desk.release(RIGHT);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.menus_of_the_desktop.len(), 1);
}

#[test]
fn a_title_bar_asks_the_panel_for_the_menu_of_its_window() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);

    panel.shown_part(&mut desk, bottom_panel);

    let mut program = desk.enter();

    let pane = program.named(&mut desk, "First");
    let Rect { origin, .. } = desk.areas()[0];

    pane.toplevel.show_window_menu(&program.global(), 0, 10, 5);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(
        panel.heard.windows[0].menus,
        [("DP-1".to_owned(), origin.x + 10, origin.y + 5 - 768)]
    );

    program.named(&mut desk, "Second");
    desk.point_at(5, 5);
    pane.toplevel.show_window_menu(&program.global(), 0, 10, 5);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.windows[0].menus.len(), 1);

    panel.heard.windows[0].raw.maximize();
    desk.talk(&mut panel);

    assert!(panel.heard.windows[0].is_maximized);

    panel.heard.windows[0].raw.maximize();
    desk.talk(&mut panel);

    assert!(!panel.heard.windows[0].is_maximized);
}

#[test]
fn a_panel_hears_which_screen_a_window_is_dragged_to() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = program.named(&mut desk, "Dragged");
    let mut panel = watching(&mut desk);

    assert_eq!(panel.heard.windows[0].screen, "DP-1");

    let news = panel.heard.news;
    let Rect { origin, .. } = desk.areas()[0];

    desk.point_at(origin.x + 5, origin.y + 5);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);

    let mut heard_after = |right: f64| {
        desk.hear(Input::moved(right, 0.0));
        desk.talk(&mut panel);
        (panel.heard.windows[0].screen.clone(), panel.heard.news)
    };

    assert_eq!(heard_after(10.0), ("DP-1".to_owned(), news));
    assert_eq!(heard_after(1000.0), ("DP-2".to_owned(), news + 1));
}

#[test]
fn the_windows_that_are_seen_are_told_highest_first_and_where_they_are() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = desk.let_in(PART);

    let _first = program.named(&mut desk, "First");
    let hidden = program.named(&mut desk, "Hidden");
    let _last = program.named(&mut desk, "Last");

    hidden.toplevel.set_minimized();
    desk.talk(&mut program);
    panel
        .global::<VdeShellV1>()
        .get_windows_seen(&panel.handle, ());
    desk.talk(&mut panel);

    let areas = desk.areas();
    let seen: Vec<_> = areas
        .iter()
        .rev()
        .zip([true, false])
        .map(|(area, is_active)| {
            let Rect { origin, size } = *area;

            (
                "DP-1".to_owned(),
                [origin.x, origin.y, size.width, size.height],
                is_active,
                "program".to_owned(),
            )
        })
        .collect();

    assert_eq!(areas.len(), 2);
    assert_eq!(panel.heard.seen, seen);
    assert_eq!(panel.heard.screen_in_use.as_deref(), Some("DP-1"));
    assert_eq!(panel.heard.news, 1);
}

#[test]
fn what_the_shell_starts_is_told_of_the_windows_without_being_a_part_of_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut helper = desk.let_in(Guest::Helper);

    let _window = program.named(&mut desk, "First");
    let _other = program.named(&mut desk, "Second");
    let lookout = helper.global::<VdeLookoutV1>();

    lookout.get_windows(&helper.handle, ());
    lookout.get_windows_seen(&helper.handle, ());
    desk.talk(&mut helper);

    let titles: Vec<_> = helper.told().into_iter().map(|(title, _)| title).collect();
    let is_offered = |who: &Program, interface: &str| {
        who.heard
            .globals
            .iter()
            .any(|(_, offered, _)| offered == interface)
    };

    let processes: Vec<_> = helper
        .heard
        .windows
        .iter()
        .map(|told| told.process)
        .collect();

    assert_eq!(titles, ["First", "Second"]);
    assert_eq!(processes, [Some(std::process::id()); 2]);
    assert_eq!(helper.heard.seen.len(), 2);
    assert!(!is_offered(&helper, VdeShellV1::interface().name));
    assert!(!is_offered(&program, VdeLookoutV1::interface().name));

    helper.heard.windows[0].raw.activate();
    desk.talk(&mut helper);

    assert_eq!(
        helper.told(),
        [("First", State::Active), ("Second", State::Behind)]
    );
}

#[test]
fn a_panel_without_windows_is_told_so_and_hears_nothing_while_nothing_changes() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);

    assert!(panel.told().is_empty());
    assert_eq!(panel.heard.news, 1);

    let mut program = desk.enter();

    let pane = program.named(&mut desk, "First");

    desk.talk(&mut panel);

    let news = panel.heard.news;

    pane.toplevel.set_title("First".to_owned());
    program.show(&pane, 100, 100);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.news, news);
}

#[test]
fn a_minimized_window_is_neither_seen_nor_typed_into_until_the_panel_brings_it_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);

    let _first = program.named(&mut desk, "First");
    let second = program.named(&mut desk, "Second");

    second.toplevel.set_minimized();
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(desk.areas().len(), 1);
    assert_eq!(
        panel.told(),
        [("First", State::Active), ("Second", State::Minimized)]
    );

    panel.heard.windows[1].raw.activate();
    desk.talk(&mut panel);
    desk.talk(&mut program);

    assert_eq!(desk.areas().len(), 2);
    assert_eq!(
        panel.told(),
        [("First", State::Behind), ("Second", State::Active)]
    );
}

#[test]
fn a_window_is_asked_by_the_panel_to_close_and_no_other_is() {
    let mut desk = Desk::new();

    let (mut program, mut other) = (desk.enter(), desk.enter());
    let mut panel = watching(&mut desk);

    let _first = program.named(&mut desk, "First");
    let _second = other.named(&mut desk, "Second");

    desk.talk(&mut panel);
    panel.heard.windows[0].raw.close();
    desk.talk(&mut panel);
    desk.talk(&mut program);
    desk.talk(&mut other);

    assert_eq!((program.heard.closed, other.heard.closed), (1, 0));
    assert_eq!(panel.told().len(), 2);
}

#[test]
fn the_last_window_put_away_by_the_panel_leaves_the_keys_to_nobody() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);

    program.seat();
    desk.talk(&mut program);

    let _pane = program.named(&mut desk, "Only");

    desk.talk(&mut panel);
    panel.heard.windows[0].raw.minimize();
    desk.talk(&mut panel);
    program.heard.typed.clear();
    desk.shell.hear(
        Input::Key {
            code: LETTER,
            is_pressed: true,
        },
        Duration::ZERO,
    );
    desk.talk(&mut program);

    assert!(desk.areas().is_empty());
    assert!(
        !program
            .heard
            .typed
            .iter()
            .any(|typed| matches!(typed, Typed::Key { .. }))
    );
}

#[test]
fn a_minimized_window_is_asked_for_no_picture_until_it_is_back() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);

    let pane = program.named(&mut desk, "Only");

    pane.toplevel.set_minimized();
    pane.surface.frame(&program.handle, ());
    pane.surface.commit();
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert!(desk.shell.due_on("DP-1").is_empty());

    panel.heard.windows[0].raw.activate();
    desk.talk(&mut panel);
    desk.shell
        .due_on("DP-1")
        .was_shown(Duration::from_millis(7), Duration::ZERO, Haste::AtTheBeat);
    desk.talk(&mut program);

    assert_eq!(program.heard.done, [7]);
}

#[test]
fn a_window_that_may_not_come_to_the_front_asks_until_it_is_looked_at() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);
    let first = program.named(&mut desk, "First");
    let second = program.named(&mut desk, "Second");
    let activation: XdgActivationV1 = program.global();
    let bell: XdgSystemBellV1 = program.global();
    let asking = |panel: &Program| -> Vec<bool> {
        let windows = &panel.heard.windows;

        windows.iter().map(|told| told.asks_to_be_seen).collect()
    };

    activation.activate("vde-made-up".to_owned(), &first.surface);
    bell.ring(Some(&second.surface));
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(asking(&panel), [true, false]);

    panel.heard.windows[0].raw.activate();
    desk.talk(&mut panel);

    assert_eq!(asking(&panel), [false, false]);

    bell.ring(Some(&second.surface));
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(asking(&panel), [false, true]);
}

#[test]
fn a_window_kept_on_top_by_the_panel_is_above_the_one_that_is_used() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);
    let _first = program.named(&mut desk, "First");
    let _second = program.named(&mut desk, "Second");

    desk.talk(&mut panel);

    let below = desk.areas();

    panel.heard.windows[0].raw.stay_on_top(1);
    panel.heard.windows[1].raw.activate();
    desk.talk(&mut panel);

    let above = desk.areas();

    assert_eq!(above, [below[1], below[0]]);
    assert!(panel.heard.windows[0].stays_on_top);
    assert_eq!(
        panel.told(),
        [("First", State::Behind), ("Second", State::Active)]
    );
}

#[test]
fn the_panel_is_told_which_windows_are_kept_from_captures_whoever_ruled_it() {
    let kept = |is_kept| vde_config::Rule {
        program: "org.example.Vault".to_owned(),
        ruled: vde_config::Ruled {
            hidden_from_captures: Some(is_kept),
            ..vde_config::Ruled::default()
        },
        ..vde_config::Rule::default()
    };
    let told = |panel: &Program| {
        panel
            .heard
            .windows
            .iter()
            .map(|told| told.is_kept_from_captures)
            .collect::<Vec<_>>()
    };
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);

    program.opened_as(&mut desk, ("org.example.Vault", ""));
    program.opened_as(&mut desk, ("org.example.Notes", ""));
    desk.talk(&mut panel);

    assert_eq!(told(&panel), [false, false]);

    desk.shell.is_ruled_by(&[kept(true)]);
    desk.talk(&mut panel);

    assert_eq!(told(&panel), [true, false]);

    let mut later = watching(&mut desk);

    desk.talk(&mut later);

    assert_eq!(told(&later), [true, false]);

    desk.shell.is_ruled_by(&[]);
    desk.talk(&mut panel);

    assert_eq!(told(&panel), [false, false]);
}

#[test]
fn the_size_of_a_window_is_told_once_it_is_no_longer_resized() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);
    let pane = program.named(&mut desk, "Only");

    program.show(&pane, 300, 200);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.windows[0].size, (300, 200));

    let resizes = |desk: &mut Desk, is_resized| {
        for toplevel in desk.shell.toplevels.values_mut() {
            toplevel.is_resized = is_resized;
        }
    };

    resizes(&mut desk, true);
    program.show(&pane, 340, 220);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.windows[0].size, (300, 200));

    resizes(&mut desk, false);
    program.show(&pane, 350, 230);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.windows[0].size, (350, 230));
}

#[test]
fn where_a_window_lies_is_told_in_shares_of_its_screen_and_once_it_is_let_go() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);
    let pane = program.named(&mut desk, "Only");

    program.show(&pane, 300, 200);
    desk.talk(&mut program);
    desk.talk(&mut panel);

    let screen = desk.shell.screens[0].area.size;
    let area = |desk: &Desk| {
        let window = desk.shell.desktop.focused().unwrap();

        desk.shell.area_of_window(window)
    };
    let shares = |area: Rect| {
        [
            area.origin.x * 1000 / screen.width,
            area.origin.y * 1000 / screen.height,
            area.size.width * 1000 / screen.width,
            area.size.height * 1000 / screen.height,
        ]
    };

    let before = shares(area(&desk));

    assert_eq!(panel.heard.windows[0].lies, before);

    let from = area(&desk).origin;

    desk.key(SUPER, true, 1);
    desk.point_at(from.x + 50, from.y + 50);
    desk.press(LEFT);
    desk.point_at(from.x + 90, from.y + 80);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.windows[0].lies, before);

    desk.release(LEFT);
    desk.key(SUPER, false, 1);
    desk.talk(&mut panel);

    let after = shares(area(&desk));

    assert_ne!(after, before);
    assert_eq!(panel.heard.windows[0].lies, after);
}

#[test]
fn a_window_is_put_on_half_of_the_screen_and_fills_it_by_the_panel() {
    let placement = |desk: &Desk| desk.shell.desktop.focused().unwrap().placement;
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);
    let _pane = program.named(&mut desk, "Only");

    desk.talk(&mut panel);
    panel.heard.windows[0].raw.put("right".to_owned());
    desk.talk(&mut panel);

    assert_eq!(placement(&desk), Placement::Tiled(Tile::RIGHT));

    panel.heard.windows[0].raw.fill();
    desk.talk(&mut panel);

    assert_eq!(placement(&desk), Placement::Fullscreen);

    panel.heard.windows[0].raw.fill();
    panel.heard.windows[0].raw.put("nowhere".to_owned());
    desk.talk(&mut panel);

    assert_eq!(placement(&desk), Placement::Tiled(Tile::RIGHT));
}

#[test]
fn a_panel_hears_which_keys_stick_only_when_that_changes() {
    let stuck = Stuck {
        once: Modifiers::SHIFT,
        until_struck_again: Modifiers::CONTROL,
    };

    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);

    let windows_told = panel.heard.news;

    panel
        .global::<VdeShellV1>()
        .get_stuck_keys(&panel.handle, ());
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_stuck, []);

    desk.shell.tell_what_sticks(stuck);
    desk.shell.tell_what_sticks(stuck);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_stuck, [(1, 4)]);

    panel
        .global::<VdeShellV1>()
        .get_stuck_keys(&panel.handle, ());
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_stuck, [(1, 4), (1, 4)]);

    desk.shell.tell_what_sticks(Stuck::default());
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_stuck[2..], [(0, 0), (0, 0)]);
    assert_eq!(panel.heard.news, windows_told);
}

#[test]
fn a_part_hears_that_graphics_memory_ran_out_as_it_does_and_as_it_asks_later() {
    let mut desk = Desk::new();

    let mut portal = watching(&mut desk);
    let asks = |program: &Program| {
        program
            .global::<VdeShellV1>()
            .get_graphics_memory(&program.handle, ());
    };

    asks(&portal);
    desk.talk(&mut portal);

    assert!(portal.heard.told_full.is_empty());

    desk.shell.tells_whether_graphics_memory_is_full(true);
    desk.shell.tells_whether_graphics_memory_is_full(true);
    desk.talk(&mut portal);

    assert_eq!(portal.heard.told_full, [true]);

    asks(&portal);
    desk.talk(&mut portal);
    desk.shell.tells_whether_graphics_memory_is_full(false);
    desk.talk(&mut portal);

    assert_eq!(portal.heard.told_full, [true, true, false, false]);
}

#[test]
fn a_panel_chooses_the_layout_and_hears_which_is_used() {
    let mut desk = Desk::new();

    let mut panel = watching(&mut desk);

    desk.shell
        .type_with(Keys::of(Some("us,it"), "", &[]))
        .unwrap();
    panel.global::<VdeShellV1>().use_layout(1);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_layouts, [1]);

    panel.global::<VdeShellV1>().use_layout(0);
    desk.talk(&mut panel);

    assert_eq!(panel.heard.told_layouts, [1, 0]);
}
