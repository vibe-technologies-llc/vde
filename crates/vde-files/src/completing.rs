use std::{fs, path::PathBuf, rc::Rc, sync::Arc, thread};

use vde_core::{Chord, Key, KeyEvent, Modifiers};
use vde_shares::Meant;
use vde_toolkit::{
    Area, Desk, Drawn, Element, Heeded, Text, Tone, Way,
    widgets::{Ink, Rect, Size},
};

use crate::{
    files::{Files, Message},
    view,
};

const ROW: f32 = 34.0;

#[derive(Clone, Debug, Default)]
pub struct Below {
    pub folder: PathBuf,
    pub names: Vec<String>,
}

impl Below {
    fn read(folder: PathBuf) -> Self {
        let mut names: Vec<String> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();

        names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        Self { folder, names }
    }
}

impl Files {
    pub fn type_a_path(&mut self, typed: String, desk: &Desk<Message>) {
        let folder = Meant::read(typed.trim())
            .is_none()
            .then(|| self.path_meant_by(begun_in(&typed).0));

        self.typed = Some(typed);
        self.marked_below = None;

        let Some(folder) = folder.filter(|folder| self.below.folder != *folder) else {
            return;
        };
        let post = desk.post();

        self.below = Arc::new(Below {
            folder: folder.clone(),
            names: Vec::new(),
        });
        thread::spawn(move || post.send(Message::KnownBelow(Arc::new(Below::read(folder)))));
    }

    pub fn learn_what_lies_below(&mut self, below: Arc<Below>) {
        if self.below.folder == below.folder {
            self.below = below;
        }
    }

    pub fn could_be_meant(&self) -> Vec<&str> {
        let Some(typed) = self.typed.as_deref() else {
            return Vec::new();
        };
        let (before, begun) = begun_in(typed);
        let sought = begun.to_lowercase();

        if Meant::read(typed.trim()).is_some() || self.path_meant_by(before) != self.below.folder {
            return Vec::new();
        }

        self.below
            .names
            .iter()
            .map(String::as_str)
            .filter(|name| !name.starts_with('.') || begun.starts_with('.'))
            .filter(|name| name.to_lowercase().starts_with(&sought))
            .collect()
    }

    pub fn path_marked(&self) -> Option<PathBuf> {
        let could_be = self.could_be_meant();
        let name = could_be.get(self.marked_below?)?;

        Some(self.below.folder.join(name))
    }

    pub(crate) fn marks_what_could_be_meant(
        &mut self,
        event: &KeyEvent,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        let could_be = self.could_be_meant();

        if could_be.is_empty() || !event.modifiers.without_locks().is_empty() {
            return Heeded::Not;
        }

        let last = could_be.len() - 1;
        let marked = match (event.key, self.marked_below) {
            (Key::Down, None) => Some(0),
            (Key::Down, Some(at)) => (at < last).then_some(at + 1),
            (Key::Up, None) => Some(last),
            (Key::Up, Some(at)) => at.checked_sub(1),
            _ => return Heeded::Not,
        };

        if let Some(name) = marked.and_then(|at| could_be.get(at)) {
            desk.bring_into_view(key_of(name));
        }

        self.marked_below = marked;
        Heeded::Anew
    }

    pub fn complete_what_is_typed(&mut self, desk: &Desk<Message>) {
        let Some(typed) = &self.typed else {
            return;
        };
        let (before, begun) = begun_in(typed);
        let could_be = self.could_be_meant();

        let Some(first) = could_be.first() else {
            return;
        };
        let shared = shared_by(&could_be);

        let marked = self.marked_below.and_then(|at| could_be.get(at));

        let completed = if let Some(marked) = marked {
            format!("{before}{marked}/")
        } else if could_be.len() > 1 && shared.chars().count() > begun.chars().count() {
            format!("{before}{shared}")
        } else {
            format!("{before}{first}/")
        };

        self.type_a_path(completed, desk);
    }
}

pub fn shown(files: &Files) -> Option<Element<Message>> {
    const TALLEST: f32 = 8.5 * ROW;

    let could_be = files.could_be_meant();
    let begun = files.typed.as_deref().map_or("", |typed| begun_in(typed).1);
    let next = files.marked_below.unwrap_or_default();

    let rows: Vec<Element<Message>> = could_be
        .iter()
        .enumerate()
        .map(|(at, name)| {
            let is_marked = files.marked_below == Some(at);

            row(files, name, begun.chars().count(), (is_marked, at == next))
        })
        .collect();

    (!rows.is_empty()).then(|| {
        Element::Low(
            TALLEST,
            "folders to go to".to_owned(),
            Box::new(Element::Several(Way::Flush, rows)),
        )
    })
}

fn row(
    files: &Files,
    name: &str,
    begun: usize,
    (is_marked, is_next): (bool, bool),
) -> Element<Message> {
    const PICTURE: u32 = 16;

    let picture = view::icon(&files.pictures, "folder", PICTURE);
    let completes = is_next.then(|| {
        Element::Text(Text {
            text: Chord::new(Modifiers::NONE, Key::Tab).told(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        })
    });
    let inner = picture
        .map(|picture| Element::Picture(picture, PICTURE as f32))
        .into_iter()
        .chain([with_what_is_begun(name.to_owned(), begun)])
        .chain(completes)
        .collect();

    Element::from(Area {
        least: ROW,
        around: (6.0, 4.0),
        is_chosen: is_marked,
        means: Some(Message::Go(files.below.folder.join(name))),
        ..Area::of(key_of(name), Element::row(inner))
    })
    .spoken(name.to_owned())
}

fn with_what_is_begun(name: String, begun: usize) -> Element<Message> {
    const TALL: f32 = 20.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let end = name
                .char_indices()
                .nth(begun)
                .map_or(name.len(), |(end, _)| end);
            let (typed, rest) = name.split_at(end);
            let wide = on.measure.width_as(Size::Plain, true, typed);
            let left = Rect {
                x: rect.x + wide,
                width: (rect.width - wide).max(0.0),
                ..rect
            };
            let ink = Ink::of(on.wear.text, on.wear.raised);

            on.left(rect, typed, ink.bold());
            on.left(left, rest, ink);
        }),
    })
}

fn key_of(name: &str) -> String {
    format!("folder to go to {name}")
}

fn begun_in(typed: &str) -> (&str, &str) {
    typed.split_at(typed.rfind('/').map_or(0, |place| place + 1))
}

fn shared_by<'a>(names: &[&'a str]) -> &'a str {
    let Some((first, others)) = names.split_first() else {
        return "";
    };

    let is_shared = |end: usize| {
        others.iter().all(|other| {
            let same: Vec<char> = other.chars().flat_map(char::to_lowercase).collect();
            let wanted: Vec<char> = first[..end].chars().flat_map(char::to_lowercase).collect();

            same.starts_with(&wanted)
        })
    };

    first
        .char_indices()
        .map(|(at, letter)| at + letter.len_utf8())
        .take_while(|end| is_shared(*end))
        .last()
        .map_or("", |end| &first[..end])
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::Arc};

    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_toolkit::{App, Desk, Offscreen, config::Settings, widgets::Measure};

    use super::{Below, begun_in, shared_by};
    use crate::files::{Files, Message};

    fn typing(typed: &str, names: &[&str]) -> Files {
        let mut files = Files::new(PathBuf::from("/"));

        files.below = Arc::new(Below {
            folder: PathBuf::from("/srv"),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        });
        files.update(Message::Typed(typed.to_owned()), &mut Desk::default());
        files
    }

    fn completed(typed: &str, names: &[&str]) -> Option<String> {
        let mut files = typing(typed, names);

        files.update(Message::CompleteThePath, &mut Desk::default());
        files.typed
    }

    #[test]
    fn what_was_begun_is_what_comes_after_the_last_slash() {
        assert_eq!(begun_in("/srv/mus"), ("/srv/", "mus"));
        assert_eq!(begun_in("/srv/"), ("/srv/", ""));
        assert_eq!(begun_in("mus"), ("", "mus"));
    }

    #[test]
    fn folders_that_could_be_meant_are_offered_whatever_their_case_and_hidden_ones_once_asked_for()
    {
        let names = [".music", "Music", "museum", "Pictures"];

        assert_eq!(
            typing("/srv/mu", &names).could_be_meant(),
            ["Music", "museum"]
        );
        assert_eq!(typing("/srv/.m", &names).could_be_meant(), [".music"]);
        assert_eq!(typing("/srv/", &names).could_be_meant().len(), 3);
        assert!(typing("smb://srv/mu", &names).could_be_meant().is_empty());
    }

    #[test]
    fn what_is_typed_is_completed_as_far_as_all_agree_and_then_to_the_first() {
        let names = ["Music", "Museum", "Pictures"];

        assert_eq!(completed("/srv/m", &names).unwrap(), "/srv/Mus");
        assert_eq!(completed("/srv/mus", &names).unwrap(), "/srv/Music/");
        assert_eq!(completed("/srv/pi", &names).unwrap(), "/srv/Pictures/");
        assert_eq!(completed("/srv/x", &names).unwrap(), "/srv/x");
    }

    #[test]
    fn tab_completes_the_path_that_is_typed_in_the_bar() {
        let files = typing("/srv/pi", &["Pictures"]);
        let measure = Measure::like(1.0, 8.0, 17.0);

        let mut window = Offscreen::of(files, &Settings::default(), measure);

        window.is_sized(1100, 800);
        window.types(&KeyEvent::pressed(Key::Tab, Modifiers::NONE));

        assert_eq!(window.app_mut().typed.as_deref(), Some("/srv/Pictures/"));
    }

    #[test]
    fn the_arrows_walk_through_the_folders_below_the_path_and_enter_goes_to_the_marked_one() {
        let files = typing("/srv/", &["Music", "Pictures"]);
        let measure = Measure::like(1.0, 8.0, 17.0);

        let mut window = Offscreen::of(files, &Settings::default(), measure);

        window.is_sized(1100, 800);

        for (key, marked) in [
            (Key::Down, Some("/srv/Music")),
            (Key::Down, Some("/srv/Pictures")),
            (Key::Down, None),
            (Key::Up, Some("/srv/Pictures")),
        ] {
            window.types(&KeyEvent::pressed(key, Modifiers::NONE));

            assert_eq!(window.app_mut().path_marked(), marked.map(PathBuf::from));
        }

        window.types(&KeyEvent::pressed(Key::Enter, Modifiers::NONE));

        assert_eq!(window.app_mut().typed, None);
    }

    #[test]
    fn letters_of_more_than_one_byte_are_shared_whole() {
        assert_eq!(shared_by(&["Żółw", "żółty"]), "Żół");
        assert_eq!(shared_by(&[]), "");
    }
}
