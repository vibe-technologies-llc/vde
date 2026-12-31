use std::{
    io::{self, Seek, SeekFrom, Write},
    time::Duration,
};

use crate::{
    boxed::Bytes,
    track::{NOT_TURNED, Of, Pieces, TICKS_OF_THE_WHOLE},
    units::{heads, with_lengths},
};

const HEAD_OF_A_LARGE_BOX: usize = 16;
const PICTURES: usize = 0;
const SOUND: usize = 1;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the film could not be written")]
    NotWritten {
        #[from]
        source: io::Error,
    },
    #[error("the film does not say how its pictures are written")]
    NoHead,
}

#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    pub width: u16,
    pub height: u16,
    pub head: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct Sound {
    pub channels: u8,
    pub skipped_at_first: u16,
}

struct Last {
    bytes: Vec<u8>,
    at: Duration,
    is_key: bool,
}

pub struct Reel<W> {
    out: W,
    at: u64,
    large_box_at: u64,
    parts: u32,
    tracks: Vec<Pieces>,
    last: Option<Last>,
    told: u64,
    written_until: Duration,
}

impl Sound {
    pub const RATE: u32 = 48_000;
}

impl<W: Write + Seek> Reel<W> {
    pub fn begin(out: W, picture: Picture<'_>, sound: Option<Sound>) -> Result<Self> {
        const TICKS_OF_PICTURES: u32 = 90_000;

        let mut tracks = vec![Pieces::new(
            1,
            Of::Pictures {
                width: picture.width,
                height: picture.height,
            },
            TICKS_OF_PICTURES,
            described(picture)?,
        )];

        tracks.extend(
            sound.map(|sound| Pieces::new(2, Of::Sound, Sound::RATE, described_sound(sound))),
        );

        let mut reel = Self {
            out,
            at: 0,
            large_box_at: 0,
            parts: 0,
            tracks,
            last: None,
            told: 0,
            written_until: Duration::ZERO,
        };
        let kind = Bytes::boxed(*b"ftyp", |into| {
            into.raw(b"isom").long(0x200).raw(b"isomiso6avc1mp41");
        });

        reel.write(&kind.0)?;
        reel.large_box_at = reel.at;

        let room = Bytes::boxed(*b"free", |into| {
            into.nothing(HEAD_OF_A_LARGE_BOX / 2);
        });

        reel.write(&room.0)?;
        reel.write(&reel.told_of_the_whole(true).0)?;
        reel.out.flush()?;
        Ok(reel)
    }

    pub fn picture(&mut self, coded: &[u8], at: Duration, is_key: bool) -> Result<()> {
        const OF_A_PART: Duration = Duration::from_secs(1);

        self.settle(at);
        self.last = Some(Last {
            bytes: with_lengths(coded),
            at,
            is_key,
        });

        if at.saturating_sub(self.written_until) >= OF_A_PART {
            self.write_a_part()?;
            self.written_until = at;
        }

        Ok(())
    }

    pub fn sound(&mut self, coded: &[u8], samples: u32) {
        if let Some(sound) = self.tracks.get_mut(SOUND) {
            sound.takes(coded, samples, true);
        }
    }

    pub fn ends(mut self, at: Duration) -> Result<W> {
        self.settle(at);
        self.write_a_part()?;

        let end = self.at;

        self.write(&self.told_of_the_whole(false).0)?;

        let mut head = Bytes::default();

        head.long(1).raw(b"mdat").longest(end - self.large_box_at);
        self.out.seek(SeekFrom::Start(self.large_box_at))?;
        self.out.write_all(&head.0)?;
        self.out.flush()?;
        Ok(self.out)
    }

    fn settle(&mut self, until: Duration) {
        let Some(last) = self.last.take() else {
            return;
        };
        let pictures = &mut self.tracks[PICTURES];

        let until = pictures.ticks_of(until.max(last.at));
        let lasts = u32::try_from(until.saturating_sub(self.told))
            .unwrap_or(u32::MAX)
            .max(1);

        self.told += u64::from(lasts);
        pictures.takes(&last.bytes, lasts, last.is_key);
    }

    fn write_a_part(&mut self) -> Result<()> {
        const HEAD_OF_A_BOX: usize = 8;

        if self.tracks.iter().all(|track| track.waiting.is_empty()) {
            return Ok(());
        }

        self.parts += 1;

        let told = |data_at: usize| {
            let mut data_at = data_at;

            Bytes::boxed(*b"moof", |into| {
                into.put_whole(*b"mfhd", 0, 0, |into| {
                    into.long(self.parts);
                });

                for track in self.tracks.iter().filter(|track| !track.waiting.is_empty()) {
                    track.told_in_a_part(into, data_at as u32);
                    data_at += track.bytes.len();
                }
            })
        };
        let length = told(0).0.len();

        let mut part = told(length + HEAD_OF_A_BOX);

        part.put(*b"mdat", |into| {
            for track in &self.tracks {
                into.raw(&track.bytes);
            }
        });

        let mut data_at = self.at + (length + HEAD_OF_A_BOX) as u64;

        self.write(&part.0)?;

        for track in &mut self.tracks {
            let length = track.bytes.len() as u64;

            track.is_written(data_at);
            data_at += length;
        }

        self.out.flush()?;
        Ok(())
    }

    fn told_of_the_whole(&self, goes_on: bool) -> Bytes {
        const AS_FAST_AS_IT_WAS: u32 = 0x0001_0000;
        const FULLY_LOUD: u16 = 0x0100;

        let lasts = self
            .tracks
            .iter()
            .map(Pieces::lasts_of_the_whole)
            .max()
            .unwrap_or_default();

        Bytes::boxed(*b"moov", |into| {
            into.put_whole(*b"mvhd", 1, 0, |into| {
                into.longest(0)
                    .longest(0)
                    .long(TICKS_OF_THE_WHOLE)
                    .longest(lasts)
                    .long(AS_FAST_AS_IT_WAS)
                    .short(FULLY_LOUD)
                    .nothing(10);

                for part in NOT_TURNED {
                    into.long(part);
                }

                into.nothing(24).long(self.tracks.len() as u32 + 1);
            });

            for track in &self.tracks {
                track.told(into);
            }

            if goes_on {
                into.put(*b"mvex", |into| {
                    for track in &self.tracks {
                        into.put_whole(*b"trex", 0, 0, |into| {
                            into.long(track.number).long(1).nothing(12);
                        });
                    }
                });
            }
        })
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.at += bytes.len() as u64;
        Ok(())
    }
}

fn described(picture: Picture<'_>) -> Result<Vec<u8>> {
    const DOTS_OF_AN_INCH: u32 = 0x0048_0000;
    const COLOURS: u16 = 24;
    const BT_709: u16 = 1;
    const HIGH_PROFILE: u8 = 100;

    let (sequence, pictures) = heads(picture.head).ok_or(Error::NoHead)?;
    let says_its_samples = sequence[1] >= HIGH_PROFILE;

    Ok(Bytes::boxed(*b"avc1", |into| {
        into.nothing(6)
            .short(1)
            .nothing(16)
            .short(picture.width)
            .short(picture.height)
            .long(DOTS_OF_AN_INCH)
            .long(DOTS_OF_AN_INCH)
            .long(0)
            .short(1)
            .nothing(32)
            .short(COLOURS)
            .short(u16::MAX);
        into.put(*b"avcC", |into| {
            into.byte(1)
                .raw(&sequence[1..4])
                .byte(0xff)
                .byte(0xe1)
                .short(sequence.len() as u16)
                .raw(sequence)
                .byte(1)
                .short(pictures.len() as u16)
                .raw(pictures);

            if says_its_samples {
                into.raw(&[0xfd, 0xf8, 0xf8, 0]);
            }
        });
        into.put(*b"colr", |into| {
            into.raw(b"nclx")
                .short(BT_709)
                .short(BT_709)
                .short(BT_709)
                .byte(0);
        });
    })
    .0)
}

fn described_sound(sound: Sound) -> Vec<u8> {
    const BITS: u16 = 16;

    Bytes::boxed(*b"Opus", |into| {
        into.nothing(6)
            .short(1)
            .nothing(8)
            .short(sound.channels.into())
            .short(BITS)
            .nothing(4)
            .long(Sound::RATE << 16);
        into.put(*b"dOps", |into| {
            into.byte(0)
                .byte(sound.channels)
                .short(sound.skipped_at_first)
                .long(Sound::RATE)
                .short(0)
                .byte(0);
        });
    })
    .0
}

#[cfg(test)]
mod tests {
    use std::{io::Cursor, time::Duration};

    use super::{Error, Picture, Reel, Sound, described};

    const HEAD: [u8; 18] = [
        0, 0, 0, 1, 0x67, 100, 0, 41, 7, 7, 0, 0, 0, 1, 0x68, 1, 2, 3,
    ];
    const A_KEY: [u8; 8] = [0, 0, 0, 1, 0x65, 1, 2, 3];
    const THE_REST: [u8; 6] = [0, 0, 0, 1, 0x41, 9];

    fn begun(sound: Option<Sound>) -> Reel<Cursor<Vec<u8>>> {
        let picture = Picture {
            width: 640,
            height: 360,
            head: &HEAD,
        };

        Reel::begin(Cursor::default(), picture, sound).unwrap()
    }

    fn boxes(mut bytes: &[u8]) -> Vec<(String, &[u8])> {
        let mut all = Vec::new();

        while let [a, b, c, d, kind @ .., _] = bytes
            && kind.len() >= 4
        {
            let told = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
            let (head, length) = if told == 1 {
                let long = bytes[8..16].try_into().unwrap();

                (16, u64::from_be_bytes(long) as usize)
            } else {
                (8, told)
            };

            all.push((
                String::from_utf8_lossy(&kind[..4]).into_owned(),
                &bytes[head..length],
            ));
            bytes = &bytes[length..];
        }

        all
    }

    fn within<'a>(bytes: &'a [u8], path: &[&str]) -> &'a [u8] {
        path.iter().fold(bytes, |bytes, wanted| {
            boxes(bytes)
                .into_iter()
                .find(|(kind, _)| kind == wanted)
                .unwrap()
                .1
        })
    }

    fn filmed(sound: Option<Sound>) -> Vec<u8> {
        let mut reel = begun(sound);

        for second in 0..3 {
            let at = Duration::from_secs(second);

            reel.sound(&[7; 5], 960);
            reel.picture(&A_KEY, at, true).unwrap();
            reel.picture(&THE_REST, at + Duration::from_millis(250), false)
                .unwrap();
        }

        reel.ends(Duration::from_secs(4)).unwrap().into_inner()
    }

    #[test]
    fn a_film_that_ended_is_one_large_box_and_a_table_of_what_lies_in_it() {
        let film = filmed(None);
        let kinds: Vec<_> = boxes(&film).into_iter().map(|(kind, _)| kind).collect();

        assert_eq!(kinds, ["ftyp", "mdat", "moov"]);

        let tables = ["moov", "trak", "mdia", "minf", "stbl"];
        let table = |name| within(&film, &[&tables[..], &[name]].concat());
        let numbers = |name| -> Vec<u32> {
            table(name)[4..]
                .chunks(4)
                .map(|bytes| u32::from_be_bytes(bytes.try_into().unwrap()))
                .collect()
        };

        assert_eq!(numbers("stsz"), [0, 6, 8, 6, 8, 6, 8, 6]);
        assert_eq!(numbers("stss"), [3, 1, 3, 5]);
        assert_eq!(
            numbers("stts"),
            [
                6, 1, 22_500, 1, 67_500, 1, 22_500, 1, 67_500, 1, 22_500, 1, 157_500
            ]
        );

        let first = numbers("co64")[2] as usize;

        assert_eq!(film[first..first + 8], [0, 0, 0, 4, 0x65, 1, 2, 3]);
    }

    #[test]
    fn a_film_that_was_cut_off_is_still_told_part_by_part() {
        let mut reel = begun(None);

        reel.picture(&A_KEY, Duration::ZERO, true).unwrap();
        reel.picture(&THE_REST, Duration::from_secs(1), false)
            .unwrap();

        let film = reel.out.into_inner();
        let kinds: Vec<_> = boxes(&film).into_iter().map(|(kind, _)| kind).collect();

        assert_eq!(kinds, ["ftyp", "free", "moov", "moof", "mdat"]);
        assert_eq!(within(&film, &["mdat"]), [0, 0, 0, 4, 0x65, 1, 2, 3]);
    }

    #[test]
    fn only_a_high_profile_says_how_its_samples_are_kept() {
        let simpler = [
            0, 0, 0, 1, 0x67, 66, 192, 41, 7, 7, 0, 0, 0, 1, 0x68, 1, 2, 3,
        ];
        let told = |head| {
            let picture = Picture {
                width: 2,
                height: 2,
                head,
            };

            described(picture).unwrap().len()
        };

        assert_eq!(told(&HEAD), told(&simpler) + 4);
    }

    #[test]
    fn sound_lies_beside_the_pictures() {
        let film = filmed(Some(Sound {
            channels: 2,
            skipped_at_first: 312,
        }));
        let tracks = boxes(within(&film, &["moov"]))
            .into_iter()
            .filter(|(kind, _)| kind == "trak")
            .count();

        assert_eq!(tracks, 2);
    }

    #[test]
    fn a_film_whose_pictures_do_not_say_how_they_are_written_is_not_begun() {
        let picture = Picture {
            width: 1,
            height: 1,
            head: &[],
        };

        assert!(matches!(
            Reel::begin(Cursor::new(Vec::new()), picture, None),
            Err(Error::NoHead)
        ));
    }
}
