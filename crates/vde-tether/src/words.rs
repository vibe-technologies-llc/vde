mod browse;
mod files;
mod notices;
mod playing;
mod steering;
mod who;

pub use self::{
    browse::{BrowseRefused, BrowseWanted},
    files::{Arrived, FileOffer, Offering, Refusal, StopReason, Stopped, Taken},
    notices::{Button, Notice, NoticeAnswered, NoticeEnded, NoticePress, NoticePutAway},
    playing::{PlayerCommand, PlayerOrder, Playing, PlayingEnded, PlayingState},
    steering::{KeyPress, PointerButton, PointerMove, Scroll, Typed},
    who::{Kind, Place, Who},
};
use crate::{
    Garbled,
    coding::{Message, Reader, Text, Writer, said},
    keys::PictureId,
    powers::Power,
};

pub const LONGEST_CLIP: usize = 1 << 20;
pub const LARGEST_PICTURE: usize = 512 << 10;
pub const LONGEST_WORD: usize = LONGEST_CLIP + 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasts {
    Always,
    UntilNewer,
    Shortly,
    ForNow,
}

macro_rules! words {
    ($($number:literal $name:ident $lasts:ident $needs:expr),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum Word {
            $($name($name),)*
        }

        impl Word {
            pub(crate) const fn number(&self) -> u64 {
                match self {
                    $(Self::$name(_) => $number,)*
                }
            }

            pub(crate) fn written(&self) -> Vec<u8> {
                let mut out = Writer::default();

                out.plain(self.number());

                match self {
                    $(Self::$name(said) => said.put_into(&mut out),)*
                }

                out.done()
            }

            pub(crate) fn read(bytes: &[u8]) -> Result<Option<Self>, Garbled> {
                let mut reader = Reader::new(bytes);

                Ok(match reader.plain()? {
                    $($number => Some(Self::$name($name::read_from(reader)?)),)*
                    _ => None,
                })
            }

            pub const fn lasts(&self) -> Lasts {
                match self {
                    $(Self::$name(_) => Lasts::$lasts,)*
                }
            }

            pub const fn needs(&self) -> Option<Power> {
                match self {
                    $(Self::$name(_) => $needs,)*
                }
            }
        }

        $(
            impl From<$name> for Word {
                fn from(said: $name) -> Self {
                    Self::$name(said)
                }
            }
        )*
    };
}

words! {
    1 Who UntilNewer None,
    2 Battery UntilNewer Some(Power::ShowBattery),
    3 Clip UntilNewer Some(Power::SetClipboard),
    4 Link Always Some(Power::OpenLinks),
    5 Offering Always None,
    6 Taken Always None,
    7 Stopped Always None,
    8 Notice Always Some(Power::ShowNotices),
    9 NoticeEnded Always Some(Power::ShowNotices),
    10 NoticePress Shortly Some(Power::ActOnNotices),
    11 NoticeAnswered Always Some(Power::ActOnNotices),
    12 NoticePutAway Always Some(Power::ActOnNotices),
    13 PictureWanted Shortly None,
    14 Picture Shortly None,
    15 Playing Always Some(Power::ShowPlaying),
    16 PlayingEnded Always Some(Power::ShowPlaying),
    17 PlayerOrder Shortly Some(Power::ControlPlaying),
    18 Ring Shortly Some(Power::Ring),
    19 PointerMove ForNow Some(Power::Steer),
    20 PointerButton ForNow Some(Power::Steer),
    21 Scroll ForNow Some(Power::Steer),
    22 KeyPress ForNow Some(Power::Steer),
    23 Typed ForNow Some(Power::Steer),
    24 Arrived Always None,
    25 Call UntilNewer Some(Power::PauseForCalls),
    26 BrowseWanted Shortly None,
    27 BrowseRefused Shortly None,
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Battery {
        1 percent: u8,
        2 is_charging: bool,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Clip {
        1 text: Text<LONGEST_CLIP>,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Link {
        1 address: Text<8192>,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Ring {
        1 rings: bool,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Call {
        1 is_on: bool,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PictureWanted {
        1 picture: PictureId,
    }
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Picture {
        1 picture: PictureId,
        2 bytes: crate::coding::Blob<LARGEST_PICTURE>,
    }
}

impl Word {
    pub(crate) fn replaces(&self, older: &Self) -> bool {
        match (self, older) {
            (Self::Notice(new), Self::Notice(old)) => new.key == old.key,
            (Self::Playing(new), Self::Playing(old)) => new.player == old.player,
            _ => self.lasts() == Lasts::UntilNewer && self.number() == older.number(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::net::IpAddr;

    use super::{
        Arrived, Battery, BrowseRefused, BrowseWanted, Button, Call, Clip, FileOffer, KeyPress, Kind,
        Lasts, Link, Notice, NoticeAnswered, NoticeEnded, NoticePress, NoticePutAway, Offering,
        Picture, PictureWanted, Place, PlayerCommand, PlayerOrder, Playing, PlayingEnded,
        PlayingState, PointerButton, PointerMove, Refusal, Ring, Scroll, StopReason, Stopped,
        Taken, Typed, Who, Word,
    };
    use crate::{
        Garbled, PictureId, TransferId,
        coding::{Blob, Few, Text, Writer},
        powers::Powers,
    };

    fn text<const MOST: usize>(text: &str) -> Text<MOST> {
        Text::new(text).unwrap()
    }

    pub(crate) fn notice(key: &str, title: &str) -> Notice {
        Notice {
            key: text(key),
            app: text("Mail"),
            app_id: text("org.example.mail"),
            app_picture: Some(PictureId::new([1; 16])),
            title: text(title),
            text: text("See you at eight?"),
            posted_at_ms: 1_800_000_000_000,
            can_be_put_away: true,
            is_secret: true,
            is_silent: false,
            picture: None,
            buttons: Few::new([
                Button {
                    number: 0,
                    label: text("Reply"),
                    answer_hint: Some(text("Write an answer")),
                },
                Button {
                    number: 1,
                    label: text("Mark as read"),
                    answer_hint: None,
                },
            ])
            .unwrap(),
        }
    }

    pub(crate) fn one_of_each() -> Vec<Word> {
        let transfer = TransferId::new([9; 16]);
        let picture = PictureId::new([4; 16]);

        vec![
            Who {
                name: text("desk"),
                kind: Kind::Computer,
                system: text("VDE"),
                version: text("0.1.0"),
                can: Powers::all(),
                allows: Powers::NONE,
                places: Few::new([Place {
                    address: IpAddr::from([10, 0, 0, 2]),
                    port: 23833,
                }])
                .unwrap(),
            }
            .into(),
            Battery {
                percent: 81,
                is_charging: true,
            }
            .into(),
            Clip {
                text: text("copied ✓"),
            }
            .into(),
            Link {
                address: text("https://example.org/a?b=c"),
            }
            .into(),
            Offering {
                transfer,
                offered_as: FileOffer::Files,
                count: 2,
                bytes: 5_000_000_000,
                names: Few::new([text("a.jpg"), text("b")]).unwrap(),
            }
            .into(),
            Taken { transfer }.into(),
            Stopped {
                transfer,
                why: StopReason::Refused,
                refusal: Some(Refusal::NoRoom),
            }
            .into(),
            notice("0|mail|7", "Ada").into(),
            NoticeEnded {
                key: text("0|mail|7"),
            }
            .into(),
            NoticePress {
                key: text("0|mail|7"),
                button: Some(1),
            }
            .into(),
            NoticeAnswered {
                key: text("0|mail|7"),
                button: 0,
                answer: text("Yes!"),
            }
            .into(),
            NoticePutAway {
                key: text("0|mail|7"),
            }
            .into(),
            PictureWanted { picture }.into(),
            Picture {
                picture,
                bytes: Blob::new([1, 2, 3]).unwrap(),
            }
            .into(),
            Playing {
                player: text("org.example.player"),
                name: text("Player"),
                state: PlayingState::Plays,
                title: text("Song"),
                artist: text("Band"),
                album: text("Album"),
                art: Some(picture),
                position_ms: Some(61_000),
                length_ms: Some(200_000),
                position_age_ms: 15,
                volume_percent: Some(40),
                can: Few::new([PlayerCommand::PlayOrPause, PlayerCommand::Next]).unwrap(),
            }
            .into(),
            PlayingEnded {
                player: text("org.example.player"),
            }
            .into(),
            PlayerOrder {
                player: text("org.example.player"),
                command: PlayerCommand::SeekTo,
                value: Some(90_000),
            }
            .into(),
            Ring { rings: true }.into(),
            PointerMove {
                right: -300,
                down: 4,
            }
            .into(),
            PointerButton {
                button: 1,
                is_down: true,
            }
            .into(),
            Scroll {
                right: 0,
                down: -1200,
                is_over: true,
            }
            .into(),
            KeyPress {
                key: 30,
                is_down: false,
            }
            .into(),
            Typed { text: text("ä") }.into(),
            Arrived { transfer }.into(),
            Call { is_on: true }.into(),
            BrowseWanted { session: 17 }.into(),
            BrowseRefused { session: 17 }.into(),
        ]
    }

    #[test]
    fn every_word_is_read_back_as_it_was_written() {
        let all = one_of_each();
        let numbers: Vec<u64> = all.iter().map(Word::number).collect();

        assert_eq!(numbers, (1..=27).collect::<Vec<u64>>());

        for word in all {
            assert_eq!(Word::read(&word.written()), Ok(Some(word)));
        }
    }

    #[test]
    fn a_word_cut_off_or_spoilt_anywhere_is_an_error_or_another_word_and_never_a_panic() {
        for word in one_of_each() {
            let whole = word.written();

            for length in 0..whole.len() {
                let _ = Word::read(&whole[..length]);
            }

            for at in 0..whole.len() {
                for with in [0x00, 0x01, 0x7f, 0x80, 0xff] {
                    let mut spoilt = whole.clone();

                    spoilt[at] ^= with;

                    if let Ok(Some(other)) = Word::read(&spoilt) {
                        assert_eq!(Word::read(&other.written()), Ok(Some(other)));
                    }
                }
            }
        }
    }

    #[test]
    fn an_unknown_word_and_an_unknown_field_are_passed_over() {
        let mut unknown = Writer::default();

        unknown.plain(9_000);
        unknown.bytes(1, b"from tomorrow");

        assert_eq!(Word::read(&unknown.done()), Ok(None));

        let ring = Word::from(Ring { rings: true });
        let mut longer = ring.written();
        let mut more = Writer::default();

        more.bytes(77, b"from tomorrow");
        more.number(78, 5);
        longer.extend(more.done());

        assert_eq!(Word::read(&longer), Ok(Some(ring)));
        assert_eq!(Word::read(&[]), Err(Garbled::CutOff));
    }

    #[test]
    fn a_choice_that_is_not_known_yet_is_taken_as_another_one() {
        let mut out = Writer::default();

        out.plain(17);
        out.bytes(1, b"player");
        out.number(2, 400);

        let Ok(Some(Word::PlayerOrder(order))) = Word::read(&out.done()) else {
            panic!("an order is read");
        };

        assert_eq!(order.command, PlayerCommand::Unknown);
    }

    #[test]
    fn what_is_written_shortly_after_replaces_only_what_says_the_same_thing() {
        let battery = |percent| {
            Word::from(Battery {
                percent,
                is_charging: false,
            })
        };
        let notice = |key| Word::from(notice(key, "title"));

        assert!(battery(3).replaces(&battery(4)));
        assert!(notice("a").replaces(&notice("a")));
        assert!(!notice("a").replaces(&notice("b")));
        assert!(!battery(3).replaces(&notice("a")));
        assert_eq!(battery(3).lasts(), Lasts::UntilNewer);

        let ring = Word::from(Ring { rings: true });

        assert!(!ring.replaces(&ring));

        let call_on = Word::from(Call { is_on: true });
        let call_off = Word::from(Call { is_on: false });

        assert!(call_off.replaces(&call_on));
        assert_eq!(call_on.lasts(), Lasts::UntilNewer);
    }
}
