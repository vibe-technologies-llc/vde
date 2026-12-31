use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

use rustix::fs::{FileType, Mode, OFlags, Stat, fstat, open, stat};

use crate::{
    directory::is_a_name,
    error::{Error, Result},
    people::Person,
};

const KEPT_AT: &str = "/etc/vde/autologin";
const ROOT: u32 = 0;
const WRITABLE_BY_OTHERS: u32 = 0o022;

pub fn who_logs_in_by_themselves() -> Result<Option<String>> {
    named_at(Path::new(KEPT_AT), ROOT)
}

pub fn lets_log_in_by_themselves(person: Option<&Person>) -> Result<()> {
    written_at(Path::new(KEPT_AT), person)
}

pub fn may_log_in_by_themselves(person: &Person) -> bool {
    person.may_log_in() && person.is_checkable && !person.has_a_home_of_homed()
}

fn named_at(path: &Path, owner: u32) -> Result<Option<String>> {
    const LONGEST: u64 = 512;

    let not_read = |source| Error::AutologinNotRead { source };
    let file = match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(file) => File::from(file),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(errno) => return Err(not_read(errno.into())),
    };

    let held = fstat(&file).map_err(|errno| not_read(errno.into()))?;
    let folder = path.parent().unwrap_or(Path::new("/"));
    let around = stat(folder).map_err(|errno| not_read(errno.into()))?;
    let is_a_file = FileType::from_raw_mode(held.st_mode) == FileType::RegularFile;

    if !is_a_file || [held, around].iter().any(|held| !is_only_of(held, owner)) {
        return Err(Error::AutologinNotTrusted);
    }

    let mut said = String::new();

    file.take(LONGEST)
        .read_to_string(&mut said)
        .map_err(not_read)?;

    let name = said.strip_suffix('\n').unwrap_or(&said);

    Ok(is_a_name(name).then(|| name.to_owned()))
}

fn is_only_of(held: &Stat, owner: u32) -> bool {
    held.st_uid == owner && held.st_mode & WRITABLE_BY_OTHERS == 0
}

fn written_at(path: &Path, person: Option<&Person>) -> Result<()> {
    const READ_BY_ALL: u32 = 0o644;
    const ENTERED_BY_ALL: u32 = 0o755;

    let not_kept = |source| Error::AutologinNotKept { source };

    let Some(person) = person else {
        return match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(not_kept(error)),
            _ => Ok(()),
        };
    };

    if !may_log_in_by_themselves(person) || !is_a_name(&person.name) {
        return Err(Error::MayNotLogInByThemselves {
            name: person.name.clone(),
        });
    }

    if let Some(folder) = path.parent().filter(|folder| !folder.is_dir()) {
        DirBuilder::new()
            .recursive(true)
            .mode(ENTERED_BY_ALL)
            .create(folder)
            .and_then(|()| fs::set_permissions(folder, fs::Permissions::from_mode(ENTERED_BY_ALL)))
            .map_err(not_kept)?;
    }

    let beside = path.with_added_extension("new");

    match fs::remove_file(&beside) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(not_kept(error)),
        _ => {}
    }

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(READ_BY_ALL)
        .open(&beside)
        .map_err(not_kept)?;

    file.set_permissions(fs::Permissions::from_mode(READ_BY_ALL))
        .and_then(|()| writeln!(file, "{}", person.name))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&beside, path))
        .map_err(not_kept)
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::PathBuf,
        process,
    };

    use rustix::process::getuid;

    use super::{named_at, written_at};
    use crate::{error::Error, people::People};

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-autologin-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn person(line: &str) -> People {
        People::read(line)
    }

    #[test]
    fn nobody_logs_in_by_themselves_until_somebody_is_named_and_again_once_taken_back() {
        let folder = folder("named");
        let path = folder.join("vde").join("autologin");
        let owner = getuid().as_raw();
        let people = person("ada:x:1000:1000::/home/ada:/bin/sh");

        assert_eq!(named_at(&path, owner).unwrap(), None);

        written_at(&path, people.named("ada")).unwrap();

        let folder_of_it = path.parent().unwrap();

        assert_eq!(named_at(&path, owner).unwrap().as_deref(), Some("ada"));
        assert_eq!(
            fs::metadata(folder_of_it).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );

        written_at(&path, None).unwrap();
        written_at(&path, None).unwrap();

        assert_eq!(named_at(&path, owner).unwrap(), None);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_somebody_else_could_have_written_names_nobody() {
        let folder = folder("trusted");
        let path = folder.join("autologin");
        let owner = getuid().as_raw();
        let link = folder.join("link");

        fs::write(&path, "ada\n").unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();

        assert!(matches!(
            named_at(&path, owner),
            Err(Error::AutologinNotTrusted)
        ));

        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();

        for mode in [0o666, 0o664] {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();

            assert!(matches!(
                named_at(&path, owner),
                Err(Error::AutologinNotTrusted)
            ));
        }

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        symlink(&path, &link).unwrap();

        assert!(matches!(
            named_at(&path, owner + 1),
            Err(Error::AutologinNotTrusted)
        ));
        assert!(named_at(&link, owner).is_err());

        for said in ["ada\nben\n", "../ada", ""] {
            fs::write(&path, said).unwrap();

            assert_eq!(named_at(&path, owner).unwrap(), None, "{said:?}");
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn neither_root_nor_a_service_nor_a_home_that_needs_its_password_logs_in_by_itself() {
        let folder = folder("refused");
        let path = folder.join("autologin");

        for line in [
            "root:x:0:0::/root:/bin/sh",
            "git:x:1000:1000::/srv/git:/usr/bin/nologin",
            "nora:x:60123:60123::/home/nora:/bin/sh",
        ] {
            let people = person(line);
            let name = line.split(':').next().unwrap();

            assert!(matches!(
                written_at(&path, people.named(name)),
                Err(Error::MayNotLogInByThemselves { .. })
            ));
            assert!(!path.exists());
        }

        fs::remove_dir_all(folder).unwrap();
    }
}
