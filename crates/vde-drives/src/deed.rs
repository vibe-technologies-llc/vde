use std::{
    fs::File,
    path::{Path, PathBuf},
};

use vde_core::Secret;
use zbus::{Connection, Fd, OwnedObjectPath, Variant};

use crate::{
    begins::{Change, change_of, is_taken_on_this_machine},
    disk::{Disk, Free, Holds, Kind, Part, Table},
    erasing::{OwnErase, erases_itself},
    error::{Error, Result},
    job::Job,
    objects::{
        BLOCK, DRIVE, ENCRYPTED, FILESYSTEM, JOB, LOOP, MANAGER, MANAGER_AT, Options, PARTITION,
        SWAP, TABLE, UDISKS, asked_of,
    },
};

#[derive(Clone, Debug)]
pub enum Deed {
    Open(Box<Part>),
    Close(Box<Part>),
    Unlock(Box<Part>, Secret),
    Lock(Box<Part>),
    Format(Box<Part>, Fill),
    Make {
        disk: Box<Disk>,
        free: Free,
        size: u64,
        fill: Fill,
    },
    Remove(Box<Part>),
    Resize {
        part: Box<Part>,
        size: u64,
        passphrase: Option<Secret>,
    },
    Rename(Box<Part>, String),
    ChangePassphrase {
        part: Box<Part>,
        old: Secret,
        new: Secret,
    },
    BeginsAtStart(Box<Part>, bool),
    Clear {
        disk: Box<Disk>,
        table: Option<Table>,
        erases: bool,
    },
    EraseItself(Box<Disk>, OwnErase),
    Check(Box<Part>),
    Mend(Box<Part>),
    TakeOut(Box<Disk>),
    LookAtTheHealth(Box<Disk>),
    Test {
        disk: Box<Disk>,
        is_thorough: bool,
    },
    StopTheTest(Box<Disk>),
    OpenAnImage(PathBuf),
    CloseTheImage(Box<Disk>),
    Stop(Job),
}

#[derive(Clone, Debug)]
pub struct Fill {
    pub format: String,
    pub name: String,
    pub passphrase: Option<Secret>,
    pub erases: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Opened(PathBuf),
    Sound,
    Damaged,
    Nothing,
}

impl Deed {
    pub fn is_destructive(&self) -> bool {
        matches!(
            self,
            Self::Format(..) | Self::Remove(_) | Self::Clear { .. } | Self::EraseItself(..)
        )
    }

    fn touches_the_machine(&self) -> Option<PathBuf> {
        match self {
            Self::Close(part)
            | Self::Lock(part)
            | Self::Format(part, _)
            | Self::Remove(part)
            | Self::Resize { part, .. }
            | Self::BeginsAtStart(part, _)
            | Self::Mend(part) => part.is_of_the_machine().then(|| part.device.clone()),

            Self::Clear { disk, .. } | Self::TakeOut(disk) | Self::EraseItself(disk, _) => {
                disk.is_of_the_machine().then(|| disk.device.clone())
            }

            _ => None,
        }
    }

    pub(crate) async fn done(self, bus: &Connection) -> Result<Done> {
        let nothing = || (Options::new(),);

        if let Some(device) = self.touches_the_machine() {
            return Err(Error::OfTheMachine { device });
        }

        match self {
            Self::Open(part) => return opened(bus, &part).await,
            Self::Close(part) => closed(bus, &part).await?,

            Self::Unlock(part, secret) => {
                let options = (secret.reveal(), Options::new());
                let unlocked = asked_of(bus, &part.block, (ENCRYPTED, "Unlock"), &options).await?;
                let inner: OwnedObjectPath = unlocked.body().deserialize()?;

                return mounted(bus, &inner).await.or(Ok(Done::Nothing));
            }

            Self::Lock(part) => {
                closed(bus, &part).await?;
                asked_of(bus, &part.block, (ENCRYPTED, "Lock"), &nothing()).await?;
            }

            Self::Format(part, fill) => {
                let mut options = fill.options();

                options.extend(emptied(bus, &part).await?);

                let options = (fill.format.as_str(), options);

                asked_of(bus, &part.block, (BLOCK, "Format"), &options).await?;
            }

            Self::Make {
                disk,
                free,
                size,
                fill,
            } => {
                let kind = if free.is_inside { "logical" } else { "primary" };
                let of_the_part = match disk.table {
                    Some(Table::Mbr) => Options::from([("partition-type", Variant::from(kind))]),
                    Some(Table::Gpt) => Options::new(),

                    None => {
                        return Err(Error::DoesNotFit {
                            device: disk.device,
                        });
                    }
                };
                let made = (
                    free.start,
                    size.min(free.size),
                    "",
                    "",
                    of_the_part,
                    fill.format.as_str(),
                    fill.options(),
                );

                asked_of(bus, &disk.block, (TABLE, "CreatePartitionAndFormat"), &made).await?;
            }

            Self::Remove(part) => {
                let options = (emptied(bus, &part).await?,);

                asked_of(bus, &part.block, (PARTITION, "Delete"), &options).await?;
            }

            Self::Resize {
                part,
                size,
                passphrase,
            } => resized(bus, &part, size, passphrase.as_ref()).await?,

            Self::Rename(part, name) => {
                let named = (name.as_str(), Options::new());

                asked_of(bus, part.inner(), (FILESYSTEM, "SetLabel"), &named).await?;
            }

            Self::ChangePassphrase { part, old, new } => {
                let both = (old.reveal(), new.reveal(), Options::new());

                asked_of(bus, &part.block, (ENCRYPTED, "ChangePassphrase"), &both).await?;
            }

            Self::BeginsAtStart(part, is_on) => {
                match change_of(&part, is_on, is_taken_on_this_machine()) {
                    Some(Change::Adds(item)) => {
                        let added = (item, Options::new());

                        asked_of(bus, part.inner(), (BLOCK, "AddConfigurationItem"), &added)
                            .await?;
                    }

                    Some(Change::Replaces { old, new }) => {
                        let both = (old, new, Options::new());

                        asked_of(bus, part.inner(), (BLOCK, "UpdateConfigurationItem"), &both)
                            .await?;
                    }

                    None => {}
                }
            }

            Self::Clear {
                disk,
                table,
                erases,
            } => {
                let into = match table {
                    Some(Table::Gpt) => "gpt",
                    Some(Table::Mbr) => "dos",
                    None => "empty",
                };
                let mut options = Options::new();

                for part in disk.parts() {
                    options.extend(emptied(bus, part).await?);
                }

                options.extend(erases.then(|| ("erase", Variant::from("zero"))));
                asked_of(bus, &disk.block, (BLOCK, "Format"), &(into, options)).await?;
            }

            Self::EraseItself(disk, way) => {
                for part in disk.parts() {
                    shut(bus, part).await?;
                }

                erases_itself(bus, &disk, way).await?;
            }

            Self::Check(part) => return looked_through(bus, &part, "Check").await,
            Self::Mend(part) => return looked_through(bus, &part, "Repair").await,

            Self::TakeOut(disk) => {
                for part in disk.parts() {
                    shut(bus, part).await?;
                }

                let way_out = if disk.can_be_turned_off {
                    Some("PowerOff")
                } else if disk.can_be_ejected {
                    Some("Eject")
                } else {
                    None
                };

                if let (Some(way_out), Some(drive)) = (way_out, &disk.drive) {
                    asked_of(bus, drive, (DRIVE, way_out), &nothing()).await?;
                }
            }

            Self::LookAtTheHealth(disk) => {
                if let (Some(health), Some(drive)) = (&disk.health, &disk.drive) {
                    health.look_again(bus, drive).await?;
                }
            }

            Self::Test { disk, is_thorough } => {
                if let (Some(health), Some(drive)) = (&disk.health, &disk.drive) {
                    health.test(bus, drive, is_thorough).await?;
                }
            }

            Self::StopTheTest(disk) => {
                if let (Some(health), Some(drive)) = (&disk.health, &disk.drive) {
                    health.stop_the_test(bus, drive).await?;
                }
            }

            Self::OpenAnImage(path) => {
                image_opened(bus, &path).await?;
            }

            Self::CloseTheImage(disk) => {
                if !matches!(disk.kind, Kind::Image(_)) {
                    return Err(Error::DoesNotFit {
                        device: disk.device,
                    });
                }

                for part in disk.parts() {
                    closed(bus, part).await?;
                }

                asked_of(bus, &disk.block, (LOOP, "Delete"), &nothing()).await?;
            }

            Self::Stop(job) => {
                asked_of(bus, &job.path, (JOB, "Cancel"), &nothing()).await?;
            }
        }

        Ok(Done::Nothing)
    }
}

impl Fill {
    fn options(&self) -> Options<'_> {
        let mut options = Options::from([("update-partition-type", Variant::from(true))]);

        options
            .extend((!self.name.is_empty()).then(|| ("label", Variant::from(self.name.as_str()))));
        options.extend(self.erases.then(|| ("erase", Variant::from("zero"))));
        options.extend(
            self.belongs_to_whom()
                .then(|| ("take-ownership", Variant::from(true))),
        );

        if let Some(passphrase) = &self.passphrase {
            options.insert("encrypt.passphrase", Variant::from(passphrase.reveal()));
            options.insert("encrypt.type", Variant::from("luks2"));
        }

        options
    }

    fn belongs_to_whom(&self) -> bool {
        ["ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs"].contains(&self.format.as_str())
    }
}

async fn emptied(bus: &Connection, part: &Part) -> Result<Options<'static>> {
    if part.is_in_the_tables {
        return Ok(Options::from([("tear-down", Variant::from(true))]));
    }

    shut(bus, part).await?;
    Ok(Options::new())
}

pub async fn shut(bus: &Connection, part: &Part) -> Result<()> {
    closed(bus, part).await?;

    if part.opened.is_some() {
        let nothing = (Options::new(),);

        asked_of(bus, &part.block, (ENCRYPTED, "Lock"), &nothing).await?;
    }

    Ok(())
}

pub async fn image_opened(bus: &Connection, image: &Path) -> Result<OwnedObjectPath> {
    let file = File::open(image).map_err(|source| Error::Read {
        path: image.to_path_buf(),
        source,
    })?;
    let options = Options::from([("read-only", Variant::from(true))]);

    let opened = bus
        .call_method(
            Some(UDISKS),
            MANAGER_AT,
            Some(MANAGER),
            "LoopSetup",
            &(Fd::from(&file), options),
        )
        .await?;

    Ok(opened.body().deserialize()?)
}

async fn opened(bus: &Connection, part: &Part) -> Result<Done> {
    match (&part.holds, part.at.first()) {
        (_, Some(at)) => Ok(Done::Opened(at.clone())),

        (Holds::Locked, None) => Err(Error::Locked {
            device: part.device.clone(),
        }),

        (Holds::Swap { .. }, None) => {
            asked_of(bus, part.inner(), (SWAP, "Start"), &(Options::new(),)).await?;
            Ok(Done::Nothing)
        }

        _ => mounted(bus, part.inner()).await,
    }
}

pub async fn mounted(bus: &Connection, block: &OwnedObjectPath) -> Result<Done> {
    let at: String = asked_of(bus, block, (FILESYSTEM, "Mount"), &(Options::new(),))
        .await?
        .body()
        .deserialize()?;

    Ok(Done::Opened(PathBuf::from(at)))
}

pub async fn closed(bus: &Connection, part: &Part) -> Result<()> {
    if let Holds::Swap { is_used: true } = part.holds {
        asked_of(bus, part.inner(), (SWAP, "Stop"), &(Options::new(),)).await?;
    }

    for _ in &part.at {
        let closed = asked_of(
            bus,
            part.inner(),
            (FILESYSTEM, "Unmount"),
            &(Options::new(),),
        )
        .await;

        match closed.map_err(Error::from) {
            Ok(_) | Err(Error::NotOpen) => {}
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

async fn resized(
    bus: &Connection,
    part: &Part,
    size: u64,
    passphrase: Option<&Secret>,
) -> Result<()> {
    const WHOLE: u64 = 0;

    let of_the_files = async |size: u64| -> Result<()> {
        if matches!(part.holds, Holds::Files(_)) {
            let to = (size, Options::new());

            asked_of(bus, part.inner(), (FILESYSTEM, "Resize"), &to).await?;
        }

        Ok(())
    };
    let of_the_lock = async |size: u64| -> Result<()> {
        if part.is_encrypted {
            let options: Options<'_> = passphrase
                .map(|passphrase| ("passphrase", Variant::from(passphrase.reveal())))
                .into_iter()
                .collect();
            let to = (size, options);

            asked_of(bus, &part.block, (ENCRYPTED, "Resize"), &to).await?;
        }

        Ok(())
    };
    let of_the_part = async || -> Result<()> {
        let to = (size, Options::new());

        asked_of(bus, &part.block, (PARTITION, "Resize"), &to).await?;
        Ok(())
    };

    if part.holds == Holds::Locked {
        return Err(Error::Locked {
            device: part.device.clone(),
        });
    }

    if size < part.size {
        let room = room_within(part, size)?;

        put_in_order(bus, part).await?;
        of_the_files(room).await?;
        of_the_lock(room).await?;
        of_the_part().await
    } else {
        of_the_part().await?;
        of_the_lock(WHOLE).await?;
        of_the_files(WHOLE).await
    }
}

fn room_within(part: &Part, size: u64) -> Result<u64> {
    if !matches!(part.holds, Holds::Files(_)) {
        return Err(Error::DoesNotFit {
            device: part.device.clone(),
        });
    }

    if part.is_encrypted && part.opened_size.is_none() {
        return Err(Error::Locked {
            device: part.device.clone(),
        });
    }

    part.room_at(size).ok_or_else(|| Error::LeavesNoRoom {
        device: part.device.clone(),
        size,
    })
}

async fn put_in_order(bus: &Connection, part: &Part) -> Result<()> {
    if !matches!(part.holds, Holds::Files(_)) || !part.at.is_empty() {
        return Ok(());
    }

    match looked_through(bus, part, "Repair").await {
        Ok(Done::Damaged) => Err(Error::Damaged {
            device: part.device.clone(),
        }),
        Ok(_) | Err(Error::NotSupported { .. }) => Ok(()),
        Err(error) => Err(error),
    }
}

async fn looked_through(bus: &Connection, part: &Part, method: &str) -> Result<Done> {
    let is_sound: bool = asked_of(bus, part.inner(), (FILESYSTEM, method), &(Options::new(),))
        .await?
        .body()
        .deserialize()?;

    Ok(if is_sound { Done::Sound } else { Done::Damaged })
}

#[cfg(test)]
mod tests {
    use super::room_within;
    use crate::{
        disk::{Holds, MEBIBYTE, Part},
        error::Error,
    };

    fn unlocked(size: u64, inner: Option<u64>) -> Part {
        Part {
            is_encrypted: true,
            opened_size: inner,
            ..Part::imagined("sdz1", 1, 0, size, Holds::Files("ext4".to_owned()))
        }
    }

    #[test]
    fn a_part_is_not_cut_to_the_head_of_its_lock() {
        let part = unlocked(300 * MEBIBYTE, Some(284 * MEBIBYTE));

        assert_eq!(room_within(&part, 80 * MEBIBYTE).unwrap(), 64 * MEBIBYTE);

        for size in [0, 15 * MEBIBYTE, 16 * MEBIBYTE, 17 * MEBIBYTE - 1] {
            assert!(matches!(
                room_within(&part, size),
                Err(Error::LeavesNoRoom { .. })
            ));
        }
    }

    #[test]
    fn a_part_is_not_made_smaller_where_what_it_holds_does_not_shrink_with_it() {
        let unknown = unlocked(300 * MEBIBYTE, None);
        let volumes = Part {
            holds: Holds::Other("LVM2_member".to_owned()),
            ..unlocked(300 * MEBIBYTE, Some(284 * MEBIBYTE))
        };

        assert!(matches!(
            room_within(&unknown, 80 * MEBIBYTE),
            Err(Error::Locked { .. })
        ));
        assert!(matches!(
            room_within(&volumes, 80 * MEBIBYTE),
            Err(Error::DoesNotFit { .. })
        ));
    }
}
