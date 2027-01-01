use std::{collections::HashMap, fs::File, os::fd::OwnedFd};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_core::Rect;
use vde_wayland::{RemoteInput, RemoteScreen, SentElsewhere};
use vde_work::Sharing;

use super::{Broken, Keymap, Server};

pub const BOTH: u32 = Sharing::KEYBOARD | Sharing::POINTER;
pub const EVERYTHING: u64 = 0b1_1111;

const SENDER: u32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub object: u64,
    pub interface: String,
    pub opcode: u32,
    pub body: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Client {
    pub interfaces: HashMap<u64, String>,
    pub events: Vec<Event>,
    pub files: Vec<OwnedFd>,
    read: Vec<u8>,
}

#[derive(Default)]
pub struct Message(Vec<u8>);

impl Message {
    pub fn number(mut self, number: u32) -> Self {
        self.0.extend(number.to_ne_bytes());
        self
    }

    pub fn part(mut self, part: f32) -> Self {
        self.0.extend(part.to_ne_bytes());
        self
    }

    pub fn long(mut self, long: u64) -> Self {
        self.0.extend(long.to_ne_bytes());
        self
    }

    pub fn text(mut self, text: &str) -> Self {
        let length = text.len() + 1;

        self.0.extend((length as u32).to_ne_bytes());
        self.0.extend(text.as_bytes());
        self.0
            .resize(self.0.len() + length.next_multiple_of(4) - text.len(), 0);
        self
    }

    pub fn to(self, object: u64, opcode: u32) -> Vec<u8> {
        let length = 16 + self.0.len() as u32;

        let mut bytes = object.to_ne_bytes().to_vec();

        bytes.extend(length.to_ne_bytes());
        bytes.extend(opcode.to_ne_bytes());
        bytes.extend(self.0);
        bytes
    }
}

impl Event {
    pub fn number(&self, at: usize) -> u32 {
        u32::from_ne_bytes(self.body[at..at + 4].try_into().unwrap())
    }

    pub fn long(&self, at: usize) -> u64 {
        u64::from_ne_bytes(self.body[at..at + 8].try_into().unwrap())
    }

    pub fn text(&self, at: usize) -> String {
        let length = self.number(at) as usize;

        String::from_utf8(self.body[at + 4..at + 4 + length - 1].to_vec()).unwrap()
    }
}

impl Client {
    pub fn takes(&mut self, bytes: &[u8], file: Option<OwnedFd>) {
        self.read.extend(bytes);
        self.files.extend(file);

        while self.read.len() >= 16 {
            let object = u64::from_ne_bytes(self.read[..8].try_into().unwrap());
            let length = u32::from_ne_bytes(self.read[8..12].try_into().unwrap()) as usize;
            let opcode = u32::from_ne_bytes(self.read[12..16].try_into().unwrap());

            if self.read.len() < length {
                return;
            }

            let body = self.read[16..length].to_vec();

            self.read.drain(..length);
            self.heard(object, opcode, body);
        }
    }

    fn heard(&mut self, object: u64, opcode: u32, body: Vec<u8>) {
        let interface = if object == 0 {
            "ei_handshake".to_owned()
        } else {
            self.interfaces.get(&object).cloned().unwrap_or_default()
        };
        let event = Event {
            object,
            interface,
            opcode,
            body,
        };

        match (event.interface.as_str(), opcode) {
            ("ei_handshake", 2) => {
                self.interfaces
                    .insert(event.long(4), "ei_connection".to_owned());
            }

            ("ei_connection", 1) => {
                self.interfaces.insert(event.long(0), "ei_seat".to_owned());
            }

            ("ei_seat", 4) => {
                self.interfaces
                    .insert(event.long(0), "ei_device".to_owned());
            }

            ("ei_device", 5) => {
                self.interfaces.insert(event.long(0), event.text(8));
            }

            _ => {}
        }

        self.events.push(event);
    }

    pub fn object(&self, interface: &str) -> u64 {
        self.objects(interface).last().copied().unwrap()
    }

    pub fn objects(&self, interface: &str) -> Vec<u64> {
        let gone: Vec<u64> = self
            .events
            .iter()
            .filter(|event| {
                event.opcode == 0
                    && event.interface != "ei_handshake"
                    && event.interface != "ei_connection"
            })
            .map(|event| event.object)
            .collect();

        let mut known: Vec<u64> = self
            .interfaces
            .iter()
            .filter(|(id, name)| name.as_str() == interface && !gone.contains(id))
            .map(|(id, _)| *id)
            .collect();

        known.sort_unstable();
        known
    }

    pub fn device_of(&self, part: &str) -> u64 {
        let part = self.object(part);

        self.events
            .iter()
            .find(|event| {
                event.interface == "ei_device" && event.opcode == 5 && event.long(0) == part
            })
            .map(|event| event.object)
            .unwrap()
    }

    pub fn told(&self, interface: &str, opcode: u32) -> Vec<&Event> {
        self.events
            .iter()
            .filter(|event| event.interface == interface && event.opcode == opcode)
            .collect()
    }
}

pub fn handshake(context: u32) -> Vec<u8> {
    let mut bytes = [
        Message::default().number(1).to(0, 0),
        Message::default().text("a stand-in").to(0, 3),
        Message::default().number(context).to(0, 2),
    ]
    .concat();

    for (name, version) in [
        ("ei_connection", 1),
        ("ei_callback", 1),
        ("ei_pingpong", 1),
        ("ei_seat", 1),
        ("ei_device", 2),
        ("ei_pointer", 1),
        ("ei_pointer_absolute", 1),
        ("ei_scroll", 1),
        ("ei_button", 1),
        ("ei_keyboard", 1),
        ("ei_touchscreen", 1),
        ("ei_text", 1),
    ] {
        bytes.extend(Message::default().text(name).number(version).to(0, 4));
    }

    bytes.extend(Message::default().to(0, 1));
    bytes
}

pub fn a_screen(name: &str, x: i32) -> RemoteScreen {
    RemoteScreen {
        name: name.to_owned(),
        area: Rect::new(x, 0, 1000, 800),
        scale: 1.0,
    }
}

pub fn a_layout(text: &str) -> Keymap {
    let file = File::from(memfd_create("keymap", MemfdFlags::CLOEXEC).unwrap());

    Keymap {
        file: file.into(),
        text: text.as_bytes().to_vec(),
    }
}

fn a_server(devices: u32) -> Server {
    Server::granted(
        devices,
        vec![a_screen("DP-1", 0), a_screen("DP-2", 1000)],
        Some(a_layout("a layout")),
    )
}

fn hear(server: &mut Server, client: &mut Client) {
    while let Some(said) = server.next_to_say() {
        client.takes(&said.bytes, said.file);
    }
}

fn says(
    server: &mut Server,
    client: &mut Client,
    bytes: &[u8],
) -> Result<Vec<RemoteInput>, Broken> {
    let mut meant = Vec::new();

    server.hears(bytes, &mut meant)?;
    hear(server, client);
    Ok(meant)
}

fn bound(devices: u32, capabilities: u64) -> (Server, Client) {
    let mut server = a_server(devices);
    let mut client = Client::default();

    hear(&mut server, &mut client);
    says(&mut server, &mut client, &handshake(SENDER)).unwrap();

    let seat = client.object("ei_seat");
    let bind = Message::default().long(capabilities).to(seat, 1);

    says(&mut server, &mut client, &bind).unwrap();
    (server, client)
}

fn emulates(client: &Client, part: &str) -> Vec<u8> {
    Message::default()
        .number(0)
        .number(1)
        .to(client.device_of(part), 1)
}

fn framed(client: &Client, part: &str) -> Vec<u8> {
    Message::default()
        .number(0)
        .long(0)
        .to(client.device_of(part), 3)
}

#[test]
fn a_client_that_sends_input_is_given_a_seat_and_devices_with_regions_and_the_layout() {
    let (_, client) = bound(BOTH, EVERYTHING);

    let capabilities: Vec<String> = client
        .told("ei_seat", 2)
        .iter()
        .map(|event| event.text(8))
        .collect();
    let regions: Vec<[u32; 4]> = client
        .told("ei_device", 4)
        .iter()
        .map(|event| [0, 4, 8, 12].map(|at| event.number(at)))
        .collect();
    let named: Vec<String> = client
        .told("ei_device", 12)
        .iter()
        .map(|event| event.text(0))
        .collect();

    assert_eq!(
        capabilities,
        [
            "ei_pointer",
            "ei_pointer_absolute",
            "ei_scroll",
            "ei_button",
            "ei_keyboard"
        ]
    );
    assert_eq!(client.told("ei_device", 7).len(), 3);
    assert_eq!(regions, [[0, 0, 1000, 800], [1000, 0, 1000, 800]]);
    assert_eq!(named, ["DP-1", "DP-2"]);
    assert_eq!(client.told("ei_keyboard", 1)[0].number(4), 8);
    assert_eq!(client.files.len(), 1);
}

#[test]
fn only_what_was_allowed_is_offered_and_bound() {
    let (mut server, mut client) = bound(Sharing::KEYBOARD, 1 << 4);

    assert_eq!(client.told("ei_seat", 2).len(), 1);
    assert_eq!(client.told("ei_device", 7).len(), 1);

    let seat = client.object("ei_seat");
    let bind = Message::default().long(EVERYTHING).to(seat, 1);

    assert_eq!(
        says(&mut server, &mut client, &bind),
        Err(Broken::NotOffered)
    );
}

#[test]
fn what_is_sent_counts_once_its_frame_ends_and_only_while_the_device_emulates() {
    let (mut server, mut client) = bound(BOTH, EVERYTHING);

    let motion = Message::default()
        .part(2.0)
        .part(-3.0)
        .to(client.object("ei_pointer"), 1);
    let key = Message::default()
        .number(30)
        .number(1)
        .to(client.object("ei_keyboard"), 1);
    let button = Message::default()
        .number(0x110)
        .number(1)
        .to(client.objects("ei_button")[0], 1);
    let frame = framed(&client, "ei_pointer");

    let early = [motion.clone(), frame.clone()].concat();

    assert_eq!(says(&mut server, &mut client, &early), Ok(Vec::new()));

    let emulating = [emulates(&client, "ei_pointer"), motion, button].concat();

    assert_eq!(says(&mut server, &mut client, &emulating), Ok(Vec::new()));
    assert_eq!(
        says(&mut server, &mut client, &frame),
        Ok(vec![
            RemoteInput::MoveBy { dx: 2.0, dy: -3.0 },
            RemoteInput::Button {
                code: 0x110,
                is_pressed: true
            },
        ])
    );

    let typed = [
        emulates(&client, "ei_keyboard"),
        key,
        framed(&client, "ei_keyboard"),
    ]
    .concat();

    assert_eq!(
        says(&mut server, &mut client, &typed),
        Ok(vec![RemoteInput::Key {
            code: 30,
            is_pressed: true
        }])
    );

    let stops = Message::default()
        .number(0)
        .to(client.device_of("ei_keyboard"), 2);

    assert_eq!(
        says(&mut server, &mut client, &stops),
        Ok(vec![RemoteInput::LetGo])
    );
}

#[test]
fn what_is_cut_into_pieces_is_put_together_again() {
    let (mut server, mut client) = bound(BOTH, EVERYTHING);

    let absolute = Message::default()
        .part(1200.0)
        .part(40.0)
        .to(client.object("ei_pointer_absolute"), 1);
    let all = [
        emulates(&client, "ei_pointer_absolute"),
        absolute,
        framed(&client, "ei_pointer_absolute"),
    ]
    .concat();

    let meant: Vec<RemoteInput> = all
        .chunks(3)
        .flat_map(|piece| says(&mut server, &mut client, piece).unwrap())
        .collect();

    assert_eq!(meant, [RemoteInput::Point { x: 1200.0, y: 40.0 }]);
}

#[test]
fn the_devices_are_made_anew_when_the_screens_or_the_layout_change() {
    let (mut server, mut client) = bound(BOTH, EVERYTHING);
    let absolute = client.device_of("ei_pointer_absolute");
    let keys = client.device_of("ei_keyboard");

    server
        .is_told_of_the_desk(vec![a_screen("DP-1", 0)], Some(a_layout("a layout")))
        .unwrap();
    hear(&mut server, &mut client);

    assert_ne!(client.device_of("ei_pointer_absolute"), absolute);
    assert_eq!(client.device_of("ei_keyboard"), keys);
    assert_eq!(client.told("ei_device", 4).len(), 3);

    server
        .is_told_of_the_desk(vec![a_screen("DP-1", 0)], Some(a_layout("another one")))
        .unwrap();
    hear(&mut server, &mut client);

    assert_ne!(client.device_of("ei_keyboard"), keys);
    assert_eq!(client.files.len(), 2);
}

#[test]
fn a_client_that_would_receive_or_speaks_nonsense_is_not_heard() {
    let mut server = a_server(BOTH);
    let mut client = Client::default();

    assert_eq!(
        says(&mut server, &mut client, &handshake(1)),
        Err(Broken::NotASender)
    );

    for (length, bytes) in [
        (4_u32, Message::default().to(0, 0)[..8].to_vec()),
        (5000, Vec::new()),
    ] {
        let mut server = a_server(BOTH);
        let mut header = 0_u64.to_ne_bytes().to_vec();

        header.extend(length.to_ne_bytes());
        header.extend(0_u32.to_ne_bytes());
        header.extend(bytes);

        assert_eq!(
            says(&mut server, &mut client, &header),
            Err(Broken::Length { length })
        );
    }

    let unterminated = Message::default().number(900).to(0, 4);

    assert_eq!(
        says(&mut a_server(BOTH), &mut client, &unterminated),
        Err(Broken::CutShort)
    );
}

#[test]
fn nothing_grows_without_end_however_much_is_sent() {
    let (mut server, mut client) = bound(BOTH, EVERYTHING);

    let one = Message::default()
        .part(1.0)
        .part(1.0)
        .to(client.object("ei_pointer"), 1);
    let starts = emulates(&client, "ei_pointer");

    says(&mut server, &mut client, &starts).unwrap();

    let never_framed = one.repeat(65);

    assert_eq!(
        says(&mut server, &mut client, &never_framed),
        Err(Broken::FrameTooLong { most: 64 })
    );

    let (mut server, client) = bound(BOTH, EVERYTHING);
    let connection = client.object("ei_connection");
    let mut meant = Vec::new();

    let unread = (0..20_000_u64).try_for_each(|callback| {
        let sync = Message::default()
            .long(callback + 1)
            .number(1)
            .to(connection, 0);

        server.hears(&sync, &mut meant)
    });

    assert_eq!(unread, Err(Broken::NotReading));

    let (mut server, mut client) = bound(BOTH, EVERYTHING);
    let seat = client.object("ei_seat");

    let again_and_again = (0..2000_u64).try_for_each(|turn| {
        let bind = Message::default()
            .long(if turn % 2 == 0 { 1 } else { EVERYTHING })
            .to(seat, 1);

        says(&mut server, &mut client, &bind).map(drop)
    });

    assert_eq!(again_and_again, Err(Broken::TooMuchMade));
}

#[test]
fn a_sync_is_answered_at_once() {
    let (mut server, mut client) = bound(BOTH, EVERYTHING);
    let connection = client.object("ei_connection");

    client.interfaces.insert(7, "ei_callback".to_owned());

    let sync = Message::default().long(7).number(1).to(connection, 0);

    says(&mut server, &mut client, &sync).unwrap();

    assert_eq!(client.told("ei_callback", 0).len(), 1);
}

const RECEIVER: u32 = 1;
const TAKES_IT: u64 = 0b1_1101;

fn telling(devices: u32) -> (Server, Client) {
    let mut server = Server::telling(devices, Some(a_layout("a layout")));
    let mut client = Client::default();

    hear(&mut server, &mut client);
    says(&mut server, &mut client, &handshake(RECEIVER)).unwrap();
    (server, client)
}

fn telling_and_bound() -> (Server, Client) {
    let (mut server, mut client) = telling(BOTH);
    let seat = client.object("ei_seat");
    let bind = Message::default().long(TAKES_IT).to(seat, 1);

    says(&mut server, &mut client, &bind).unwrap();
    (server, client)
}

fn told_since(client: &Client, since: usize) -> Vec<(String, u32)> {
    client.events[since..]
        .iter()
        .map(|event| (event.interface.clone(), event.opcode))
        .collect()
}

#[test]
fn a_client_that_takes_input_is_offered_a_pointer_and_a_keyboard_with_the_layout() {
    let (_, client) = telling_and_bound();

    let capabilities: Vec<String> = client
        .told("ei_seat", 2)
        .iter()
        .map(|event| event.text(8))
        .collect();

    assert_eq!(
        capabilities,
        ["ei_pointer", "ei_scroll", "ei_button", "ei_keyboard"]
    );
    assert_eq!(client.told("ei_device", 7).len(), 2);
    assert_eq!(client.told("ei_keyboard", 1).len(), 1);
    assert_eq!(client.files.len(), 1);
    assert!(client.told("ei_device", 9).is_empty());
}

#[test]
fn only_a_client_that_takes_input_is_told_it_and_it_sends_none() {
    let mut server = Server::telling(BOTH, None);

    assert_eq!(
        server.hears(&handshake(SENDER), &mut Vec::new()),
        Err(Broken::NotAReceiver)
    );

    let (mut server, mut client) = telling_and_bound();
    let pointer = client.device_of("ei_pointer");
    let emulates = Message::default().number(0).number(1).to(pointer, 1);

    assert!(matches!(
        says(&mut server, &mut client, &emulates),
        Err(Broken::NoSuchRequest { .. })
    ));
}

#[test]
fn what_is_taken_is_told_within_one_activation_with_the_frames_it_belongs_to() {
    let (mut server, mut client) = telling_and_bound();

    server.tells_of(SentElsewhere::Motion { dx: 1.0, dy: 1.0 });
    hear(&mut server, &mut client);

    assert!(client.told("ei_pointer", 1).is_empty());

    server.starts_telling(7);
    hear(&mut server, &mut client);

    assert_eq!(client.told("ei_device", 9).len(), 2);
    assert_eq!(client.told("ei_device", 9)[0].number(4), 7);

    let since = client.events.len();

    server.tells_of(SentElsewhere::Motion { dx: 2.5, dy: -1.0 });
    server.tells_of(SentElsewhere::Frame { microseconds: 99 });
    server.tells_of(SentElsewhere::Key {
        code: 30,
        is_pressed: true,
    });
    server.tells_of(SentElsewhere::Modifiers {
        pressed: 1,
        latched: 2,
        locked: 3,
        group: 4,
    });
    server.tells_of(SentElsewhere::Button {
        code: 0x110,
        is_pressed: true,
    });
    server.tells_of(SentElsewhere::Notches { x: 0, y: -120 });
    server.tells_of(SentElsewhere::Frame { microseconds: 100 });
    hear(&mut server, &mut client);

    assert_eq!(
        told_since(&client, since),
        [
            ("ei_pointer".to_owned(), 1),
            ("ei_device".to_owned(), 11),
            ("ei_keyboard".to_owned(), 2),
            ("ei_keyboard".to_owned(), 3),
            ("ei_button".to_owned(), 1),
            ("ei_scroll".to_owned(), 2),
            ("ei_device".to_owned(), 11),
            ("ei_device".to_owned(), 11),
        ]
    );

    let modifiers = client.told("ei_keyboard", 3)[0].clone();

    assert_eq!([4, 8, 12, 16].map(|at| modifiers.number(at)), [1, 3, 2, 4]);
    assert_eq!(client.told("ei_device", 11)[0].long(4), 99);
}

#[test]
fn what_is_still_held_is_let_go_of_before_the_telling_stops() {
    let (mut server, mut client) = telling_and_bound();

    server.starts_telling(1);
    server.tells_of(SentElsewhere::Key {
        code: 42,
        is_pressed: true,
    });
    server.tells_of(SentElsewhere::Button {
        code: 0x111,
        is_pressed: true,
    });
    hear(&mut server, &mut client);

    let since = client.events.len();

    server.stops_telling();
    server.tells_of(SentElsewhere::Motion { dx: 1.0, dy: 1.0 });
    hear(&mut server, &mut client);

    assert_eq!(
        told_since(&client, since),
        [
            ("ei_keyboard".to_owned(), 2),
            ("ei_button".to_owned(), 1),
            ("ei_device".to_owned(), 11),
            ("ei_device".to_owned(), 11),
            ("ei_device".to_owned(), 10),
            ("ei_device".to_owned(), 10),
        ]
    );
    assert_eq!(client.told("ei_keyboard", 2).last().unwrap().number(4), 0);
    assert_eq!(client.told("ei_button", 1).last().unwrap().number(4), 0);
}

#[test]
fn a_device_made_while_input_is_taken_is_told_so_at_once() {
    let (mut server, mut client) = telling(BOTH);

    server.starts_telling(3);
    hear(&mut server, &mut client);

    let bind = Message::default()
        .long(TAKES_IT)
        .to(client.object("ei_seat"), 1);

    says(&mut server, &mut client, &bind).unwrap();

    assert_eq!(client.told("ei_device", 9).len(), 2);
    assert_eq!(client.told("ei_device", 9)[1].number(4), 3);
}

#[test]
fn a_client_allowed_to_touch_has_a_touchscreen_over_the_screens_whose_fingers_are_heard() {
    let (mut server, mut client) = bound(Sharing::TOUCH, 1 << 5);
    let told: Vec<String> = client
        .told("ei_seat", 2)
        .iter()
        .map(|event| event.text(8))
        .collect();

    assert_eq!(told, ["ei_touchscreen"]);
    assert_eq!(client.told("ei_device", 4).len(), 2);

    let touchscreen = client.object("ei_touchscreen");
    let device = client.device_of("ei_touchscreen");
    let finger = |opcode| {
        Message::default()
            .number(9)
            .part(5.0)
            .part(6.0)
            .to(touchscreen, opcode)
    };

    let sent = [
        Message::default().number(0).number(1).to(device, 1),
        finger(1),
        Message::default().number(0).long(0).to(device, 3),
        finger(2),
        Message::default().number(9).to(touchscreen, 3),
        Message::default().number(0).long(0).to(device, 3),
        Message::default().number(0).long(0).to(device, 3),
    ]
    .concat();
    let meant = says(&mut server, &mut client, &sent).unwrap();
    let touch = |is_new| RemoteInput::Touch {
        finger: 9,
        is_new,
        x: 5.0,
        y: 6.0,
    };

    assert_eq!(
        meant,
        [
            touch(true),
            RemoteInput::TouchesTold,
            touch(false),
            RemoteInput::Lift { finger: 9 },
            RemoteInput::TouchesTold,
        ]
    );
}
