use jiff::Timestamp;

use crate::{
    client::{Client, encoded},
    error::{About, Error, Garbled},
    json::{Fields, clean_up_to},
    limits,
    listening::{Listening, Told},
};

const HEADER: usize = 8;
const LONGEST_STAMP: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Out,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub said: Said,
    pub at: Option<Timestamp>,
    pub text: String,
    pub cut: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LogOptions {
    pub since: Option<Timestamp>,
    pub tail: Option<u32>,
    pub follow: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Demux {
    header: [u8; HEADER],
    held: usize,
    said: Option<Said>,
    left: u64,
}

impl Demux {
    pub(crate) fn push(
        &mut self,
        mut bytes: &[u8],
        mut piece: impl FnMut(Said, &[u8], bool) -> bool,
    ) -> Result<bool, Error> {
        while !bytes.is_empty() {
            if self.left == 0 {
                let count = (HEADER - self.held).min(bytes.len());

                self.header[self.held..self.held + count].copy_from_slice(&bytes[..count]);
                self.held += count;
                bytes = &bytes[count..];

                if self.held < HEADER {
                    break;
                }

                let [kind, a, b, c, size @ ..] = self.header;

                if [a, b, c] != [0; 3] {
                    return Err(Error::NotUnderstood(Garbled::Frame));
                }

                self.said = Some(match kind {
                    0 | 1 => Said::Out,
                    2 | 3 => Said::Error,
                    _ => return Err(Error::NotUnderstood(Garbled::Frame)),
                });
                self.left = u64::from(u32::from_be_bytes(size));
                self.held = 0;

                continue;
            }

            let Some(said) = self.said else {
                break;
            };
            let count = bytes
                .len()
                .min(usize::try_from(self.left).unwrap_or(usize::MAX));
            let begins = self.header_is_fresh();

            self.left -= count as u64;

            if !piece(said, &bytes[..count], begins) {
                return Ok(false);
            }

            bytes = &bytes[count..];
        }

        Ok(true)
    }

    fn header_is_fresh(&self) -> bool {
        let [_, _, _, _, size @ ..] = self.header;

        self.left == u64::from(u32::from_be_bytes(size))
    }

    pub(crate) fn is_between_frames(&self) -> bool {
        self.held == 0 && self.left == 0
    }
}

#[derive(Debug, Default)]
struct Partial {
    at: Option<Timestamp>,
    text: Vec<u8>,
    stamp: Option<Vec<u8>>,
    overflowed: bool,
}

#[derive(Debug, Default)]
struct Splitter {
    out: Partial,
    error: Partial,
}

fn stamp_of(word: &[u8]) -> Option<Timestamp> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

impl Partial {
    fn began_a_frame(&mut self) {
        self.stamp = Some(Vec::new());
    }

    fn take(&mut self, said: Said, byte: u8) -> Option<Line> {
        if let Some(mut stamp) = self.stamp.take() {
            if byte == b' ' {
                match stamp_of(&stamp) {
                    Some(at) => {
                        if self.text.is_empty() && !self.overflowed {
                            self.at = Some(at);
                        }

                        return None;
                    }

                    None => {
                        stamp.push(byte);

                        return self.put(said, &stamp);
                    }
                }
            }

            stamp.push(byte);

            if byte == b'\n' || stamp.len() > LONGEST_STAMP {
                return self.put(said, &stamp);
            }

            self.stamp = Some(stamp);

            return None;
        }

        self.put(said, &[byte])
    }

    fn put(&mut self, said: Said, bytes: &[u8]) -> Option<Line> {
        let mut line = None;

        for byte in bytes {
            if *byte == b'\n' {
                let was_cut = self.overflowed;
                let ended = self.ended(said);

                if !was_cut {
                    line = Some(ended);
                }
            } else if !self.overflowed {
                self.text.push(*byte);

                if self.text.len() > limits::LOG_LINE {
                    let mut cut = self.ended(said);

                    cut.cut = true;
                    self.overflowed = true;
                    line = Some(cut);
                }
            }
        }

        line
    }

    fn ended(&mut self, said: Said) -> Line {
        let text = self.text.strip_suffix(b"\r").unwrap_or(&self.text);
        let line = Line {
            said,
            at: self.at.take(),
            text: clean_up_to(&String::from_utf8_lossy(text), limits::LOG_LINE),
            cut: false,
        };

        self.text.clear();
        self.overflowed = false;

        line
    }

    fn rest(&mut self, said: Said) -> Option<Line> {
        if let Some(stamp) = self.stamp.take()
            && stamp_of(&stamp).is_none()
        {
            self.text.extend(stamp);
        }

        (!self.text.is_empty() && !self.overflowed).then(|| self.ended(said))
    }
}

impl Splitter {
    fn push(
        &mut self,
        said: Said,
        bytes: &[u8],
        begins: bool,
        mut heard: impl FnMut(Line) -> bool,
    ) -> bool {
        let partial = match said {
            Said::Out => &mut self.out,
            Said::Error => &mut self.error,
        };

        if begins {
            partial.began_a_frame();
        }

        for byte in bytes {
            if let Some(line) = partial.take(said, *byte)
                && !heard(line)
            {
                return false;
            }
        }

        true
    }

    fn push_terminal(&mut self, bytes: &[u8], mut heard: impl FnMut(Line) -> bool) -> bool {
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            if self.out.text.is_empty() && self.out.stamp.is_none() && !self.out.overflowed {
                self.out.began_a_frame();
            }

            for byte in piece {
                if let Some(line) = self.out.take(Said::Out, *byte)
                    && !heard(line)
                {
                    return false;
                }
            }
        }

        true
    }

    fn rest(&mut self, mut heard: impl FnMut(Line) -> bool) {
        for line in [self.out.rest(Said::Out), self.error.rest(Said::Error)]
            .into_iter()
            .flatten()
        {
            if !heard(line) {
                return;
            }
        }
    }
}

fn query(options: LogOptions) -> String {
    let mut query = format!(
        "stdout=true&stderr=true&timestamps=true&follow={}",
        options.follow
    );

    if let Some(since) = options.since {
        query.push_str(&format!(
            "&since={}.{:09}",
            since.as_second(),
            since.subsec_nanosecond().max(0)
        ));
    }

    let tail = options
        .tail
        .or_else(|| options.since.is_none().then_some(limits::LOG_TAIL));

    if let Some(tail) = tail {
        query.push_str(&format!("&tail={tail}"));
    }

    query
}

impl Client {
    pub fn logs(
        &self,
        container: &str,
        options: LogOptions,
        told: impl FnMut(Told<Line>) -> bool + Send + 'static,
    ) -> Listening {
        let client = self.clone();
        let container = container.to_owned();

        Listening::telling(told, move |ear, tell| {
            let has_terminal = client
                .inspected(&container)?
                .at("Config")
                .flag("Tty")
                .unwrap_or(false);
            let path = format!(
                "/containers/{}/logs?{}",
                encoded(&container),
                query(options)
            );
            let about = About::Container(container.clone());

            let Some(mut answer) = client.streamed(ear, "GET", &path, &about)? else {
                return Ok(());
            };

            let mut demux = Demux::default();
            let mut splitter = Splitter::default();
            let mut room = [0; limits::LOG_LINE];

            loop {
                let read = answer.read(&mut room)?;

                if read == 0 {
                    break;
                }

                let going = if has_terminal {
                    splitter.push_terminal(&room[..read], &mut *tell)
                } else {
                    demux.push(&room[..read], |said, bytes, begins| {
                        splitter.push(said, bytes, begins, &mut *tell)
                    })?
                };

                if !going {
                    return Ok(());
                }
            }

            splitter.rest(&mut *tell);

            if demux.is_between_frames() {
                Ok(())
            } else {
                Err(Error::CutOff)
            }
        })
    }
}
