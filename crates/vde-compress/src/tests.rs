use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::{Key, KeyEvent, Modifiers, Secret};
use vde_work::{Format, Level, Weighed};

use crate::{
    compress::{Compress, Order, Part, PartSize, Said, Then, Trouble, name_for},
    remembered::Remembered,
};

fn asked() -> Compress {
    Compress::of(
        vec![PathBuf::from("/a/one"), PathBuf::from("/a/two")],
        PathBuf::from("/a"),
        "a".to_owned(),
    )
}

fn told(compress: &mut Compress, all: impl IntoIterator<Item = Said>) -> Then {
    all.into_iter()
        .map(|said| compress.hears(said))
        .last()
        .unwrap()
}

fn order_of(compress: &mut Compress) -> Order {
    match compress.hears(Said::Starts) {
        Then::Starts(order) => order,
        other => panic!("{other:?} in place of an order: {:?}", compress.trouble()),
    }
}

#[test]
fn what_was_chosen_is_what_is_ordered() {
    let mut compress = asked();

    told(
        &mut compress,
        [
            Said::Named("trip".to_owned()),
            Said::As(Format::SevenZip),
            Said::Squeezed(Level::Small),
            Said::Into(PathBuf::from("/b")),
            Said::Typed(Secret::of("words")),
            Said::Again(Secret::of("words")),
            Said::SkipsHidden,
            Said::Adds,
            Said::Adding(" *.tmp ".to_owned()),
            Said::Added,
            Said::Splits(PartSize::Fat),
            Said::BinsTheOriginals,
        ],
    );

    let Order {
        paths,
        into,
        name,
        how,
    } = order_of(&mut compress);

    assert_eq!(paths.len(), 2);
    assert_eq!((into, name), (PathBuf::from("/b"), "trip.7z".into()));
    assert_eq!((how.format, how.level), (Format::SevenZip, Level::Small));
    assert_eq!(how.password.unwrap().reveal(), "words");
    assert!(how.hides_names && how.skips.hidden && how.bins_the_originals);
    assert_eq!(how.skips.named, ["*.tmp"]);
    assert_eq!(how.largest_part, Some(4_000_000_000));
}

#[test]
fn a_format_without_a_password_takes_none_along_and_keeps_it_for_the_next() {
    let mut compress = asked();

    told(
        &mut compress,
        [
            Said::As(Format::Zip),
            Said::Typed(Secret::of("words")),
            Said::As(Format::TarZstd),
        ],
    );

    assert_eq!(compress.trouble(), None);
    assert!(!compress.is_locked() && !compress.hides_names());

    compress.hears(Said::As(Format::Zip));

    assert!(compress.is_locked());
    assert_eq!(compress.trouble(), Some(Trouble::NotRepeated));

    compress.hears(Said::Again(Secret::of("other")));

    assert_eq!(compress.trouble(), Some(Trouble::Differs));

    compress.hears(Said::As(Format::Tar));

    assert!(order_of(&mut compress).how.password.is_none());
}

#[test]
fn nothing_starts_while_something_is_wrong() {
    let mut compress = asked();

    for (name, trouble) in [
        ("", Trouble::NoName),
        ("  ", Trouble::NoName),
        ("a/b", Trouble::NameNotAllowed),
        (&"x".repeat(253), Trouble::NameTooLong),
    ] {
        compress.hears(Said::Named(name.to_owned()));

        assert_eq!(compress.trouble(), Some(trouble), "{name:?}");
        assert!(matches!(compress.hears(Said::Starts), Then::Stays));
    }
}

#[test]
fn only_the_latest_count_is_taken_and_leaving_everything_out_is_said() {
    let mut compress = asked();
    let count = |kept_files| {
        Arc::new(Weighed {
            files: 3,
            kept_files,
            ..Weighed::default()
        })
    };
    let first = compress.counting().number;
    let second = compress.counting().number;

    compress.hears(Said::Counted(first, count(1)));

    assert!(compress.counted.is_none());

    compress.hears(Said::Counted(second, count(0)));

    assert_eq!(compress.trouble(), Some(Trouble::NothingLeft));
}

#[test]
fn a_pattern_is_kept_once_and_can_be_taken_away() {
    let mut compress = asked();

    for _ in 0..2 {
        told(
            &mut compress,
            [Said::Adds, Said::Adding("*.tmp".to_owned()), Said::Added],
        );
    }

    assert_eq!(compress.skips.named, ["*.tmp"]);
    assert!(matches!(compress.hears(Said::Skips(0)), Then::Counts));
    assert!(matches!(compress.hears(Said::Skips(0)), Then::Counts));
    assert!(compress.skips.named.is_empty());
}

#[test]
fn compress_dialog_marks_a_mismatched_password_invalid_and_never_reveals_it() {
    use vde_toolkit::{App, Desk, Element, Offscreen, config::Settings, widgets::Measure};

    struct Dialog(Compress);

    impl App for Dialog {
        type Message = Said;

        fn title(&self) -> String {
            "Compress".to_owned()
        }

        fn dialog(&self) -> Option<vde_toolkit::Dialog<Said>> {
            Some(self.0.dialog(&crate::Art::default(), |said| said))
        }

        fn view(&self) -> Element<Said> {
            Element::Spread
        }

        fn update(&mut self, message: Said, _desk: &mut Desk<Said>) {
            let _ = self.0.hears(message);
        }
    }

    let mut compress = asked();

    told(
        &mut compress,
        [
            Said::As(Format::Zip),
            Said::Turned(Part::Password),
            Said::Typed(Secret::of("S3cr3t-Pass")),
            Said::Again(Secret::of("Wrong-Pass")),
        ],
    );

    let mut window = Offscreen::of(
        Dialog(compress),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(600, 600);

    let root = window.heard();
    let mut nodes = Vec::new();

    root.each(&mut |node| nodes.push(node.clone()));

    let dumped = format!("{root:?}");

    assert!(!dumped.contains("S3cr3t-Pass"));
    assert!(!dumped.contains("Wrong-Pass"));
    assert!(nodes.iter().any(|node| {
        node.role == vde_toolkit::aloud::Role::SecretEntry
            && node.states.has(vde_toolkit::aloud::State::InvalidEntry)
    }));
}

#[test]
fn what_is_remembered_is_the_format_and_the_level_alone() {
    let mut compress = asked();

    told(
        &mut compress,
        [
            Said::As(Format::SevenZip),
            Said::Squeezed(Level::Fast),
            Said::Typed(Secret::of("hunter2")),
            Said::Again(Secret::of("hunter2")),
        ],
    );

    let told = format!("{compress:?}");

    order_of(&mut compress);

    assert!(!told.contains("hunter2"));
    assert!(!format!("{:?}", Remembered::of(Format::Zip, Level::Fast)).contains("hunter2"));
}

#[test]
fn the_parts_are_turned_by_keys_and_escape_first_leaves_the_pattern() {
    let mut compress = asked();
    let turned = |compress: &mut Compress, key| {
        let said = compress
            .typed(&KeyEvent::pressed(key, Modifiers::CONTROL))
            .unwrap();

        compress.hears(said);
        compress.part
    };

    assert_eq!(turned(&mut compress, Key::PageDown), Part::Password);
    assert_eq!(turned(&mut compress, Key::PageDown), Part::Files);
    assert_eq!(turned(&mut compress, Key::PageDown), Part::Archive);
    assert_eq!(turned(&mut compress, Key::PageUp), Part::Files);

    let escape = KeyEvent::pressed(Key::Escape, Modifiers::NONE);

    assert!(compress.typed(&escape).is_none());

    compress.hears(Said::Adds);

    let said = compress.typed(&escape).unwrap();

    compress.hears(said);

    assert!(compress.adding.is_none());
}

#[test]
fn an_archive_is_named_after_what_is_in_it() {
    let into = Path::new("/home/Lisbon spring");
    let of = |paths: &[&str], is_one_file| {
        let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();

        name_for(&paths, into, is_one_file)
    };

    assert_eq!(of(&["/a/Budget.ods"], true), "Budget");
    assert_eq!(of(&["/a/Photos 2.0"], false), "Photos 2.0");
    assert_eq!(of(&["/a/b", "/a/c"], false), "Lisbon spring");
    assert_eq!(name_for(&[], Path::new("/"), false), "Archive");
}

#[test]
fn an_archive_begun_with_nothing_goes_where_the_first_of_its_files_lies_and_is_named_after_it() {
    let mut compress = Compress::of(Vec::new(), PathBuf::from("/home"), "Archive".to_owned());

    assert_eq!(compress.trouble(), Some(Trouble::NothingAdded));

    compress.takes(vec![PathBuf::from("/a/Budget.ods")], true);

    assert_eq!(compress.trouble(), None);
    assert_eq!(compress.folder(), Path::new("/a"));
    assert_eq!(compress.name(), "Budget");

    compress.takes(
        vec![
            PathBuf::from("/b/Notes.txt"),
            PathBuf::from("/a/Budget.ods"),
        ],
        false,
    );

    assert_eq!(compress.sources().len(), 2);
    assert_eq!(compress.folder(), Path::new("/a"));

    compress.leaves(&[PathBuf::from("/a/Budget.ods")]);

    assert_eq!(compress.sources(), [PathBuf::from("/b/Notes.txt")]);
}

#[test]
fn a_name_and_a_folder_that_were_chosen_stay_when_files_are_added() {
    let mut compress = Compress::of(Vec::new(), PathBuf::from("/home"), "Archive".to_owned());

    told(
        &mut compress,
        [
            Said::Named("Garden".to_owned()),
            Said::Into(PathBuf::from("/kept")),
        ],
    );
    compress.takes(vec![PathBuf::from("/a/Budget.ods")], true);

    assert_eq!(compress.name(), "Garden");
    assert_eq!(compress.folder(), Path::new("/kept"));
}

#[test]
fn a_lock_that_is_turned_on_wants_a_password_and_forgets_it_when_it_is_turned_off() {
    let mut compress = asked();

    told(&mut compress, [Said::As(Format::Zip), Said::Locks]);

    assert_eq!(compress.trouble(), Some(Trouble::NoPassword));

    compress.hears(Said::Typed(Secret::of("words")));

    assert_eq!(compress.trouble(), Some(Trouble::NotRepeated));

    compress.hears(Said::Locks);

    assert_eq!(compress.trouble(), None);
    assert!(order_of(&mut compress).how.password.is_none());
}

#[test]
fn compress_dialog_passes_the_window_check() {
    use vde_toolkit::{App, Desk, Element, Offscreen, config::Settings, widgets::Measure};

    struct Dialog(Compress);

    impl App for Dialog {
        type Message = Said;

        fn title(&self) -> String {
            "Compress".to_owned()
        }

        fn dialog(&self) -> Option<vde_toolkit::Dialog<Said>> {
            Some(self.0.dialog(&crate::Art::default(), |said| said))
        }

        fn view(&self) -> Element<Said> {
            Element::Spread
        }

        fn update(&mut self, message: Said, _desk: &mut Desk<Said>) {
            let _ = self.0.hears(message);
        }
    }

    let mut window = Offscreen::of(
        Dialog(asked()),
        &Settings::default(),
        Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(600, 600);
    window.check().assert_clean();
}
