use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    rc::Rc,
};

use vde_programs::FOLDER;
use vde_toolkit::{Area, Button, Choice, Element, Leaf, Tone, Typing};
use vde_words::{common, numbers};
use vde_work::{Error, NewName, checked_name, parted_name};

use crate::{
    doing::Deed,
    files::{Files, Message},
    seen::Listing,
    words,
};

pub const FIELDS: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Replacing,
    Adding,
    Numbering,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Renames {
    Begin,
    By(By),
    Typed(usize, String),
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flaw {
    Taken,
    TooLong,
    NoName,
}

struct Named {
    path: PathBuf,
    is_a_folder: bool,
    name: OsString,
    flaw: Option<Flaw>,
}

pub struct Renaming {
    by: By,
    typed: [[String; FIELDS]; By::ALL.len()],
    named: Vec<Named>,
    there: HashSet<PathBuf>,
}

impl By {
    const ALL: [Self; 3] = [Self::Replacing, Self::Adding, Self::Numbering];

    fn called(self) -> &'static str {
        match self {
            Self::Replacing => words::renaming_replace(),
            Self::Adding => words::renaming_add(),
            Self::Numbering => words::renaming_number(),
        }
    }

    fn fields(self) -> [&'static str; FIELDS] {
        match self {
            Self::Replacing => [words::renaming_sought(), words::renaming_instead()],
            Self::Adding => [words::renaming_before(), words::renaming_after()],
            Self::Numbering => [words::renaming_called(), words::renaming_first()],
        }
    }
}

impl Named {
    fn was(&self) -> &OsStr {
        self.path.file_name().unwrap_or_default()
    }

    fn is_changed(&self) -> bool {
        self.was() != self.name
    }
}

impl Renaming {
    pub fn of(listing: &Listing) -> Self {
        let folder = &listing.folder;
        let named = listing
            .chosen_entries()
            .map(|entry| {
                let path = folder.path.join(&entry.name);

                Named {
                    name: path.file_name().unwrap_or_default().to_os_string(),
                    is_a_folder: entry.kind == FOLDER,
                    path,
                    flaw: None,
                }
            })
            .collect();

        Self {
            by: By::default(),
            typed: By::ALL.map(|by| match by {
                By::Numbering => [String::new(), numbers().whole(1)],
                By::Replacing | By::Adding => Default::default(),
            }),
            named,
            there: folder
                .entries
                .iter()
                .map(|entry| folder.path.join(&entry.name))
                .collect(),
        }
    }

    pub fn is_by(&mut self, by: By) {
        self.by = by;
        self.name_them();
    }

    pub fn is_typed(&mut self, field: usize, text: String) {
        self.typed[self.by as usize][field] = text;
        self.name_them();
    }

    pub fn is_ready(&self) -> bool {
        self.named.iter().any(Named::is_changed)
            && self.named.iter().all(|named| named.flaw.is_none())
    }

    pub fn names(self) -> Vec<NewName> {
        self.named
            .into_iter()
            .filter(Named::is_changed)
            .map(|named| NewName {
                path: named.path,
                name: named.name,
            })
            .collect()
    }

    fn name_them(&mut self) {
        let [one, other] = &self.typed[self.by as usize];

        const LARGEST: f64 = 1e15;

        let first = numbers()
            .read(other)
            .filter(|first| (0.0..=LARGEST).contains(first) && first.fract() == 0.0)
            .map(|first| first as u64);
        let digits = first.map_or(0, |first| {
            (first + self.named.len().saturating_sub(1) as u64)
                .to_string()
                .len()
        });

        for (place, named) in (0..).zip(&mut self.named) {
            named.name = match self.by {
                By::Replacing => replaced(named.was(), one, other),
                By::Adding => added(named.was(), named.is_a_folder, one, other),
                By::Numbering => first.map_or_else(
                    || named.was().to_os_string(),
                    |first| {
                        let number = format!("{:0digits$}", first + place);

                        numbered(named.was(), named.is_a_folder, one, &number)
                    },
                ),
            };
        }

        self.find_flaws();
    }

    fn find_flaws(&mut self) {
        let mut wanted: HashMap<PathBuf, usize> = HashMap::new();
        let left: HashSet<&PathBuf> = self
            .named
            .iter()
            .filter(|named| named.is_changed())
            .map(|named| &named.path)
            .collect();

        for named in &self.named {
            *wanted
                .entry(named.path.with_file_name(&named.name))
                .or_default() += 1;
        }

        let flaws: Vec<Option<Flaw>> = self
            .named
            .iter()
            .map(|named| {
                let to = named.path.with_file_name(&named.name);

                match checked_name(&named.name) {
                    Err(Error::TooLong { .. }) => Some(Flaw::TooLong),
                    Err(_) => Some(Flaw::NoName),
                    Ok(()) if !named.is_changed() => None,

                    Ok(()) => {
                        let is_there = self.there.contains(&to) && !left.contains(&to);

                        (is_there || wanted[&to] > 1).then_some(Flaw::Taken)
                    }
                }
            })
            .collect();

        for (named, flaw) in self.named.iter_mut().zip(flaws) {
            named.flaw = flaw;
        }
    }

    fn finds_nothing(&self) -> bool {
        let [sought, _] = &self.typed[By::Replacing as usize];

        self.by == By::Replacing
            && !sought.is_empty()
            && !self
                .named
                .iter()
                .any(|named| lies_within(sought, named.was()))
    }

    fn trouble(&self) -> Option<String> {
        let count = |flaw| {
            self.named
                .iter()
                .filter(|named| named.flaw == Some(flaw))
                .count() as u64
        };

        if count(Flaw::NoName) > 0 {
            return Some(words::renaming_no_name().to_owned());
        }

        if count(Flaw::TooLong) > 0 {
            return Some(words::renaming_too_long(count(Flaw::TooLong)));
        }

        (count(Flaw::Taken) > 0).then(|| words::renaming_taken(count(Flaw::Taken)))
    }
}

fn lies_within(sought: &str, name: &OsStr) -> bool {
    name.as_bytes()
        .windows(sought.len())
        .any(|part| part == sought.as_bytes())
}

fn replaced(was: &OsStr, sought: &str, instead: &str) -> OsString {
    let (mut rest, sought) = (was.as_bytes(), sought.as_bytes());

    if sought.is_empty() {
        return was.to_os_string();
    }

    let mut name = Vec::with_capacity(rest.len());

    while let Some(at) = rest.windows(sought.len()).position(|part| part == sought) {
        name.extend_from_slice(&rest[..at]);
        name.extend_from_slice(instead.as_bytes());
        rest = &rest[at + sought.len()..];
    }

    name.extend_from_slice(rest);
    OsString::from_vec(name)
}

fn added(was: &OsStr, is_a_folder: bool, before: &str, after: &str) -> OsString {
    let (stem, ending) = parted_name(was, is_a_folder);

    [OsStr::new(before), stem, OsStr::new(after), ending]
        .into_iter()
        .collect()
}

fn numbered(was: &OsStr, is_a_folder: bool, called: &str, number: &str) -> OsString {
    let (_, ending) = parted_name(was, is_a_folder);
    let between = if called.ends_with(char::is_alphanumeric) {
        " "
    } else {
        ""
    };

    [
        OsStr::new(called),
        OsStr::new(between),
        OsStr::new(number),
        ending,
    ]
    .into_iter()
    .collect()
}

pub fn leaf(files: &Files) -> Option<Leaf<Message>> {
    const SHOWN: usize = 200;
    const TALL: f32 = 260.0;

    let renaming = files.doing.renaming.as_ref()?;
    let says = |said| Message::Do(Deed::NameAll(said));

    let done = renaming.is_ready().then(|| says(Renames::Done));

    let switcher = Element::Switcher(
        By::ALL
            .into_iter()
            .map(|by| Choice {
                text: by.called().to_owned(),
                tone: Tone::Plain,
                means: says(Renames::By(by)),
            })
            .collect(),
        Some(renaming.by as usize),
    );
    let fields = (0..)
        .zip(renaming.by.fields())
        .zip(&renaming.typed[renaming.by as usize])
        .map(|((field, name), text)| {
            Element::close(vec![
                Element::label(name),
                Element::Typing(Typing {
                    key: format!("renaming {:?} {field}", renaming.by),
                    text: text.clone(),
                    unless_typed: String::new(),
                    icon: None,
                    takes_the_keys: field == 0,
                    is_wide: true,
                    selects: None,
                    typed: Rc::new(move |text| {
                        Message::Do(Deed::NameAll(Renames::Typed(field, text)))
                    }),
                    entered: done.clone(),
                }),
            ])
        })
        .collect();
    let mut rows: Vec<Element<Message>> = renaming.named.iter().take(SHOWN).map(row).collect();
    let more = renaming.named.len().saturating_sub(SHOWN);

    if more > 0 {
        rows.push(Element::toned(
            words::clashing_and_more(more as u64),
            Tone::Faint,
        ));
    }

    let mut parts = vec![
        Element::heading(words::renaming_heading(renaming.named.len() as u64)),
        switcher,
        Element::tab_of(
            "ways to rename",
            (renaming.by as usize, format!("{:?}", renaming.by)),
            Element::beside(fields),
        ),
        Element::no_taller_than(TALL, "renaming", Element::close(rows)),
    ];

    parts.push(match renaming.trouble() {
        Some(trouble) => Element::toned(trouble, Tone::Danger),
        None if renaming.finds_nothing() => Element::toned(words::renaming_nowhere(), Tone::Faint),
        None => Element::toned(" ", Tone::Faint),
    });
    parts.push(Element::answers(vec![
        Element::button(common::not_now(), Message::Do(Deed::NotNow)),
        Element::Button(Button {
            text: words::renaming_done().to_owned(),
            icon: None,
            is_main: true,
            means: done,
        }),
    ]));

    Some(Leaf {
        view: Element::column(parts),
        wide: 560.0,
        tallest: 560.0,
    })
}

fn row(named: &Named) -> Element<Message> {
    let tone = match named.flaw {
        Some(_) => Tone::Danger,
        None if named.is_changed() => Tone::Plain,
        None => Tone::Faint,
    };

    let half = |side: &str, name: &OsStr, tone| {
        Element::Area(Box::new(Area::of(
            format!("{side} {}", named.path.display()),
            Element::toned(name.to_string_lossy(), tone),
        )))
    };

    Element::beside(vec![
        half("was", named.was(), Tone::Faint),
        half("is", &named.name, tone),
    ])
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf, sync::Arc};

    use vde_programs::{FOLDER, Mimes};
    use vde_toolkit::Chosen;
    use vde_work::{Entry, Folder};

    use super::{By, Renaming};
    use crate::seen::Listing;

    fn listing(names: &[&str], chosen: usize) -> Listing {
        let entries = names
            .iter()
            .map(|name| {
                let mut entry = Entry::new((*name).into(), None, false, &Mimes::default());

                if name.contains("folder") {
                    entry.kind = FOLDER.to_owned();
                }

                entry
            })
            .collect();

        Listing {
            folder: Arc::new(Folder {
                path: PathBuf::from("/there"),
                entries,
                ..Folder::default()
            }),
            order: Arc::new((0..names.len()).collect()),
            chosen: Arc::new(Chosen::these(0..chosen)),
        }
    }

    fn named(renaming: &Renaming) -> Vec<String> {
        renaming
            .named
            .iter()
            .map(|named| named.name.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn text_is_replaced_wherever_it_stands_in_the_names() {
        let mut renaming = Renaming::of(&listing(&["a-b-c.txt", "none.txt"], 2));

        assert!(!renaming.is_ready());

        renaming.is_typed(0, "-".to_owned());
        renaming.is_typed(1, " ".to_owned());

        assert_eq!(named(&renaming), ["a b c.txt", "none.txt"]);
        assert!(renaming.is_ready());
        assert!(!renaming.finds_nothing());
        assert_eq!(renaming.names().len(), 1);
    }

    #[test]
    fn text_that_stands_in_no_name_is_told() {
        let mut renaming = Renaming::of(&listing(&["DSC.jpg"], 1));

        assert!(!renaming.finds_nothing());

        renaming.is_typed(0, "dsc".to_owned());

        assert!(renaming.finds_nothing());

        renaming.is_by(By::Numbering);

        assert!(!renaming.finds_nothing());
    }

    #[test]
    fn text_is_added_before_and_after_what_a_file_is_called_and_not_after_its_ending() {
        let mut renaming = Renaming::of(&listing(&["a.tar.gz", "folder.d"], 2));

        renaming.is_by(By::Adding);
        renaming.is_typed(0, "x ".to_owned());
        renaming.is_typed(1, " y".to_owned());

        assert_eq!(named(&renaming), ["x a y.tar.gz", "x folder.d y"]);
    }

    #[test]
    fn numbers_are_as_long_as_the_longest_and_keep_the_endings() {
        let mut renaming = Renaming::of(&listing(&["b.jpg", "a.png", "folder"], 3));

        renaming.is_by(By::Numbering);
        renaming.is_typed(0, "Sea".to_owned());

        assert_eq!(named(&renaming), ["Sea 1.jpg", "Sea 2.png", "Sea 3"]);

        renaming.is_typed(0, "sea_".to_owned());
        renaming.is_typed(1, "9".to_owned());

        assert_eq!(named(&renaming), ["sea_09.jpg", "sea_10.png", "sea_11"]);

        renaming.is_typed(1, "x".to_owned());

        assert!(!renaming.is_ready());
    }

    #[test]
    fn a_number_too_large_to_count_on_from_is_not_taken() {
        let mut renaming = Renaming::of(&listing(&["b.jpg", "a.png"], 2));

        renaming.is_by(By::Numbering);
        renaming.is_typed(0, "Sea".to_owned());

        for number in [
            "18446744073709551615",
            "18446744073709551616",
            &"9".repeat(40),
        ] {
            renaming.is_typed(1, number.to_owned());

            assert!(!renaming.is_ready(), "{number}");
        }

        renaming.is_typed(1, "999999999999999".to_owned());

        assert_eq!(
            named(&renaming),
            ["Sea 0999999999999999.jpg", "Sea 1000000000000000.png"]
        );
    }

    #[test]
    fn a_name_that_is_taken_or_none_keeps_all_from_being_done() {
        let mut renaming = Renaming::of(&listing(&["a1", "a2", "b1"], 2));

        renaming.is_typed(0, "a".to_owned());
        renaming.is_typed(1, "b".to_owned());

        assert!(!renaming.is_ready());
        assert!(renaming.trouble().is_some());

        renaming.is_typed(1, "/".to_owned());

        assert!(!renaming.is_ready());

        renaming.is_typed(1, "c".to_owned());

        assert!(renaming.is_ready());
        assert_eq!(renaming.trouble(), None);
    }

    #[test]
    fn names_may_be_passed_on_from_one_to_the_next() {
        let mut renaming = Renaming::of(&listing(&["1", "2", "3"], 3));

        renaming.is_by(By::Numbering);
        renaming.is_typed(1, "2".to_owned());

        assert_eq!(named(&renaming), ["2", "3", "4"]);
        assert!(renaming.is_ready());
    }

    #[test]
    fn letters_that_cannot_be_read_stay_as_they_were() {
        let mut listing = listing(&["a"], 1);

        let folder = Arc::get_mut(&mut listing.folder).unwrap();

        folder.entries[0].name = OsString::from_vec(b"a\xff-b".to_vec());

        let mut renaming = Renaming::of(&listing);

        renaming.is_typed(0, "-".to_owned());

        assert_eq!(
            renaming.names()[0].name,
            OsString::from_vec(b"a\xffb".to_vec())
        );
    }
}
