use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
};

use vde_status::{Drive, Make};
use vde_toolkit::{
    Button, Desk, Dialog, Element, Text, Tone, Typing,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};
use vde_work::{MOUNTED, Space, unescaped};

use crate::{
    files::{Files, Message},
    pictures::Wanted,
    plugged::{self, Plug},
    properties::{how_full, said},
    words,
};

#[derive(Clone, Debug)]
pub enum Subject {
    Drive(Box<Drive>),
    ThisComputer,
}

#[derive(Clone, Debug)]
pub enum Said {
    About(Subject),
    Gathered(u64, Facts),
    Typed(String),
    Rename,
    Close,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub name: String,
    pub space: Option<Space>,
    pub size: u64,
    pub format: String,
    pub device: Option<PathBuf>,
    pub at: Option<PathBuf>,
    pub is_read_only: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Mounted {
    pub format: String,
    device: String,
    is_read_only: bool,
}

#[derive(Debug)]
pub struct Shown {
    subject: Subject,
    facts: Option<Facts>,
    typed: String,
    number: u64,
}

impl Subject {
    fn name(&self) -> String {
        match self {
            Self::Drive(drive) => drive.called(),
            Self::ThisComputer => words::place_this_computer().to_owned(),
        }
    }

    fn at(&self) -> Option<PathBuf> {
        match self {
            Self::Drive(drive) => drive.at.clone(),
            Self::ThisComputer => Some(PathBuf::from(plugged::THIS_COMPUTER)),
        }
    }
}

impl Shown {
    fn renamed_to(&self) -> Option<(&Drive, &str)> {
        let Subject::Drive(drive) = &self.subject else {
            return None;
        };
        let name = self.typed.trim();

        (drive.can_be_renamed() && !name.is_empty() && name != drive.label)
            .then_some((&**drive, name))
    }
}

impl Files {
    pub fn about_a_drive(&mut self, said: Said, desk: &mut Desk<Message>) {
        match said {
            Said::About(subject) => {
                let number = self.drive.as_ref().map_or(0, |shown| shown.number) + 1;
                let typed = match &subject {
                    Subject::Drive(drive) => drive.label.clone(),
                    Subject::ThisComputer => String::new(),
                };

                gather(&subject, number, desk);
                self.drive = Some(Shown {
                    subject,
                    facts: None,
                    typed,
                    number,
                });
            }

            Said::Gathered(number, facts) => {
                if let Some(shown) = self.drive.as_mut().filter(|shown| shown.number == number) {
                    shown.facts = Some(facts);
                }
            }

            Said::Typed(typed) => {
                if let Some(shown) = &mut self.drive {
                    shown.typed = typed;
                }
            }

            Said::Close => self.drive = None,

            Said::Rename => {
                let renamed = self
                    .drive
                    .as_ref()
                    .and_then(Shown::renamed_to)
                    .map(|(drive, name)| (drive.clone(), name.to_owned()));

                if let Some((drive, name)) = renamed {
                    self.plug(Plug::Rename(drive, name), desk);
                }
            }
        }
    }

    pub fn look_at_the_drive_again(&mut self, desk: &Desk<Message>) {
        let Some(shown) = &mut self.drive else {
            return;
        };
        let Subject::Drive(drive) = &mut shown.subject else {
            return;
        };

        if let Some(now) = self
            .plugged
            .drives
            .iter()
            .find(|now| now.device == drive.device)
        {
            **drive = now.clone();
            shown.number += 1;
            gather(&shown.subject, shown.number, desk);
        }
    }
}

fn gather(subject: &Subject, number: u64, desk: &Desk<Message>) {
    let (subject, post) = (subject.clone(), desk.post());

    thread::spawn(move || {
        let mounts = fs::read_to_string(MOUNTED).unwrap_or_default();
        let space = subject.at().and_then(|at| Space::at(&at));

        let facts = gathered(&subject, &mounts, space);

        post.send(Message::Drive(Said::Gathered(number, facts)))
    });
}

fn gathered(subject: &Subject, mounts: &str, space: Option<Space>) -> Facts {
    let at = subject.at();
    let mounted = at.as_deref().and_then(|at| mounted_at(mounts, at));
    let drive = match subject {
        Subject::Drive(drive) => Some(&**drive),
        Subject::ThisComputer => None,
    };

    let format = drive
        .map(|drive| drive.format.clone())
        .filter(|format| !format.is_empty())
        .or_else(|| Some(mounted.as_ref()?.format.clone()))
        .unwrap_or_default();
    let device = drive
        .map(|drive| drive.device.clone())
        .filter(|device| !device.as_os_str().is_empty())
        .or_else(|| Some(PathBuf::from(&mounted.as_ref()?.device)));

    Facts {
        name: subject.name(),
        size: drive.map_or_else(|| space.map_or(0, |space| space.whole), |drive| drive.size),
        space,
        format: called(&format),
        device,
        at,
        is_read_only: drive.is_some_and(|drive| drive.is_read_only)
            || mounted.is_some_and(|mounted| mounted.is_read_only),
    }
}

pub fn mounted_at(mounts: &str, at: &Path) -> Option<Mounted> {
    const PLACE: usize = 4;
    const OPTIONS: usize = 5;

    mounts.lines().rev().find_map(|line| {
        let (mount, source) = line.split_once(" - ")?;
        let mount: Vec<&str> = mount.split(' ').collect();
        let mut source = source.split(' ');

        (unescaped(mount.get(PLACE)?) == at).then_some(Mounted {
            format: source.next()?.to_owned(),
            device: unescaped(source.next()?).display().to_string(),
            is_read_only: mount.get(OPTIONS)?.split(',').any(|option| option == "ro"),
        })
    })
}

pub fn called(format: &str) -> String {
    match format {
        "ext2" => "Ext2",
        "ext3" => "Ext3",
        "ext4" => "Ext4",
        "btrfs" => "Btrfs",
        "xfs" => "XFS",
        "f2fs" => "F2FS",
        "zfs" => "ZFS",
        "vfat" => "FAT",
        "exfat" => "exFAT",
        "ntfs" | "ntfs3" => "NTFS",
        "iso9660" => "ISO 9660",
        "udf" => "UDF",
        "tmpfs" => words::drive_format_memory(),
        "cifs" | "smb3" => words::drive_format_windows(),
        "nfs" | "nfs4" => "NFS",
        other => other,
    }
    .to_owned()
}

pub fn rows(facts: &Facts) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();

    if facts.space.is_none() && facts.size > 0 {
        rows.push((words::sort_size(), sized(facts.size)));
    }

    if !facts.format.is_empty() {
        rows.push((words::drive_formatted_as(), facts.format.clone()));
    }

    rows.extend(
        facts
            .device
            .as_ref()
            .map(|device| (words::drive_device(), device.display().to_string())),
    );

    match &facts.at {
        Some(at) => {
            rows.push((words::drive_mounted_at(), at.display().to_string()));
            rows.push((
                words::drive_access(),
                if facts.is_read_only {
                    words::drive_read_only()
                } else {
                    words::drive_read_write()
                }
                .to_owned(),
            ));
        }

        None => rows.push((
            words::drive_mounted_at(),
            words::drive_not_mounted().to_owned(),
        )),
    }

    rows
}

pub fn dialog(files: &Files) -> Option<Dialog<Message>> {
    const WIDE: f32 = 440.0;
    const WHAT_STAYS: f32 = 40.0 + 56.0 + 14.0 + 2.0 * 16.0;
    const ROW: f32 = 44.0;
    const HOW_FULL: f32 = 66.0;
    const NAMING: f32 = 78.0;
    const SIDE: u32 = 52;

    let shown = files.drive.as_ref()?;
    let icon = match &shown.subject {
        Subject::Drive(drive) if drive.make != Make::BuiltIn => "drive-removable-media",
        _ => "drive-harddisk",
    };
    let picture = files.pictures.of(Wanted::Icon {
        name: icon.to_owned(),
        side: SIDE * 2,
    });

    let sign = picture.map_or_else(
        || Element::icon(Icon::Drive, None),
        |picture| Element::Picture(picture, SIDE as f32),
    );
    let named = Element::close(vec![
        Element::Text(Text {
            text: shown.subject.name(),
            size: Size::Large,
            tone: Tone::Plain,
            is_bold: true,
        }),
        Element::Text(Text {
            text: words::drive_label().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ]);

    let mut parts = vec![Element::row(vec![sign, named]), Element::gap(10.0)];
    let mut tall = WHAT_STAYS;

    if let Some(facts) = &shown.facts {
        let how_full = facts.space.and_then(how_full);
        let told = rows(facts);

        tall += how_full.as_ref().map_or(0.0, |_| HOW_FULL) + ROW * told.len() as f32;
        parts.push(Element::Snug(
            how_full
                .into_iter()
                .chain(told.iter().map(|(name, told)| said(name, told)))
                .collect(),
        ));
    }

    if let Subject::Drive(drive) = &shown.subject
        && drive.can_be_renamed()
    {
        let renames = shown.renamed_to().map(|_| Message::Drive(Said::Rename));

        tall += NAMING;
        parts.push(Element::gap(10.0));
        parts.push(Element::label(common::name()));
        parts.push(Element::gap(2.0));
        parts.push(Element::row(vec![
            Element::Typing(Typing {
                key: "drive name".to_owned(),
                text: shown.typed.clone(),
                unless_typed: words::drive_name_hint().to_owned(),
                icon: Some(Icon::Pencil),
                takes_the_keys: false,
                is_wide: true,
                selects: None,
                typed: Rc::new(|typed| Message::Drive(Said::Typed(typed))),
                entered: renames.clone(),
            }),
            Element::Button(Button {
                text: common::rename().to_owned(),
                icon: None,
                is_main: false,
                means: renames,
            }),
        ]));
    }

    Some(Dialog {
        title: words::menu_properties().to_owned(),
        icon: Icon::Info,
        view: Element::close(parts),
        wide: WIDE,
        tall,
        closed: Message::Drive(Said::Close),
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use vde_work::Space;

    use super::{Facts, Subject, gathered, mounted_at, rows};

    const MOUNTS: &str = "\
22 1 0:20 / / rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw,compress=zstd:3\n\
40 22 8:1 / /run/media/a\\040b ro,nosuid shared:9 - vfat /dev/sda1 rw,uid=1000\n\
41 22 8:2 / /mnt/twice rw shared:10 - ext4 /dev/sdb1 rw\n\
42 41 8:3 / /mnt/twice rw shared:11 - xfs /dev/sdc1 rw\n";

    #[test]
    fn the_file_system_of_a_place_is_that_which_was_mounted_there_last() {
        let at = |place: &str| mounted_at(MOUNTS, Path::new(place));

        assert_eq!(at("/").unwrap().format, "btrfs");
        assert_eq!(at("/mnt/twice").unwrap().device, "/dev/sdc1");
        assert!(at("/run/media/a b").unwrap().is_read_only);
        assert!(!at("/").unwrap().is_read_only);
        assert_eq!(at("/nowhere"), None);
    }

    #[test]
    fn what_is_told_of_this_computer_comes_from_where_it_is_mounted() {
        let space = Space {
            free: 40,
            whole: 100,
        };
        let facts = gathered(&Subject::ThisComputer, MOUNTS, Some(space));

        assert_eq!(
            facts,
            Facts {
                name: "This computer".to_owned(),
                space: Some(space),
                size: 100,
                format: "Btrfs".to_owned(),
                device: Some(PathBuf::from("/dev/nvme0n1p2")),
                at: Some(PathBuf::from("/")),
                is_read_only: false,
            }
        );
        assert_eq!(
            rows(&facts),
            [
                ("File system", "Btrfs".to_owned()),
                ("Device", "/dev/nvme0n1p2".to_owned()),
                ("Mounted at", "/".to_owned()),
                ("Access", "Read and write".to_owned()),
            ]
        );
    }

    #[test]
    fn a_drive_that_is_not_mounted_tells_its_size_and_that_it_is_not() {
        let facts = Facts {
            size: 8_000_000_000,
            format: "FAT".to_owned(),
            ..Facts::default()
        };

        assert_eq!(
            rows(&facts),
            [
                ("Size", "8.0 GB".to_owned()),
                ("File system", "FAT".to_owned()),
                ("Mounted at", "Not mounted".to_owned()),
            ]
        );
    }
}
