use std::{fs::File, iter, os::fd::OwnedFd, slice, time::Duration};

use vde_config::{Permitted, Power, Powers, Strangers};
use vde_core::{DeviceNumber, Size};
use vde_kms::{Connector, Headset, LeaseId, Lent};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop, event_created_child,
};
use wayland_protocols::wp::drm_lease::v1::client::{
    wp_drm_lease_connector_v1::{self, WpDrmLeaseConnectorV1},
    wp_drm_lease_device_v1::{self, WpDrmLeaseDeviceV1},
    wp_drm_lease_request_v1::{Error, WpDrmLeaseRequestV1},
    wp_drm_lease_v1::{self, WpDrmLeaseV1},
};

use super::{Desk, Guest, Heard, Program, offering::nobody_gets};
use crate::shell::{HeadsetsOf, Visitor, headsets::Wish};

const CARD: DeviceNumber = DeviceNumber {
    major: 226,
    minor: 0,
};
const OTHER: DeviceNumber = DeviceNumber {
    major: 226,
    minor: 1,
};
const LEFT: u32 = 41;
const RIGHT: u32 = 49;
const PLAYER: &str = "/usr/bin/player";
const LONG_AFTER: Duration = Duration::from_secs(11);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    File,
    Offered,
    Named(String),
    Described(String),
    Numbered(u32),
    SaidAll,
    Withdrawn,
    Done,
    Released,
    Lent,
    Finished,
}

impl Dispatch<WpDrmLeaseDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WpDrmLeaseDeviceV1,
        event: wp_drm_lease_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wp_drm_lease_device_v1::Event;

        match event {
            Event::DrmFd { .. } => heard.headsets.push(Told::File),

            Event::Connector { id } => {
                heard.headsets.push(Told::Offered);
                heard.connectors.push(id);
            }

            Event::Done => heard.headsets.push(Told::Done),
            Event::Released => heard.headsets.push(Told::Released),
            _ => {}
        }
    }

    event_created_child!(Self, WpDrmLeaseDeviceV1, [
        wp_drm_lease_device_v1::EVT_CONNECTOR_OPCODE => (WpDrmLeaseConnectorV1, ()),
    ]);
}

impl Dispatch<WpDrmLeaseConnectorV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &WpDrmLeaseConnectorV1,
        event: wp_drm_lease_connector_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wp_drm_lease_connector_v1::Event;

        match event {
            Event::Name { name } => heard.headsets.push(Told::Named(name)),

            Event::Description { description } => {
                heard.headsets.push(Told::Described(description));
            }

            Event::ConnectorId { connector_id } => {
                heard.headsets.push(Told::Numbered(connector_id));
            }

            Event::Done => heard.headsets.push(Told::SaidAll),

            Event::Withdrawn => {
                heard.headsets.push(Told::Withdrawn);
                heard.connectors.retain(|connector| connector != raw);
            }

            _ => {}
        }
    }
}

impl Dispatch<WpDrmLeaseV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WpDrmLeaseV1,
        event: wp_drm_lease_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_drm_lease_v1::Event::LeaseFd { .. } => heard.headsets.push(Told::Lent),
            wp_drm_lease_v1::Event::Finished => heard.headsets.push(Told::Finished),
            _ => {}
        }
    }
}

delegate_noop!(Heard: WpDrmLeaseRequestV1);

fn headset(number: u32) -> Headset {
    Headset {
        number,
        connector: Connector {
            name: format!("DP-{number}"),
            is_connected: true,
            modes: Vec::new(),
            edid: None,
            millimetres: Size::default(),
            has_variable_refresh: false,
        },
    }
}

fn a_file() -> OwnedFd {
    File::open("/dev/null").unwrap().into()
}

fn numbered(id: u32) -> LeaseId {
    LeaseId::new(id).unwrap()
}

fn lent_as(id: u32) -> Lent {
    Lent {
        id: numbered(id),
        file: a_file(),
    }
}

fn introduced(number: u32) -> [Told; 5] {
    [
        Told::Offered,
        Told::Named(format!("DP-{number}")),
        Told::Described(format!("DP-{number}")),
        Told::Numbered(number),
        Told::SaidAll,
    ]
}

impl Desk {
    pub fn has_headsets(&mut self, is_ours: bool, here: &[Headset]) {
        self.shell.knows_the_headsets(iter::once(HeadsetsOf {
            card: CARD,
            is_ours,
            here,
        }));
    }

    fn with_headsets(permitted: Permitted, numbers: &[u32]) -> Self {
        let here: Vec<Headset> = numbers.iter().copied().map(headset).collect();
        let mut desk = Self::over(permitted);

        desk.has_headsets(true, &here);
        desk
    }

    fn lets_all_look(&mut self) {
        for card in [CARD, OTHER] {
            while let Some(device) = self.shell.who_wants_to_look_through(card) {
                self.shell.lets_look_through(&device, Some(&a_file()));
            }
        }
    }

    fn wish(&mut self) -> Option<Wish> {
        self.shell.next_wish_for_a_headset(CARD)
    }

    fn grants(&mut self, id: u32) {
        let wish = self.wish().unwrap();

        self.shell.lends_headsets(wish, &lent_as(id));
    }

    fn takes_back(&mut self) -> Vec<u32> {
        let over = self.shell.leases_to_take_back(CARD);

        for id in &over {
            self.shell.lease_was_taken_back(CARD, *id);
        }

        over.into_iter().map(LeaseId::get).collect()
    }
}

impl Program {
    fn looks_for_headsets(&mut self, desk: &mut Desk) -> WpDrmLeaseDeviceV1 {
        let device = self.global();

        desk.talk(self);
        desk.lets_all_look();
        desk.talk(self);
        device
    }

    fn told_of_headsets(&mut self, desk: &mut Desk) -> Vec<Told> {
        desk.talk(self);
        std::mem::take(&mut self.heard.headsets)
    }

    fn asks_for(
        &self,
        device: &WpDrmLeaseDeviceV1,
        connectors: &[WpDrmLeaseConnectorV1],
    ) -> WpDrmLeaseV1 {
        let request = device.create_lease_request(&self.handle, ());

        for connector in connectors {
            request.request_connector(connector);
        }

        request.submit(&self.handle, ())
    }
}

fn saying(unknown: Strangers, said: Option<bool>) -> Permitted {
    let mut powers = Powers {
        unknown,
        ..Powers::default()
    };

    if let Some(may) = said {
        powers.say(PLAYER, Power::Headset, may);
    }

    Permitted {
        powers,
        ..Permitted::default()
    }
}

fn player() -> Visitor {
    Visitor {
        program: Some(PLAYER.to_owned()),
        ..Guest::Program.into()
    }
}

fn playing(numbers: &[u32]) -> (Desk, Program, WpDrmLeaseDeviceV1) {
    let mut desk = Desk::with_headsets(saying(Strangers::Refused, Some(true)), numbers);

    let mut program = desk.let_in_as(player());

    let device = program.looks_for_headsets(&mut desk);

    program.heard.headsets.clear();
    (desk, program, device)
}

fn with_one_lent() -> (Desk, Program, WpDrmLeaseDeviceV1, WpDrmLeaseV1) {
    let (mut desk, mut program, device) = playing(&[LEFT]);

    let lease = program.asks_for(&device, &program.heard.connectors.clone());

    desk.talk(&mut program);
    desk.grants(1);

    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Lent, Told::Withdrawn, Told::Done]
    );

    (desk, program, device, lease)
}

#[test]
fn a_program_is_told_of_every_headset_once_it_was_given_a_file_to_look_through() {
    let mut desk = Desk::with_headsets(saying(Strangers::Refused, Some(true)), &[LEFT, RIGHT]);

    let mut program = desk.let_in_as(player());

    let _device: WpDrmLeaseDeviceV1 = program.global();

    assert_eq!(program.told_of_headsets(&mut desk), []);

    desk.lets_all_look();

    let expected: Vec<Told> = iter::once(Told::File)
        .chain(introduced(LEFT))
        .chain(introduced(RIGHT))
        .chain([Told::Done])
        .collect();

    assert_eq!(program.told_of_headsets(&mut desk), expected);
    assert!(desk.shell.who_wants_to_look_through(CARD).is_none());
}

#[test]
fn a_program_for_which_the_card_could_not_be_opened_is_told_of_no_headset() {
    let mut desk = Desk::with_headsets(saying(Strangers::Refused, Some(true)), &[LEFT]);

    let mut program = desk.let_in_as(player());

    let _device: WpDrmLeaseDeviceV1 = program.global();

    desk.talk(&mut program);

    let device = desk.shell.who_wants_to_look_through(CARD).unwrap();

    desk.shell.lets_look_through(&device, None);
    desk.has_headsets(true, &[headset(LEFT), headset(RIGHT)]);

    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Done, Told::Done]
    );
}

#[test]
fn a_headset_is_told_when_it_is_plugged_in_and_when_it_is_unplugged() {
    let (mut desk, mut program, _device) = playing(&[]);
    let expected: Vec<Told> = introduced(LEFT).into_iter().chain([Told::Done]).collect();

    desk.has_headsets(true, &[headset(LEFT)]);

    assert_eq!(program.told_of_headsets(&mut desk), expected);

    desk.has_headsets(true, &[headset(LEFT)]);

    assert_eq!(program.told_of_headsets(&mut desk), []);

    desk.has_headsets(true, &[]);

    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Withdrawn, Told::Done]
    );
}

#[test]
fn a_headset_is_lent_to_one_program_and_offered_to_all_once_it_is_given_back() {
    let (mut desk, mut program, _device, lease) = with_one_lent();
    let mut other = desk.let_in_as(player());

    let _device = other.looks_for_headsets(&mut desk);

    assert_eq!(other.told_of_headsets(&mut desk), [Told::File, Told::Done]);
    assert_eq!(desk.takes_back(), [0; 0]);

    lease.destroy();
    desk.talk(&mut program);

    assert_eq!(other.told_of_headsets(&mut desk), []);
    assert_eq!(desk.takes_back(), [1]);

    let expected: Vec<Told> = introduced(LEFT).into_iter().chain([Told::Done]).collect();

    assert_eq!(program.told_of_headsets(&mut desk), expected);
    assert_eq!(other.told_of_headsets(&mut desk), expected);
}

#[test]
fn only_the_headsets_that_were_named_are_lent() {
    let (mut desk, mut program, device) = playing(&[LEFT, RIGHT]);

    let _lease = program.asks_for(&device, &program.heard.connectors[1..]);

    desk.talk(&mut program);

    let wish = desk.wish().unwrap();

    assert_eq!(wish.headsets(), [RIGHT]);

    desk.shell.lends_headsets(wish, &lent_as(1));

    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Lent, Told::Withdrawn, Told::Done]
    );
    assert_eq!(program.heard.connectors.len(), 1);
}

#[test]
fn a_headset_is_given_back_by_a_program_that_is_gone() {
    let (mut desk, program, device, lease) = with_one_lent();
    let mut other = desk.let_in_as(player());

    drop((program, device, lease));
    desk.talk(&mut other);

    assert_eq!(desk.takes_back(), [1]);
}

#[test]
fn a_program_that_is_gone_before_it_was_answered_is_lent_nothing() {
    let (mut desk, mut program, device) = playing(&[LEFT]);
    let mut other = desk.let_in_as(player());

    let lease = program.asks_for(&device, &program.heard.connectors.clone());

    desk.talk(&mut program);
    drop((program, device, lease));
    desk.talk(&mut other);

    assert!(desk.wish().is_none());
}

#[test]
fn a_lease_whose_file_was_closed_is_finished_once_and_taken_back() {
    let (mut desk, mut program, _device, _lease) = with_one_lent();

    desk.shell.only_these_leases_go_on(CARD, &[numbered(1)]);

    assert_eq!(program.told_of_headsets(&mut desk), []);

    desk.shell.only_these_leases_go_on(CARD, &[]);
    desk.shell.only_these_leases_go_on(CARD, &[]);

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
    assert_eq!(desk.takes_back(), [1]);
    assert_eq!(program.told_of_headsets(&mut desk).len(), 6);
}

#[test]
fn a_headset_that_is_unplugged_while_it_is_lent_ends_the_lease() {
    let (mut desk, mut program, _device, _lease) = with_one_lent();

    desk.has_headsets(true, &[]);

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
    assert_eq!(desk.takes_back(), [1]);
    assert_eq!(program.told_of_headsets(&mut desk), []);
}

#[test]
fn another_console_withdraws_what_is_free_and_ends_no_lease() {
    let (mut desk, mut program, device) = playing(&[LEFT, RIGHT]);
    let here = [headset(LEFT), headset(RIGHT)];

    let _lease = program.asks_for(&device, slice::from_ref(&program.heard.connectors[0]));

    desk.talk(&mut program);
    desk.grants(1);
    program.told_of_headsets(&mut desk);
    desk.has_headsets(false, &here);

    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Withdrawn, Told::Done]
    );

    desk.has_headsets(true, &here);

    let expected: Vec<Told> = introduced(RIGHT).into_iter().chain([Told::Done]).collect();

    assert_eq!(program.told_of_headsets(&mut desk), expected);
    assert_eq!(desk.takes_back(), [0; 0]);
}

#[test]
fn a_headset_that_was_withdrawn_is_not_lent_and_its_successor_is() {
    let (mut desk, mut program, device) = playing(&[LEFT]);
    let before = program.heard.connectors.clone();

    desk.has_headsets(true, &[]);
    desk.has_headsets(true, &[headset(LEFT)]);
    program.told_of_headsets(&mut desk);

    let _late = program.asks_for(&device, &before);

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
    assert!(desk.wish().is_none());

    let _lease = program.asks_for(&device, &program.heard.connectors.clone());

    desk.talk(&mut program);

    assert_eq!(desk.wish().unwrap().headsets(), [LEFT]);
}

#[test]
fn of_two_that_wish_for_a_headset_the_second_is_refused() {
    let (mut desk, mut program, device) = playing(&[LEFT]);
    let connectors = program.heard.connectors.clone();

    let _first = program.asks_for(&device, &connectors);
    let _second = program.asks_for(&device, &connectors);

    desk.talk(&mut program);
    desk.grants(1);

    assert!(desk.wish().is_none());
    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Lent, Told::Withdrawn, Told::Done, Told::Finished]
    );
}

#[test]
fn a_wish_that_cannot_be_met_is_finished() {
    let (mut desk, mut program, device) = playing(&[LEFT]);

    let _lease = program.asks_for(&device, &program.heard.connectors.clone());

    desk.talk(&mut program);
    desk.wish().unwrap().refuse();

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
    assert_eq!(program.heard.connectors.len(), 1);
}

#[test]
fn a_lease_of_nothing_or_of_one_headset_twice_cuts_its_program_off() {
    let fault = |error: Error| {
        Some((
            WpDrmLeaseRequestV1::interface().name.to_owned(),
            error as u32,
        ))
    };

    for (times, error) in [(0, Error::EmptyLease), (2, Error::DuplicateConnector)] {
        let (mut desk, mut program, device) = playing(&[LEFT]);
        let connectors = vec![program.heard.connectors[0].clone(); times];

        let _lease = program.asks_for(&device, &connectors);

        assert!(!desk.is_heard_by(&mut program));
        assert_eq!(program.fault(), fault(error));
    }
}

#[test]
fn a_headset_of_another_card_cuts_its_program_off() {
    let mut desk = Desk::over(saying(Strangers::Refused, Some(true)));

    desk.shell.knows_the_headsets(
        [(CARD, [headset(LEFT)]), (OTHER, [headset(RIGHT)])]
            .iter()
            .map(|(card, here)| HeadsetsOf {
                card: *card,
                is_ours: true,
                here,
            }),
    );

    let mut program = desk.let_in_as(player());

    let first = program.looks_for_headsets(&mut desk);

    let _second: WpDrmLeaseDeviceV1 = program.nth_global(1);

    desk.talk(&mut program);
    desk.lets_all_look();
    desk.talk(&mut program);

    let _lease = program.asks_for(&first, &program.heard.connectors[1..]);

    assert!(!desk.is_heard_by(&mut program));
    assert_eq!(
        program.fault(),
        Some((
            WpDrmLeaseRequestV1::interface().name.to_owned(),
            Error::WrongDevice as u32
        ))
    );
}

#[test]
fn a_program_that_was_not_allowed_is_told_of_headsets_and_lent_none() {
    let mut desk = Desk::with_headsets(saying(Strangers::Refused, None), &[LEFT]);

    let mut program = desk.let_in_as(player());

    let device = program.looks_for_headsets(&mut desk);

    program.heard.headsets.clear();

    let _lease = program.asks_for(&device, &program.heard.connectors.clone());

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
    assert!(desk.wish().is_none());
}

#[test]
fn a_lease_is_over_once_the_person_takes_the_leave_back() {
    let (mut desk, mut program, _device, _lease) = with_one_lent();

    desk.shell.offers(saying(Strangers::Allowed, Some(true)));

    assert_eq!(program.told_of_headsets(&mut desk), []);

    desk.shell.offers(saying(Strangers::Refused, Some(false)));

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
    assert_eq!(desk.takes_back(), [1]);
}

#[test]
fn a_wish_that_waits_is_finished_once_the_person_takes_the_leave_back() {
    let (mut desk, mut program, device) = playing(&[LEFT]);

    let _lease = program.asks_for(&device, &program.heard.connectors.clone());

    desk.talk(&mut program);
    desk.shell.offers(nobody_gets::<WpDrmLeaseDeviceV1>());

    assert!(desk.wish().is_none());
    assert_eq!(program.told_of_headsets(&mut desk), [Told::Finished]);
}

#[test]
fn no_sandbox_is_told_of_a_headset() {
    let mut desk = Desk::with_headsets(saying(Strangers::Allowed, None), &[LEFT]);

    for (guest, expected) in [(Guest::Program, true), (Guest::Sandboxed, false)] {
        let program = desk.let_in(guest);
        let is_told = program
            .heard
            .globals
            .iter()
            .any(|(_, interface, _)| interface == WpDrmLeaseDeviceV1::interface().name);

        assert_eq!(is_told, expected, "{guest:?}");
    }
}

#[test]
fn a_card_that_is_gone_takes_its_headsets_along_and_lets_its_programs_go() {
    let (mut desk, mut program, device, _lease) = with_one_lent();
    let interface = WpDrmLeaseDeviceV1::interface().name;
    let is_offered = |program: &Program| {
        program
            .heard
            .globals
            .iter()
            .any(|(_, offered, _)| offered == interface)
    };

    assert!(is_offered(&program));

    desk.shell.knows_the_headsets(iter::empty());

    assert_eq!(
        program.told_of_headsets(&mut desk),
        [Told::Finished, Told::Done]
    );
    assert!(!is_offered(&program));
    assert!(!is_offered(&desk.let_in_as(player())));

    device.release();

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Released]);

    desk.shell.time_is(LONG_AFTER);
    desk.has_headsets(true, &[headset(LEFT)]);

    assert!(is_offered(&desk.let_in_as(player())));
}

#[test]
fn a_program_that_let_go_of_the_card_keeps_its_lease_and_hears_no_more() {
    let (mut desk, mut program, device, lease) = with_one_lent();

    device.release();

    assert_eq!(program.told_of_headsets(&mut desk), [Told::Released]);

    lease.destroy();
    desk.talk(&mut program);

    assert_eq!(desk.takes_back(), [1]);
    assert_eq!(program.told_of_headsets(&mut desk), []);
}

#[test]
fn a_program_that_binds_a_card_which_is_just_gone_is_told_that_there_is_nothing() {
    let mut desk = Desk::with_headsets(saying(Strangers::Refused, Some(true)), &[LEFT]);

    let mut waiting = desk.let_in_as(player());
    let mut late = desk.let_in_as(player());

    let _first: WpDrmLeaseDeviceV1 = waiting.global();

    desk.talk(&mut waiting);
    desk.shell.knows_the_headsets(iter::empty());

    let _second: WpDrmLeaseDeviceV1 = late.global();

    assert_eq!(waiting.told_of_headsets(&mut desk), [Told::Done]);
    assert_eq!(late.told_of_headsets(&mut desk), [Told::Done]);
    assert!(desk.shell.who_wants_to_look_through(CARD).is_none());
}
