use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    path::{Path, PathBuf},
};

use vde_core::Secret;
use vde_packing::{
    LeftOut, Limits, Owner, Packing, Reading, Top, Watching, made_at, name_without_ending,
};

use crate::{
    copying::{
        Going, LONGEST_NAME, checked_name, gone, is_there, moved_past_no_links, numbered_names,
        part_in,
    },
    error::{Error, Result},
    words,
    work::How,
};

#[derive(Debug)]
pub struct Made {
    pub paths: Vec<PathBuf>,
    pub left_out: Vec<PathBuf>,
}

impl Watching for Going {
    fn expect(&self, bytes: u64) {
        self.expect(bytes);
    }

    fn advance(&self, bytes: u64) {
        self.advance(bytes);
    }

    fn at(&self, name: &OsStr) {
        self.at(name);
    }

    fn is_stopped(&self) -> bool {
        self.is_stopped()
    }
}

pub fn unpacked(
    archive: &Path,
    (into, folder): (&Path, &Path),
    password: Option<&Secret>,
    owner: Option<Owner>,
    going: &Going,
) -> Result<Made> {
    let name = archive.file_name().unwrap_or_default();
    let part = part_in(folder);
    let reading = Reading {
        owner,
        password,
        limits: Limits::default(),
        watching: going,
    };

    going.at(name);

    let unpacked = vde_packing::unpack(archive, &part, &reading)
        .map_err(|error| Error::packing(error, into))?;
    let (from, wanted) = match &unpacked.top {
        Top::One(top) => (part.join(top), top.clone()),
        Top::Several => (part.clone(), name_without_ending(name)),
    };

    let put = put_where_free(&from, folder, &wanted);

    if put.is_err() || matches!(unpacked.top, Top::One(_)) {
        let _ = gone(&part);
    }

    Ok(Made {
        paths: vec![into.join(put?)],
        left_out: names_of(unpacked.left_out),
    })
}

pub fn packed(
    paths: &[PathBuf],
    (into, folder): (&Path, &Path),
    name: &OsStr,
    how: &How,
    owner: Option<Owner>,
    watching: &dyn Watching,
) -> Result<Made> {
    checked_name(name)?;

    let part = part_in(folder);
    let packing = Packing {
        format: how.format,
        level: how.level,
        password: how.password.as_ref(),
        hides_names: how.hides_names,
        skips: Some(&how.skips),
        largest_part: how.largest_part,
        owner,
        watching,
    };

    let left_out = vde_packing::pack_with(paths, &part, &packing)
        .map_err(|error| Error::packing(error, into))?;

    let made = made_at(&part);
    let is_readable = if how.bins_the_originals {
        proved(&made, how, watching).map_err(|error| Error::packing(error, into))
    } else {
        Ok(())
    };

    let put = is_readable.and_then(|()| put_all_where_free(&made, folder, name));

    if put.is_err() {
        for part in &made {
            let _ = gone(part);
        }
    }

    Ok(Made {
        paths: put?.into_iter().map(|name| into.join(name)).collect(),
        left_out: names_of(left_out),
    })
}

fn names_of(left_out: Vec<LeftOut>) -> Vec<PathBuf> {
    left_out.into_iter().map(|left_out| left_out.name).collect()
}

fn proved(made: &[PathBuf], how: &How, watching: &dyn Watching) -> vde_packing::Result<()> {
    let Some(first) = made.first() else {
        return Ok(());
    };

    for part in made {
        File::open(part)
            .and_then(|file| file.sync_all())
            .map_err(|source| vde_packing::Error::Written {
                path: part.clone(),
                source,
            })?;
    }

    vde_packing::test(
        first,
        &Reading {
            password: how.password.as_ref(),
            limits: Limits {
                most_entries: u64::MAX,
                ..Limits::default()
            },
            watching,
            ..Reading::default()
        },
    )
    .map(|_| ())
}

pub fn told(error: &vde_packing::Error) -> String {
    use vde_packing::Error as Packing;

    match error {
        Packing::NotAnArchive { path } | Packing::HoldsFiles { path } => {
            words::no_archive(path.display())
        }

        Packing::Rar { path } => words::rar_not_read(path.display()),
        Packing::Damaged { path, .. }
        | Packing::DamagedZip { path, .. }
        | Packing::DamagedSevenZip { path, .. } => words::archive_damaged(path.display()),
        Packing::UnknownMethod { path } => words::archive_unknown_method(path.display()),
        Packing::TooMuchMemory { path } => words::archive_needs_memory(path.display()),
        Packing::Sparse { path, .. } => words::archive_has_holes(path.display()),
        Packing::UnsafeName { path, .. } => words::archive_reaches_outside(path.display()),
        Packing::Twice { path, .. } => words::archive_names_twice(path.display()),
        Packing::TooMany { path, .. } => words::archive_holds_too_much(path.display()),
        Packing::NoRoom { path, .. } => words::no_room_to_unpack(path.display()),
        Packing::Changed { path } => words::changed_while_packed(path.display()),
        Packing::NameNotText { path } => words::name_not_text(path.display()),

        Packing::ZipNotWritten { path, .. }
        | Packing::SevenZipNotWritten { path, .. }
        | Packing::NameTaken { path, .. }
        | Packing::CannotEdit { path } => words::not_packed(path.display()),

        Packing::PasswordNotSupported { .. } => words::not_packed(""),
        &Packing::TooManyParts { most, .. } => words::too_many_parts(most),

        Packing::Read { path, .. } => words::could_not_read(path.display()),
        Packing::Written { path, .. } => words::could_not_write(path.display()),
        Packing::NeedsPassword { path } => words::needs_a_password(path.display()),
        Packing::WrongPassword { path } => words::wrong_password(path.display()),
        Packing::Stopped => words::was_stopped().to_owned(),

        Packing::ReaderNotStarted { path, .. }
        | Packing::ReaderEnded { path, .. }
        | Packing::ReaderGarbled { path } => words::archive_reading_ended(path.display()),
        Packing::ReaderSilent { path } => words::archive_reading_silent(path.display()),
    }
}

fn put_all_where_free(made: &[PathBuf], folder: &Path, name: &OsStr) -> Result<Vec<OsString>> {
    const LONGEST_NUMBER: usize = 4;

    if let [only] = made {
        return put_where_free(only, folder, name).map(|name| vec![name]);
    }

    let in_parts = |name: &OsStr| -> Vec<OsString> {
        (1..=made.len())
            .map(|number| {
                let mut part = name.to_os_string();

                part.push(format!(".{number:03}"));
                part
            })
            .collect()
    };
    let is_free = |name: &OsStr| {
        !is_there(&folder.join(name))
            && in_parts(name)
                .iter()
                .all(|part| !is_there(&folder.join(part)))
    };

    let free = std::iter::once(name.to_os_string())
        .chain(numbered_names(name, false, LONGEST_NAME - LONGEST_NUMBER))
        .find(|name| is_free(name))
        .unwrap_or_else(|| name.to_os_string());
    let names = in_parts(&free);

    for (place, (part, name)) in made.iter().zip(&names).enumerate() {
        let to = folder.join(name);

        if let Err(source) = moved_past_no_links(part, &to) {
            for put in &names[..place] {
                let _ = gone(&folder.join(put));
            }

            return Err(Error::written(&to, source));
        }
    }

    Ok(names)
}

fn put_where_free(from: &Path, folder: &Path, name: &OsStr) -> Result<OsString> {
    let is_a_folder = fs::symlink_metadata(from).is_ok_and(|about| about.is_dir());
    let wanted = folder.join(name);

    let free = if is_there(&wanted) {
        numbered_names(name, is_a_folder, LONGEST_NAME)
            .find(|numbered| !is_there(&folder.join(numbered)))
            .unwrap_or_else(|| name.to_os_string())
    } else {
        name.to_os_string()
    };
    let to = folder.join(&free);

    moved_past_no_links(from, &to).map_err(|source| Error::written(&to, source))?;
    Ok(free)
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::{OsStr, OsString},
        fs::{self, File},
        io::Write,
        os::unix::fs::symlink,
        path::PathBuf,
    };

    use vde_core::Secret;
    use vde_packing::{Format, Skips};
    use zip::{AesMode, ZipWriter, write::SimpleFileOptions};

    use crate::{
        Bin, Done, Going, How, Outcome, Why, Work,
        said::{heard, told},
        scratch::Scratch,
    };

    fn does(scratch: &Scratch, work: Work) -> Outcome {
        work.done_by(&Bin::at(scratch.at("Trash")), &Going::new(|_| {}))
    }

    fn packs(scratch: &Scratch, paths: &[&str], name: &str, format: Format) -> Outcome {
        packs_as(scratch, paths, name, How::of(format))
    }

    fn packs_as(scratch: &Scratch, paths: &[&str], name: &str, how: How) -> Outcome {
        let work = Work::Pack {
            paths: paths.iter().map(|path| scratch.at(path)).collect(),
            into: scratch.at("."),
            name: name.into(),
            how,
        };

        does(scratch, work)
    }

    fn unpacks(scratch: &Scratch, archive: &str, password: Option<&str>) -> Outcome {
        let work = Work::Unpack {
            archive: scratch.at(archive),
            into: scratch.at("."),
            password: password.map(Secret::of),
        };

        does(scratch, work)
    }

    fn names(scratch: &Scratch) -> Vec<OsString> {
        let mut names: Vec<OsString> = fs::read_dir(scratch.at("."))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != "Trash")
            .collect();

        names.sort();
        names
    }

    fn made(scratch: &Scratch, name: &str) -> PathBuf {
        scratch.at(".").join(name)
    }

    #[test]
    fn what_is_packed_and_unpacked_gets_a_number_where_its_name_is_taken_and_is_undone() {
        let scratch = Scratch::new("packed");

        fs::create_dir(scratch.at("work")).unwrap();
        fs::write(scratch.at("work/a.txt"), "a").unwrap();

        let packed = packs(&scratch, &["work"], "work.tar.gz", Format::TarGzip);
        let again = packs(&scratch, &["work"], "work.tar.gz", Format::TarGzip);

        assert!(packed.failed.is_empty(), "{:?}", packed.failed);
        assert_eq!(packed.shows, [made(&scratch, "work.tar.gz")]);
        assert_eq!(again.shows, [made(&scratch, "work (2).tar.gz")]);

        let unpacked = unpacks(&scratch, "work.tar.gz", None);

        assert!(unpacked.failed.is_empty(), "{:?}", unpacked.failed);
        assert_eq!(unpacked.shows, [made(&scratch, "work (2)")]);
        assert_eq!(
            fs::read_to_string(scratch.at("work (2)/a.txt")).unwrap(),
            "a"
        );
        assert_eq!(
            names(&scratch),
            ["work", "work (2)", "work (2).tar.gz", "work.tar.gz"]
        );

        let undone = does(&scratch, Work::Undo(unpacked.done));

        assert!(matches!(undone.done.as_slice(), [Done::Binned(_)]));
        assert_eq!(names(&scratch), ["work", "work (2).tar.gz", "work.tar.gz"]);

        let redone = does(&scratch, Work::DoAgain(undone.done));

        assert!(redone.failed.is_empty(), "{:?}", redone.failed);
        assert_eq!(names(&scratch).len(), 4);

        let unpacked = does(&scratch, Work::Undo(packed.done));

        assert!(unpacked.failed.is_empty(), "{:?}", unpacked.failed);
        assert!(!scratch.at("work.tar.gz").exists());
    }

    #[test]
    fn several_things_at_the_top_go_into_a_folder_named_as_the_archive() {
        let scratch = Scratch::new("several");

        fs::write(scratch.at("a"), "a").unwrap();
        fs::write(scratch.at("b"), "b").unwrap();
        packs(&scratch, &["a", "b"], "both.zip", Format::Zip);

        let unpacked = unpacks(&scratch, "both.zip", None);

        assert_eq!(unpacked.shows, [made(&scratch, "both")]);
        assert_eq!(names(&scratch), ["a", "b", "both", "both.zip"]);
        assert_eq!(fs::read_to_string(scratch.at("both/b")).unwrap(), "b");
    }

    #[test]
    fn a_single_thing_at_the_top_is_unpacked_as_itself() {
        let scratch = Scratch::new("single");

        fs::write(scratch.at("notes.txt"), "n").unwrap();
        packs(&scratch, &["notes.txt"], "sent.7z", Format::SevenZip);

        let unpacked = unpacks(&scratch, "sent.7z", None);

        assert_eq!(unpacked.shows, [made(&scratch, "notes (2).txt")]);
        assert_eq!(names(&scratch), ["notes (2).txt", "notes.txt", "sent.7z"]);
    }

    #[test]
    fn a_stop_or_a_damaged_archive_leaves_nothing_behind() {
        let scratch = Scratch::new("stopped");

        fs::write(scratch.at("a"), vec![b'a'; 100_000]).unwrap();
        packs(&scratch, &["a"], "a.zip", Format::Zip);

        let stopped = Going::new(|_| {});

        stopped.stop();

        for work in [
            Work::Unpack {
                archive: scratch.at("a.zip"),
                into: scratch.at("."),
                password: None,
            },
            Work::Pack {
                paths: vec![scratch.at("a")],
                into: scratch.at("."),
                name: "b.zip".into(),
                how: How::of(Format::Zip),
            },
        ] {
            let outcome = work.done_by(&Bin::at(scratch.at("Trash")), &stopped);

            assert!(outcome.done.is_empty() && outcome.failed.is_empty());
        }

        fs::write(scratch.at("broken.zip"), b"PK\x03\x04 and nothing more").unwrap();

        let broken = unpacks(&scratch, "broken.zip", None);

        assert!(broken.done.is_empty());
        assert_eq!(broken.failed.len(), 1);
        assert!(broken.failed[0].told.contains("broken.zip is damaged"));
        assert_eq!(names(&scratch), ["a", "a.zip", "broken.zip"]);
    }

    #[test]
    fn a_locked_archive_says_so_and_takes_its_password_which_is_never_shown() {
        let scratch = Scratch::new("locked");
        let options = SimpleFileOptions::default().with_aes_encryption(AesMode::Aes256, "hunter2");
        let mut zip = ZipWriter::new(File::create(scratch.at("kept.zip")).unwrap());

        zip.start_file("secret.txt", options).unwrap();
        zip.write_all(b"s").unwrap();
        zip.finish().unwrap();

        let asked = unpacks(&scratch, "kept.zip", None);

        assert_eq!(asked.failed[0].why, Why::Locked(scratch.at("kept.zip")));

        let wrong = unpacks(&scratch, "kept.zip", Some("hunter3"));

        assert_eq!(
            wrong.failed[0].why,
            Why::WrongPassword(scratch.at("kept.zip"))
        );
        assert_eq!(names(&scratch), ["kept.zip"]);

        let work = Work::Unpack {
            archive: scratch.at("kept.zip"),
            into: scratch.at("."),
            password: Some(Secret::of("hunter2")),
        };

        assert!(!format!("{work:?}").contains("hunter2"));

        let mut sent = Vec::new();

        told(&work, &mut sent).unwrap();

        let heard: Work = heard(sent.as_slice()).unwrap();

        assert_eq!(heard, work);

        let opened = does(&scratch, heard);

        assert!(opened.failed.is_empty(), "{:?}", opened.failed);
        assert_eq!(fs::read_to_string(scratch.at("secret.txt")).unwrap(), "s");
    }

    #[test]
    fn what_was_left_out_is_told_and_the_rest_is_kept() {
        let scratch = Scratch::new("left-out");

        fs::create_dir(scratch.at("tree")).unwrap();
        fs::write(scratch.at("tree/a"), "a").unwrap();
        symlink("/etc/passwd", scratch.at("tree/out")).unwrap();
        packs(&scratch, &["tree"], "t.tar.xz", Format::TarXz);

        let unpacked = unpacks(&scratch, "t.tar.xz", None);

        assert_eq!(unpacked.shows, [made(&scratch, "tree (2)")]);
        assert_eq!(unpacked.done.len(), 1);
        assert_eq!(
            unpacked.failed[0].told,
            "1 item in tree (2) was skipped: a device or a link that points outside"
        );
        assert!(fs::symlink_metadata(scratch.at("tree (2)/out")).is_err());
        assert_eq!(
            fs::read_dir(scratch.at("tree (2)"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>(),
            [OsStr::new("a")]
        );
    }

    #[test]
    fn the_originals_go_to_the_trash_once_the_archive_is_there_and_come_back_by_undoing() {
        let scratch = Scratch::new("binned");
        let how = How {
            password: Some(Secret::of("hunter2")),
            hides_names: true,
            skips: Skips {
                hidden: true,
                named: vec!["*.tmp".to_owned()],
            },
            bins_the_originals: true,
            ..How::of(Format::SevenZip)
        };

        fs::create_dir(scratch.at("work")).unwrap();

        for name in ["a.txt", "b.tmp", ".hidden"] {
            fs::write(scratch.at("work").join(name), name).unwrap();
        }

        let packed = packs_as(&scratch, &["work"], "work.7z", how);

        assert!(packed.failed.is_empty(), "{:?}", packed.failed);
        assert_eq!(names(&scratch), ["work.7z"]);
        assert!(matches!(
            packed.done.as_slice(),
            [Done::Made(_), Done::Binned(_)]
        ));

        let opened = unpacks(&scratch, "work.7z", Some("hunter2"));

        assert!(opened.failed.is_empty(), "{:?}", opened.failed);
        assert_eq!(fs::read_dir(scratch.at("work")).unwrap().count(), 1);

        does(&scratch, Work::Undo(opened.done));
        does(&scratch, Work::Undo(packed.done));

        assert_eq!(names(&scratch), ["work"]);
        assert_eq!(fs::read_dir(scratch.at("work")).unwrap().count(), 3);
    }

    #[test]
    fn an_original_that_holds_the_archive_or_is_not_whole_in_it_stays() {
        let scratch = Scratch::new("stays");
        let how = How {
            bins_the_originals: true,
            ..How::of(Format::Zip)
        };

        fs::create_dir(scratch.at("work")).unwrap();
        fs::write(scratch.at("work/a.txt"), "a").unwrap();

        let work = Work::Pack {
            paths: vec![scratch.at("work")],
            into: scratch.at("work"),
            name: "work.zip".into(),
            how: how.clone(),
        };
        let inside = does(&scratch, work);

        assert_eq!(
            inside.failed[0].told,
            "work was not moved to the trash because the archive is in it"
        );
        assert!(scratch.at("work/work.zip").exists());

        let _pipe = std::os::unix::net::UnixListener::bind(scratch.at("work/door")).unwrap();
        let partly = packs_as(&scratch, &["work"], "partly.zip", how);

        assert_eq!(partly.failed.len(), 2);
        assert!(scratch.at("work/a.txt").exists());
        assert!(scratch.at("partly.zip").exists());
    }

    #[test]
    fn parts_are_put_beside_what_is_there_and_are_unpacked_by_any_of_them() {
        let scratch = Scratch::new("parts");
        let how = How {
            largest_part: Some(40_000),
            ..How::of(Format::Tar)
        };

        fs::write(scratch.at("a"), vec![b'a'; 100_000]).unwrap();
        fs::write(scratch.at("a.tar.002"), "another").unwrap();

        let packed = packs_as(&scratch, &["a"], "a.tar", how.clone());

        assert!(packed.failed.is_empty(), "{:?}", packed.failed);
        assert_eq!(
            names(&scratch),
            [
                "a",
                "a (2).tar.001",
                "a (2).tar.002",
                "a (2).tar.003",
                "a.tar.002"
            ]
        );

        let unpacked = unpacks(&scratch, "a (2).tar.002", None);

        assert!(unpacked.failed.is_empty(), "{:?}", unpacked.failed);
        assert_eq!(fs::read(scratch.at("a (2)")).unwrap(), vec![b'a'; 100_000]);

        let tiny = packs_as(
            &scratch,
            &["a"],
            "tiny.tar",
            How {
                largest_part: Some(100),
                ..how
            },
        );

        assert_eq!(
            tiny.failed[0].told,
            "The archive would have more than 500 parts. Choose a larger part size"
        );
        assert_eq!(names(&scratch).len(), 6);
    }

    #[test]
    fn a_name_that_is_none_packs_nothing() {
        let scratch = Scratch::new("no-name");

        fs::write(scratch.at("a"), "a").unwrap();

        for name in ["", "..", "x/y.zip"] {
            let outcome = packs(&scratch, &["a"], name, Format::Zip);

            assert!(outcome.done.is_empty() && outcome.failed.len() == 1);
        }

        assert_eq!(names(&scratch), ["a"]);
    }
}
