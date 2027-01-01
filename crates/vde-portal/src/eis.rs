use std::{
    collections::{HashMap, VecDeque},
    os::fd::OwnedFd,
};

use vde_wayland::{RemoteInput, RemoteScreen};
use vde_work::Sharing;

const OF_THE_HANDSHAKE: u64 = 0;
const FIRST_OF_THE_SERVER: u64 = 0xff00_0000_0000_0000;
const HEADER: usize = 16;

const POINTER: u64 = 1 << 0;
const POINTER_ABSOLUTE: u64 = 1 << 1;
const SCROLL: u64 = 1 << 2;
const BUTTON: u64 = 1 << 3;
const KEYBOARD: u64 = 1 << 4;
const TOUCHSCREEN: u64 = 1 << 5;

const CAPABILITIES: [(u64, Face); 6] = [
    (POINTER, Face::Pointer),
    (POINTER_ABSOLUTE, Face::PointerAbsolute),
    (SCROLL, Face::Scroll),
    (BUTTON, Face::Button),
    (KEYBOARD, Face::Keyboard),
    (TOUCHSCREEN, Face::Touchscreen),
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Face {
    Handshake,
    Connection,
    Callback,
    Pingpong,
    Seat,
    Device,
    Pointer,
    PointerAbsolute,
    Scroll,
    Button,
    Keyboard,
    Touchscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Relative,
    Absolute,
    Keys,
    Fingers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Object {
    Handshake,
    Connection,
    Seat,
    Device(Kind),
    Part(Kind, Face),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Broken {
    #[error("a message of {length} bytes is none")]
    Length { length: u32 },
    #[error("a message ends too soon")]
    CutShort,
    #[error("a text is none")]
    NotText,
    #[error("{face:?} has no request {opcode}")]
    NoSuchRequest { face: Face, opcode: u32 },
    #[error("the handshake leaves out what it may not")]
    Unfinished,
    #[error("only a client that sends input is heard")]
    NotASender,
    #[error("only a client that takes input is told it")]
    NotAReceiver,
    #[error("what it binds was never offered")]
    NotOffered,
    #[error("more than {most} events wait for one frame")]
    FrameTooLong { most: usize },
    #[error("too much was made for one connection")]
    TooMuchMade,
    #[error("it does not read what it is told")]
    NotReading,
}

#[derive(Debug)]
pub struct Said {
    pub bytes: Vec<u8>,
    pub file: Option<OwnedFd>,
}

#[derive(Debug)]
pub struct Keymap {
    pub file: OwnedFd,
    pub text: Vec<u8>,
}

#[derive(Debug)]
struct Device {
    id: u64,
    parts: Vec<u64>,
    is_emulating: bool,
    frame: Vec<RemoteInput>,
}

#[derive(Debug)]
pub struct Server {
    devices_granted: u32,
    incoming: Vec<u8>,
    said: VecDeque<Said>,
    waiting_to_be_said: usize,
    objects: HashMap<u64, Object>,
    versions: HashMap<Face, u32>,
    is_a_sender: bool,
    told: Option<telling::Told>,
    made: u64,
    serial: u32,
    bound: u64,
    devices: Vec<(Kind, Device)>,
    screens: Vec<RemoteScreen>,
    keymap: Option<Keymap>,
}

struct Reading<'a>(&'a [u8]);

#[derive(Default)]
struct Writing(Vec<u8>);

impl Face {
    const OFFERED: [(Self, &'static str, u32); 12] = [
        (Self::Handshake, "ei_handshake", 1),
        (Self::Connection, "ei_connection", 1),
        (Self::Callback, "ei_callback", 1),
        (Self::Pingpong, "ei_pingpong", 1),
        (Self::Seat, "ei_seat", 1),
        (Self::Device, "ei_device", 2),
        (Self::Pointer, "ei_pointer", 1),
        (Self::PointerAbsolute, "ei_pointer_absolute", 1),
        (Self::Scroll, "ei_scroll", 1),
        (Self::Button, "ei_button", 1),
        (Self::Keyboard, "ei_keyboard", 1),
        (Self::Touchscreen, "ei_touchscreen", 1),
    ];

    fn named(name: &str) -> Option<(Self, u32)> {
        Self::OFFERED
            .iter()
            .find(|(_, known, _)| *known == name)
            .map(|(face, _, version)| (*face, *version))
    }

    fn name(self) -> &'static str {
        Self::OFFERED
            .iter()
            .find(|(face, ..)| *face == self)
            .map_or("", |(_, name, _)| name)
    }
}

impl<'a> Reading<'a> {
    fn bytes(&mut self, length: usize) -> Result<&'a [u8], Broken> {
        let (taken, left) = self.0.split_at_checked(length).ok_or(Broken::CutShort)?;

        self.0 = left;
        Ok(taken)
    }

    fn four(&mut self) -> Result<[u8; 4], Broken> {
        self.bytes(4)?.try_into().map_err(|_| Broken::CutShort)
    }

    fn number(&mut self) -> Result<u32, Broken> {
        Ok(u32::from_ne_bytes(self.four()?))
    }

    fn whole(&mut self) -> Result<i32, Broken> {
        Ok(i32::from_ne_bytes(self.four()?))
    }

    fn part(&mut self) -> Result<f64, Broken> {
        let part = f64::from(f32::from_ne_bytes(self.four()?));

        Ok(if part.is_finite() { part } else { 0.0 })
    }

    fn long(&mut self) -> Result<u64, Broken> {
        let bytes = self.bytes(8)?.try_into().map_err(|_| Broken::CutShort)?;

        Ok(u64::from_ne_bytes(bytes))
    }

    fn text(&mut self) -> Result<&'a str, Broken> {
        let length = self.number()? as usize;
        let bytes = self.bytes(length.next_multiple_of(4))?;

        let text = bytes
            .get(..length.saturating_sub(1))
            .ok_or(Broken::NotText)?;

        std::str::from_utf8(text).map_err(|_| Broken::NotText)
    }
}

impl Writing {
    fn number(mut self, number: u32) -> Self {
        self.0.extend(number.to_ne_bytes());
        self
    }

    fn part(mut self, part: f32) -> Self {
        self.0.extend(part.to_ne_bytes());
        self
    }

    fn long(mut self, long: u64) -> Self {
        self.0.extend(long.to_ne_bytes());
        self
    }

    fn text(self, text: &str) -> Self {
        let length = text.len() + 1;

        let mut written = self.number(length as u32);

        written.0.extend(text.as_bytes());
        written
            .0
            .resize(written.0.len() + length.next_multiple_of(4) - text.len(), 0);
        written
    }
}

impl Server {
    pub fn granted(
        devices_granted: u32,
        screens: Vec<RemoteScreen>,
        keymap: Option<Keymap>,
    ) -> Self {
        let mut server = Self {
            devices_granted,
            incoming: Vec::new(),
            said: VecDeque::new(),
            waiting_to_be_said: 0,
            objects: HashMap::from([(OF_THE_HANDSHAKE, Object::Handshake)]),
            versions: HashMap::new(),
            is_a_sender: false,
            told: None,
            made: 0,
            serial: 0,
            bound: 0,
            devices: Vec::new(),
            screens,
            keymap,
        };

        server.tells(OF_THE_HANDSHAKE, 0, Writing::default().number(1));
        server
    }

    pub fn next_to_say(&mut self) -> Option<Said> {
        let said = self.said.pop_front()?;

        self.waiting_to_be_said -= said.bytes.len();
        Some(said)
    }

    pub fn puts_back(&mut self, said: Said) {
        self.waiting_to_be_said += said.bytes.len();
        self.said.push_front(said);
    }

    pub fn has_to_say(&self) -> bool {
        !self.said.is_empty()
    }

    pub fn hears(&mut self, bytes: &[u8], meant: &mut Vec<RemoteInput>) -> Result<(), Broken> {
        const LONGEST: u32 = 4096;

        self.incoming.extend_from_slice(bytes);

        let mut heard = 0;

        loop {
            let mut header = Reading(&self.incoming[heard..]);

            if header.0.len() < HEADER {
                break;
            }

            let (object, length, opcode) = (header.long()?, header.number()?, header.number()?);

            if !(HEADER as u32..=LONGEST).contains(&length) {
                return Err(Broken::Length { length });
            }

            let Some(body) = header.0.get(..length as usize - HEADER) else {
                break;
            };
            let body = body.to_vec();

            heard += length as usize;
            self.hears_a_request(object, opcode, Reading(&body), meant)?;

            if self.waiting_to_be_said > 256 * 1024 {
                return Err(Broken::NotReading);
            }
        }

        self.incoming.drain(..heard);
        Ok(())
    }

    pub fn is_told_of_the_desk(
        &mut self,
        screens: Vec<RemoteScreen>,
        keymap: Option<Keymap>,
    ) -> Result<(), Broken> {
        let mut gone = Vec::new();

        if screens != self.screens {
            self.screens = screens;
            gone.extend([Kind::Absolute, Kind::Fingers]);
        }

        let is_another_layout = keymap.as_ref().map(|keymap| &keymap.text)
            != self.keymap.as_ref().map(|keymap| &keymap.text);

        if is_another_layout {
            self.keymap = keymap;
            gone.push(Kind::Keys);
        }

        for kind in &gone {
            self.removes(*kind);
        }

        self.makes_the_devices()
    }

    pub fn says_goodbye(&mut self) {
        if self.made > 0 {
            let told = Writing::default().number(self.serial).number(0).number(0);

            self.tells(FIRST_OF_THE_SERVER, 0, told);
        }
    }

    fn tells(&mut self, object: u64, opcode: u32, body: Writing) {
        self.tells_with(object, opcode, body, None);
    }

    fn tells_with(&mut self, object: u64, opcode: u32, body: Writing, file: Option<OwnedFd>) {
        let length = (HEADER + body.0.len()) as u32;

        let mut bytes = Writing::default()
            .long(object)
            .number(length)
            .number(opcode)
            .0;

        bytes.extend(body.0);
        self.waiting_to_be_said += bytes.len();

        match self.said.back_mut() {
            Some(last) if file.is_none() => last.bytes.extend(bytes),
            _ => self.said.push_back(Said { bytes, file }),
        }
    }

    fn makes(&mut self, object: Object) -> Result<u64, Broken> {
        const MOST_MADE: u64 = 1024;

        if self.made >= MOST_MADE {
            return Err(Broken::TooMuchMade);
        }

        let id = FIRST_OF_THE_SERVER + self.made;

        self.made += 1;
        self.objects.insert(id, object);
        Ok(id)
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    fn version_of(&self, face: Face) -> u32 {
        self.versions.get(&face).copied().unwrap_or(1)
    }

    fn hears_a_request(
        &mut self,
        object: u64,
        opcode: u32,
        mut body: Reading<'_>,
        meant: &mut Vec<RemoteInput>,
    ) -> Result<(), Broken> {
        let Some(&known) = self.objects.get(&object) else {
            return Ok(());
        };

        match known {
            Object::Handshake => self.hears_the_handshake(opcode, body),
            Object::Connection => self.hears_the_connection(opcode, body, meant),
            Object::Seat => self.hears_the_seat(opcode, body, meant),
            Object::Device(kind) => self.hears_a_device(kind, opcode, meant),

            Object::Part(kind, face) => {
                if opcode == 0 {
                    self.releases(object);
                    return Ok(());
                }

                if self.told.is_some() {
                    return Err(Broken::NoSuchRequest { face, opcode });
                }

                let is_granted = self.is_granted(face);
                let input = input_of(face, opcode, &mut body)?;

                match self.device(kind).filter(|device| device.is_emulating) {
                    Some(device) if is_granted => gathers(&mut device.frame, input),
                    _ => Ok(()),
                }
            }
        }
    }

    fn hears_the_handshake(&mut self, opcode: u32, mut body: Reading<'_>) -> Result<(), Broken> {
        match opcode {
            0 | 3 => Ok(()),
            1 => self.finishes_the_handshake(),

            2 => {
                self.is_a_sender = body.number()? == 2;
                Ok(())
            }

            4 => {
                let (name, version) = (body.text()?, body.number()?);

                if let Some((face, offered)) = Face::named(name) {
                    self.versions.insert(face, version.min(offered));
                }

                Ok(())
            }

            opcode => Err(Broken::NoSuchRequest {
                face: Face::Handshake,
                opcode,
            }),
        }
    }

    fn finishes_the_handshake(&mut self) -> Result<(), Broken> {
        let needed = [
            Face::Connection,
            Face::Callback,
            Face::Pingpong,
            Face::Seat,
            Face::Device,
        ];

        if needed.iter().any(|face| !self.versions.contains_key(face)) {
            return Err(Broken::Unfinished);
        }

        match (&self.told, self.is_a_sender) {
            (None, false) => return Err(Broken::NotASender),
            (Some(_), true) => return Err(Broken::NotAReceiver),
            _ => {}
        }

        for (face, name, _) in Face::OFFERED {
            if let Some(&version) = self.versions.get(&face)
                && face != Face::Handshake
            {
                self.tells(
                    OF_THE_HANDSHAKE,
                    1,
                    Writing::default().text(name).number(version),
                );
            }
        }

        let connection = self.makes(Object::Connection)?;
        let serial = self.next_serial();

        self.tells(
            OF_THE_HANDSHAKE,
            2,
            Writing::default()
                .number(serial)
                .long(connection)
                .number(self.version_of(Face::Connection)),
        );
        self.objects.remove(&OF_THE_HANDSHAKE);
        self.offers_a_seat(connection)
    }

    fn offers_a_seat(&mut self, connection: u64) -> Result<(), Broken> {
        let seat = self.makes(Object::Seat)?;
        let version = self.version_of(Face::Seat);

        self.tells(connection, 1, Writing::default().long(seat).number(version));
        self.tells(seat, 1, Writing::default().text("VDE"));

        for (mask, face) in CAPABILITIES {
            if self.versions.contains_key(&face) && self.is_granted(face) {
                self.tells(seat, 2, Writing::default().long(mask).text(face.name()));
            }
        }

        self.tells(seat, 3, Writing::default());
        Ok(())
    }

    fn is_granted(&self, face: Face) -> bool {
        let device = match face {
            Face::Keyboard => Sharing::KEYBOARD,
            Face::Touchscreen => Sharing::TOUCH,
            _ => Sharing::POINTER,
        };

        let is_ever_told =
            self.told.is_none() || !matches!(face, Face::PointerAbsolute | Face::Touchscreen);

        is_ever_told && self.devices_granted & device != 0
    }

    fn hears_the_connection(
        &mut self,
        opcode: u32,
        mut body: Reading<'_>,
        meant: &mut Vec<RemoteInput>,
    ) -> Result<(), Broken> {
        match opcode {
            0 => {
                let callback = body.long()?;

                if !self.objects.contains_key(&callback) {
                    self.tells(callback, 0, Writing::default().long(0));
                }

                Ok(())
            }

            1 => {
                self.objects.clear();
                self.devices.clear();
                meant.push(RemoteInput::LetGo);
                Ok(())
            }

            opcode => Err(Broken::NoSuchRequest {
                face: Face::Connection,
                opcode,
            }),
        }
    }

    fn hears_the_seat(
        &mut self,
        opcode: u32,
        mut body: Reading<'_>,
        meant: &mut Vec<RemoteInput>,
    ) -> Result<(), Broken> {
        match opcode {
            0 => Ok(()),

            1 => {
                let wanted = body.long()?;
                let offered = CAPABILITIES
                    .iter()
                    .filter(|(_, face)| self.versions.contains_key(face) && self.is_granted(*face))
                    .fold(0, |offered, (mask, _)| offered | mask);

                if wanted & !offered != 0 {
                    return Err(Broken::NotOffered);
                }

                if wanted != self.bound {
                    self.bound = wanted;

                    for kind in [Kind::Relative, Kind::Absolute, Kind::Keys, Kind::Fingers] {
                        self.removes(kind);
                    }

                    meant.push(RemoteInput::LetGo);
                }

                self.makes_the_devices()
            }

            opcode => Err(Broken::NoSuchRequest {
                face: Face::Seat,
                opcode,
            }),
        }
    }

    fn hears_a_device(
        &mut self,
        kind: Kind,
        opcode: u32,
        meant: &mut Vec<RemoteInput>,
    ) -> Result<(), Broken> {
        if opcode != 0 && self.told.is_some() {
            return Err(Broken::NoSuchRequest {
                face: Face::Device,
                opcode,
            });
        }

        match opcode {
            0 => {
                self.removes(kind);
                meant.push(RemoteInput::LetGo);
            }

            1 => {
                if let Some(device) = self.device(kind) {
                    device.is_emulating = true;
                }
            }

            2 => {
                if let Some(device) = self.device(kind) {
                    device.is_emulating = false;
                    device.frame.clear();
                    meant.push(RemoteInput::LetGo);
                }
            }

            3 => {
                if let Some(device) = self.device(kind) {
                    let has_fingers = kind == Kind::Fingers && !device.frame.is_empty();

                    meant.append(&mut device.frame);

                    if has_fingers {
                        meant.push(RemoteInput::TouchesTold);
                    }
                }
            }

            opcode => {
                return Err(Broken::NoSuchRequest {
                    face: Face::Device,
                    opcode,
                });
            }
        }

        Ok(())
    }

    fn device(&mut self, kind: Kind) -> Option<&mut Device> {
        self.devices
            .iter_mut()
            .find(|(known, _)| *known == kind)
            .map(|(_, device)| device)
    }

    fn seat(&self) -> Option<u64> {
        self.objects
            .iter()
            .find(|(_, object)| **object == Object::Seat)
            .map(|(id, _)| *id)
    }

    fn releases(&mut self, part: u64) {
        let serial = self.next_serial();

        self.objects.remove(&part);
        self.tells(part, 0, Writing::default().number(serial));

        for (_, device) in &mut self.devices {
            device.parts.retain(|known| *known != part);
        }
    }

    fn removes(&mut self, kind: Kind) {
        let Some(at) = self.devices.iter().position(|(known, _)| *known == kind) else {
            return;
        };
        let (_, device) = self.devices.remove(at);
        let serial = self.next_serial();

        for part in device.parts {
            self.objects.remove(&part);
            self.tells(part, 0, Writing::default().number(serial));
        }

        self.objects.remove(&device.id);
        self.tells(device.id, 0, Writing::default().number(serial));
    }

    fn makes_the_devices(&mut self) -> Result<(), Broken> {
        let Some(seat) = self.seat() else {
            return Ok(());
        };

        for (kind, main, faces) in [
            (
                Kind::Relative,
                POINTER,
                [POINTER, SCROLL, BUTTON].as_slice(),
            ),
            (
                Kind::Absolute,
                POINTER_ABSOLUTE,
                [POINTER_ABSOLUTE, SCROLL, BUTTON].as_slice(),
            ),
            (Kind::Keys, KEYBOARD, [KEYBOARD].as_slice()),
            (Kind::Fingers, TOUCHSCREEN, [TOUCHSCREEN].as_slice()),
        ] {
            let lacks_what_it_needs = match kind {
                Kind::Relative => false,
                Kind::Absolute | Kind::Fingers => self.screens.is_empty(),
                Kind::Keys => self.keymap.is_none(),
            };

            if self.bound & main == 0 || lacks_what_it_needs || self.device(kind).is_some() {
                continue;
            }

            let faces: Vec<Face> = CAPABILITIES
                .iter()
                .filter(|(mask, _)| faces.contains(mask) && self.bound & mask != 0)
                .map(|(_, face)| *face)
                .collect();

            self.makes_a_device(seat, kind, &faces)?;
        }

        Ok(())
    }

    fn makes_a_device(&mut self, seat: u64, kind: Kind, faces: &[Face]) -> Result<(), Broken> {
        const VIRTUAL: u32 = 1;
        const XKB: u32 = 1;

        let id = self.makes(Object::Device(kind))?;
        let version = self.version_of(Face::Device);
        let name = match (kind, self.told.is_some()) {
            (Kind::Relative, false) => "VDE remote pointer",
            (Kind::Relative, true) => "VDE pointer",
            (Kind::Absolute, _) => "VDE remote absolute pointer",
            (Kind::Fingers, _) => "VDE remote touchscreen",
            (Kind::Keys, false) => "VDE remote keyboard",
            (Kind::Keys, true) => "VDE keyboard",
        };

        self.tells(seat, 4, Writing::default().long(id).number(version));
        self.tells(id, 1, Writing::default().text(name));
        self.tells(id, 2, Writing::default().number(VIRTUAL));

        if matches!(kind, Kind::Absolute | Kind::Fingers) {
            for screen in self.screens.clone() {
                if version >= 2 {
                    self.tells(id, 12, Writing::default().text(&screen.name));
                }

                let region = Writing::default()
                    .number(screen.area.origin.x.max(0) as u32)
                    .number(screen.area.origin.y.max(0) as u32)
                    .number(screen.area.size.width.max(0) as u32)
                    .number(screen.area.size.height.max(0) as u32)
                    .part(screen.scale as f32);

                self.tells(id, 4, region);
            }
        }

        let mut parts = Vec::new();

        for face in faces {
            let part = self.makes(Object::Part(kind, *face))?;
            let version = self.version_of(*face);

            self.tells(
                id,
                5,
                Writing::default()
                    .long(part)
                    .text(face.name())
                    .number(version),
            );
            parts.push(part);

            let keymap = self.keymap.as_ref().filter(|_| *face == Face::Keyboard);

            if let Some((file, size)) =
                keymap.and_then(|keymap| Some((keymap.file.try_clone().ok()?, keymap.text.len())))
            {
                self.tells_with(
                    part,
                    1,
                    Writing::default().number(XKB).number(size as u32),
                    Some(file),
                );
            }
        }

        let serial = self.next_serial();

        self.tells(id, 6, Writing::default());
        self.tells(id, 7, Writing::default().number(serial));

        if let Some(sequence) = self.told.as_ref().and_then(telling::Told::sequence) {
            let serial = self.next_serial();

            self.tells(id, 9, Writing::default().number(serial).number(sequence));
        }

        self.devices.push((
            kind,
            Device {
                id,
                parts,
                is_emulating: false,
                frame: Vec::new(),
            },
        ));
        Ok(())
    }
}

fn gathers(frame: &mut Vec<RemoteInput>, input: Option<RemoteInput>) -> Result<(), Broken> {
    const MOST_IN_A_FRAME: usize = 64;

    let Some(input) = input else {
        return Ok(());
    };

    if frame.len() >= MOST_IN_A_FRAME {
        return Err(Broken::FrameTooLong {
            most: MOST_IN_A_FRAME,
        });
    }

    frame.push(input);
    Ok(())
}

fn input_of(
    face: Face,
    opcode: u32,
    body: &mut Reading<'_>,
) -> Result<Option<RemoteInput>, Broken> {
    Ok(Some(match (face, opcode) {
        (Face::Pointer, 1) => RemoteInput::MoveBy {
            dx: body.part()?,
            dy: body.part()?,
        },

        (Face::PointerAbsolute, 1) => RemoteInput::Point {
            x: body.part()?,
            y: body.part()?,
        },

        (Face::Scroll, 1) => RemoteInput::Scroll {
            dx: body.part()?,
            dy: body.part()?,
        },

        (Face::Scroll, 2) => RemoteInput::Notches {
            x: body.whole()?,
            y: body.whole()?,
        },

        (Face::Scroll, 3) => {
            let (_, _, is_called_off) = (body.number()?, body.number()?, body.number()?);

            if is_called_off != 0 {
                return Ok(None);
            }

            RemoteInput::ScrollEnds
        }

        (Face::Button, 1) => RemoteInput::Button {
            code: body.number()?,
            is_pressed: body.number()? == 1,
        },

        (Face::Touchscreen, 1 | 2) => RemoteInput::Touch {
            finger: body.number()?,
            is_new: opcode == 1,
            x: body.part()?,
            y: body.part()?,
        },

        (Face::Touchscreen, 3) => RemoteInput::Lift {
            finger: body.number()?,
        },

        (Face::Keyboard, 1) => RemoteInput::Key {
            code: body.number()?,
            is_pressed: body.number()? == 1,
        },

        _ => return Err(Broken::NoSuchRequest { face, opcode }),
    }))
}

mod telling;

#[cfg(test)]
pub mod tests;
