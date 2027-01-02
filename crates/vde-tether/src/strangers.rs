use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant, SystemTime},
};

use crate::{
    Code, Identity, PublicKey, TransferId,
    carry::{Destination, Giving, Item, ItemKind, Landing, Reached, Reading, Source, Taking},
    coding::Few,
    dns::Packet,
    frames::Frame,
    kept::Kept,
    pulse::{Pace, Part},
    sealed::{LONGEST_RECORD, first_record},
    shake::{Answering, Calling, Gate, LONGEST_MESSAGE, PREFACE, Speaks},
    talk::{Next, Talk},
    words::{FileOffer, LONGEST_WORD, Offering, Word},
};

const MOST_HELD: usize = 1 << 20;

pub fn say(bytes: &[u8]) {
    let Some((kind, said)) = bytes.split_first() else {
        return;
    };

    match kind % 8 {
        0 => says_a_code(said),
        1 => says_what_was_kept(said),
        2 => says_a_packet(said),
        3 => knocks(said),
        4 => answers(said),
        5 => talks(said),
        6 => sends_files(said),
        _ => says_a_word(said),
    }
}

fn says_a_code(said: &[u8]) {
    if let Ok(text) = str::from_utf8(said)
        && let Ok(code) = Code::read(text)
    {
        assert_eq!(
            Code::read(&code.text()).map(|again| again.secret),
            Ok(code.secret)
        );
    }
}

fn says_what_was_kept(said: &[u8]) {
    if let Ok(kept) = Kept::read(said) {
        let again = Kept::read(&kept.written()).map(|again| again.written());

        assert_eq!(again.ok(), Some(kept.written()));
    }
}

fn says_a_packet(said: &[u8]) {
    if let Some(packet) = Packet::read(said) {
        let _ = packet.written();
    }
}

fn says_a_word(said: &[u8]) {
    if let Ok(Some(word)) = Word::read(said) {
        assert_eq!(Word::read(&word.written()), Ok(Some(word)));
    }

    if let Ok(frame) = Frame::read(said) {
        let _ = frame.written();
    }
}

fn knocks(said: &[u8]) {
    let Some((preface, rest)) = said.split_first_chunk::<PREFACE>() else {
        return;
    };
    let message = first_record(rest).map_or(rest, |(message, _)| message);
    let computer = Identity::of([5; 32].into());

    let answered = Answering::knocked(&computer, *preface, message, Speaks::HERE, || Gate::Open);

    if let Ok((_, second)) = answered {
        assert!(second.len() <= LONGEST_MESSAGE);
    }
}

fn answers(said: &[u8]) {
    let phone = Identity::of([6; 32].into());
    let computer = PublicKey::new([7; 32]);

    if let Ok((calling, _)) = Calling::begin(&phone, &computer, None, Speaks::HERE) {
        assert!(calling.answered(said).is_err());
    }
}

fn frames(said: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = said;

    std::iter::from_fn(move || {
        let (length, after) = rest.split_first_chunk::<2>()?;

        let length = usize::from(u16::from_le_bytes(*length))
            .min(after.len())
            .min(LONGEST_RECORD);
        let (frame, left) = after.split_at(length);

        rest = left;
        Some(frame)
    })
}

fn talks(said: &[u8]) {
    let now = Instant::now();
    let mut talk = Talk::new(1, Part::Follows, Pace::QUICK, now);

    talk.opened(Part::Follows, Pace::QUICK, now);

    for (count, frame) in frames(said).enumerate() {
        let now = now + Duration::from_millis(count as u64);
        let _ = talk.heard(frame, now);

        assert!(talk.holds() <= LONGEST_WORD);

        for _ in 0..16 {
            if !matches!(talk.next(now), Next::Frame(_)) {
                break;
            }
        }
    }
}

fn sends_files(said: &[u8]) {
    let items = vec![
        Item {
            path: vec!["a".to_owned()],
            kind: ItemKind::File { size: 8 },
            modified: None,
        },
        Item {
            path: vec!["b".to_owned()],
            kind: ItemKind::Folder,
            modified: None,
        },
    ];
    let offer = Offering {
        transfer: TransferId::new([1; 16]),
        offered_as: FileOffer::Files,
        count: items.len() as u32,
        bytes: 8,
        names: Few::default(),
    };
    let mut taking = Taking::new(&offer, Box::new(Nowhere::default()));
    let mut giving = Giving::new(items, Box::new(Nowhere::default()));
    let mut frame = Vec::new();

    if taking.begin().is_err() {
        return;
    }

    for said in frames(said) {
        if taking.heard(said).is_err() {
            break;
        }
    }

    for said in frames(said) {
        let _ = giving.heard(said);

        if giving.next(&mut frame).is_err() {
            break;
        }

        assert!(frame.len() <= LONGEST_RECORD);
    }
}

#[derive(Default)]
struct Nowhere {
    ended: BTreeMap<u32, u64>,
}

struct Held(Vec<u8>);

impl Source for Nowhere {
    fn open(&mut self, _: u32, item: &Item) -> io::Result<Box<dyn Reading>> {
        Ok(Box::new(Held(vec![7; item.size() as usize])))
    }
}

impl Destination for Nowhere {
    fn reached(&mut self) -> io::Result<Reached> {
        Ok(Reached::default())
    }

    fn begin(&mut self, _: u32, _: &Item) -> io::Result<Box<dyn Landing>> {
        Ok(Box::new(Held(Vec::new())))
    }

    fn ended(&mut self, index: u32, item: &Item, _: Box<dyn Landing>) -> io::Result<()> {
        assert!(item.size() <= 8, "no more is taken than was offered");
        assert!(self.ended.insert(index, item.size()).is_none());
        assert!(
            item.modified
                .is_none_or(|time| time >= SystemTime::UNIX_EPOCH)
        );
        Ok(())
    }

    fn finish(&mut self) -> io::Result<Vec<String>> {
        assert_eq!(self.ended.len(), 2, "nothing is whole before it all came");
        Ok(Vec::new())
    }

    fn abandon(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Reading for Held {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        let rest = self.0.get(at as usize..).unwrap_or_default();
        let length = rest.len().min(into.len());

        into[..length].copy_from_slice(&rest[..length]);
        Ok(length)
    }
}

impl Landing for Held {
    fn write_at(&mut self, at: u64, bytes: &[u8]) -> io::Result<()> {
        let end = at as usize + bytes.len();

        assert!(end <= MOST_HELD, "no more is taken than was offered");

        self.0.resize(self.0.len().max(end), 0);
        self.0[at as usize..end].copy_from_slice(bytes);
        Ok(())
    }

    fn cut_to(&mut self, length: u64) -> io::Result<()> {
        self.0.truncate(length as usize);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path};

    use super::say;
    use crate::{
        Code, OneTimeSecret, PublicKey,
        carry::{CarryFrame, Item, ItemKind, Reached},
        coding::{Few, Text},
        dns::{Packet, Question, Wanted},
        frames::{Frame, Greeting},
        kept::Kept,
        shake::{Calling, Speaks},
        words::{StopReason, tests::one_of_each},
    };

    fn framed(frames: &[Vec<u8>]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|frame| {
                let length = (frame.len() as u16).to_le_bytes();

                length.into_iter().chain(frame.iter().copied())
            })
            .collect()
    }

    fn seeds() -> Vec<(&'static str, Vec<u8>)> {
        let computer = crate::Identity::of([5; 32].into());
        let phone = crate::Identity::of([6; 32].into());
        let code = Code {
            computer: computer.public(),
            secret: OneTimeSecret::new([3; 16]),
            port: crate::PORT,
            addresses: Few::first([[10, 0, 0, 2].into()]),
            name: Some(Text::cut("Desk")),
        };
        let kept = Kept {
            identity: phone.clone(),
            others: Few::default(),
            forgotten: Few::first([PublicKey::new([4; 32])]),
            port: Some(crate::PORT),
        };
        let packet = Packet {
            questions: vec![Question {
                name: crate::engine::service(),
                wanted: Wanted::Pointer,
                answers_to_one: true,
            }],
            ..Packet::default()
        };

        let (_, knock) = Calling::begin(&phone, &computer.public(), None, Speaks::HERE).unwrap();
        let (_, pairing) = Calling::begin(
            &phone,
            &computer.public(),
            Some(&OneTimeSecret::new([3; 16])),
            Speaks::HERE,
        )
        .unwrap();
        let greeting = Frame::Greeting(Greeting {
            conversation: 9,
            yours: None,
            taken: 0,
        })
        .written();
        let words: Vec<Vec<u8>> = one_of_each()
            .iter()
            .map(|word| Frame::Word(&word.written()).written())
            .collect();

        let talk = [
            vec![greeting],
            words,
            vec![
                Frame::LongBegins(b"ab").written(),
                Frame::LongGoesOn(b"cd").written(),
                Frame::LongEnds(b"ef").written(),
                Frame::Beat(4).written(),
                Frame::Taken(1).written(),
            ],
        ]
        .concat();
        let file = Item {
            path: vec!["a".to_owned()],
            kind: ItemKind::File { size: 8 },
            modified: None,
        };
        let files = [
            CarryFrame::From(Reached::default()),
            CarryFrame::Begins {
                index: 0,
                item: file,
                from: 0,
            },
            CarryFrame::Piece(&[7; 8]),
            CarryFrame::Ends(*blake3::hash(&[7; 8]).as_bytes()),
            CarryFrame::Begins {
                index: 1,
                item: Item {
                    path: vec!["b".to_owned()],
                    kind: ItemKind::Folder,
                    modified: None,
                },
                from: 0,
            },
            CarryFrame::AllSent,
            CarryFrame::Stop(StopReason::CalledOff),
        ]
        .map(|frame| frame.written());

        let mut seeds = vec![
            ("code", [&[0], code.text().as_bytes()].concat()),
            ("kept", [&[1], &kept.written()[..]].concat()),
            ("packet", [&[2], &packet.written()[..]].concat()),
            ("knock", [&[3], &knock[..]].concat()),
            ("knock-to-pair", [&[3], &pairing[..]].concat()),
            ("answer", [&[4], &[7; 64][..]].concat()),
            ("talk", [&[5], &framed(&talk)[..]].concat()),
            ("files", [&[6], &framed(&files)[..]].concat()),
        ];

        for (name, word) in ["who", "notice", "playing"].into_iter().zip([0, 7, 14]) {
            seeds.push((name, [&[7], &one_of_each()[word].written()[..]].concat()));
        }

        seeds
    }

    #[test]
    fn whatever_a_stranger_says_cut_off_or_spoilt_nothing_panics() {
        for (_, seed) in seeds() {
            for length in 0..=seed.len() {
                say(&seed[..length]);
            }

            for at in 0..seed.len() {
                for spoils in [0x01, 0x80, 0xff] {
                    let mut spoilt = seed.clone();

                    spoilt[at] ^= spoils;
                    say(&spoilt);
                }
            }
        }
    }

    #[test]
    #[ignore = "it writes the seeds of the fuzz target"]
    fn the_seeds_are_written() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/tether");

        fs::create_dir_all(&folder).unwrap();

        for (name, seed) in seeds() {
            fs::write(folder.join(name), seed).unwrap();
        }

        assert!(env::var_os("CARGO_MANIFEST_DIR").is_some());
    }
}
