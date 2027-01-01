use std::{
    collections::HashMap,
    ffi::OsString,
    fs::File,
    os::{fd, unix::ffi::OsStringExt},
    path::PathBuf,
};

use rustix::fs::OFlags;
use zbus::{Connection, OwnedFd, OwnedObjectPath, OwnedVariant, Variant, block_on};

use crate::error::Result;

pub const UDISKS: &str = "org.freedesktop.UDisks2";
pub const MANAGER_AT: &str = "/org/freedesktop/UDisks2/Manager";
pub const MANAGER: &str = "org.freedesktop.UDisks2.Manager";
pub const BLOCK: &str = "org.freedesktop.UDisks2.Block";
pub const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
pub const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
pub const SWAP: &str = "org.freedesktop.UDisks2.Swapspace";
pub const LOOP: &str = "org.freedesktop.UDisks2.Loop";
pub const PARTITION: &str = "org.freedesktop.UDisks2.Partition";
pub const TABLE: &str = "org.freedesktop.UDisks2.PartitionTable";
pub const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
pub const ATA: &str = "org.freedesktop.UDisks2.Drive.Ata";
pub const NVME: &str = "org.freedesktop.UDisks2.NVMe.Controller";
pub const NAMESPACE: &str = "org.freedesktop.UDisks2.NVMe.Namespace";
pub const JOB: &str = "org.freedesktop.UDisks2.Job";
const NOWHERE: &str = "/";

pub type Said = HashMap<String, OwnedVariant>;
pub type About = HashMap<String, Said>;
pub type Objects = HashMap<OwnedObjectPath, About>;
pub type Options<'a> = HashMap<&'a str, Variant<'a>>;

pub fn taken<T: TryFrom<OwnedVariant>>(said: &Said, key: &str) -> Option<T> {
    T::try_from(said.get(key)?.clone()).ok()
}

pub fn written(said: &Said, key: &str) -> String {
    taken::<String>(said, key)
        .map(|text| text.trim().to_owned())
        .unwrap_or_default()
}

pub fn led_to(said: &Said, key: &str) -> Option<OwnedObjectPath> {
    taken::<OwnedObjectPath>(said, key).filter(|path| path.as_str() != NOWHERE)
}

pub fn path_in(said: &Said, key: &str) -> Option<PathBuf> {
    taken::<Vec<u8>>(said, key)
        .map(path_of)
        .filter(|path| !path.as_os_str().is_empty())
}

pub fn paths_in(said: &Said, key: &str) -> Vec<PathBuf> {
    taken::<Vec<Vec<u8>>>(said, key)
        .unwrap_or_default()
        .into_iter()
        .map(path_of)
        .collect()
}

pub fn path_of(mut bytes: Vec<u8>) -> PathBuf {
    bytes.retain(|byte| *byte != 0);
    PathBuf::from(OsString::from_vec(bytes))
}

pub async fn read(bus: &Connection) -> zbus::Result<Objects> {
    bus.call_method(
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

pub async fn asked_of<B: serde::Serialize + zbus::Type>(
    bus: &Connection,
    path: &OwnedObjectPath,
    (of, method): (&str, &str),
    body: &B,
) -> zbus::Result<zbus::Message> {
    bus.call_method(Some(UDISKS), path, Some(of), method, body)
        .await
}

pub fn device_opened(
    bus: &Connection,
    block: &OwnedObjectPath,
    mode: &str,
    flags: OFlags,
) -> Result<File> {
    let flags = (flags | OFlags::CLOEXEC).bits().cast_signed();
    let options = Options::from([("flags", Variant::from(flags))]);

    let device: OwnedFd = block_on(asked_of(
        bus,
        block,
        (BLOCK, "OpenDevice"),
        &(mode, options),
    ))?
    .body()
    .deserialize()?;

    Ok(File::from(fd::OwnedFd::from(device)))
}
