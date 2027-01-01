use std::{
    env, fs,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
};

use vde_toolkit::{
    config::Settings,
    wayland::{ForTheReader, Reader},
};

use crate::greeter::{Message, Teller};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    NoScreenReader,
    NoSpeech,
    DidNotStart,
}

#[derive(Clone, Debug)]
pub struct Finds {
    pub program: Option<PathBuf>,
    pub can_speak: bool,
    pub runtime_folder: Option<PathBuf>,
    pub starts_the_sound: fn(),
}

#[derive(Debug, Default)]
pub struct ScreenReader {
    is_on: bool,
    program: Option<Child>,
}

impl Finds {
    fn here() -> Self {
        Self {
            program: vde_programs::screen_reader(),
            can_speak: vde_programs::can_speak(),
            runtime_folder: env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            starts_the_sound,
        }
    }
}

impl ScreenReader {
    pub const fn is_on(&self) -> bool {
        self.is_on
    }

    pub fn turned(&mut self, is_on: bool, finds: &Finds) -> Option<Unread> {
        self.ends();
        self.is_on = is_on;

        if !is_on {
            return None;
        }

        let Some(program) = &finds.program else {
            return Some(Unread::NoScreenReader);
        };

        (finds.starts_the_sound)();

        let may_write_into = finds
            .runtime_folder
            .as_ref()
            .map(|folder| folder.join("orca"));

        if let Some(folder) = &may_write_into
            && let Err(error) = fs::create_dir_all(folder)
        {
            eprintln!("vde-greeter: the screen reader has nowhere to write: {error}");
        }

        let environment: Vec<(&str, PathBuf)> = may_write_into
            .iter()
            .flat_map(|folder| {
                ["XDG_CONFIG_HOME", "XDG_DATA_HOME"].map(|name| (name, folder.clone()))
            })
            .collect();

        match vde_programs::begin_the_screen_reader(program, &environment) {
            Ok(program) => {
                self.program = Some(program);
                (!finds.can_speak).then_some(Unread::NoSpeech)
            }

            Err(error) => {
                eprintln!("vde-greeter: the screen reader did not start: {error}");
                Some(Unread::DidNotStart)
            }
        }
    }

    fn ends(&mut self) {
        if let Some(program) = self.program.take()
            && let Err(error) = vde_programs::end_the_screen_reader(program)
        {
            eprintln!("vde-greeter: the screen reader is not ended: {error}");
        }
    }
}

impl Drop for ScreenReader {
    fn drop(&mut self) {
        self.ends();
    }
}

pub fn heard_for(teller: Teller, is_on: bool) {
    thread::spawn(move || {
        if let Err(error) = hears(&teller, is_on) {
            eprintln!("vde-greeter: no key begins a screen reader: {error}");
        }
    });
}

fn hears(teller: &Teller, is_on: bool) -> vde_toolkit::wayland::Result<()> {
    let mut reader = Reader::taken()?;
    let mut screen_reader = ScreenReader::default();

    if is_on {
        let unread = screen_reader.turned(true, &Finds::here());

        teller.tell(Message::Unread(unread));
    }

    loop {
        for told in reader.wait()? {
            if told != ForTheReader::Asked {
                continue;
            }

            let unread = screen_reader.turned(!screen_reader.is_on(), &Finds::here());

            teller.tell(Message::Unread(unread));
            keeps(screen_reader.is_on());
        }
    }
}

fn keeps(is_on: bool) {
    let kept = Settings::change(|settings| settings.ease.reads_the_screen = is_on);

    if let Err(error) = kept {
        eprintln!("vde-greeter: the screen reader is forgotten at the next start: {error}");
    }
}

fn starts_the_sound() {
    let asked = Command::new("systemctl")
        .args(["--user", "--no-block", "start"])
        .args([
            "pipewire.socket",
            "pipewire-pulse.socket",
            "wireplumber.service",
        ])
        .stdin(Stdio::null())
        .status();

    if let Err(error) = asked {
        eprintln!("vde-greeter: the sound is not started: {error}");
    }
}

#[cfg(test)]
mod tests;
