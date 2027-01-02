use thiserror::Error;
use zeroize::Zeroizing;

use crate::{
    Garbled,
    coding::{Few, Field, Message, Reader, Text, Value, Writer, said},
    keys::{Identity, KEY, NoChance, PublicKey},
    powers::Powers,
    words::{Kind, Place, Who},
};

pub const MOST_OTHERS: usize = 64;
pub const MOST_FORGOTTEN: usize = 32;
pub const MOST_PLACES: usize = 16;

const VERSION: u8 = 1;

#[derive(Debug, Error)]
pub enum NotKept {
    #[error("it was written by a newer version ({version})")]
    ByNewer { version: u8 },
    #[error("it is empty")]
    Empty,
    #[error("it cannot be read: {0}")]
    Garbled(#[from] Garbled),
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Known {
        1 key: PublicKey,
        2 name: Text<64>,
        3 kind: Kind,
        4 system: Text<64>,
        5 version: Text<32>,
        6 may: Powers,
        7 can: Powers,
        8 allows: Powers,
        9 places: Few<Place, MOST_PLACES>,
        10 typed: Few<Text<255>, 8>,
    }
}

#[derive(Clone, Debug)]
pub struct Kept {
    pub identity: Identity,
    pub others: Few<Known, MOST_OTHERS>,
    pub forgotten: Few<PublicKey, MOST_FORGOTTEN>,
    pub port: Option<u16>,
}

said! {
    struct Written {
        1 identity: Identity,
        2 others: Few<Known, MOST_OTHERS>,
        3 forgotten: Few<PublicKey, MOST_FORGOTTEN>,
        4 port: Option<u16>,
    }
}

impl Known {
    pub(crate) fn met(key: PublicKey, name: Text<64>, kind: Kind, may: Powers) -> Self {
        Self {
            key,
            name,
            kind,
            system: Text::default(),
            version: Text::default(),
            may,
            can: Powers::NONE,
            allows: Powers::NONE,
            places: Few::default(),
            typed: Few::default(),
        }
    }

    pub(crate) fn has_introduced_itself(&self) -> bool {
        self.allows != Powers::NONE
            || self.can != Powers::NONE
            || !self.system.as_str().is_empty()
            || !self.version.as_str().is_empty()
    }

    pub(crate) fn said(&mut self, who: &Who) -> bool {
        let before = self.clone();

        self.name = who.name.clone();
        self.kind = who.kind;
        self.system = who.system.clone();
        self.version = who.version.clone();
        self.can = who.can;
        self.allows = who.allows;

        if !who.places.is_empty() {
            let reached = self.places.first().copied();

            self.places = Few::first(
                reached.into_iter().chain(
                    who.places
                        .iter()
                        .copied()
                        .filter(|place| Some(*place) != reached),
                ),
            );
        }

        *self != before
    }

    pub(crate) fn reached_at(&mut self, place: Place) -> bool {
        if self.places.first() == Some(&place) {
            return false;
        }

        self.places = Few::first(
            [place]
                .into_iter()
                .chain(self.places.iter().copied().filter(|one| *one != place)),
        );
        true
    }
}

impl Kept {
    pub fn by_chance() -> Result<Self, NoChance> {
        Ok(Self {
            identity: Identity::by_chance()?,
            others: Few::default(),
            forgotten: Few::default(),
            port: None,
        })
    }

    pub fn written(&self) -> Zeroizing<Vec<u8>> {
        let inside = Zeroizing::new(
            Written {
                identity: self.identity.clone(),
                others: self.others.clone(),
                forgotten: self.forgotten.clone(),
                port: self.port,
            }
            .written(),
        );
        let mut whole = Zeroizing::new(Vec::with_capacity(1 + inside.len()));

        whole.push(VERSION);
        whole.extend_from_slice(&inside);
        whole
    }

    pub fn read(bytes: &[u8]) -> Result<Self, NotKept> {
        let (&version, rest) = bytes.split_first().ok_or(NotKept::Empty)?;

        if version > VERSION {
            return Err(NotKept::ByNewer { version });
        }

        let Written {
            identity,
            others,
            forgotten,
            port,
        } = Written::read_from(Reader::new(rest))?;

        Ok(Self {
            identity,
            others,
            forgotten,
            port,
        })
    }
}

impl Field for Identity {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.bytes(field, self.private());
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        let bytes = value.bytes(field)?;
        let mut private = Zeroizing::new([0; KEY]);

        if bytes.len() != KEY {
            return Err(Garbled::OtherLength {
                field,
                found: bytes.len(),
                expected: KEY,
            });
        }

        private.copy_from_slice(bytes);
        *held = Some(Self::of(private));
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{Kept, Known, NotKept};
    use crate::{
        Garbled, PublicKey,
        coding::{Few, Text, Writer},
        powers::{Power, Powers},
        words::{Kind, Place, Who},
    };

    fn place(last: u8) -> Place {
        Place {
            address: IpAddr::from([10, 0, 0, last]),
            port: 23833,
        }
    }

    fn kept() -> Kept {
        let mut known = Known::met(
            PublicKey::new([5; 32]),
            Text::new("phone").unwrap(),
            Kind::Phone,
            Powers::NONE | Power::Ring,
        );

        known.reached_at(place(2));
        known.typed = Few::new([Text::new("desk.example:4000").unwrap()]).unwrap();

        Kept {
            others: Few::new([known]).unwrap(),
            forgotten: Few::new([PublicKey::new([6; 32])]).unwrap(),
            port: Some(40_000),
            ..Kept::by_chance().unwrap()
        }
    }

    #[test]
    fn what_is_kept_is_read_back_with_the_same_key() {
        let kept = kept();
        let read = Kept::read(&kept.written()).unwrap();

        assert_eq!(read.identity.public(), kept.identity.public());
        assert_eq!(read.others, kept.others);
        assert_eq!(read.forgotten, kept.forgotten);
        assert_eq!(read.port, kept.port);
    }

    #[test]
    fn what_a_later_release_adds_to_this_version_is_passed_over_and_a_newer_version_is_refused() {
        let kept = kept();
        let mut longer = kept.written().to_vec();
        let mut more = Writer::default();

        more.bytes(40, b"added later");
        longer.extend(more.done());

        assert_eq!(Kept::read(&longer).unwrap().others, kept.others);

        longer[0] = 2;

        assert!(matches!(
            Kept::read(&longer),
            Err(NotKept::ByNewer { version: 2 })
        ));
    }

    #[test]
    fn what_the_first_version_wrote_is_read_for_good() {
        let mut first = vec![1, 3, 32];

        first.extend([0x77; 32]);
        first.extend([5, 49, 3, 32]);
        first.extend([0x11; 32]);
        first.extend([5, 1, b'p', 6, 1, 9, 0]);
        first.extend([11, 0, 12, 1, 14, 0, 16]);
        first.push(0);

        let read = Kept::read(&first).unwrap();

        assert_eq!(read.identity.private(), &[0x77; 32]);
        assert_eq!(read.others[0].key, PublicKey::new([0x11; 32]));
        assert_eq!(read.others[0].name.as_str(), "p");
        assert!(read.others[0].may.has(Power::SendFiles));
    }

    #[test]
    fn what_was_cut_off_on_the_disk_is_an_error_and_no_new_identity() {
        let whole = kept().written();

        assert!(matches!(Kept::read(&[]), Err(NotKept::Empty)));

        for length in 1..35 {
            assert!(matches!(
                Kept::read(&whole[..length]),
                Err(NotKept::Garbled(Garbled::CutOff | Garbled::Missing { .. }))
            ));
        }
    }

    #[test]
    fn the_place_that_worked_last_comes_first_and_stays_so_when_the_computer_tells_its_own() {
        let mut known = kept().others[0].clone();

        assert!(known.reached_at(place(3)));
        assert!(!known.reached_at(place(3)));
        assert_eq!(known.places[..], [place(3), place(2)]);

        let who = Who {
            name: known.name.clone(),
            kind: known.kind,
            system: known.system.clone(),
            version: known.version.clone(),
            can: known.can,
            allows: known.allows,
            places: Few::new([place(9), place(3)]).unwrap(),
        };

        assert!(known.said(&who));
        assert!(!known.said(&who));
        assert_eq!(known.places[..], [place(3), place(9)]);
    }
}
