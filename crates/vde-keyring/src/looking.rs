use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::mpsc::{Sender, channel},
    thread,
};

use vde_core::Picture;
use vde_programs::{Dress, Entry, Shelf, own_icons};
use vde_toolkit::Post;

use crate::{app::Message, model::NOBODY, words};

const SMALL: u32 = 48;
const LARGE: u32 = 128;
const FLATPAK: &str = "flatpak:";
const APP_IMAGE: &str = "appimage:";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub name: String,
    pub small: Option<Picture>,
    pub large: Option<Picture>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Faces {
    known: HashMap<String, Face>,
}

#[derive(Debug)]
struct Look {
    programs: Vec<String>,
    dress: Dress,
}

#[derive(Debug)]
pub struct Looker(Sender<Look>);

impl Faces {
    pub fn learns(&mut self, found: Vec<(String, Face)>) {
        self.known.extend(found);
    }

    pub fn called(&self, program: &str) -> String {
        self.known
            .get(program)
            .map_or_else(|| name_of(program), |face| face.name.clone())
    }

    pub fn small(&self, program: &str) -> Option<&Picture> {
        self.known.get(program)?.small.as_ref()
    }

    pub fn large(&self, program: &str) -> Option<&Picture> {
        self.known.get(program)?.large.as_ref()
    }

    pub fn knows(&self, program: &str) -> bool {
        self.known.contains_key(program)
    }
}

impl Looker {
    pub fn started(post: Post<Message>) -> io::Result<Self> {
        let (looks, sent) = channel::<Look>();

        thread::Builder::new()
            .name("looker".to_owned())
            .spawn(move || {
                let entries = vde_programs::all();
                let mut shelf = Shelf::default();

                post.send(Message::OwnIcons(
                    vde_programs::icon_of(own_icons::KEYRING, &Dress::default(), SMALL),
                    vde_programs::icon_of(own_icons::KEYRING, &Dress::default(), LARGE),
                ));

                for Look { programs, dress } in sent {
                    let icons = shelf.icons(&dress);
                    let found = programs
                        .into_iter()
                        .map(|program| {
                            let entry = entry_of(&entries, &program);
                            let icon = entry.and_then(|entry| entry.icon.as_deref());
                            let face = Face {
                                name: entry
                                    .map_or_else(|| name_of(&program), |entry| entry.name.clone()),
                                small: icon.and_then(|icon| icons.drawn(icon, SMALL)),
                                large: icon.and_then(|icon| icons.drawn(icon, LARGE)),
                            };

                            (program, face)
                        })
                        .collect();

                    post.send(Message::Looked(found));
                }
            })?;

        Ok(Self(looks))
    }

    pub fn looks_up(&self, programs: Vec<String>, dress: Dress) {
        if self.0.send(Look { programs, dress }).is_err() {
            eprintln!("vde-keyring: nobody looks up the programs");
        }
    }
}

fn entry_of<'a>(entries: &'a [Entry], program: &str) -> Option<&'a Entry> {
    if let Some(id) = program.strip_prefix(FLATPAK) {
        vde_programs::of_a_window(entries, id)
    } else if let Some(within) = program.strip_prefix(APP_IMAGE) {
        let (name, _) = within.split_once('/').unwrap_or((within, ""));

        vde_programs::of_a_window(entries, name)
    } else if NOBODY.contains(&program) {
        None
    } else {
        vde_programs::behind(entries, Path::new(program))
    }
}

pub fn name_of(program: &str) -> String {
    let bare = if NOBODY.contains(&program) {
        ""
    } else if let Some(id) = program.strip_prefix(FLATPAK) {
        id.rsplit('.').next().unwrap_or(id)
    } else if let Some(within) = program.strip_prefix(APP_IMAGE) {
        within.split_once('/').map_or(within, |(name, _)| name)
    } else {
        program.rsplit('/').next().unwrap_or(program)
    };
    let mut letters = bare.chars();

    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => words::unknown_program().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::name_of;

    #[test]
    fn a_program_nobody_knows_is_called_by_its_file() {
        for (program, name) in [
            ("/usr/bin/git", "Git"),
            ("flatpak:org.gnome.Geary", "Geary"),
            ("appimage:Cursor/usr/bin/cursor", "Cursor"),
            ("", "Unknown app"),
            ("?", "Unknown app"),
            ("next to us", "Unknown app"),
        ] {
            assert_eq!(name_of(program), name, "{program}");
        }
    }
}
