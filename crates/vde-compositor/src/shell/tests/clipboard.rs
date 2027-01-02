use std::{
    fs::File,
    io::{PipeReader, Read, Write},
    os::fd::AsFd,
    time::Duration,
};

use vde_core::Rect;
use vde_input::Input;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_source::{self, WlDataSource},
    },
};
use wayland_protocols::{
    ext::data_control::v1::client::{
        ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
        ext_data_control_manager_v1::ExtDataControlManagerV1,
        ext_data_control_offer_v1::ExtDataControlOfferV1,
        ext_data_control_source_v1::{self, ExtDataControlSourceV1},
    },
    wp::primary_selection::zv1::client::{
        zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
        zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
        zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
        zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
    },
    xdg::toplevel_drag::v1::client::{
        xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1,
        xdg_toplevel_drag_v1::XdgToplevelDragV1,
    },
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

use super::{Desk, Guest, Heard, LEFT, Pane, Program, TEXT, locking::Locker};
use crate::shell::{Look, Piece, Shape};

pub type Selected = ZwpPrimarySelectionOfferV1;
pub type Controlled = ExtDataControlOfferV1;
pub type OlderControlled = ZwlrDataControlOfferV1;

const CONTROL: u16 = 29;
pub const ESCAPE: u16 = 1;

type Ends = fn(&mut Desk);

#[derive(Clone, Debug, PartialEq)]
pub enum Dragged {
    Enter { x: f64, y: f64 },
    Motion { x: f64, y: f64 },
    Leave,
    Drop,
    Target(Option<String>),
    Action(DndAction),
    Performed,
    Finished,
}

impl Heard {
    pub fn is_dragged_over(&mut self, event: wl_data_device::Event) {
        let dragged = match event {
            wl_data_device::Event::Enter { x, y, id, .. } => {
                self.dragged_in = id;
                Dragged::Enter { x, y }
            }

            wl_data_device::Event::Motion { x, y, .. } => Dragged::Motion { x, y },
            wl_data_device::Event::Leave => Dragged::Leave,
            wl_data_device::Event::Drop => Dragged::Drop,
            _ => return,
        };

        self.dragged.push(dragged);
    }

    pub fn is_dragged_away(&mut self, event: wl_data_source::Event) {
        self.dragged.push(match event {
            wl_data_source::Event::Target { mime_type } => Dragged::Target(mime_type),

            wl_data_source::Event::Action { dnd_action } => {
                Dragged::Action(dnd_action.into_result().unwrap())
            }

            wl_data_source::Event::DndDropPerformed => Dragged::Performed,
            wl_data_source::Event::DndFinished => Dragged::Finished,
            _ => return,
        });
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpPrimarySelectionDeviceV1,
        event: zwp_primary_selection_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_primary_selection_device_v1::Event::Selection { id } = event {
            heard.selected.push(id);
        }
    }

    event_created_child!(Self, ZwpPrimarySelectionDeviceV1, [
        zwp_primary_selection_device_v1::EVT_DATA_OFFER_OPCODE => (ZwpPrimarySelectionOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::Selection { id } => {
                heard.times_empty += usize::from(id.is_none());
                heard.controlled[0] = id;
            }

            ext_data_control_device_v1::Event::PrimarySelection { id } => heard.controlled[1] = id,
            ext_data_control_device_v1::Event::Finished => heard.over.push("clipboard"),
            _ => {}
        }
    }

    event_created_child!(Self, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwpPrimarySelectionSourceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpPrimarySelectionSourceV1,
        event: zwp_primary_selection_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_primary_selection_source_v1::Event::Send { mime_type, fd } => {
                File::from(fd).write_all(mime_type.as_bytes()).unwrap();
            }

            zwp_primary_selection_source_v1::Event::Cancelled => heard.is_cancelled = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                File::from(fd).write_all(mime_type.as_bytes()).unwrap();
            }

            ext_data_control_source_v1::Event::Cancelled => heard.is_cancelled = true,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::Selection { id } => heard.older_controlled[0] = id,

            zwlr_data_control_device_v1::Event::PrimarySelection { id } => {
                heard.older_controlled[1] = id;
            }

            zwlr_data_control_device_v1::Event::Finished => heard.over.push("older clipboard"),

            _ => {}
        }
    }

    event_created_child!(Self, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                File::from(fd).write_all(mime_type.as_bytes()).unwrap();
            }

            zwlr_data_control_source_v1::Event::Cancelled => heard.is_cancelled = true,
            _ => {}
        }
    }
}

delegate_noop!(Heard: ZwpPrimarySelectionDeviceManagerV1);
delegate_noop!(Heard: ignore ZwpPrimarySelectionOfferV1);
delegate_noop!(Heard: ExtDataControlManagerV1);
delegate_noop!(Heard: ZwlrDataControlManagerV1);
delegate_noop!(Heard: XdgToplevelDragManagerV1);
delegate_noop!(Heard: XdgToplevelDragV1);
delegate_noop!(Heard: ignore ExtDataControlOfferV1);
delegate_noop!(Heard: ignore ZwlrDataControlOfferV1);

#[test]
fn what_one_program_copied_another_pastes() {
    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut pastes = desk.enter();
    let (manager, device) = copies.clipboard();
    let (others, other) = pastes.clipboard();
    let _copies = copies.opened(&mut desk, 100, 100);

    let ignored = others.create_data_source(&pastes.handle, ());

    other.set_selection(Some(&ignored), 0);
    desk.talk(&mut pastes);

    assert!(pastes.heard.is_cancelled);

    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);

    assert!(pastes.heard.copied.is_none());

    let _pastes = pastes.opened(&mut desk, 100, 100);

    assert_eq!(pastes.heard.offered, [TEXT]);

    let (mut read, write) = std::io::pipe().unwrap();
    let offer = pastes.heard.copied.clone().unwrap();

    offer.receive(TEXT.to_owned(), write.as_fd());
    desk.talk(&mut pastes);
    drop(write);
    desk.talk(&mut copies);

    let mut pasted = String::new();

    read.read_to_string(&mut pasted).unwrap();

    assert_eq!(pasted, TEXT);

    drop((copies, manager, device, source, _copies));
    desk.talk(&mut pastes);

    assert!(pastes.heard.copied.is_none());
}

pub fn read(mut from: PipeReader) -> String {
    let mut text = String::new();

    from.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn what_is_selected_is_pasted_apart_from_what_was_copied() {
    let mut desk = Desk::new();

    let mut selects = desk.enter();
    let mut pastes = desk.enter();
    let manager: ZwpPrimarySelectionDeviceManagerV1 = selects.global();

    let device = manager.get_device(&selects.global(), &selects.handle, ());
    let others: ZwpPrimarySelectionDeviceManagerV1 = pastes.global();
    let _other = others.get_device(&pastes.global(), &pastes.handle, ());
    let _clipboard = pastes.clipboard();
    let _selects = selects.opened(&mut desk, 100, 100);
    let source = manager.create_source(&selects.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut selects);

    let _pastes = pastes.opened(&mut desk, 100, 100);
    let offer = pastes.heard.selected.last().cloned().flatten().unwrap();
    let (from, to) = std::io::pipe().unwrap();

    assert!(pastes.heard.copied.is_none());

    offer.receive(TEXT.to_owned(), to.as_fd());
    desk.talk(&mut pastes);
    drop(to);
    desk.talk(&mut selects);

    assert_eq!(read(from), TEXT);

    source.destroy();
    desk.talk(&mut selects);
    desk.talk(&mut pastes);

    assert!(pastes.heard.selected.last().unwrap().is_none());
}

#[test]
fn a_program_that_keeps_the_clipboard_needs_no_window() {
    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut keeps = desk.enter();
    let (manager, device) = copies.clipboard();
    let keeper: ExtDataControlManagerV1 = keeps.global();

    let kept = keeper.get_data_device(&keeps.global(), &keeps.handle, ());
    let _copies = copies.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);
    desk.talk(&mut keeps);

    assert!(keeps.heard.controlled[0].is_some());
    assert!(keeps.heard.controlled[1].is_none());

    let ours = keeper.create_data_source(&keeps.handle, ());

    ours.offer(TEXT.to_owned());
    kept.set_selection(Some(&ours));
    desk.talk(&mut keeps);
    desk.talk(&mut copies);

    assert!(copies.heard.is_cancelled);
    assert!(copies.heard.copied.is_some());

    kept.set_primary_selection(Some(&ours));

    assert!(!desk.is_heard_by(&mut keeps));
}

#[test]
fn what_is_given_back_never_takes_the_place_of_what_was_copied_since() {
    const GIVEN_BACK: &str = "application/x-vde-given-back";

    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut keeps = desk.enter();
    let (manager, device) = copies.clipboard();
    let keeper: ExtDataControlManagerV1 = keeps.global();

    let kept = keeper.get_data_device(&keeps.global(), &keeps.handle, ());
    let _copies = copies.opened(&mut desk, 100, 100);

    let gives_back = |keeps: &Program| {
        let ours = keeper.create_data_source(&keeps.handle, ());

        ours.offer(GIVEN_BACK.to_owned());
        kept.set_selection(Some(&ours));
    };
    let copied = |copies: &Program| {
        let source = manager.create_data_source(&copies.handle, ());

        source.offer(TEXT.to_owned());
        source
    };

    let first = copied(&copies);

    device.set_selection(Some(&first), 0);
    desk.talk(&mut copies);

    let second = copied(&copies);

    first.destroy();
    device.set_selection(Some(&second), 0);
    desk.talk(&mut copies);
    gives_back(&keeps);
    desk.talk(&mut keeps);
    desk.talk(&mut copies);

    assert!(keeps.heard.is_cancelled);
    assert!(!copies.heard.is_cancelled);

    keeps.heard.is_cancelled = false;
    second.destroy();
    desk.talk(&mut copies);

    assert!(copies.heard.copied.is_none());

    gives_back(&keeps);
    desk.talk(&mut keeps);
    desk.talk(&mut copies);

    assert!(!keeps.heard.is_cancelled);
    assert!(copies.heard.copied.is_some());
}

pub struct Dragging {
    pub desk: Desk,
    pub gives: Program,
    takes: Program,
    source: WlDataSource,
    _held: (Pane, Pane, [Box<dyn std::any::Any>; 4]),
}

pub fn dragging() -> Dragging {
    dragging_to(Program::clipboard)
}

fn dragging_to(taken_by: impl Fn(&Program) -> (WlDataDeviceManager, WlDataDevice)) -> Dragging {
    let mut desk = Desk::new();

    let mut gives = desk.enter();
    let mut takes = desk.enter();

    let seats = (gives.seat(), takes.seat());
    let (manager, device) = gives.clipboard();
    let others = taken_by(&takes);
    let below = takes.opened(&mut desk, 400, 400);
    let above = gives.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&gives.handle, ());
    let picture = gives.surface();

    desk.point_at(500, 400);
    desk.press(LEFT);
    source.offer(TEXT.to_owned());
    source.set_actions(DndAction::Copy | DndAction::Move);
    device.start_drag(Some(&source), &above.surface, Some(&picture), 0);
    picture.offset(4, 6);
    picture.attach(Some(&gives.buffer(20, 10)), 0, 0);
    picture.commit();
    desk.talk(&mut gives);
    desk.talk(&mut takes);

    Dragging {
        desk,
        gives,
        takes,
        source,
        _held: (
            above,
            below,
            [
                Box::new(seats),
                Box::new((manager, device)),
                Box::new(others),
                Box::new(picture),
            ],
        ),
    }
}

#[test]
fn a_window_that_a_press_brought_forward_slips_back_when_something_is_dragged_from_it() {
    let mut desk = Desk::new();

    let mut gives = desk.enter();
    let mut takes = desk.enter();

    let _seat = gives.seat();
    let (manager, device) = gives.clipboard();
    let below = gives.opened(&mut desk, 400, 400);
    let _above = takes.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&gives.handle, ());
    let front = desk.shell.placed().last().unwrap().surface;
    let edge = desk.areas()[0].origin;

    desk.point_at(edge.x + 5, edge.y + 5);
    desk.press(LEFT);

    assert_ne!(desk.shell.placed().last().unwrap().surface, front);

    source.offer(TEXT.to_owned());
    device.start_drag(Some(&source), &below.surface, None, 0);
    desk.talk(&mut gives);

    assert_eq!(desk.shell.placed().last().unwrap().surface, front);

    desk.release(LEFT);
    desk.press(LEFT);
    desk.release(LEFT);

    assert_ne!(desk.shell.placed().last().unwrap().surface, front);
}

#[test]
fn what_is_dragged_from_one_program_is_dropped_into_another() {
    let Dragging {
        mut desk,
        mut gives,
        mut takes,
        source: _source,
        _held,
    } = dragging();

    assert_eq!(desk.areas().last(), Some(&Rect::new(504, 406, 20, 10)));

    desk.point_at(350, 300);
    desk.talk(&mut takes);
    desk.point_at(360, 300);
    desk.talk(&mut takes);

    assert_eq!(
        takes.heard.dragged,
        [
            Dragged::Enter { x: 50.0, y: 100.0 },
            Dragged::Motion { x: 60.0, y: 100.0 }
        ]
    );
    assert_eq!(takes.heard.offered, [TEXT]);

    let offer = takes.heard.dragged_in.clone().unwrap();

    offer.accept(0, Some(TEXT.to_owned()));
    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
    desk.talk(&mut takes);
    desk.hear(Input::Key {
        code: CONTROL,
        is_pressed: true,
    });
    desk.release(LEFT);
    desk.talk(&mut takes);

    let (from, to) = std::io::pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());
    offer.finish();
    offer.destroy();
    desk.talk(&mut takes);
    drop(to);
    desk.talk(&mut gives);

    assert_eq!(read(from), TEXT);
    assert_eq!(
        takes.heard.dragged[2..],
        [
            Dragged::Action(DndAction::Move),
            Dragged::Action(DndAction::Copy),
            Dragged::Drop
        ]
    );

    let told = &gives.heard.dragged;
    let end = [
        Dragged::Target(Some(TEXT.to_owned())),
        Dragged::Action(DndAction::Move),
        Dragged::Action(DndAction::Copy),
        Dragged::Performed,
        Dragged::Finished,
    ];

    assert_eq!(told[told.len() - end.len()..], end);
    assert!(!gives.heard.is_cancelled);
    assert_eq!(desk.areas().len(), 2);
}

#[test]
fn the_window_something_is_dropped_into_comes_forward_with_the_keys() {
    let Dragging {
        mut desk,
        mut takes,
        source: _source,
        _held,
        ..
    } = dragging();
    let front = |desk: &Desk| {
        let windows = desk.shell.desktop.lowest_first();

        windows.last().map(|window| window.id)
    };

    let before = front(&desk);

    desk.point_at(350, 300);
    desk.talk(&mut takes);

    let offer = takes.heard.dragged_in.clone().unwrap();

    offer.accept(0, Some(TEXT.to_owned()));
    offer.set_actions(DndAction::Copy, DndAction::Copy);
    desk.talk(&mut takes);

    let into = desk
        .shell
        .desktop
        .lowest_first()
        .find(|window| Some(window.id) != before)
        .map(|window| window.id);

    desk.release(LEFT);

    assert!(into.is_some());
    assert_eq!(front(&desk), into);
    assert_eq!(desk.shell.desktop.focused().map(|window| window.id), into);
}

#[test]
fn a_program_that_forgets_what_it_gave_before_it_says_that_it_took_it_goes_on() {
    let Dragging {
        mut desk,
        mut gives,
        mut takes,
        source,
        _held,
    } = dragging();

    assert_eq!(
        desk.shell.pointer().unwrap().look,
        Look::Shape(Shape::Default)
    );

    desk.point_at(350, 300);
    desk.talk(&mut takes);

    let offer = takes.heard.dragged_in.clone().unwrap();

    offer.accept(0, Some(TEXT.to_owned()));
    offer.set_actions(DndAction::Move, DndAction::Move);
    desk.talk(&mut takes);
    desk.release(LEFT);
    desk.talk(&mut takes);
    source.destroy();
    desk.talk(&mut gives);
    offer.finish();
    offer.destroy();
    desk.talk(&mut takes);

    assert_eq!(takes.heard.dragged.last(), Some(&Dragged::Drop));
    assert_eq!(desk.areas().len(), 2);
    assert_eq!(desk.shell.pointer().unwrap().look, Look::ARROW);
}

#[test]
fn what_is_dropped_into_an_older_program_ends_for_the_one_it_came_from() {
    let Dragging {
        mut desk,
        mut gives,
        mut takes,
        source: _source,
        _held,
    } = dragging_to(|takes| takes.clipboard_of(takes.older(2)));

    desk.point_at(350, 300);
    desk.talk(&mut takes);

    let offer = takes.heard.dragged_in.clone().unwrap();

    offer.accept(0, Some(TEXT.to_owned()));
    desk.talk(&mut takes);
    desk.release(LEFT);
    desk.talk(&mut takes);
    offer.destroy();
    desk.talk(&mut takes);
    desk.talk(&mut gives);

    assert_eq!(
        gives.heard.dragged.last_chunk(),
        Some(&[Dragged::Performed, Dragged::Finished])
    );
    assert!(!gives.heard.is_cancelled);
}

#[test]
fn what_nobody_takes_or_what_is_escaped_from_is_dragged_in_vain() {
    let ends: [fn(&mut Desk); 2] = [
        |desk| desk.release(LEFT),
        |desk| {
            desk.hear(Input::Key {
                code: ESCAPE,
                is_pressed: true,
            });
        },
    ];

    for end in ends {
        let Dragging {
            mut desk,
            mut gives,
            mut takes,
            source: _source,
            _held,
        } = dragging();

        desk.point_at(350, 300);
        end(&mut desk);
        desk.talk(&mut takes);
        desk.talk(&mut gives);

        assert!(gives.heard.is_cancelled);
        assert_eq!(takes.heard.dragged.last(), Some(&Dragged::Leave));
        assert_eq!(desk.areas().len(), 2);
    }
}

#[test]
fn a_window_that_is_attached_follows_the_pointer_and_is_dropped_through() {
    let Dragging {
        mut desk,
        mut gives,
        mut takes,
        source,
        _held,
    } = dragging();
    let drags: XdgToplevelDragManagerV1 = gives.global();

    let drag = drags.get_xdg_toplevel_drag(&source, &gives.handle, ());
    let torn = gives.opened(&mut desk, 200, 150);

    drag.attach(&torn.toplevel, 30, 10);
    desk.talk(&mut gives);
    desk.point_at(350, 300);
    desk.talk(&mut takes);

    assert!(desk.areas().contains(&Rect::new(320, 290, 200, 150)));
    assert_eq!(takes.heard.dragged, [Dragged::Enter { x: 50.0, y: 100.0 }]);

    desk.release(LEFT);
    desk.talk(&mut gives);
    desk.point_at(100, 100);

    assert!(gives.heard.is_cancelled);
    assert!(desk.areas().contains(&Rect::new(320, 290, 200, 150)));
}

fn carrying_a_window() -> (Dragging, XdgToplevelDragV1) {
    let mut dragging = dragging();

    let drags: XdgToplevelDragManagerV1 = dragging.gives.global();
    let drag = drags.get_xdg_toplevel_drag(&dragging.source, &dragging.gives.handle, ());

    dragging.desk.talk(&mut dragging.gives);
    (dragging, drag)
}

fn escape(desk: &mut Desk) {
    desk.hear(Input::Key {
        code: ESCAPE,
        is_pressed: true,
    });
}

#[test]
fn a_tab_let_go_over_nothing_is_told_apart_from_one_that_was_escaped_with() {
    let ends: [(Ends, bool); 2] = [(|desk| desk.release(LEFT), true), (escape, false)];

    for (end, is_let_go) in ends {
        let (
            Dragging {
                mut desk,
                mut gives,
                takes: _takes,
                source: _source,
                _held,
            },
            _drag,
        ) = carrying_a_window();

        desk.point_at(20, 20);
        end(&mut desk);
        desk.talk(&mut gives);

        assert!(gives.heard.is_cancelled);
        assert_eq!(gives.heard.dragged.contains(&Dragged::Performed), is_let_go);
    }
}

#[test]
fn a_window_opened_for_what_was_let_go_of_lies_where_that_was_and_only_the_one() {
    let (
        Dragging {
            mut desk,
            mut gives,
            takes: _takes,
            source: _source,
            _held,
        },
        drag,
    ) = carrying_a_window();

    desk.point_at(120, 90);
    desk.release(LEFT);
    desk.talk(&mut gives);
    desk.point_at(700, 700);

    let torn = gives.pane();

    desk.talk(&mut gives);

    assert!(
        desk.sizes().contains(&(20, 10)),
        "its picture stays until the window is there"
    );

    drag.attach(&torn.toplevel, 30, 10);
    gives.show(&torn, 200, 150);
    desk.talk(&mut gives);

    assert!(desk.areas().contains(&Rect::new(90, 80, 200, 150)));
    assert!(!desk.sizes().contains(&(20, 10)));

    let another = gives.pane();

    desk.talk(&mut gives);
    drag.attach(&another.toplevel, 30, 10);
    gives.show(&another, 210, 160);
    desk.talk(&mut gives);

    assert!(!desk.areas().contains(&Rect::new(90, 80, 210, 160)));
}

#[test]
fn the_picture_of_a_tab_goes_after_a_moment_if_no_window_opens_for_it() {
    let (
        Dragging {
            mut desk,
            mut gives,
            takes: _takes,
            source: _source,
            _held,
        },
        _drag,
    ) = carrying_a_window();

    desk.point_at(120, 90);
    desk.release(LEFT);
    desk.talk(&mut gives);

    assert_eq!(
        desk.shell.what_stays_goes_at(),
        Some(Duration::from_secs(1))
    );

    desk.shell.time_is(Duration::from_secs(1));

    assert!(!desk.sizes().contains(&(20, 10)));
}

#[test]
fn a_window_that_was_carried_is_back_where_it_was_once_the_drag_is_escaped_from() {
    let (
        Dragging {
            mut desk,
            mut gives,
            takes: _takes,
            source: _source,
            _held,
        },
        drag,
    ) = carrying_a_window();

    let carried = gives.opened(&mut desk, 200, 150);
    let was = desk.areas();

    drag.attach(&carried.toplevel, 30, 10);
    desk.talk(&mut gives);
    desk.point_at(120, 90);

    assert!(desk.areas().contains(&Rect::new(90, 80, 200, 150)));

    escape(&mut desk);
    desk.talk(&mut gives);

    assert!(
        was.iter()
            .filter(|area| area.size.width == 200)
            .all(|area| desk.areas().contains(area))
    );
}

#[test]
fn a_tab_is_only_offered_to_windows_of_the_program_it_is_from() {
    let is_offered = |kind: String| {
        let (
            Dragging {
                mut desk,
                mut gives,
                mut takes,
                source,
                _held,
            },
            _drag,
        ) = carrying_a_window();

        source.offer(kind);
        desk.talk(&mut gives);
        takes.heard.dragged_in = None;
        desk.point_at(500, 300);
        desk.point_at(350, 300);
        desk.talk(&mut takes);

        takes.heard.dragged_in.is_some()
    };
    let of_a_tab = |process: u32| format!("application/x-vde-tab-{process}");

    assert!(is_offered(of_a_tab(std::process::id())));
    assert!(!is_offered(of_a_tab(1)));
}

#[test]
fn a_carried_window_is_seen_through_while_another_takes_it_and_lies_above_that_one_if_it_stays() {
    let (
        Dragging {
            mut desk,
            mut gives,
            mut takes,
            source: _source,
            _held,
        },
        drag,
    ) = carrying_a_window();

    let carried = gives.opened(&mut desk, 200, 150);
    let seen = |desk: &Desk| {
        desk.shell
            .placed()
            .iter()
            .find(|placed| placed.piece == Piece::Picture && placed.area.size.width == 200)
            .map(|placed| placed.opacity)
    };

    drag.attach(&carried.toplevel, 30, 10);
    desk.talk(&mut gives);
    desk.point_at(350, 300);
    desk.talk(&mut takes);

    assert_eq!(seen(&desk), Some(1.0));

    let offer = takes.heard.dragged_in.clone().unwrap();

    offer.accept(0, Some(TEXT.to_owned()));
    offer.set_actions(DndAction::Move, DndAction::Move);
    desk.talk(&mut takes);

    assert_eq!(seen(&desk), Some(1.0));

    desk.shell.time_is(Duration::from_millis(200));

    assert_eq!(seen(&desk), Some(0.35));

    desk.release(LEFT);
    desk.talk(&mut takes);
    desk.shell.time_is(Duration::from_millis(600));

    assert_eq!(seen(&desk), Some(0.35), "it is about to be closed");

    desk.shell.time_is(Duration::from_millis(1000));

    assert_eq!(seen(&desk), Some(1.0));

    let sizes = desk.sizes();

    assert_eq!(sizes[sizes.len() - 2..], [(400, 400), (200, 150)]);
}

#[test]
fn a_carried_window_stays_above_the_one_it_is_held_over() {
    let (
        Dragging {
            mut desk,
            mut gives,
            takes: _takes,
            source: _source,
            _held,
        },
        drag,
    ) = carrying_a_window();

    let carried = gives.opened(&mut desk, 200, 150);

    drag.attach(&carried.toplevel, 30, 10);
    desk.talk(&mut gives);
    desk.shell.time_is(Duration::from_millis(1000));
    desk.point_at(350, 300);
    desk.shell.time_is(Duration::from_millis(1700));

    let sizes = desk.sizes();
    let place_of = |size| sizes.iter().rposition(|known| *known == size);

    assert!(place_of((200, 150)) > place_of((400, 400)), "{sizes:?}");
    assert!(place_of((400, 400)) > place_of((100, 100)), "{sizes:?}");
}

#[test]
fn a_window_that_something_is_held_over_comes_to_the_front_after_a_moment() {
    let Dragging {
        mut desk,
        gives: _gives,
        takes: _takes,
        source: _source,
        _held,
    } = dragging();
    let after = Duration::from_millis;

    desk.shell.time_is(after(1000));
    desk.point_at(350, 300);

    assert_eq!(desk.shell.has_to_look_at(), Some(after(1700)));
    assert_eq!(desk.shell.brings_what_is_held_over_at(), Some(after(1700)));

    desk.shell.time_is(after(1500));
    desk.point_at(360, 300);
    desk.shell.time_is(after(1699));

    assert_eq!(desk.sizes().last(), Some(&(20, 10)));
    assert_eq!(desk.sizes()[desk.sizes().len() - 2], (100, 100));

    desk.shell.time_is(after(1700));

    assert_eq!(desk.sizes()[desk.sizes().len() - 2], (400, 400));
    assert_eq!(desk.shell.brings_what_is_held_over_at(), None);

    desk.point_at(20, 20);

    assert_eq!(desk.shell.brings_what_is_held_over_at(), None);
}

#[test]
fn nothing_is_dragged_by_a_program_that_is_not_pressed() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (manager, device) = program.clipboard();
    let pane = program.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&program.handle, ());

    device.start_drag(Some(&source), &pane.surface, None, 0);
    desk.talk(&mut program);

    assert!(program.heard.is_cancelled);
    assert!(device.is_alive());
}

#[test]
fn older_clipboard_tools_copy_paste_and_refuse_reused_sources() {
    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut tool = desk.enter();
    let (manager, device) = copies.clipboard();
    let keeper: ZwlrDataControlManagerV1 = tool.global();

    let kept = keeper.get_data_device(&tool.global(), &tool.handle, ());
    let _copies = copies.opened(&mut desk, 100, 100);
    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);
    desk.talk(&mut tool);

    let offer = tool.heard.older_controlled[0].clone().unwrap();
    let (from, to) = std::io::pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());
    desk.talk(&mut tool);
    drop(to);
    desk.talk(&mut copies);

    assert_eq!(read(from), TEXT);
    assert!(tool.heard.older_controlled[1].is_none());

    let ours = keeper.create_data_source(&tool.handle, ());

    ours.offer(TEXT.to_owned());
    kept.set_selection(Some(&ours));
    desk.talk(&mut tool);
    desk.talk(&mut copies);

    assert!(copies.heard.is_cancelled);
    assert!(copies.heard.copied.is_some());

    let primary = keeper.create_data_source(&tool.handle, ());

    primary.offer(TEXT.to_owned());
    kept.set_primary_selection(Some(&primary));
    desk.talk(&mut tool);

    assert!(tool.heard.older_controlled[1].is_some());

    let mut bad_offer = desk.enter();

    let bad_keeper: ZwlrDataControlManagerV1 = bad_offer.global();
    let bad_device = bad_keeper.get_data_device(&bad_offer.global(), &bad_offer.handle, ());
    let bad_source = bad_keeper.create_data_source(&bad_offer.handle, ());

    bad_source.offer(TEXT.to_owned());
    bad_device.set_selection(Some(&bad_source));
    bad_source.offer("text/html".to_owned());

    assert!(!desk.is_heard_by(&mut bad_offer));
    assert_eq!(
        bad_offer.fault(),
        Some((
            "zwlr_data_control_source_v1".to_owned(),
            zwlr_data_control_source_v1::Error::InvalidOffer as u32
        ))
    );

    kept.set_primary_selection(Some(&ours));

    assert!(!desk.is_heard_by(&mut tool));
    assert_eq!(
        tool.fault(),
        Some((
            "zwlr_data_control_device_v1".to_owned(),
            zwlr_data_control_device_v1::Error::UsedSource as u32
        ))
    );
}

#[test]
fn older_clipboard_tools_are_kept_from_sandboxes_and_do_nothing_while_locked() {
    let mut desk = Desk::new();

    let sandboxed = desk.let_in(Guest::Sandboxed);

    assert!(
        !sandboxed
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == "zwlr_data_control_manager_v1")
    );

    let mut copies = desk.enter();
    let mut tool = desk.enter();
    let mut locker = Locker::enters(&mut desk);
    let (manager, device) = copies.clipboard();
    let _copies = copies.opened(&mut desk, 100, 100);

    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);

    let keeper: ZwlrDataControlManagerV1 = tool.global();
    let kept = keeper.get_data_device(&tool.global(), &tool.handle, ());

    desk.talk(&mut tool);

    let offer = tool.heard.older_controlled[0].clone().unwrap();

    desk.shell.ask_to_lock();

    let (mut from, to) = std::io::pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());
    desk.talk(&mut tool);
    drop(to);
    desk.talk(&mut copies);

    let mut locked_read = String::new();

    from.read_to_string(&mut locked_read).unwrap();

    assert!(locked_read.is_empty());

    let locked_source = keeper.create_data_source(&tool.handle, ());

    locked_source.offer("text/html".to_owned());
    kept.set_selection(Some(&locked_source));
    desk.talk(&mut tool);
    desk.talk(&mut copies);

    assert!(!copies.heard.is_cancelled);

    let mut late = desk.enter();

    let late_keeper: ZwlrDataControlManagerV1 = late.global();
    let _late_device = late_keeper.get_data_device(&late.global(), &late.handle, ());

    desk.talk(&mut late);

    assert!(late.heard.older_controlled[0].is_none());

    locker.unlock(&mut desk);
    desk.talk(&mut late);

    assert!(late.heard.older_controlled[0].is_some());

    drop((tool, keeper, kept, offer, locked_source));
    desk.talk(&mut late);
}

#[test]
fn a_clipboard_offer_got_before_the_lock_is_not_read_behind_it() {
    let mut desk = Desk::new();

    let mut copies = desk.enter();
    let mut pastes = desk.enter();
    let _locker = Locker::enters(&mut desk);
    let (manager, device) = copies.clipboard();
    let _copies = copies.opened(&mut desk, 100, 100);
    let _clipboard = pastes.clipboard();
    let source = manager.create_data_source(&copies.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut copies);

    let _pastes = pastes.opened(&mut desk, 100, 100);
    let offer = pastes.heard.copied.clone().unwrap();

    desk.shell.ask_to_lock();

    let (from, to) = std::io::pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());
    desk.talk(&mut pastes);
    drop(to);
    desk.talk(&mut copies);

    assert!(read(from).is_empty());
}

#[test]
fn a_primary_selection_offer_got_before_the_lock_is_not_read_behind_it() {
    let mut desk = Desk::new();

    let mut selects = desk.enter();
    let mut pastes = desk.enter();
    let _locker = Locker::enters(&mut desk);
    let manager: ZwpPrimarySelectionDeviceManagerV1 = selects.global();

    let device = manager.get_device(&selects.global(), &selects.handle, ());
    let others: ZwpPrimarySelectionDeviceManagerV1 = pastes.global();
    let _other = others.get_device(&pastes.global(), &pastes.handle, ());
    let _clipboard = pastes.clipboard();
    let _selects = selects.opened(&mut desk, 100, 100);
    let source = manager.create_source(&selects.handle, ());

    source.offer(TEXT.to_owned());
    device.set_selection(Some(&source), 0);
    desk.talk(&mut selects);

    let _pastes = pastes.opened(&mut desk, 100, 100);
    let offer = pastes.heard.selected.last().cloned().flatten().unwrap();

    desk.shell.ask_to_lock();

    let (from, to) = std::io::pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());
    desk.talk(&mut pastes);
    drop(to);
    desk.talk(&mut selects);

    assert!(read(from).is_empty());
}

#[test]
fn a_drag_offer_got_before_the_lock_is_not_read_behind_it() {
    let Dragging {
        mut desk,
        mut gives,
        mut takes,
        source: _source,
        _held,
    } = dragging();
    let _locker = Locker::enters(&mut desk);

    desk.point_at(350, 300);
    desk.talk(&mut takes);

    let offer = takes.heard.dragged_in.clone().unwrap();

    offer.accept(0, Some(TEXT.to_owned()));
    offer.set_actions(DndAction::Copy, DndAction::Copy);
    desk.talk(&mut takes);
    desk.release(LEFT);
    desk.talk(&mut takes);
    desk.talk(&mut gives);
    desk.shell.ask_to_lock();

    let (from, to) = std::io::pipe().unwrap();

    offer.receive(TEXT.to_owned(), to.as_fd());
    desk.talk(&mut takes);
    drop(to);
    desk.talk(&mut gives);

    assert!(read(from).is_empty());
}
