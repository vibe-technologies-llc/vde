use std::{path::Path, time::Duration};

use vde_drives::{Deed, Disk, Done, Error, Holds, Kind, OwnErase, Part, Table, Verdict};
use vde_toolkit::{Tone, widgets::Icon};
use vde_words::sized;

use crate::{
    bench::{Errand, Finished, Outcome},
    draft::Stretch,
    words,
};

pub fn sign_of(disk: &Disk) -> Icon {
    match disk.kind {
        Kind::Stick | Kind::Card => Icon::Usb,
        Kind::Image(_) => Icon::Save,
        _ => Icon::Drive,
    }
}

pub fn kind_of(disk: &Disk) -> &'static str {
    match disk.kind {
        Kind::Nvme => words::kind_nvme(),
        Kind::Solid => words::kind_solid(),
        Kind::Spinning => words::kind_spinning(),
        Kind::Stick => words::kind_stick(),
        Kind::Card => words::kind_card(),
        Kind::Disc => words::kind_disc(),
        Kind::Image(_) => words::kind_image(),
        Kind::Together => words::kind_together(),
    }
}

pub fn format_called(format: &str) -> String {
    match format {
        "vfat" => "FAT32",
        "exfat" => "exFAT",
        "ntfs" => "NTFS",
        "btrfs" => "Btrfs",
        "ext2" => "Ext2",
        "ext3" => "Ext3",
        "ext4" => "Ext4",
        "xfs" => "XFS",
        "f2fs" => "F2FS",
        "udf" => "UDF",
        "iso9660" => "ISO 9660",
        "LVM2_member" => "LVM",
        "linux_raid_member" => "RAID",
        "zfs_member" => "ZFS",
        "BitLocker" => "BitLocker",
        other => return other.to_owned(),
    }
    .to_owned()
}

pub fn format_is_for(format: &str) -> &'static str {
    match format {
        "ext4" => words::for_linux(),
        "btrfs" => words::for_linux_with_snapshots(),
        "xfs" => words::for_large_files(),
        "f2fs" => words::for_flash(),
        "vfat" => words::for_everything_small(),
        "exfat" => words::for_everything(),
        "ntfs" => words::for_windows(),
        _ => "",
    }
}

pub fn part_called(part: &Part) -> String {
    match (part.called(), &part.holds) {
        (Some(name), _) => name.to_owned(),
        (None, Holds::Swap { .. }) => words::swap().to_owned(),
        (None, Holds::More(_)) => words::more_parts().to_owned(),
        (None, _) if part.at.iter().any(|at| at == Path::new("/")) => words::system().to_owned(),

        (None, _) if part.at.iter().any(|at| at.starts_with("/boot")) => {
            words::starting().to_owned()
        }

        (None, _) => part
            .number
            .map_or_else(|| words::whole_drive().to_owned(), words::part_number),
    }
}

pub fn name_of(stretch: &Stretch<'_>) -> String {
    stretch
        .part
        .map_or_else(|| words::unused_space().to_owned(), part_called)
}

pub fn format_told(stretch: &Stretch<'_>) -> String {
    let Some(part) = stretch.part else {
        return String::new();
    };

    match &part.holds {
        Holds::Files(format) | Holds::Other(format) => format_called(format),
        Holds::Swap { .. } => words::swap().to_owned(),
        Holds::Locked => words::encrypted().to_owned(),
        Holds::More(_) => words::more_parts().to_owned(),
        Holds::Nothing => words::holds_nothing().to_owned(),
    }
}

pub fn mounted_told(stretch: &Stretch<'_>) -> String {
    let Some(part) = stretch.part else {
        return String::new();
    };
    let root = Path::new("/");

    let at = part
        .at
        .iter()
        .find(|at| *at == root)
        .or_else(|| part.at.first());

    match (&part.holds, at) {
        (_, Some(at)) => at.display().to_string(),
        (Holds::Locked, None) => words::locked().to_owned(),
        (Holds::Swap { is_used: true }, None) => words::in_use().to_owned(),
        (Holds::Files(_), None) => words::not_mounted().to_owned(),
        _ => String::new(),
    }
}

pub fn lock_of(part: &Part) -> Option<Icon> {
    part.is_encrypted.then_some(if part.holds == Holds::Locked {
        Icon::Lock
    } else {
        Icon::Unlocked
    })
}

pub fn is_blank(disk: &Disk) -> bool {
    disk.is_plugged_in
        && disk
            .parts()
            .iter()
            .all(|part| part.number.is_none() && part.holds == Holds::Nothing)
}

pub fn about_of(disk: &Disk) -> String {
    let warmth = disk.health.as_ref().and_then(|health| health.warmth);

    [kind_of(disk).to_owned(), sized(disk.size)]
        .into_iter()
        .chain(warmth.map(warmth_told))
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

pub const fn table_called(table: Table) -> &'static str {
    match table {
        Table::Gpt => "GPT",
        Table::Mbr => "MBR",
    }
}

pub fn verdict_told(verdict: Verdict) -> (&'static str, Tone) {
    match verdict {
        Verdict::Good => (words::healthy(), Tone::Success),
        Verdict::Watch => (words::worth_watching(), Tone::Warning),
        Verdict::Failing => (words::failing(), Tone::Danger),
    }
}

pub fn warmth_told(warmth: f64) -> String {
    words::degrees(vde_words::numbers().decimal(warmth, 0))
}

pub fn speed_told(bytes_a_second: f64) -> String {
    words::a_second(sized(bytes_a_second as u64))
}

pub fn told_left(left: Duration) -> String {
    const MINUTE: u64 = 60;
    const LONGEST_IN_MINUTES: u64 = 90;

    match left.as_secs().div_ceil(MINUTE) {
        0 | 1 => words::left_a_moment().to_owned(),
        minutes if minutes > LONGEST_IN_MINUTES => words::left_hours(minutes.div_ceil(60)),
        minutes => words::left_minutes(minutes),
    }
}

pub fn takes_about(time: Duration) -> String {
    const MINUTE: u64 = 60;
    const LONGEST_IN_MINUTES: u64 = 90;

    match time.as_secs().div_ceil(MINUTE) {
        0 | 1 => words::takes_a_moment().to_owned(),
        minutes if minutes > LONGEST_IN_MINUTES => words::takes_hours(minutes.div_ceil(60)),
        minutes => words::takes_minutes(minutes),
    }
}

pub fn time_to_move(disk: &Disk, size: u64, reads_at: Option<f64>) -> Duration {
    const TIMES_OVER_THE_DRIVE: f64 = 3.0;

    let usual = match disk.kind {
        Kind::Nvme => 900e6,
        Kind::Solid | Kind::Together | Kind::Image(_) => 300e6,
        Kind::Spinning => 90e6,
        Kind::Stick | Kind::Card | Kind::Disc => 25e6,
    };
    let speed = reads_at.map_or(usual, |measured| measured.min(usual * 2.0));

    Duration::from_secs_f64(size as f64 * TIMES_OVER_THE_DRIVE / speed.max(1e6))
}

pub fn way_called(way: OwnErase) -> (&'static str, &'static str) {
    match way {
        OwnErase::Ata {
            is_enhanced: false, ..
        } => (words::way_ata(), words::way_ata_about()),

        OwnErase::Ata {
            is_enhanced: true, ..
        } => (words::way_ata_enhanced(), words::way_ata_enhanced_about()),

        OwnErase::NvmeFormat => (words::way_format(), words::way_format_about()),
        OwnErase::NvmeSanitize => (words::way_sanitize(), words::way_sanitize_about()),
    }
}

pub fn time_of(way: OwnErase) -> String {
    match (way, way.takes()) {
        (_, Some(time)) => takes_about(time),
        (OwnErase::NvmeSanitize, None) => words::takes_up_to_hours().to_owned(),
        (_, None) => words::takes_some_minutes().to_owned(),
    }
}

pub fn power_cut_during(way: OwnErase) -> &'static str {
    match way {
        OwnErase::Ata { .. } => words::power_cut_ata(),
        OwnErase::NvmeFormat => words::power_cut_format(),
        OwnErase::NvmeSanitize => words::power_cut_sanitize(),
    }
}

pub fn file_called(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn told_of_an_errand(errand: &Errand) -> String {
    match errand {
        Errand::SavesADisk(disk, _) => words::doing_saves(&disk.name),
        Errand::SavesAPart(part, _) => words::doing_saves(part_called(part)),
        Errand::Writes(disk, from, _) => words::doing_writes(&disk.name, file_called(from)),
        Errand::Measures(disk) => words::doing_measures(&disk.name),
        Errand::Moves { name, .. } => words::doing_moves(name),

        Errand::Does(deed) => match deed {
            Deed::Format(part, _) => words::doing_formats(part_called(part)),
            Deed::Make { disk, .. } => words::doing_makes(&disk.name),

            Deed::Clear { disk, .. } | Deed::EraseItself(disk, _) => {
                words::doing_erases(&disk.name)
            }

            Deed::Remove(part) => words::doing_removes(part_called(part)),
            Deed::Resize { part, .. } => words::doing_resizes(part_called(part)),
            Deed::Check(part) => words::doing_checks(part_called(part)),
            Deed::Mend(part) => words::doing_mends(part_called(part)),
            Deed::Close(part) | Deed::Lock(part) => words::doing_closes(part_called(part)),
            Deed::TakeOut(disk) => words::doing_takes_out(&disk.name),

            Deed::Open(part) | Deed::Unlock(part, _) => words::doing_opens(part_called(part)),
            _ => words::doing_changes().to_owned(),
        },
    }
}

pub fn told_of_the_end(finished: &Finished) -> Option<(String, String)> {
    let what = told_of_an_errand(&finished.errand);

    match (&*finished.outcome, &finished.errand) {
        (Outcome::Failed(Error::Stopped | Error::Dismissed), _) => None,

        (Outcome::Failed(error), _) => Some((words::did_not_work(what), told_of_an_error(error))),

        (Outcome::Saved(saved, into), _) if saved.unreadable > 0 => {
            let size = sized(saved.unreadable);

            Some(match &saved.beside_the_earlier {
                Some(beside) => (
                    words::image_is_saved(file_called(beside)),
                    words::image_has_gaps_and_the_earlier_stays(file_called(into), size),
                ),
                None => (
                    words::image_is_saved(file_called(into)),
                    words::image_has_gaps(size),
                ),
            })
        }

        (Outcome::Saved(_, into), _) => {
            Some((words::image_is_saved(file_called(into)), String::new()))
        }

        (Outcome::Written, Errand::Writes(disk, ..)) => Some((
            words::image_is_written(&disk.name),
            words::image_is_checked().to_owned(),
        )),

        (Outcome::Did(Done::Sound), Errand::Does(Deed::Mend(part))) => {
            Some((words::is_mended(part_called(part)), String::new()))
        }

        (Outcome::Did(Done::Sound), Errand::Does(Deed::Check(part))) => {
            Some((words::is_sound(part_called(part)), String::new()))
        }

        (Outcome::Did(Done::Damaged), Errand::Does(Deed::Mend(part))) => Some((
            words::is_not_mended(part_called(part)),
            words::is_not_mended_about().to_owned(),
        )),

        (Outcome::Did(Done::Damaged), Errand::Does(Deed::Check(part))) => Some((
            words::is_damaged(part_called(part)),
            words::is_damaged_about().to_owned(),
        )),

        (Outcome::Did(_), Errand::Does(Deed::Format(part, _))) => {
            Some((words::is_formatted(part_called(part)), String::new()))
        }

        (Outcome::Moved { unreadable }, Errand::Moves { name, .. }) => Some((
            words::is_moved(name),
            if *unreadable > 0 {
                words::image_has_gaps(sized(*unreadable))
            } else {
                String::new()
            },
        )),

        (Outcome::Did(_), Errand::Does(Deed::Clear { disk, .. } | Deed::EraseItself(disk, _))) => {
            Some((words::is_erased(&disk.name), String::new()))
        }

        (Outcome::Did(_), Errand::Does(Deed::Resize { part, .. })) => {
            Some((words::is_resized(part_called(part)), String::new()))
        }

        (Outcome::Did(_), Errand::Does(Deed::TakeOut(disk))) => {
            Some((words::can_be_taken_out(&disk.name), String::new()))
        }

        _ => None,
    }
}

pub fn told_of_an_error(error: &Error) -> String {
    match error {
        Error::OfTheMachine { .. } => words::error_of_the_machine().to_owned(),
        Error::Locked { .. } => words::error_locked().to_owned(),

        Error::DoesNotFit { .. } | Error::LeavesNoRoom { .. } => {
            words::error_does_not_fit().to_owned()
        }

        Error::TableNotUnderstood { .. } => words::error_table_not_understood().to_owned(),
        Error::NewPlaceNotKnown { .. } => words::error_new_place_not_known().to_owned(),
        Error::NotNoted { .. } => words::error_not_noted().to_owned(),
        Error::SharesItsDrive { .. } => words::error_shares_its_drive().to_owned(),
        Error::NotErased => words::error_not_erased().to_owned(),
        Error::Damaged { .. } => words::is_damaged_about().to_owned(),
        Error::GivesNothing { .. } => words::error_gives_nothing().to_owned(),
        Error::NotOpen => words::error_not_open().to_owned(),
        Error::Busy => words::error_busy().to_owned(),
        Error::NotAllowed => words::error_not_allowed().to_owned(),
        Error::Dismissed | Error::Stopped => words::error_stopped().to_owned(),
        Error::WrongPassphrase => words::error_wrong_passphrase().to_owned(),
        Error::Refused { .. } => words::error_refused().to_owned(),
        Error::NotSupported { .. } => words::error_not_supported().to_owned(),
        Error::NotReached(_) => words::error_not_reached().to_owned(),

        Error::TooLarge { path, drive } => words::error_too_large(sized(*drive), file_called(path)),

        Error::StartsNothing { path } => words::error_starts_nothing(file_called(path)),
        Error::CannotBeSplit { path } => words::error_cannot_be_split(file_called(path)),
        Error::Gone { .. } => words::error_gone().to_owned(),
        Error::Differs { .. } => words::error_differs().to_owned(),
        Error::Image(error) => words::error_image(vde_words::reason(error)),

        Error::Read { path, source } => {
            words::error_read(path.display(), vde_words::reason(source))
        }

        Error::Write { path, source } => {
            words::error_write(path.display(), vde_words::reason(source))
        }
    }
}
