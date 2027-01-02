use std::{error::Error, fmt, io::Write as _};

use vde_tether::{
    CarryEnded, CodeEnded, Event, Known, Power, PublicKey, TransferId,
    words::{Kind, PlayerCommand, PlayingState, Refusal, StopReason, Word},
};

pub(crate) const POWERS: [(Power, &str); 12] = [
    (Power::SendFiles, "send-files"),
    (Power::OpenLinks, "open-links"),
    (Power::SetClipboard, "set-clipboard"),
    (Power::ShowNotices, "show-notices"),
    (Power::ActOnNotices, "act-on-notices"),
    (Power::ShowPlaying, "show-playing"),
    (Power::ControlPlaying, "control-playing"),
    (Power::ShowBattery, "show-battery"),
    (Power::Ring, "ring"),
    (Power::Steer, "steer"),
    (Power::PauseForCalls, "pause-for-calls"),
    (Power::BrowseFiles, "browse-files"),
];

pub(crate) enum Told<'a> {
    Ready {
        port: u16,
        key: PublicKey,
    },
    Code {
        text: &'a str,
    },
    Known {
        known: &'a Known,
    },
    Sending {
        transfer: TransferId,
    },
    PictureCame {
        picture: vde_tether::PictureId,
        bytes: usize,
    },
    Browsed {
        names: &'a [String],
    },
    ReadText {
        text: &'a str,
    },
    Gone,
    Failed {
        why: &'a dyn Error,
    },
    Happened(&'a Event),
}

struct Hex<'a>(&'a [u8]);

struct Plain<'a>(&'a str);

struct Names<'a, T>(&'a [T]);

struct Button(Option<u32>);

pub(crate) fn say(told: &Told<'_>) {
    let line = told.to_string();

    if line.is_empty() {
        return;
    }

    let mut out = std::io::stdout().lock();

    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub(crate) fn unwritten(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars();

    while let Some(letter) = letters.next() {
        plain.push(match letter {
            '\\' => match letters.next() {
                Some('n') => '\n',
                Some(other) => other,
                None => '\\',
            },
            other => other,
        });
    }

    plain
}

impl fmt::Display for Hex<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

impl fmt::Display for Plain<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.chars().try_for_each(|letter| match letter {
            '\n' => formatter.write_str("\\n"),
            '\\' => formatter.write_str("\\\\"),
            letter if letter.is_control() => formatter.write_str(" "),
            letter => write!(formatter, "{letter}"),
        })
    }
}

impl<T: AsRef<str>> fmt::Display for Names<'_, T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (at, name) in self.0.iter().enumerate() {
            if at > 0 {
                formatter.write_str("/")?;
            }

            Plain(name.as_ref()).fmt(formatter)?;
        }

        Ok(())
    }
}

impl fmt::Display for Button {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .map_or(Ok(()), |button| write!(formatter, " {button}"))
    }
}

const fn when(is_so: bool, word: &str) -> &str {
    if is_so { word } else { "" }
}

const fn way(is_down: bool) -> &'static str {
    if is_down { "down" } else { "up" }
}

impl fmt::Display for Told<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready { port, key } => write!(formatter, "ready {port} {}", Hex(key.bytes())),
            Self::Code { text } => write!(formatter, "code {text}"),
            Self::Known { known } => write!(
                formatter,
                "known {} {}",
                Hex(known.key.bytes()),
                Plain(known.name.as_str())
            ),

            Self::Sending { transfer } => {
                write!(formatter, "sending {}", Hex(transfer.bytes()))
            }

            Self::PictureCame { picture, bytes } => {
                write!(formatter, "picture {} {bytes}", Hex(picture.bytes()))
            }

            Self::Browsed { names } => {
                formatter.write_str("browsed")?;

                for name in *names {
                    write!(formatter, " |{}", Plain(name))?;
                }

                Ok(())
            }

            Self::ReadText { text } => write!(formatter, "read-file {}", Plain(text)),

            Self::Gone => formatter.write_str("gone"),
            Self::Failed { why } => write!(formatter, "failed {}", Plain(&why.to_string())),
            Self::Happened(event) => happened(event, formatter),
        }
    }
}

fn happened(event: &Event, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match event {
        Event::Paired { other } => write!(
            formatter,
            "paired {} {}",
            Hex(other.key.bytes()),
            Plain(other.name.as_str())
        ),
        Event::CodeEnded { why } => write!(
            formatter,
            "code-ended {}",
            match why {
                CodeEnded::Used => "used",
                CodeEnded::TooOld => "too-old",
                CodeEnded::WrongTry => "wrong-try",
                CodeEnded::TakenBack => "taken-back",
            }
        ),
        Event::Near { other, is_fresh } => write!(
            formatter,
            "near {}{}",
            Hex(other.bytes()),
            when(*is_fresh, " fresh")
        ),
        Event::Away { other } => write!(formatter, "away {}", Hex(other.bytes())),
        Event::Met { other } => write!(
            formatter,
            "met {} {} {}",
            Hex(other.key.bytes()),
            kind(other.kind),
            Plain(other.name.as_str())
        ),

        Event::ForgottenBy { other } => {
            write!(formatter, "forgotten-by {}", Hex(other.bytes()))
        }

        Event::Told { word, .. } => told(word, formatter),

        Event::Offered { offer, .. } => {
            let names: Vec<&str> = offer.names.iter().map(|name| name.as_str()).collect();

            write!(
                formatter,
                "offered {} {} {} {}",
                Hex(offer.transfer.bytes()),
                offer.count,
                offer.bytes,
                Names(&names)
            )
        }

        Event::Carried {
            transfer,
            bytes,
            of,
            ..
        } => write!(formatter, "carried {} {bytes} {of}", Hex(transfer.bytes())),

        Event::CarryEnded { transfer, how, .. } => {
            let transfer = Hex(transfer.bytes());

            match how {
                CarryEnded::Sent => write!(formatter, "sent {transfer}"),

                CarryEnded::Arrived { names } => {
                    write!(formatter, "arrived {transfer} {}", Names(names))
                }

                CarryEnded::RefusedByThem { why } => {
                    write!(formatter, "refused {transfer} {}", refusal(*why))
                }

                CarryEnded::StoppedByThem { why } => {
                    write!(formatter, "stopped {transfer} there {}", reason(*why))
                }

                CarryEnded::StoppedHere { why } => {
                    write!(formatter, "stopped {transfer} here {}", reason(*why))
                }
            }
        }

        Event::NotSaved { why } => write!(formatter, "failed {why}"),

        Event::NotPaired { .. } | Event::PictureArrived { .. } | Event::PictureMissed { .. } => {
            Ok(())
        }
    }
}

fn told(word: &Word, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    match word {
        Word::Battery(said) => write!(
            formatter,
            "battery {}{}",
            said.percent,
            when(said.is_charging, " charging")
        ),
        Word::Clip(said) => write!(formatter, "clipboard {}", Plain(said.text.as_str())),
        Word::Link(said) => write!(formatter, "link {}", Plain(said.address.as_str())),
        Word::Ring(said) => formatter.write_str(if said.rings { "ring" } else { "stop-ringing" }),
        Word::Notice(said) => write!(
            formatter,
            "notice {} {}|{}|{}",
            Plain(said.key.as_str()),
            Plain(said.app.as_str()),
            Plain(said.title.as_str()),
            Plain(said.text.as_str())
        ),

        Word::NoticeEnded(said) => {
            write!(formatter, "notice-ended {}", Plain(said.key.as_str()))
        }

        Word::NoticePress(said) => write!(
            formatter,
            "pressed {}{}",
            Plain(said.key.as_str()),
            Button(said.button)
        ),
        Word::NoticeAnswered(said) => write!(
            formatter,
            "answered {} {} {}",
            Plain(said.key.as_str()),
            said.button,
            Plain(said.answer.as_str())
        ),

        Word::NoticePutAway(said) => {
            write!(formatter, "put-away {}", Plain(said.key.as_str()))
        }

        Word::Playing(said) => write!(
            formatter,
            "playing {} {} {}|{}",
            Plain(said.player.as_str()),
            match said.state {
                PlayingState::Plays => "plays",
                PlayingState::Rests => "rests",
                PlayingState::Loads => "loads",
                PlayingState::Unknown => "unknown",
            },
            Plain(said.title.as_str()),
            Plain(said.artist.as_str())
        ),

        Word::PlayingEnded(said) => {
            write!(formatter, "playing-ended {}", Plain(said.player.as_str()))
        }

        Word::PlayerOrder(said) => {
            write!(
                formatter,
                "ordered {} {}",
                Plain(said.player.as_str()),
                command(said.command)
            )?;
            said.value
                .map_or(Ok(()), |value| write!(formatter, " {value}"))
        }

        Word::PointerMove(said) => write!(formatter, "moved {} {}", said.right, said.down),

        Word::PointerButton(said) => {
            write!(formatter, "button {} {}", said.button, way(said.is_down))
        }

        Word::Scroll(said) => write!(
            formatter,
            "scrolled {} {}{}",
            said.right,
            said.down,
            when(said.is_over, " over")
        ),
        Word::KeyPress(said) => write!(formatter, "key {} {}", said.key, way(said.is_down)),
        Word::Typed(said) => write!(formatter, "typed {}", Plain(said.text.as_str())),
        Word::Call(said) => formatter.write_str(if said.is_on { "call on" } else { "call off" }),
        _ => Ok(()),
    }
}

const fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Phone => "phone",
        Kind::Tablet => "tablet",
        Kind::Computer => "computer",
        Kind::Laptop => "laptop",
        Kind::Unknown => "unknown",
    }
}

const fn command(command: PlayerCommand) -> &'static str {
    match command {
        PlayerCommand::PlayOrPause => "play-or-pause",
        PlayerCommand::Play => "play",
        PlayerCommand::Pause => "pause",
        PlayerCommand::Next => "next",
        PlayerCommand::Previous => "previous",
        PlayerCommand::Stop => "stop",
        PlayerCommand::SeekTo => "seek",
        PlayerCommand::SetVolume => "volume",
        PlayerCommand::Unknown => "unknown",
    }
}

const fn refusal(why: Refusal) -> &'static str {
    match why {
        Refusal::ByThePerson => "by-the-person",
        Refusal::NotAllowed => "not-allowed",
        Refusal::NoRoom => "no-room",
        Refusal::TooManyAtOnce => "too-many-at-once",
        Refusal::Unknown => "unknown",
    }
}

const fn reason(why: StopReason) -> &'static str {
    match why {
        StopReason::Refused => "refused",
        StopReason::CalledOff => "called-off",
        StopReason::CannotBeRead => "cannot-be-read",
        StopReason::CannotBeWritten => "cannot-be-written",
        StopReason::Changed => "changed",
        StopReason::Spoilt => "spoilt",
        StopReason::NotAsOffered => "not-as-offered",
        StopReason::Forgotten => "forgotten",
        StopReason::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::{Plain, unwritten};

    #[test]
    fn a_text_stays_on_one_line_and_is_read_back() {
        for text in ["plain", "two\nlines", r"a \n that is none", "żółw\\"] {
            let written = Plain(text).to_string();

            assert!(!written.contains('\n'));
            assert_eq!(unwritten(&written), text);
        }
    }
}
