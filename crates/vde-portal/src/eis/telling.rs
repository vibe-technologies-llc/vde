use std::mem;

use vde_wayland::SentElsewhere;

use super::{Face, Keymap, Kind, Object, Server, Writing};

const DEVICE_STARTS: u32 = 9;
const DEVICE_STOPS: u32 = 10;
const DEVICE_FRAMES: u32 = 11;

#[derive(Debug, Default)]
pub struct Told {
    sequence: Option<u32>,
    keys: Vec<u32>,
    buttons: Vec<u32>,
    unframed: Vec<Kind>,
    microseconds: u64,
}

impl Told {
    pub const fn sequence(&self) -> Option<u32> {
        self.sequence
    }
}

impl Server {
    pub fn telling(devices_granted: u32, keymap: Option<Keymap>) -> Self {
        let mut server = Self::granted(devices_granted, Vec::new(), keymap);

        server.told = Some(Told::default());
        server
    }

    pub fn waits_to_be_said(&self) -> usize {
        self.waiting_to_be_said
    }

    pub fn starts_telling(&mut self, sequence: u32) {
        self.stops_telling();

        let Some(told) = &mut self.told else {
            return;
        };

        told.sequence = Some(sequence);

        for id in self.device_ids() {
            let serial = self.next_serial();

            self.tells(
                id,
                DEVICE_STARTS,
                Writing::default().number(serial).number(sequence),
            );
        }
    }

    pub fn stops_telling(&mut self) {
        let Some(told) = self.told.as_mut().filter(|told| told.sequence.is_some()) else {
            return;
        };

        let (keys, buttons) = (mem::take(&mut told.keys), mem::take(&mut told.buttons));
        let microseconds = told.microseconds;

        for code in keys.into_iter().rev() {
            self.tells_the_part(Kind::Keys, Face::Keyboard, 2, pressed(code, false));
        }

        for code in buttons {
            self.tells_the_part(Kind::Relative, Face::Button, 1, pressed(code, false));
        }

        self.frames(microseconds);

        for id in self.device_ids() {
            let serial = self.next_serial();

            self.tells(id, DEVICE_STOPS, Writing::default().number(serial));
        }

        if let Some(told) = &mut self.told {
            told.sequence = None;
        }
    }

    pub fn tells_of(&mut self, sent: SentElsewhere) {
        let Some(told) = self.told.as_mut().filter(|told| told.sequence.is_some()) else {
            return;
        };

        match sent {
            SentElsewhere::Motion { dx, dy } => {
                let body = Writing::default().part(dx as f32).part(dy as f32);

                self.tells_the_part(Kind::Relative, Face::Pointer, 1, body);
            }

            SentElsewhere::Button { code, is_pressed } => {
                told.buttons.retain(|held| *held != code);

                if is_pressed {
                    told.buttons.push(code);
                }

                let body = pressed(code, is_pressed);

                self.tells_the_part(Kind::Relative, Face::Button, 1, body);
            }

            SentElsewhere::Scroll { dx, dy } => {
                let body = Writing::default().part(dx as f32).part(dy as f32);

                self.tells_the_part(Kind::Relative, Face::Scroll, 1, body);
            }

            SentElsewhere::Notches { x, y } => {
                let body = Writing::default()
                    .number(x.cast_unsigned())
                    .number(y.cast_unsigned());

                self.tells_the_part(Kind::Relative, Face::Scroll, 2, body);
            }

            SentElsewhere::ScrollEnds => {
                let body = Writing::default().number(1).number(1).number(0);

                self.tells_the_part(Kind::Relative, Face::Scroll, 3, body);
            }

            SentElsewhere::Key { code, is_pressed } => {
                told.keys.retain(|held| *held != code);

                if is_pressed {
                    told.keys.push(code);
                }

                let body = pressed(code, is_pressed);

                self.tells_the_part(Kind::Keys, Face::Keyboard, 2, body);
            }

            SentElsewhere::Modifiers {
                pressed,
                latched,
                locked,
                group,
            } => {
                let Some(part) = self.part_of(Kind::Keys, Face::Keyboard) else {
                    return;
                };
                let serial = self.next_serial();
                let body = Writing::default()
                    .number(serial)
                    .number(pressed)
                    .number(locked)
                    .number(latched)
                    .number(group);

                self.tells(part, 3, body);
            }

            SentElsewhere::Frame { microseconds } => {
                told.microseconds = microseconds;
                self.frames(microseconds);
            }
        }
    }

    fn device_ids(&self) -> Vec<u64> {
        self.devices.iter().map(|(_, device)| device.id).collect()
    }

    fn part_of(&self, kind: Kind, face: Face) -> Option<u64> {
        let (_, device) = self.devices.iter().find(|(known, _)| *known == kind)?;

        device
            .parts
            .iter()
            .copied()
            .find(|part| self.objects.get(part) == Some(&Object::Part(kind, face)))
    }

    fn tells_the_part(&mut self, kind: Kind, face: Face, opcode: u32, body: Writing) {
        let Some(part) = self.part_of(kind, face) else {
            return;
        };

        self.tells(part, opcode, body);

        if let Some(told) = &mut self.told
            && !told.unframed.contains(&kind)
        {
            told.unframed.push(kind);
        }
    }

    fn frames(&mut self, microseconds: u64) {
        let Some(told) = &mut self.told else {
            return;
        };

        for kind in mem::take(&mut told.unframed) {
            let Some(id) = self.device(kind).map(|device| device.id) else {
                continue;
            };
            let serial = self.next_serial();

            self.tells(
                id,
                DEVICE_FRAMES,
                Writing::default().number(serial).long(microseconds),
            );
        }
    }
}

fn pressed(code: u32, is_pressed: bool) -> Writing {
    Writing::default().number(code).number(is_pressed.into())
}
