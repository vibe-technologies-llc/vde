use std::time::Duration;

use zbus::{Connection, Variant};

use crate::{
    disk::Disk,
    error::{Error, Result},
    job::{Job, Task},
    objects::{
        ATA, About, BLOCK, NAMESPACE, NVME, Objects, Options, asked_of, read, taken, written,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnErase {
    Ata { is_enhanced: bool, minutes: u32 },
    NvmeFormat,
    NvmeSanitize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnErases {
    pub ways: Vec<OwnErase>,
    pub is_frozen: bool,
}

impl OwnErase {
    pub fn takes(self) -> Option<Duration> {
        match self {
            Self::Ata { minutes, .. } => Some(Duration::from_secs(u64::from(minutes) * 60)),
            Self::NvmeFormat | Self::NvmeSanitize => None,
        }
    }

    pub const fn goes_on_after_a_power_cut(self) -> bool {
        matches!(self, Self::NvmeSanitize)
    }
}

impl OwnErases {
    pub(crate) fn of(drive: &About) -> Self {
        if let Some(nvme) = drive.get(NVME) {
            let knows_sanitizing = !written(nvme, "SanitizeStatus").is_empty();

            return Self {
                ways: std::iter::once(OwnErase::NvmeFormat)
                    .chain(knows_sanitizing.then_some(OwnErase::NvmeSanitize))
                    .collect(),
                is_frozen: false,
            };
        }

        let Some(ata) = drive.get(ATA) else {
            return Self::default();
        };
        let ways = [
            (false, "SecurityEraseUnitMinutes"),
            (true, "SecurityEnhancedEraseUnitMinutes"),
        ]
        .into_iter()
        .filter_map(|(is_enhanced, key)| {
            let minutes = taken::<i32>(ata, key)?;

            u32::try_from(minutes)
                .ok()
                .filter(|minutes| *minutes > 0)
                .map(|minutes| OwnErase::Ata {
                    is_enhanced,
                    minutes,
                })
        })
        .collect();

        Self {
            ways,
            is_frozen: taken(ata, "SecurityFrozen").unwrap_or(false),
        }
    }
}

pub async fn erases_itself(bus: &Connection, disk: &Disk, way: OwnErase) -> Result<()> {
    let Some(drive) = disk.drive.as_ref().filter(|_| !disk.is_plugged_in) else {
        return Err(Error::DoesNotFit {
            device: disk.device.clone(),
        });
    };
    let in_the_same_drive = Disk::all_in(&read(bus).await?)
        .iter()
        .filter(|other| other.drive.as_ref() == Some(drive))
        .count();

    if in_the_same_drive != 1 {
        return Err(Error::SharesItsDrive {
            device: disk.device.clone(),
        });
    }

    match way {
        OwnErase::Ata { is_enhanced, .. } => {
            let options = Options::from([("enhanced", Variant::from(is_enhanced))]);

            asked_of(bus, drive, (ATA, "SecurityEraseUnit"), &(options,)).await?;
        }

        OwnErase::NvmeFormat => {
            let options = Options::from([("secure_erase", Variant::from("user_data"))]);

            asked_of(
                bus,
                &disk.block,
                (NAMESPACE, "FormatNamespace"),
                &(options,),
            )
            .await?;
        }

        OwnErase::NvmeSanitize => {
            let started = ("block-erase", Options::new());

            asked_of(bus, drive, (NVME, "SanitizeStart"), &started).await?;
            is_sanitized(bus, disk).await?;
        }
    }

    asked_of(bus, &disk.block, (BLOCK, "Rescan"), &(Options::new(),)).await?;
    Ok(())
}

async fn is_sanitized(bus: &Connection, disk: &Disk) -> Result<()> {
    const BETWEEN: Duration = Duration::from_secs(2);

    loop {
        std::thread::sleep(BETWEEN);

        let objects = read(bus).await?;
        let is_at_work = Job::all_in(&objects)
            .iter()
            .any(|job| job.task == Task::Erases && job.is_on(disk));

        match sanitizing(&objects, disk).as_deref() {
            Some(_) if is_at_work => {}
            Some("inprogress") => {}
            Some("failure") => return Err(Error::NotErased),

            None => {
                return Err(Error::Gone {
                    device: disk.device.clone(),
                });
            }

            Some(_) => return Ok(()),
        }
    }
}

fn sanitizing(objects: &Objects, disk: &Disk) -> Option<String> {
    let drive = objects.get(disk.drive.as_ref()?)?.get(NVME)?;

    Some(written(drive, "SanitizeStatus"))
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Duration};

    use zbus::{OwnedVariant, Variant};

    use super::{OwnErase, OwnErases};
    use crate::objects::{ATA, About, NVME};

    fn said(all: &[(&str, Variant<'_>)]) -> HashMap<String, OwnedVariant> {
        all.iter()
            .map(|(key, value)| ((*key).to_owned(), value.try_to_owned().unwrap()))
            .collect()
    }

    #[test]
    fn a_drive_offers_only_what_it_says_it_can_and_how_long_that_takes() {
        let drive = About::from([(
            ATA.to_owned(),
            said(&[
                ("SecurityEraseUnitMinutes", Variant::from(90_i32)),
                ("SecurityEnhancedEraseUnitMinutes", Variant::from(0_i32)),
                ("SecurityFrozen", Variant::from(true)),
            ]),
        )]);
        let erases = OwnErases::of(&drive);

        assert_eq!(
            erases.ways,
            [OwnErase::Ata {
                is_enhanced: false,
                minutes: 90,
            }]
        );
        assert!(erases.is_frozen);
        assert_eq!(erases.ways[0].takes(), Some(Duration::from_secs(90 * 60)));
    }

    #[test]
    fn only_an_nvme_drive_goes_on_by_itself_after_a_power_cut_and_others_offer_nothing() {
        let nvme = |status: &str| {
            let said = said(&[("SanitizeStatus", Variant::from(status))]);

            OwnErases::of(&About::from([(NVME.to_owned(), said)])).ways
        };
        let ways = nvme("never_sanitized");

        assert_eq!(nvme(""), [OwnErase::NvmeFormat]);

        assert_eq!(ways, [OwnErase::NvmeFormat, OwnErase::NvmeSanitize]);
        assert!(!ways[0].goes_on_after_a_power_cut());
        assert!(ways[1].goes_on_after_a_power_cut());
        assert_eq!(OwnErases::of(&About::new()), OwnErases::default());
    }
}
