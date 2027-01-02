use std::{
    env,
    fs::{self, File},
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::ChildStdin,
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use xtask::{Error, Result};

use crate::{
    headset::{self, Extent, Seen, Viewer},
    vm::{KEYS_SOCKET, Machine, Purpose, SCREEN_SOCKET, SECOND_SCREEN_SOCKET, lines_of},
};

pub const SCREEN: Extent = (1920, 1080);
const PATIENCE: Duration = Duration::from_secs(60);
const STEP_OF_THE_POINTER: Duration = Duration::from_millis(8);
const FURTHEST_PLACE: f64 = 32767.0;

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Open(String),
    Ask(String),
    Tap { keys: Vec<&'static str>, times: u32 },
    Hold(Vec<&'static str>),
    Release(Vec<&'static str>),
    Type(Vec<Vec<&'static str>>),
    Move { to: (f64, f64), within: Duration },
    Press(Button),
    Lift(Button),
    Click { button: Button, times: u32 },
    Wheel { button: Button, times: u32 },
    Wait(Duration),
    Picture(String),
    Film { name: String, pictures: u32 },
    Plug(Extent),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    Side,
    Extra,
}

impl Button {
    fn called(word: &str) -> Option<Self> {
        Some(match word {
            "left" => Self::Left,
            "middle" => Self::Middle,
            "right" => Self::Right,
            "up" => Self::WheelUp,
            "down" => Self::WheelDown,
            "side" => Self::Side,
            "extra" => Self::Extra,
            _ => return None,
        })
    }

    const fn of_the_machine(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
            Self::WheelUp => "wheel-up",
            Self::WheelDown => "wheel-down",
            Self::Side => "side",
            Self::Extra => "extra",
        }
    }
}

impl Act {
    fn read(line: &str) -> Option<Self> {
        let (act, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let words: Vec<&str> = rest.split_whitespace().collect();
        let times = |at: usize| match words.get(at) {
            Some(word) => word.parse().ok(),
            None => Some(1),
        };
        let button = || Button::called(words.first()?);

        Some(match act {
            "open" if !rest.is_empty() => Self::Open(rest.to_owned()),
            "ask" if !rest.is_empty() => Self::Ask(rest.to_owned()),
            "tap" => Self::Tap {
                keys: keys_of(words.first()?)?,
                times: times(1)?,
            },
            "hold" => Self::Hold(keys_of(words.first()?)?),
            "release" => Self::Release(keys_of(words.first()?)?),
            "type" => Self::Type(rest.chars().map(typed).collect::<Option<_>>()?),
            "move" => Self::Move {
                to: (words.first()?.parse().ok()?, words.get(1)?.parse().ok()?),
                within: Duration::from_millis(match words.get(2) {
                    Some(word) => word.parse().ok()?,
                    None => 0,
                }),
            },
            "press" => Self::Press(button()?),
            "lift" => Self::Lift(button()?),
            "click" => Self::Click {
                button: button()?,
                times: times(1)?,
            },
            "wheel" => Self::Wheel {
                button: button()?,
                times: times(1)?,
            },
            "wait" => Self::Wait(Duration::from_millis(rest.parse().ok()?)),
            "picture" => Self::Picture((*words.first()?).to_owned()),
            "film" => Self::Film {
                name: (*words.first()?).to_owned(),
                pictures: words.get(1)?.parse().ok()?,
            },

            "plug" => {
                let (width, height) = rest.split_once('x')?;

                Self::Plug((width.parse().ok()?, height.parse().ok()?))
            }

            "unplug" => Self::Plug(headset::UNPLUGGED),
            _ => return None,
        })
    }
}

fn keys_of(chord: &str) -> Option<Vec<&'static str>> {
    chord.split('+').map(key).collect()
}

fn key(word: &str) -> Option<&'static str> {
    const NAMED: [(&str, &str); 28] = [
        ("super", "meta_l"),
        ("ctrl", "ctrl"),
        ("alt", "alt"),
        ("altgr", "alt_r"),
        ("shift", "shift"),
        ("tab", "tab"),
        ("escape", "esc"),
        ("enter", "ret"),
        ("space", "spc"),
        ("backspace", "backspace"),
        ("delete", "delete"),
        ("home", "home"),
        ("end", "end"),
        ("page-up", "pgup"),
        ("page-down", "pgdn"),
        ("left", "left"),
        ("right", "right"),
        ("up", "up"),
        ("down", "down"),
        ("print", "print"),
        ("menu", "compose"),
        ("`", "grave_accent"),
        ("minus", "minus"),
        ("plus", "equal"),
        (".", "dot"),
        (",", "comma"),
        ("/", "slash"),
        ("caps-lock", "caps_lock"),
    ];
    const AS_WRITTEN: [&str; 48] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r",
        "s", "t", "u", "v", "w", "x", "y", "z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
        "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
    ];

    NAMED
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, key)| *key)
        .or_else(|| AS_WRITTEN.into_iter().find(|key| *key == word))
}

fn typed(letter: char) -> Option<Vec<&'static str>> {
    match letter {
        ' ' => keys_of("space"),
        'A'..='Z' => Some(vec![
            "shift",
            key(&letter.to_ascii_lowercase().to_string())?,
        ]),
        '-' => keys_of("minus"),
        _ => keys_of(&letter.to_string()),
    }
}

struct Hands {
    line: UnixStream,
    answers: BufReader<UnixStream>,
    at: (f64, f64),
}

impl Hands {
    fn on(socket: &Path) -> io::Result<Self> {
        let line = UnixStream::connect(socket)?;
        let answers = BufReader::new(line.try_clone()?);

        let mut hands = Self {
            line,
            answers,
            at: (0.0, 0.0),
        };

        hands.say(r#"{"execute":"qmp_capabilities"}"#)?;
        Ok(hands)
    }

    fn say(&mut self, command: &str) -> io::Result<()> {
        writeln!(self.line, "{command}")?;

        loop {
            let mut answer = String::new();

            if self.answers.read_line(&mut answer)? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }

            if answer.contains(r#""error""#) {
                return Err(io::Error::other(answer));
            }

            if answer.contains(r#""return""#) {
                return Ok(());
            }
        }
    }

    fn sends(&mut self, events: &[String]) -> io::Result<()> {
        self.say(&format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{}]}}}}"#,
            events.join(",")
        ))
    }

    fn keys(&mut self, keys: &[&str], are_down: bool) -> io::Result<()> {
        let told = |key: &&str| {
            format!(
                r#"{{"type":"key","data":{{"down":{are_down},"key":{{"type":"qcode","data":"{key}"}}}}}}"#
            )
        };

        if are_down {
            keys.iter().try_for_each(|key| self.sends(&[told(key)]))
        } else {
            keys.iter()
                .rev()
                .try_for_each(|key| self.sends(&[told(key)]))
        }
    }

    fn taps(&mut self, keys: &[&str]) -> io::Result<()> {
        const HELD_FOR: Duration = Duration::from_millis(30);

        self.keys(keys, true)?;
        thread::sleep(HELD_FOR);
        self.keys(keys, false)
    }

    fn button(&mut self, button: Button, is_down: bool) -> io::Result<()> {
        self.sends(&[format!(
            r#"{{"type":"btn","data":{{"down":{is_down},"button":"{}"}}}}"#,
            button.of_the_machine()
        )])
    }

    fn clicks(&mut self, button: Button, times: u32, apart: Duration) -> io::Result<()> {
        for _ in 0..times {
            self.button(button, true)?;
            thread::sleep(apart / 2);
            self.button(button, false)?;
            thread::sleep(apart / 2);
        }

        Ok(())
    }

    fn points_at(&mut self, (x, y): (f64, f64)) -> io::Result<()> {
        let (width, height) = SCREEN;
        let told = |axis: &str, at: f64, length: u16| {
            let at =
                (at / f64::from(length - 1) * FURTHEST_PLACE).clamp(0.0, FURTHEST_PLACE) as u32;

            format!(r#"{{"type":"abs","data":{{"axis":"{axis}","value":{at}}}}}"#)
        };

        self.at = (x, y);
        self.sends(&[told("x", x, width), told("y", y, height)])
    }

    fn moves(&mut self, to: (f64, f64), within: Duration) -> io::Result<()> {
        let from = self.at;
        let began = Instant::now();

        while began.elapsed() < within {
            let share = began.elapsed().as_secs_f64() / within.as_secs_f64();
            let between = |from: f64, to: f64| (to - from).mul_add(share, from);

            self.points_at((between(from.0, to.0), between(from.1, to.1)))?;
            thread::sleep(STEP_OF_THE_POINTER);
        }

        self.points_at(to)
    }
}

struct Trial {
    machine: Machine,
    hands: Hands,
    lines: Receiver<String>,
    guest: ChildStdin,
    pictures: PathBuf,
    viewer: Option<Viewer>,
    has_a_second_screen: bool,
}

impl Trial {
    fn begun(pictures: PathBuf) -> Result<Self> {
        fs::create_dir_all(&pictures).map_err(|source| Error::Write {
            path: pictures.clone(),
            source,
        })?;

        let mut machine = Machine::started(Purpose::Try)?;

        let lines = lines_of(machine.qemu.0.stdout.take());
        let stopped = || Error::MachineStopped {
            boot_log: machine.boot_log.clone(),
        };
        let guest = machine.qemu.0.stdin.take().ok_or_else(stopped)?;

        if !hears(&lines, "vm: ready") {
            return Err(stopped());
        }

        let hands = Hands::on(&machine.folder.0.join(KEYS_SOCKET))
            .map_err(|source| Error::Keys { source })?;

        Ok(Self {
            machine,
            hands,
            lines,
            guest,
            pictures,
            viewer: None,
            has_a_second_screen: false,
        })
    }

    fn does(&mut self, act: &Act) -> io::Result<()> {
        const BETWEEN_TAPS: Duration = Duration::from_millis(60);
        const BETWEEN_CLICKS: Duration = Duration::from_millis(80);
        const BETWEEN_NOTCHES: Duration = Duration::from_millis(20);

        match act {
            Act::Open(command) => writeln!(self.guest, "open {command}"),

            Act::Ask(command) => {
                writeln!(self.guest, "ask {command}")?;

                if hears(&self.lines, "vm: answered") {
                    Ok(())
                } else {
                    Err(io::ErrorKind::TimedOut.into())
                }
            }

            Act::Tap { keys, times } => (0..*times).try_for_each(|_| {
                self.hands.taps(keys)?;
                thread::sleep(BETWEEN_TAPS);
                Ok(())
            }),

            Act::Hold(keys) => self.hands.keys(keys, true),
            Act::Release(keys) => self.hands.keys(keys, false),
            Act::Type(letters) => letters.iter().try_for_each(|keys| self.hands.taps(keys)),
            Act::Move { to, within } => self.hands.moves(*to, *within),
            Act::Press(button) => self.hands.button(*button, true),
            Act::Lift(button) => self.hands.button(*button, false),
            Act::Click { button, times } => self.hands.clicks(*button, *times, BETWEEN_CLICKS),
            Act::Wheel { button, times } => self.hands.clicks(*button, *times, BETWEEN_NOTCHES),

            Act::Wait(how_long) => {
                thread::sleep(*how_long);
                Ok(())
            }

            Act::Picture(name) => self.pictured(name),

            Act::Film { name, pictures } => {
                let began = Instant::now();

                for at in 0..*pictures {
                    let after = began.elapsed().as_millis();

                    self.pictured(&format!("{name}-{at:02}-{after:04}ms"))?;
                }

                Ok(())
            }

            Act::Plug(extent) => {
                self.has_a_second_screen = *extent != headset::UNPLUGGED;
                headset::turns_into(&self.machine.folder.0.join(SECOND_SCREEN_SOCKET), *extent)
            }
        }
    }

    fn pictured(&mut self, name: &str) -> io::Result<()> {
        let viewer = match &mut self.viewer {
            Some(viewer) => viewer,
            none => none.insert(Viewer::on(&self.machine.folder.0.join(SCREEN_SOCKET))?),
        };
        let mut seen = viewer.sees()?;

        mark(&mut seen, self.hands.at);
        keep(&seen, &self.pictures.join(format!("{name}.png")))?;

        if self.has_a_second_screen {
            let socket = self.machine.folder.0.join(SECOND_SCREEN_SOCKET);
            let seen = Viewer::on(&socket)?.sees()?;

            keep(&seen, &self.pictures.join(format!("{name}-second.png")))?;
        }

        Ok(())
    }
}

fn mark(seen: &mut Seen, (x, y): (f64, f64)) {
    const ARM: i32 = 6;
    const RED: [u8; 3] = [255, 0, 0];

    let (width, height) = (i32::from(seen.extent.0), i32::from(seen.extent.1));
    let (x, y) = (x as i32, y as i32);

    for (x, y) in (-ARM..=ARM).flat_map(|off| [(x + off, y), (x, y + off)]) {
        if (0..width).contains(&x) && (0..height).contains(&y) {
            seen.pixels[(y * width + x) as usize] = RED;
        }
    }
}

fn keep(seen: &Seen, path: &Path) -> io::Result<()> {
    let (width, height) = seen.extent;

    let mut encoder = png::Encoder::new(File::create(path)?, width.into(), height.into());

    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(seen.pixels.as_flattened()))
        .map_err(io::Error::other)
}

fn hears(lines: &Receiver<String>, awaited: &str) -> bool {
    let until = Instant::now() + PATIENCE;

    loop {
        match lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(line) if line.trim_end() == awaited => return true,
            Ok(line) => println!("   {line}"),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
        }
    }
}

pub fn tried(words: &[String]) -> Result<()> {
    const AS_THEY_COME: &str = "-";

    let scenario = words.first().ok_or(Error::NoScenario)?;
    let pictures = words
        .get(1)
        .map_or_else(|| env::temp_dir().join("vde-tried"), PathBuf::from);

    let acts: Box<dyn Iterator<Item = (usize, String)>> = if scenario == AS_THEY_COME {
        Box::new(
            io::stdin()
                .lines()
                .map_while(io::Result::ok)
                .enumerate()
                .map(|(at, line)| (at + 1, line)),
        )
    } else {
        let text = xtask::source::read(Path::new(scenario))?;
        let lines: Vec<(usize, String)> = text
            .lines()
            .enumerate()
            .map(|(at, line)| (at + 1, line.to_owned()))
            .collect();

        for (line, text) in &lines {
            understood(*line, text)?;
        }

        Box::new(lines.into_iter())
    };

    let mut trial = Trial::begun(pictures)?;

    println!("== pictures go to {}", trial.pictures.display());

    for (line, text) in acts {
        let act = match understood(line, &text) {
            Ok(Some(act)) => act,
            Ok(None) => continue,

            Err(error) if scenario == AS_THEY_COME => {
                println!("{error}");
                continue;
            }

            Err(error) => return Err(error),
        };

        while let Ok(said) = trial.lines.try_recv() {
            println!("   {said}");
        }

        println!("{text}");

        trial
            .does(&act)
            .map_err(|source| Error::ActFailed { line, source })?;
    }

    Ok(())
}

fn understood(line: usize, text: &str) -> Result<Option<Act>> {
    if text.trim().is_empty() {
        return Ok(None);
    }

    Act::read(text.trim())
        .map(Some)
        .ok_or_else(|| Error::UnknownAct {
            line,
            text: text.to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Act, Button};

    #[test]
    fn a_scenario_says_what_the_hands_do() {
        assert_eq!(
            Act::read("tap super+left 2"),
            Some(Act::Tap {
                keys: vec!["meta_l", "left"],
                times: 2
            })
        );
        assert_eq!(
            Act::read("move 100 20.5 300"),
            Some(Act::Move {
                to: (100.0, 20.5),
                within: Duration::from_millis(300)
            })
        );
        assert_eq!(
            Act::read("click right"),
            Some(Act::Click {
                button: Button::Right,
                times: 1
            })
        );
        assert_eq!(
            Act::read("type Hi"),
            Some(Act::Type(vec![vec!["shift", "h"], vec!["i"]]))
        );
        assert_eq!(
            Act::read("open vde-files /etc"),
            Some(Act::Open("vde-files /etc".to_owned()))
        );
        assert_eq!(Act::read("plug 1280x720"), Some(Act::Plug((1280, 720))));
    }

    #[test]
    fn what_no_hand_can_do_is_refused() {
        for line in [
            "",
            "tap",
            "tap super+nothing",
            "move 1",
            "move 1 x",
            "click thumb",
            "wait long",
            "dance",
            "plug 1280",
        ] {
            assert_eq!(Act::read(line), None, "{line}");
        }
    }
}
