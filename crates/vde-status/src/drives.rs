use std::{
    collections::HashMap,
    ffi::OsString,
    fs,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use vde_core::Secret;
use vde_words::{common, sized};
use zbus::{Connection, MatchRule, OwnedObjectPath, Variant, block_on, message::Type};

use crate::{
    patience::Patience,
    refusal::Refusal,
    said::{Said, taken},
    signals::heard,
    words,
};

const UDISKS: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";

type Objects = HashMap<OwnedObjectPath, HashMap<String, Said>>;
type Options<'a> = HashMap<&'a str, Variant<'a>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Make {
    #[default]
    BuiltIn,
    Stick,
    Disc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub name: String,
    pub size: u64,
    pub make: Make,
    pub is_locked: bool,
    pub at: Option<PathBuf>,
    pub device: PathBuf,
    pub format: String,
    pub label: String,
    pub id: String,
    pub is_read_only: bool,
    block: OwnedObjectPath,
    whole: Option<OwnedObjectPath>,
    locked_by: Option<OwnedObjectPath>,
    can_be_turned_off: bool,
    can_be_ejected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfADrive {
    All(Vec<Drive>),
    Opened(PathBuf),
    LetGo(Drive),
    Stays(Drive, Option<DriveFault>),
    Failed(DriveFault),
    Lost,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DriveFault {
    #[error("{}", words::drives_unreached())]
    Unreached,
    #[error("{}", words::drive_not_allowed())]
    NotAllowed,
    #[error("{}", words::drive_busy())]
    Busy,
    #[error("{}", words::drive_wrong_password())]
    WrongPassword,
    #[error("{}", words::drive_not_opened(name))]
    NotOpened { name: String },
    #[error("{}", words::drive_not_ejected(name))]
    NotEjected { name: String },
    #[error("{}", words::drive_not_renamed(name))]
    NotRenamed { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Open,
    Unlock,
    Eject,
    Rename,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Use {
    pub free: u64,
    pub whole: u64,
    written: u64,
    under_way: u64,
}

#[derive(Clone, Debug)]
pub struct Drives {
    asks: Sender<Ask>,
    _lasts: Arc<Lasts>,
}

#[derive(Debug)]
struct Lasts(Sender<Ask>);

#[derive(Clone, Debug)]
enum Ask {
    Open(Drive),
    Unlock(Drive, Secret),
    LetGo(Drive),
    TakeOut(Drive),
    Rename(Drive, String),
    Changed,
    Lost,
    Over,
}

impl Drop for Lasts {
    fn drop(&mut self) {
        let _ = self.0.send(Ask::Over);
    }
}

impl Drives {
    pub fn watched(told: impl Fn(OfADrive) -> bool + Send + Sync + 'static) -> Self {
        let (asks, asked) = channel();
        let drives = Self {
            asks: asks.clone(),
            _lasts: Arc::new(Lasts(asks.clone())),
        };

        thread::spawn(move || keep_up(&asks, &asked, &Arc::new(told)));
        drives
    }

    pub fn open(&self, drive: Drive) {
        let _ = self.asks.send(Ask::Open(drive));
    }

    pub fn unlock(&self, drive: Drive, secret: Secret) {
        let _ = self.asks.send(Ask::Unlock(drive, secret));
    }

    pub fn let_go(&self, drive: Drive) {
        let _ = self.asks.send(Ask::LetGo(drive));
    }

    pub fn take_out(&self, drive: Drive) {
        let _ = self.asks.send(Ask::TakeOut(drive));
    }

    pub fn rename(&self, drive: Drive, label: String) {
        let _ = self.asks.send(Ask::Rename(drive, label));
    }
}

impl Drive {
    pub fn stick(device: &str, size: u64) -> Self {
        Self {
            name: String::new(),
            size,
            make: Make::Stick,
            is_locked: false,
            at: None,
            device: PathBuf::from(device),
            format: String::new(),
            label: String::new(),
            id: String::new(),
            is_read_only: false,
            block: OwnedObjectPath::default(),
            whole: None,
            locked_by: None,
            can_be_turned_off: false,
            can_be_ejected: false,
        }
    }

    pub fn plugged_in_since(before: &[Self], now: &[Self]) -> Vec<Self> {
        let mut comers: Vec<Self> = Vec::new();

        let is_new = |drive: &&Self| {
            drive.make != Make::BuiltIn && !before.iter().any(|known| known.is_one_with(drive))
        };

        for drive in now.iter().filter(is_new) {
            match comers.iter_mut().find(|comer| comer.is_one_with(drive)) {
                Some(comer) if comer.size < drive.size => *comer = drive.clone(),
                Some(_) => {}
                None => comers.push(drive.clone()),
            }
        }

        comers
    }

    pub fn is_one_with(&self, other: &Self) -> bool {
        match (&self.whole, &other.whole) {
            (Some(whole), Some(others)) => whole == others,
            _ => self.device == other.device,
        }
    }

    pub fn called(&self) -> String {
        if self.is_named() {
            self.name.clone()
        } else {
            common::drive_unnamed(sized(self.size))
        }
    }

    pub const fn is_named(&self) -> bool {
        !self.name.is_empty()
    }

    pub fn is_plugged_in(&self) -> bool {
        self.make != Make::BuiltIn
    }

    pub fn in_use(&self) -> Use {
        let (written, under_way) = fs::canonicalize(&self.device)
            .ok()
            .and_then(|device| {
                let block = Path::new("/sys/class/block").join(device.file_name()?);

                written_and_under_way(&fs::read_to_string(block.join("stat")).ok()?)
            })
            .unwrap_or_default();
        let room = self
            .at
            .as_ref()
            .and_then(|at| rustix::fs::statvfs(at).ok())
            .map(|room| (room.f_bavail * room.f_frsize, room.f_blocks * room.f_frsize));
        let (free, whole) = room.unwrap_or_default();

        Use {
            free,
            whole,
            written,
            under_way,
        }
    }

    pub fn can_be_let_go(&self) -> bool {
        self.at.is_some() || self.can_be_ejected || self.can_be_turned_off
    }

    pub fn can_be_renamed(&self) -> bool {
        const WHILE_OPEN: [&str; 4] = ["ext2", "ext3", "ext4", "btrfs"];
        const ONLY_WHILE_CLOSED: [&str; 5] = ["vfat", "exfat", "ntfs", "xfs", "f2fs"];

        let format = self.format.as_str();
        let is_taken = WHILE_OPEN.contains(&format)
            || self.at.is_none() && ONLY_WHILE_CLOSED.contains(&format);

        is_taken && !self.is_read_only && !self.is_locked
    }

    fn all_in(objects: &Objects) -> Vec<Self> {
        let mut drives: Vec<Self> = objects
            .iter()
            .filter_map(|(path, about)| Self::of(path, about, objects))
            .collect();

        drives.sort_by_cached_key(|drive| {
            (
                drive.make,
                drive.name.to_lowercase(),
                drive.block.to_string(),
            )
        });
        drives
    }

    fn of(
        path: &OwnedObjectPath,
        about: &HashMap<String, Said>,
        objects: &Objects,
    ) -> Option<Self> {
        const NOWHERE: &str = "/";

        let block = about.get(BLOCK)?;
        let places = about.get(FILESYSTEM).map(places_of);
        let is_open = about
            .get(ENCRYPTED)
            .and_then(|locked| taken::<OwnedObjectPath>(locked, "CleartextDevice"))
            .is_some_and(|open| open.as_str() != NOWHERE);
        let is_locked = about.contains_key(ENCRYPTED) && !is_open;
        let is_ignored = taken(block, "HintIgnore").unwrap_or(false);
        let is_of_the_machine = places
            .iter()
            .flatten()
            .any(|place| is_of_the_machine(place));

        if is_ignored || is_of_the_machine || (places.is_none() && !is_locked) {
            return None;
        }

        let known =
            |key| taken::<OwnedObjectPath>(block, key).filter(|path| path.as_str() != NOWHERE);
        let locked_by = known("CryptoBackingDevice");

        let whole = known("Drive").or_else(|| {
            let behind = objects.get(locked_by.as_ref()?)?.get(BLOCK)?;

            taken(behind, "Drive")
        });
        let of_the_whole = whole
            .as_ref()
            .and_then(|whole| objects.get(whole)?.get(DRIVE));
        let says = |key| {
            of_the_whole
                .and_then(|whole| taken(whole, key))
                .unwrap_or(false)
        };
        let is_removable = says("Removable") || taken(block, "HintAuto").unwrap_or(false);
        let size = taken(block, "Size").unwrap_or_default();

        Some(Self {
            name: ["HintName", "IdLabel"]
                .into_iter()
                .filter_map(|key| taken::<String>(block, key))
                .find(|name| !name.is_empty())
                .unwrap_or_default(),
            size,
            make: if says("Optical") {
                Make::Disc
            } else if is_removable {
                Make::Stick
            } else {
                Make::BuiltIn
            },
            is_locked,
            at: places.and_then(|places| places.into_iter().next()),
            device: ["PreferredDevice", "Device"]
                .into_iter()
                .filter_map(|key| taken::<Vec<u8>>(block, key))
                .map(path_of_bytes)
                .find(|device| !device.as_os_str().is_empty())
                .unwrap_or_default(),
            format: taken(block, "IdType").unwrap_or_default(),
            label: taken(block, "IdLabel").unwrap_or_default(),
            id: taken(block, "IdUUID").unwrap_or_default(),
            is_read_only: taken(block, "ReadOnly").unwrap_or(false),
            block: path.clone(),
            whole,
            locked_by,
            can_be_turned_off: is_removable && says("CanPowerOff"),
            can_be_ejected: is_removable && says("Ejectable"),
        })
    }
}

impl Use {
    pub fn was_written_to_since(&self, before: &Self) -> bool {
        self.under_way > 0 || self.written > before.written
    }
}

fn written_and_under_way(told: &str) -> Option<(u64, u64)> {
    const SECTORS_WRITTEN: usize = 6;
    const UNDER_WAY: usize = 8;

    let number = |place| told.split_whitespace().nth(place)?.parse().ok();

    Some((number(SECTORS_WRITTEN)?, number(UNDER_WAY)?))
}

fn is_of_the_machine(place: &Path) -> bool {
    ["/", "/home", "/usr", "/var", "/etc"]
        .map(Path::new)
        .contains(&place)
        || place.starts_with("/boot")
        || place.starts_with("/efi")
}

fn places_of(filesystem: &Said) -> Vec<PathBuf> {
    taken::<Vec<Vec<u8>>>(filesystem, "MountPoints")
        .unwrap_or_default()
        .into_iter()
        .map(path_of_bytes)
        .collect()
}

fn path_of_bytes(mut bytes: Vec<u8>) -> PathBuf {
    bytes.retain(|byte| *byte != 0);
    PathBuf::from(OsString::from_vec(bytes))
}

fn keep_up<T: Fn(OfADrive) -> bool + Send + Sync + 'static>(
    asks: &Sender<Ask>,
    asked: &Receiver<Ask>,
    told: &Arc<T>,
) {
    let mut patience = Patience::default();

    loop {
        let reached = block_on(async {
            zbus::Result::Ok((Connection::system().await?, Connection::system().await?))
        });

        if let Ok((connection, heard_on)) = reached {
            let (asks, hears) = (asks.clone(), heard_on.clone());

            thread::spawn(move || {
                let _ = block_on(listen(&hears, &asks));
                let _ = asks.send(Ask::Lost);
            });

            let goes_on = follow(&connection, asked, told, &mut patience);
            let _ = block_on(heard_on.close());

            if !goes_on {
                return;
            }
        }

        if !told(OfADrive::Lost) {
            return;
        }

        thread::sleep(patience.waits());
    }
}

fn follow<T: Fn(OfADrive) -> bool + Send + Sync + 'static>(
    connection: &Connection,
    asked: &Receiver<Ask>,
    told: &Arc<T>,
    patience: &mut Patience,
) -> bool {
    const AT_REST: Duration = Duration::from_millis(200);

    let mut known = None;

    loop {
        let drives = block_on(read(connection)).map(|objects| Drive::all_in(&objects));

        if let Ok(drives) = drives {
            *patience = Patience::default();

            if known.as_ref() != Some(&drives) && !told(OfADrive::All(drives.clone())) {
                return false;
            }

            known = Some(drives);
        }

        let Ok(first) = asked.recv() else {
            return false;
        };

        if matches!(first, Ask::Changed) {
            thread::sleep(AT_REST);
        }

        for ask in std::iter::once(first).chain(asked.try_iter()) {
            match ask {
                Ask::Lost => return true,
                Ask::Over => return false,
                Ask::Changed => {}

                ask => {
                    let (connection, told) = (connection.clone(), Arc::clone(told));

                    thread::spawn(move || {
                        if let Some(done) = block_on(ask.done(&connection)) {
                            told(done);
                        }
                    });
                }
            }
        }
    }
}

impl Ask {
    async fn done(self, connection: &Connection) -> Option<OfADrive> {
        let (name, step, done) = match self {
            Self::Open(Drive { at: Some(at), .. }) => return Some(OfADrive::Opened(at)),

            Self::Open(drive) => {
                let opened = mounted(connection, &drive.block).await;

                (drive.called(), Step::Open, opened.map(Some))
            }

            Self::Unlock(drive, secret) => {
                let opened = unlocked(connection, &drive, secret).await;

                (drive.called(), Step::Unlock, opened.map(Some))
            }

            Self::LetGo(drive) => {
                let gone = let_go(connection, &drive).await;

                (
                    drive.called(),
                    Step::Eject,
                    gone.map(|()| Some(OfADrive::LetGo(drive))),
                )
            }

            Self::TakeOut(drive) => {
                return Some(match taken_out(connection, &drive).await {
                    Ok(()) => OfADrive::LetGo(drive),

                    Err(error) => {
                        let fault = DriveFault::of(&error, Step::Eject, drive.called());

                        OfADrive::Stays(drive, fault)
                    }
                });
            }

            Self::Rename(drive, label) => {
                let renamed = asked_of(
                    connection,
                    &drive.block,
                    (FILESYSTEM, "SetLabel"),
                    &(label.as_str(), Options::new()),
                )
                .await;

                (drive.called(), Step::Rename, renamed.map(|_| None))
            }

            Self::Changed | Self::Lost | Self::Over => return None,
        };

        done.unwrap_or_else(|error| DriveFault::of(&error, step, name).map(OfADrive::Failed))
    }
}

impl DriveFault {
    fn of(error: &zbus::Error, step: Step, name: String) -> Option<Self> {
        eprintln!("vde-status: a drive refused ({step:?}): {error}");

        let refusal = Refusal::of(error).filter(|refusal| !refusal.is_of_an_absent_service());

        let Some(Refusal { kind, said }) = refusal else {
            return Some(Self::Unreached);
        };
        let is_wrong_password = step == Step::Unlock
            && (said.contains("passphrase") || said.contains("Operation not permitted"));

        Some(match kind.as_str() {
            "NotAuthorizedDismissed" => return None,
            "NotAuthorized" | "NotAuthorizedCanObtain" => Self::NotAllowed,
            "DeviceBusy" => Self::Busy,
            _ if is_wrong_password => Self::WrongPassword,

            _ => match step {
                Step::Open | Step::Unlock => Self::NotOpened { name },
                Step::Eject => Self::NotEjected { name },
                Step::Rename => Self::NotRenamed { name },
            },
        })
    }
}

async fn unlocked(
    connection: &Connection,
    drive: &Drive,
    secret: Secret,
) -> zbus::Result<OfADrive> {
    let unlocked = asked_of(
        connection,
        &drive.block,
        (ENCRYPTED, "Unlock"),
        &(secret.reveal(), Options::new()),
    )
    .await;

    drop(secret);

    let open: OwnedObjectPath = unlocked?.body().deserialize()?;

    mounted(connection, &open).await
}

async fn mounted(connection: &Connection, block: &OwnedObjectPath) -> zbus::Result<OfADrive> {
    let at: String = asked_of(connection, block, (FILESYSTEM, "Mount"), &(Options::new(),))
        .await?
        .body()
        .deserialize()?;

    Ok(OfADrive::Opened(PathBuf::from(at)))
}

async fn taken_out(connection: &Connection, drive: &Drive) -> zbus::Result<()> {
    let all = Drive::all_in(&read(connection).await?);

    for part in all.iter().filter(|part| part.is_one_with(drive)) {
        closed(connection, part).await?;
    }

    switched_off(connection, drive).await
}

async fn let_go(connection: &Connection, drive: &Drive) -> zbus::Result<()> {
    closed(connection, drive).await?;
    switched_off(connection, drive).await
}

async fn closed(connection: &Connection, drive: &Drive) -> zbus::Result<()> {
    let nothing = (Options::new(),);

    if drive.at.is_some() {
        asked_of(connection, &drive.block, (FILESYSTEM, "Unmount"), &nothing).await?;
    }

    if let Some(locked_by) = &drive.locked_by {
        asked_of(connection, locked_by, (ENCRYPTED, "Lock"), &nothing).await?;
    }

    Ok(())
}

async fn switched_off(connection: &Connection, drive: &Drive) -> zbus::Result<()> {
    let nothing = (Options::new(),);

    let Some(whole) = &drive.whole else {
        return Ok(());
    };
    let still_in_use = Drive::all_in(&read(connection).await?)
        .iter()
        .any(|other| other.whole.as_ref() == Some(whole) && other.at.is_some());

    if still_in_use {
        return Ok(());
    }

    let way_out = if drive.can_be_turned_off {
        "PowerOff"
    } else if drive.can_be_ejected {
        "Eject"
    } else {
        return Ok(());
    };

    asked_of(connection, whole, (DRIVE, way_out), &nothing)
        .await
        .map(|_| ())
}

async fn asked_of<B: serde::Serialize + zbus::Type>(
    connection: &Connection,
    path: &OwnedObjectPath,
    (of, method): (&str, &str),
    body: &B,
) -> zbus::Result<zbus::Message> {
    connection
        .call_method(Some(UDISKS), path, Some(of), method, body)
        .await
}

async fn read(connection: &Connection) -> zbus::Result<Objects> {
    connection
        .call_method(
            Some(UDISKS),
            "/org/freedesktop/UDisks2",
            Some("org.freedesktop.DBus.ObjectManager"),
            "GetManagedObjects",
            &(),
        )
        .await?
        .body()
        .deserialize()
}

async fn listen(connection: &Connection, asks: &Sender<Ask>) -> zbus::Result<()> {
    let changed = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(UDISKS)
        .build()?;

    heard(connection, UDISKS, changed, || {
        asks.send(Ask::Changed).is_ok()
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, os::unix::net::UnixStream, path::PathBuf, sync::Arc, thread};

    use parking_lot::Mutex;
    use vde_core::Secret;
    use zbus::{
        Guid, OwnedObjectPath, OwnedVariant, Variant, block_on, connection::Builder, interface,
    };

    use super::{
        Ask, BLOCK, DRIVE, Drive, DriveFault, ENCRYPTED, FILESYSTEM, Make, Objects, OfADrive, Said,
        Step, Use, written_and_under_way,
    };
    use crate::refusal::tests::refused;

    struct PretendEncrypted;

    #[interface(name = "org.freedesktop.UDisks2.Encrypted")]
    impl PretendEncrypted {
        fn unlock(
            &self,
            passphrase: String,
            _options: HashMap<String, OwnedVariant>,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            if passphrase == "open sesame" {
                Ok(path("/open"))
            } else {
                Err(zbus::fdo::Error::Failed("wrong passphrase".to_owned()))
            }
        }
    }

    struct PretendFilesystem;

    #[interface(name = "org.freedesktop.UDisks2.Filesystem")]
    impl PretendFilesystem {
        fn mount(&self, _options: HashMap<String, OwnedVariant>) -> String {
            "/mnt/secret".to_owned()
        }
    }

    #[test]
    fn debug_of_a_drive_unlock_request_says_nothing_of_the_secret() {
        let drive = Drive {
            name: "Secret".to_owned(),
            size: 1,
            make: Make::Stick,
            is_locked: true,
            at: None,
            device: PathBuf::new(),
            format: String::new(),
            label: String::new(),
            id: String::new(),
            is_read_only: false,
            block: path("/secret"),
            whole: None,
            locked_by: None,
            can_be_turned_off: false,
            can_be_ejected: false,
        };
        let ask = Ask::Unlock(drive, Secret::of("hunter2"));
        let shown = format!("{ask:?}");

        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains('7'));
    }

    #[test]
    fn unlocking_a_drive_hands_the_secret_to_udisks_and_mounts_it() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/secret", PretendEncrypted)
                .serve_at("/open", PretendFilesystem);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();
        let drive = Drive {
            name: "Secret".to_owned(),
            size: 1,
            make: Make::Stick,
            is_locked: true,
            at: None,
            device: PathBuf::new(),
            format: String::new(),
            label: String::new(),
            id: String::new(),
            is_read_only: false,
            block: path("/secret"),
            whole: None,
            locked_by: None,
            can_be_turned_off: false,
            can_be_ejected: false,
        };

        let wrong = block_on(Ask::Unlock(drive.clone(), Secret::of("wrong")).done(&client));

        assert_eq!(wrong, Some(OfADrive::Failed(DriveFault::WrongPassword)));

        let opened = block_on(Ask::Unlock(drive, Secret::of("open sesame")).done(&client));

        assert_eq!(opened, Some(OfADrive::Opened(PathBuf::from("/mnt/secret"))));
    }

    #[test]
    fn what_udisks_says_of_a_drive_is_told_in_plain_words() {
        let told = |kind: &str, said: &str, step| {
            let error = refused(&format!("org.freedesktop.UDisks2.Error.{kind}"), said);

            DriveFault::of(&error, step, "Holiday".to_owned()).map(|fault| fault.to_string())
        };
        let raw = "Error mounting /dev/sdb1: wrong fs type, bad option, bad superblock";

        for (kind, said, step, expected) in [
            (
                "Failed",
                raw,
                Step::Open,
                "Could not open Holiday. It may be damaged or in a format that this computer does not support.",
            ),
            (
                "Failed",
                "Failed to activate device: Operation not permitted",
                Step::Unlock,
                "Wrong password",
            ),
            (
                "DeviceBusy",
                "target is busy",
                Step::Eject,
                "The drive is still in use",
            ),
            (
                "Failed",
                raw,
                Step::Eject,
                "Could not eject Holiday. Try again.",
            ),
            (
                "NotSupported",
                raw,
                Step::Rename,
                "Could not rename Holiday. The name may be too long or not allowed on this drive.",
            ),
            ("NotAuthorized", raw, Step::Open, "Permission denied"),
        ] {
            assert_eq!(told(kind, said, step).as_deref(), Some(expected), "{kind}");
        }

        assert_eq!(told("NotAuthorizedDismissed", raw, Step::Open), None);
    }

    #[test]
    fn a_drive_is_written_to_while_its_sectors_grow_or_something_is_under_way() {
        let of = |told| {
            let (written, under_way) = written_and_under_way(told).unwrap();

            Use {
                written,
                under_way,
                ..Use::default()
            }
        };
        let before = of("  310 28 9000 81 12 3 4096 40 0 60 121 0 0 0 0");

        assert!(!before.was_written_to_since(&before));
        assert!(of("310 28 9000 81 14 3 8192 40 0 60 121").was_written_to_since(&before));
        assert!(of("310 28 9000 81 12 3 4096 40 5 60 121").was_written_to_since(&before));
        assert_eq!(written_and_under_way("310 28"), None);
    }

    fn path(path: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(path).unwrap()
    }

    fn said(said: Vec<(&str, Variant<'static>)>) -> Said {
        said.into_iter()
            .map(|(key, value)| (key.to_owned(), OwnedVariant::try_from(value).unwrap()))
            .collect()
    }

    fn block(name: &'static str, drive: &str, is_ignored: bool) -> (String, Said) {
        (
            BLOCK.to_owned(),
            said(vec![
                ("IdLabel", name.into()),
                ("Size", 7_u64.into()),
                ("HintIgnore", is_ignored.into()),
                ("Drive", path(drive).into_inner().into()),
            ]),
        )
    }

    fn mounted(places: &[&str]) -> (String, Said) {
        let places: Vec<Vec<u8>> = places
            .iter()
            .map(|place| [place.as_bytes(), b"\0"].concat())
            .collect();

        (
            FILESYSTEM.to_owned(),
            said(vec![("MountPoints", places.into())]),
        )
    }

    fn locked(open: &str) -> (String, Said) {
        (
            ENCRYPTED.to_owned(),
            said(vec![("CleartextDevice", path(open).into_inner().into())]),
        )
    }

    struct RenamedFilesystem(Arc<Mutex<String>>);

    #[interface(name = "org.freedesktop.UDisks2.Filesystem")]
    impl RenamedFilesystem {
        fn set_label(&self, label: String, _options: HashMap<String, OwnedVariant>) {
            *self.0.lock() = label;
        }
    }

    #[test]
    fn a_stick_that_comes_is_told_once_by_its_largest_part_and_not_again_as_it_is_opened() {
        let part = |whole: &str, device: &str, size, make| Drive {
            size,
            make,
            device: device.into(),
            whole: Some(path(whole)),
            ..Drive::all_in(&HashMap::from([(
                path("/part"),
                HashMap::from([block("Part", "/", false), mounted(&[])]),
            )]))
            .remove(0)
        };
        let plugged_in = |before: &[Drive], now: &[Drive]| {
            Drive::plugged_in_since(before, now)
                .into_iter()
                .map(|drive| drive.device)
                .collect::<Vec<_>>()
        };

        let inside = part("/disk", "/dev/sda1", 900, Make::BuiltIn);
        let small = part("/stick", "/dev/sdb1", 1, Make::Stick);
        let large = part("/stick", "/dev/sdb2", 30, Make::Stick);
        let opened = part("/stick", "/dev/dm-0", 30, Make::Stick);
        let another = part("/other", "/dev/sdc1", 5, Make::Stick);

        let with_the_stick = [inside.clone(), small, large];

        assert_eq!(
            plugged_in(std::slice::from_ref(&inside), &with_the_stick),
            [PathBuf::from("/dev/sdb2")]
        );
        assert_eq!(
            plugged_in(&with_the_stick, &[inside.clone(), opened]),
            Vec::<PathBuf>::new()
        );
        assert_eq!(
            plugged_in(&with_the_stick, &[inside.clone(), another]),
            [PathBuf::from("/dev/sdc1")]
        );
        assert_eq!(plugged_in(&[], &[inside]), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_drive_is_renamed_by_udisks_and_only_where_its_file_system_lets_it() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let heard = Arc::new(Mutex::new(String::new()));
        let filesystem = RenamedFilesystem(Arc::clone(&heard));

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/stick", filesystem);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();
        let objects: Objects = HashMap::from([(
            path("/stick"),
            HashMap::from([block("Old", "/", false), mounted(&["/run/media/stick"])]),
        )]);
        let mut drive = Drive::all_in(&objects).remove(0);

        for (format, is_mounted, is_taken) in [
            ("ext4", true, true),
            ("btrfs", true, true),
            ("vfat", true, false),
            ("vfat", false, true),
            ("iso9660", false, false),
        ] {
            drive.format = format.to_owned();
            drive.at = is_mounted.then(|| PathBuf::from("/run/media/stick"));

            assert_eq!(drive.can_be_renamed(), is_taken, "{format} {is_mounted}");
        }

        let renamed = block_on(Ask::Rename(drive, "New".to_owned()).done(&client));

        assert_eq!(renamed, None);
        assert_eq!(*heard.lock(), "New");
    }

    #[test]
    fn drives_are_those_that_hold_files_and_do_not_belong_to_the_machine() {
        let stick = said(vec![
            ("Removable", true.into()),
            ("CanPowerOff", true.into()),
            ("Ejectable", true.into()),
        ]);
        let objects: Objects = HashMap::from([
            (
                path("/root"),
                HashMap::from([block("Root", "/", false), mounted(&["/", "/home"])]),
            ),
            (
                path("/efi"),
                HashMap::from([block("Efi", "/", true), mounted(&[])]),
            ),
            (path("/bare"), HashMap::from([block("Bare", "/", false)])),
            (
                path("/data"),
                HashMap::from([block("Data", "/", false), mounted(&["/mnt/Data"])]),
            ),
            (
                path("/stick"),
                HashMap::from([block("Stick", "/drive", false), mounted(&[])]),
            ),
            (
                path("/secret"),
                HashMap::from([block("Secret", "/drive", false), locked("/")]),
            ),
            (
                path("/open"),
                HashMap::from([block("Open", "/drive", false), locked("/data")]),
            ),
            (path("/drive"), HashMap::from([(DRIVE.to_owned(), stick)])),
        ]);
        let drives = Drive::all_in(&objects);
        let told: Vec<_> = drives
            .iter()
            .map(|drive| (drive.name.as_str(), drive.make, drive.is_locked))
            .collect();

        assert_eq!(
            told,
            [
                ("Data", Make::BuiltIn, false),
                ("Secret", Make::Stick, true),
                ("Stick", Make::Stick, false),
            ]
        );
        assert_eq!(drives[0].at, Some(PathBuf::from("/mnt/Data")));
        assert!(drives[0].can_be_let_go() && drives[2].can_be_let_go());
        assert_eq!(drives[2].size, 7);
    }
}
