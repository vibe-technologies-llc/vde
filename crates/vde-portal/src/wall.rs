use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

use parking_lot::Mutex;
use rustix::fs::OFlags;
use vde_config::Settings;
use vde_core::path_of;
use vde_work::{Asked, Leave};
use zbus::{ObjectServer, OwnedObjectPath};

use crate::{
    files::{self, Options, free_name},
    service::done_in_turn,
    words,
};

const LARGEST_PICTURE: u64 = 256 << 20;

#[derive(Debug, thiserror::Error)]
pub enum Unhung {
    #[error("{address} is no file")]
    NoFile { address: String },
    #[error("{} is no regular file", picture.display())]
    NotAFile { picture: PathBuf },
    #[error("{} is larger than a picture may be", picture.display())]
    TooLarge { picture: PathBuf },
    #[error("nowhere is a place to keep it")]
    NoHome,
    #[error("the picture could not be asked about or kept")]
    NotKept {
        #[from]
        source: io::Error,
    },
    #[error(transparent)]
    Settings(#[from] vde_config::Error),
}

pub fn picture_at(address: &str) -> Result<PathBuf, Unhung> {
    let picture = path_of(address).ok_or_else(|| Unhung::NoFile {
        address: address.to_owned(),
    })?;

    opened(&picture)?;
    Ok(picture)
}

pub fn is_allowed_already(options: &Options) -> bool {
    !files::said::<bool>(options, "show-preview").unwrap_or(false)
}

pub fn is_wanted(program: &str, picture: &Path, asked: &Asked) -> Result<bool, Unhung> {
    let wish = Leave {
        title: words::wallpaper_question().to_owned(),
        about: if program.is_empty() {
            words::program_would_change_it().to_owned()
        } else {
            words::named_would_change_it(program)
        },
        picture: Some(picture.to_path_buf()),
        grants: words::use_it().to_owned(),
        ..Leave::default()
    };

    Ok(wish.put(asked)?.is_some())
}

pub fn hung(picture: &Path) -> Result<(), Unhung> {
    static KEEPING: Mutex<()> = Mutex::new(());

    let folder = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
        .ok_or(Unhung::NoHome)?
        .join("vde/wallpaper-from-programs");
    let _keeping = KEEPING.lock();
    let kept = kept_in(&folder, picture)?;

    Settings::change(|settings| settings.wallpaper.picture = Some(kept))?;
    Ok(())
}

pub async fn kept_once_wanted(
    server: &ObjectServer,
    handle: OwnedObjectPath,
    asks: impl FnOnce(&Asked) -> Result<bool, Unhung> + Send + 'static,
    keeps: impl FnOnce() -> Result<(), Unhung> + Send + 'static,
) -> Result<bool, Unhung> {
    let is_wanted = done_in_turn(server, handle, asks).await?;

    if is_wanted {
        smol::unblock(keeps).await?;
    }

    Ok(is_wanted)
}

fn opened(picture: &Path) -> Result<File, Unhung> {
    let without_waiting = OFlags::NONBLOCK.bits().cast_signed();
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(without_waiting)
        .open(picture)?;
    let about = file.metadata()?;

    if !about.is_file() {
        return Err(Unhung::NotAFile {
            picture: picture.to_path_buf(),
        });
    }

    if about.len() > LARGEST_PICTURE {
        return Err(Unhung::TooLarge {
            picture: picture.to_path_buf(),
        });
    }

    Ok(file)
}

fn kept_in(folder: &Path, picture: &Path) -> Result<PathBuf, Unhung> {
    let mut offered = opened(picture)?.take(LARGEST_PICTURE + 1);

    fs::create_dir_all(folder)?;

    let earlier: Vec<PathBuf> = fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    let kept = free_name(folder, picture);
    let copied = File::create_new(&kept).and_then(|mut copy| io::copy(&mut offered, &mut copy));

    if !matches!(copied, Ok(length) if length <= LARGEST_PICTURE) {
        let _ = fs::remove_file(&kept);

        copied?;
        return Err(Unhung::TooLarge {
            picture: picture.to_path_buf(),
        });
    }

    for path in earlier {
        let _ = fs::remove_file(path);
    }

    Ok(kept)
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, File},
        os::unix::net::UnixStream,
        process::{self, Command},
        sync::mpsc::channel,
        thread,
        time::Duration,
    };

    use zbus::{Connection, Guid, OwnedObjectPath, OwnedVariant, block_on, connection::Builder};

    use super::{
        LARGEST_PICTURE, Unhung, is_allowed_already, kept_in, kept_once_wanted, picture_at,
    };
    use crate::{files::Options, service::done_in_turn};

    fn connected() -> (Connection, Connection) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let builder = Builder::unix_stream(theirs).server(Guid::generate()).p2p();

            block_on(builder.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();

        (client, server.join().unwrap())
    }

    #[test]
    fn only_the_last_picture_is_kept_and_never_under_the_name_of_the_one_before() {
        let folder = env::temp_dir().join(format!("vde-wall-{}", process::id()));
        let picture = env::temp_dir().join(format!("vde-wall-{}.png", process::id()));

        fs::write(&picture, "a picture").unwrap();

        let first = kept_in(&folder, &picture).unwrap();
        let second = kept_in(&folder, &picture).unwrap();

        assert_ne!(first, second);
        assert!(!first.exists());
        assert_eq!(fs::read_to_string(&second).unwrap(), "a picture");

        fs::remove_dir_all(folder).unwrap();
        fs::remove_file(picture).unwrap();
    }

    #[test]
    fn a_picture_is_asked_about_only_where_the_portal_left_that_to_us() {
        let wanting =
            |shown: bool| Options::from([("show-preview".to_owned(), OwnedVariant::from(shown))]);

        assert!(is_allowed_already(&Options::new()));
        assert!(is_allowed_already(&wanting(false)));
        assert!(!is_allowed_already(&wanting(true)));
    }

    #[test]
    fn only_a_regular_file_no_larger_than_a_picture_is_asked_about_or_copied() {
        let folder = env::temp_dir().join(format!("vde-wall-odd-{}", process::id()));
        let (kept, pipe, huge) = (
            folder.join("kept"),
            folder.join("pipe"),
            folder.join("huge.png"),
        );

        fs::create_dir_all(&folder).unwrap();

        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );

        File::create(&huge)
            .unwrap()
            .set_len(LARGEST_PICTURE + 1)
            .unwrap();

        let offered = |path: &str| picture_at(&format!("file://{path}"));
        let odd = [
            folder.to_str().unwrap(),
            pipe.to_str().unwrap(),
            "/dev/zero",
        ];

        for path in odd {
            assert!(
                matches!(offered(path), Err(Unhung::NotAFile { .. })),
                "{path}"
            );
        }

        assert!(matches!(
            offered(huge.to_str().unwrap()),
            Err(Unhung::TooLarge { .. })
        ));
        assert!(matches!(
            kept_in(&kept, &huge),
            Err(Unhung::TooLarge { .. })
        ));
        assert!(matches!(
            kept_in(&kept, &pipe),
            Err(Unhung::NotAFile { .. })
        ));
        assert!(!kept.exists());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn other_questions_do_not_wait_for_a_picture_to_be_copied() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let (_client, server) = connected();
        let handle = |name: &str| OwnedObjectPath::try_from(format!("/request/{name}")).unwrap();
        let (begins, has_begun) = channel();
        let (finishes, may_finish) = channel::<()>();
        let (answers, answered) = channel();
        let other = server.clone();

        let copying = thread::spawn(move || {
            block_on(kept_once_wanted(
                server.object_server(),
                handle("picture"),
                |_| Ok(true),
                move || {
                    begins.send(()).unwrap();
                    may_finish.recv().unwrap();
                    Ok(())
                },
            ))
        });

        has_begun.recv_timeout(PATIENCE).unwrap();

        let asking = thread::spawn(move || {
            block_on(done_in_turn(other.object_server(), handle("other"), |_| ()));
            answers.send(()).unwrap();
        });
        let was_answered = answered.recv_timeout(PATIENCE);

        finishes.send(()).unwrap();

        assert!(was_answered.is_ok());
        assert!(copying.join().unwrap().unwrap());

        asking.join().unwrap();
    }
}
