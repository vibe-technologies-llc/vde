use std::net::{IpAddr, SocketAddr};

use thiserror::Error;
use zeroize::Zeroizing;

use crate::{
    Garbled,
    coding::{Few, Field, Message, Reader, Text, Value, Writer, said},
    keys::{OneTimeSecret, PublicKey},
};

pub const SCHEME: &str = "vde-phone";
const MOST_LETTERS: usize = 512;
const FITS_A_SMALL_PICTURE: usize = 154;
const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub computer: PublicKey,
    pub secret: OneTimeSecret,
    pub port: u16,
    pub addresses: Few<IpAddr, 4>,
    pub name: Option<Text<64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum NotACode {
    #[error("it does not begin with {SCHEME}:")]
    OtherKind,
    #[error("it is longer than a code can be")]
    TooLong,
    #[error("a letter in it belongs to no code")]
    StrangeLetter,
    #[error("it cannot be read: {0}")]
    Garbled(#[from] Garbled),
}

said! {
    struct Inside {
        1 computer: PublicKey,
        2 secret: OneTimeSecret,
        3 port: u16,
        4 addresses: Few<IpAddr, 4>,
        5 name: Option<Text<64>>,
    }
}

impl Code {
    pub fn text(&self) -> Zeroizing<String> {
        let whole = self.spelled(self.name.clone());

        if whole.len() <= FITS_A_SMALL_PICTURE {
            whole
        } else {
            self.spelled(None)
        }
    }

    pub fn read(text: &str) -> Result<Self, NotACode> {
        let text = text.trim();

        if text.len() > MOST_LETTERS {
            return Err(NotACode::TooLong);
        }

        let (scheme, letters) = text.split_once(':').ok_or(NotACode::OtherKind)?;

        if !scheme.eq_ignore_ascii_case(SCHEME) {
            return Err(NotACode::OtherKind);
        }

        let bytes = unspelled(letters).ok_or(NotACode::StrangeLetter)?;

        let Inside {
            computer,
            secret,
            port,
            addresses,
            name,
        } = Inside::read_from(Reader::new(&bytes))?;

        Ok(Self {
            computer,
            secret,
            port,
            addresses,
            name,
        })
    }

    pub fn places(&self) -> impl Iterator<Item = SocketAddr> + '_ {
        self.addresses
            .iter()
            .map(|address| SocketAddr::new(*address, self.port))
    }

    fn spelled(&self, name: Option<Text<64>>) -> Zeroizing<String> {
        let inside = Zeroizing::new(
            Inside {
                computer: self.computer,
                secret: self.secret.clone(),
                port: self.port,
                addresses: self.addresses.clone(),
                name,
            }
            .written(),
        );

        let length = SCHEME.len() + 1 + inside.len().div_ceil(5) * 8;
        let mut text = Zeroizing::new(String::with_capacity(length));

        text.push_str(&SCHEME.to_ascii_uppercase());
        text.push(':');
        spell(&inside, &mut text);
        text
    }
}

impl Field for OneTimeSecret {
    type Held = Option<Self>;

    fn put(&self, field: u32, out: &mut Writer) {
        out.bytes(field, self.bytes());
    }

    fn take(held: &mut Self::Held, field: u32, value: Value<'_>) -> Result<(), Garbled> {
        let mut bytes = None;

        <[u8; Self::LENGTH]>::take(&mut bytes, field, value)?;
        *held = bytes.map(Self::new);
        Ok(())
    }

    fn whole(held: Self::Held, field: u32) -> Result<Self, Garbled> {
        held.ok_or(Garbled::Missing { field })
    }
}

fn spell(bytes: &[u8], text: &mut String) {
    for five in bytes.chunks(5) {
        let mut bits = [0; 8];

        bits[3..3 + five.len()].copy_from_slice(five);

        let bits = u64::from_be_bytes(bits);
        let letters = (five.len() * 8).div_ceil(5);

        for place in 0..letters {
            let at = bits >> (35 - 5 * place) & 31;

            text.push(char::from(LETTERS[at as usize]));
        }
    }
}

fn unspelled(letters: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(letters.len() * 5 / 8));
    let mut bits = 0_u32;
    let mut held = 0;

    for letter in letters.bytes() {
        let letter = letter.to_ascii_uppercase();
        let worth = LETTERS.iter().position(|one| *one == letter)?;

        bits = bits << 5 | worth as u32;
        held += 5;

        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held & 0xff) as u8);
        }

        bits &= 0xff;
    }

    Some(bytes)
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{Code, NotACode};
    use crate::{
        Garbled,
        coding::{Few, Text},
        keys::{OneTimeSecret, PublicKey},
    };

    fn code(addresses: &[IpAddr], name: Option<&str>) -> Code {
        Code {
            computer: PublicKey::new([0xc3; 32]),
            secret: OneTimeSecret::new([0x5a; 16]),
            port: 23833,
            addresses: Few::new(addresses).unwrap(),
            name: name.map(|name| Text::new(name).unwrap()),
        }
    }

    #[test]
    fn a_code_is_read_back_whatever_case_it_is_typed_in() {
        let home = IpAddr::from([192, 168, 1, 20]);
        let wide = IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 7]);

        for code in [
            code(&[], None),
            code(&[home], Some("desk")),
            code(&[home, wide], None),
        ] {
            let text = code.text();

            assert_eq!(Code::read(&text), Ok(code.clone()));
            assert_eq!(Code::read(&text.to_lowercase()), Ok(code.clone()));
            assert_eq!(Code::read(&format!(" {}\n", *text)), Ok(code));
        }
    }

    #[test]
    fn a_code_fits_a_small_picture_and_leaves_the_name_out_sooner_than_grow() {
        let home = IpAddr::from([192, 168, 1, 20]);
        let other = IpAddr::from([10, 0, 0, 20]);
        let wide = IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 7]);

        let usual = code(&[home, other, wide], Some("a computer with a long name"));
        let small = code(&[home], Some("desk"));

        assert!(usual.text().len() <= super::FITS_A_SMALL_PICTURE);
        assert_eq!(Code::read(&usual.text()).unwrap().name, None);
        assert_eq!(Code::read(&small.text()).unwrap().name, small.name);

        assert!(usual.text().bytes().all(|letter| matches!(
            letter,
            b'A'..=b'Z' | b'0'..=b'9' | b':' | b'-'
        )));
    }

    #[test]
    fn what_is_no_code_is_told_from_one_that_was_cut_off() {
        let text = code(&[], None).text();

        assert_eq!(Code::read("https://example.org"), Err(NotACode::OtherKind));
        assert_eq!(Code::read("nothing"), Err(NotACode::OtherKind));
        assert_eq!(Code::read("vde-phone:AB1"), Err(NotACode::StrangeLetter));
        assert_eq!(
            Code::read(&"vde-phone:".repeat(100)),
            Err(NotACode::TooLong)
        );

        for length in 10..text.len() - 1 {
            assert!(
                matches!(
                    Code::read(&text[..length]),
                    Err(NotACode::Garbled(Garbled::CutOff | Garbled::Missing { .. }))
                ),
                "{length}"
            );
        }
    }
}
