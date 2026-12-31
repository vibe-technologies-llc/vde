use std::{path::PathBuf, rc::Rc};

use vde_core::Secret;
use vde_drives::{Deed, Disk, Fill, Free, Holds, Image, Part, Resizes, Table};
use vde_toolkit::{
    Dialog, Drops, Element, Menus, SecretTyping, Setting, Tone, Typing,
    widgets::{Entry, Icon, Size},
};
use vde_words::{common, sized};

use crate::{
    app::Message,
    bench::{Errand, Seen},
    naming::{file_called, format_called, format_is_for, part_called},
    parts::{View, button, dangerous, main_button, prose},
    sizing::{MEBIBYTE, Sizing},
    words,
};

const WIDE: f32 = 420.0;

#[derive(Clone, Debug)]
pub enum Asks {
    Fills(Filling),
    Erases(Erasing),
    Resizes(Resizing),
    Names {
        part: Box<Part>,
        name: String,
    },
    Unlocks {
        part: Box<Part>,
        secret: Secret,
        is_wrong: bool,
    },
    ChangesPassphrase {
        part: Box<Part>,
        old: Secret,
        new: [Secret; 2],
    },
}

#[derive(Clone, Debug)]
pub enum Place {
    Part(Box<Part>),
    Free(Box<Disk>, Free),
}

#[derive(Clone, Debug)]
pub struct Filling {
    pub place: Place,
    pub sizing: Sizing,
    pub format: String,
    pub name: String,
    pub is_encrypted: bool,
    pub passphrase: [Secret; 2],
    pub erases: bool,
    pub typed: String,
}

#[derive(Clone, Debug)]
pub enum Erase {
    Part(Box<Part>),
    Disk(Box<Disk>, Option<Table>),
    Image(Box<Disk>, PathBuf, Image),
}

#[derive(Clone, Debug)]
pub struct Erasing {
    pub what: Erase,
    pub typed: String,
}

#[derive(Clone, Debug)]
pub struct Resizing {
    pub part: Box<Part>,
    pub sizing: Sizing,
    pub passphrase: Secret,
}

struct Lost {
    name: String,
    bytes: Option<u64>,
}

impl Filling {
    pub fn of(place: Place, seen: &Seen) -> Self {
        const LEAST: u64 = 16 * MEBIBYTE;

        let (size, name) = match &place {
            Place::Part(part) => (part.size, part.called().unwrap_or_default().to_owned()),
            Place::Free(_, free) => (free.size, String::new()),
        };
        let is_on_a_stick = match &place {
            Place::Part(part) => seen.disk_of(part).is_some_and(|disk| disk.is_plugged_in),
            Place::Free(disk, _) => disk.is_plugged_in,
        };
        let wanted: &[&str] = if is_on_a_stick {
            &["exfat", "vfat", "ext4"]
        } else {
            &["ext4", "btrfs"]
        };
        let format = wanted
            .iter()
            .find(|format| can_be_made(seen, format))
            .unwrap_or(&"ext4");

        Self {
            format: (*format).to_owned(),
            is_encrypted: false,
            passphrase: Default::default(),
            erases: false,
            typed: String::new(),
            sizing: Sizing::of(size, LEAST.min(size), size),
            place,
            name,
        }
    }

    fn lost(&self, seen: &Seen) -> Option<Lost> {
        match &self.place {
            Place::Part(part) => lost_with(part, seen),
            Place::Free(..) => None,
        }
    }

    fn can_be_done(&self, seen: &Seen) -> bool {
        let is_locked_well = !self.is_encrypted
            || (!self.passphrase[0].is_empty() && self.passphrase[0] == self.passphrase[1]);

        is_locked_well
            && self.sizing.size().is_some()
            && self
                .lost(seen)
                .is_none_or(|lost| lost.is_meant(&self.typed))
    }

    fn errand(&self) -> Errand {
        let fill = Fill {
            format: self.format.clone(),
            name: fitted(&self.name, &self.format),
            passphrase: self.is_encrypted.then(|| self.passphrase[0].clone()),
            erases: self.erases,
        };

        Errand::Does(match &self.place {
            Place::Part(part) => Deed::Format(part.clone(), fill),

            Place::Free(disk, free) => Deed::Make {
                disk: disk.clone(),
                free: *free,
                size: self.sizing.size().unwrap_or(self.sizing.most),
                fill,
            },
        })
    }
}

impl Erasing {
    fn lost(&self, seen: &Seen) -> Option<Lost> {
        match &self.what {
            Erase::Part(part) => lost_with(part, seen),

            Erase::Disk(disk, _) | Erase::Image(disk, ..) => {
                let holds_something = disk.parts().iter().any(|part| part.holds != Holds::Nothing);
                let used: Vec<u64> = disk
                    .parts()
                    .iter()
                    .filter_map(|part| Some(seen.used.get(&part.device)?.0))
                    .collect();

                holds_something.then(|| Lost {
                    name: disk.name.clone(),
                    bytes: (!used.is_empty()).then(|| used.iter().sum()),
                })
            }
        }
    }

    fn errand(&self) -> Errand {
        match &self.what {
            Erase::Part(part) => Errand::Does(Deed::Remove(part.clone())),

            Erase::Disk(disk, table) => Errand::Does(Deed::Clear {
                disk: disk.clone(),
                table: *table,
                erases: false,
            }),

            Erase::Image(disk, path, image) => Errand::Writes(disk.clone(), path.clone(), *image),
        }
    }
}

impl Resizing {
    pub fn of(part: &Part, seen: &Seen) -> Option<Self> {
        const LEAST: u64 = 16 * MEBIBYTE;

        let Holds::Files(format) = &part.holds else {
            return None;
        };
        let format = seen.abilities.of(format)?;
        let is_open = !part.at.is_empty();
        let can = |resizes: Resizes| match resizes {
            Resizes::Never => false,
            Resizes::WhileClosed => !is_open,
            Resizes::Always => true,
        };

        let used = seen.used.get(&part.device).map(|(used, _)| *used);
        let least = match used {
            _ if !can(format.shrinks) => part.size,
            Some(used) => (part.head() + used + used / 10 + LEAST).min(part.size),
            None => (part.head() + LEAST).min(part.size),
        };
        let most = if can(format.grows) {
            part.size + free_after(part, seen)
        } else {
            part.size
        };

        (least < most).then(|| Self {
            part: Box::new(part.clone()),
            sizing: Sizing::of(part.size, least, most),
            passphrase: Secret::default(),
        })
    }
}

impl Lost {
    fn is_meant(&self, typed: &str) -> bool {
        typed.trim() == self.name.trim()
    }
}

impl Asks {
    pub fn errand(&self) -> Errand {
        match self {
            Self::Fills(filling) => filling.errand(),
            Self::Erases(erasing) => erasing.errand(),

            Self::Resizes(resizing) => Errand::Does(Deed::Resize {
                part: resizing.part.clone(),
                size: resizing.sizing.size().unwrap_or(resizing.part.size),
                passphrase: (!resizing.passphrase.is_empty()).then(|| resizing.passphrase.clone()),
            }),

            Self::Names { part, name } => Errand::Does(Deed::Rename(
                part.clone(),
                match &part.holds {
                    Holds::Files(format) => fitted(name, format),
                    _ => name.clone(),
                },
            )),

            Self::Unlocks { part, secret, .. } => {
                Errand::Does(Deed::Unlock(part.clone(), secret.clone()))
            }

            Self::ChangesPassphrase { part, old, new } => Errand::Does(Deed::ChangePassphrase {
                part: part.clone(),
                old: old.clone(),
                new: new[0].clone(),
            }),
        }
    }

    pub fn can_be_done(&self, seen: &Seen) -> bool {
        match self {
            Self::Fills(filling) => filling.can_be_done(seen),

            Self::Erases(erasing) => erasing
                .lost(seen)
                .is_none_or(|lost| lost.is_meant(&erasing.typed)),

            Self::Resizes(resizing) => {
                resizing
                    .sizing
                    .size()
                    .is_some_and(|size| size != resizing.part.size)
                    && (!resizing.part.is_encrypted || !resizing.passphrase.is_empty())
            }

            Self::Names { .. } => true,
            Self::Unlocks { secret, .. } => !secret.is_empty(),

            Self::ChangesPassphrase { old, new, .. } => {
                !old.is_empty() && !new[0].is_empty() && new[0] == new[1]
            }
        }
    }

    pub fn dialog(&self, seen: &Seen) -> Dialog<Message> {
        let (title, icon, view) = match self {
            Self::Fills(filling) => self.fills(filling, seen),
            Self::Erases(erasing) => self.erases(erasing, seen),
            Self::Resizes(resizing) => self.resizes(resizing, seen),
            Self::Names { part, name } => self.names(part, name, seen),

            Self::Unlocks {
                part,
                secret,
                is_wrong,
            } => self.unlocks(part, secret, *is_wrong, seen),

            Self::ChangesPassphrase { part, old, new } => {
                self.changes_the_passphrase(part, old, new, seen)
            }
        };

        Dialog {
            view: Element::column(view),
            wide: WIDE,
            tall: 0.0,
            closed: Message::NotNow,
            title,
            icon,
        }
    }

    fn done(&self, seen: &Seen) -> Option<Message> {
        self.can_be_done(seen).then_some(Message::Does)
    }

    fn answers(&self, word: &str, is_dangerous: bool, seen: &Seen) -> View {
        let does = self.done(seen);

        Element::answers(vec![
            button(None, common::cancel(), Some(Message::NotNow)),
            if is_dangerous {
                dangerous("does-it", word, does)
            } else {
                main_button(None, word, does)
            },
        ])
    }

    fn fills(&self, filling: &Filling, seen: &Seen) -> (String, Icon, Vec<View>) {
        let lost = filling.lost(seen);
        let (title, word) = match &filling.place {
            Place::Part(part) if lost.is_some() => (
                words::erase_and_format(part_called(part)),
                words::erase_and_format_it(),
            ),
            Place::Part(part) => (words::format_the(part_called(part)), words::format_it()),
            Place::Free(..) => (words::new_part().to_owned(), words::make_it()),
        };
        let with = |change: fn(&mut Filling, String)| {
            let filling = filling.clone();

            move |text: String| {
                let mut filling = filling.clone();

                change(&mut filling, text);
                Message::Asks(Box::new(Self::Fills(filling)))
            }
        };
        let turned = |change: fn(&mut Filling)| {
            let mut filling = filling.clone();

            change(&mut filling);
            Message::Asks(Box::new(Self::Fills(filling)))
        };

        let mut all: Vec<View> = lost.as_ref().map(warning).into_iter().collect();

        if matches!(filling.place, Place::Free(..)) {
            let kept = filling.clone();

            all.extend(filling.sizing.view(move |sizing| {
                Message::Asks(Box::new(Self::Fills(Filling {
                    sizing,
                    ..kept.clone()
                })))
            }));
        }

        all.extend([
            Element::label(words::new_name()),
            field(
                "name",
                &filling.name,
                words::no_name(),
                true,
                with(|filling, name| filling.name = name),
                self.done(seen),
            ),
            Element::setting(
                words::format(),
                format_is_for(&filling.format),
                Setting::Drops {
                    text: format_called(&filling.format),
                    drops: Drops::Menu(formats_of(filling, seen)),
                },
                None,
            ),
            Element::setting(
                words::encrypt(),
                words::encrypt_about(),
                Setting::Switch {
                    is_on: filling.is_encrypted,
                    turned: turned(|filling| filling.is_encrypted = !filling.is_encrypted),
                },
                None,
            ),
        ]);

        if filling.is_encrypted {
            let secrets = [words::passphrase(), words::passphrase_again()];

            for (place, told) in secrets.into_iter().enumerate() {
                let kept = filling.clone();

                all.push(secret_field(
                    &format!("passphrase-{place}"),
                    &filling.passphrase[place],
                    told,
                    false,
                    move |secret| {
                        let mut filling = kept.clone();

                        filling.passphrase[place] = secret;
                        Message::Asks(Box::new(Self::Fills(filling)))
                    },
                    None,
                ));
            }

            all.push(prose(
                words::passphrase_cannot_be_found(),
                Size::Small,
                Tone::Faint,
            ));
        }

        all.push(Element::setting(
            words::overwrite(),
            words::overwrite_about(),
            Setting::Switch {
                is_on: filling.erases,
                turned: turned(|filling| filling.erases = !filling.erases),
            },
            None,
        ));

        if let Some(lost) = &lost {
            all.extend(typed_name(
                lost,
                &filling.typed,
                with(|filling, typed| filling.typed = typed),
                self.done(seen),
            ));
        }

        all.push(self.answers(word, lost.is_some(), seen));
        (title, Icon::Drive, all)
    }

    fn erases(&self, erasing: &Erasing, seen: &Seen) -> (String, Icon, Vec<View>) {
        let lost = erasing.lost(seen);
        let (title, about, word, sign) = match &erasing.what {
            Erase::Part(part) => (
                words::remove_the(part_called(part)),
                words::remove_about(sized(part.size)),
                words::remove_it(),
                Icon::Trash,
            ),

            Erase::Disk(disk, _) => (
                words::erase_the(&disk.name),
                words::erase_about().to_owned(),
                words::erase_it(),
                Icon::Trash,
            ),

            Erase::Image(disk, path, image) => (
                words::write_onto(&disk.name),
                match image {
                    Image::WholeDrive => words::write_about(file_called(path)),
                    Image::Disc => words::write_disc_about(file_called(path)),
                },
                words::write_it(),
                Icon::Upload,
            ),
        };

        let mut all: Vec<View> = lost.as_ref().map(warning).into_iter().collect();

        all.push(prose(about, Size::Small, Tone::Faint));

        if let Some(lost) = &lost {
            let kept = erasing.clone();

            all.extend(typed_name(
                lost,
                &erasing.typed,
                move |typed| {
                    Message::Asks(Box::new(Self::Erases(Erasing {
                        typed,
                        ..kept.clone()
                    })))
                },
                self.done(seen),
            ));
        }

        all.push(self.answers(word, true, seen));
        (title, sign, all)
    }

    fn resizes(&self, resizing: &Resizing, seen: &Seen) -> (String, Icon, Vec<View>) {
        let kept = resizing.clone();
        let mut all = Vec::from(resizing.sizing.view(move |sizing| {
            Message::Asks(Box::new(Self::Resizes(Resizing {
                sizing,
                ..kept.clone()
            })))
        }));

        if resizing.part.is_encrypted {
            let kept = resizing.clone();

            all.push(secret_field(
                "passphrase",
                &resizing.passphrase,
                words::passphrase(),
                false,
                move |passphrase| {
                    Message::Asks(Box::new(Self::Resizes(Resizing {
                        passphrase,
                        ..kept.clone()
                    })))
                },
                self.done(seen),
            ));
        }

        all.push(prose(words::resize_about(), Size::Small, Tone::Faint));
        all.push(self.answers(words::resize_it(), false, seen));
        (
            words::resize_the(part_called(&resizing.part)),
            Icon::Sliders,
            all,
        )
    }

    fn names(&self, part: &Part, name: &str, seen: &Seen) -> (String, Icon, Vec<View>) {
        let kept = Box::new(part.clone());

        (
            words::rename_the(part_called(part)),
            Icon::Pencil,
            vec![
                field(
                    "name",
                    name,
                    words::no_name(),
                    true,
                    move |name| {
                        Message::Asks(Box::new(Self::Names {
                            part: kept.clone(),
                            name,
                        }))
                    },
                    self.done(seen),
                ),
                self.answers(common::rename(), false, seen),
            ],
        )
    }

    fn unlocks(
        &self,
        part: &Part,
        secret: &Secret,
        is_wrong: bool,
        seen: &Seen,
    ) -> (String, Icon, Vec<View>) {
        let kept = Box::new(part.clone());
        let mut all = vec![secret_field(
            "passphrase",
            secret,
            words::passphrase(),
            true,
            move |secret| {
                Message::Asks(Box::new(Self::Unlocks {
                    part: kept.clone(),
                    is_wrong: false,
                    secret,
                }))
            },
            self.done(seen),
        )];

        if is_wrong {
            all.push(prose(
                words::error_wrong_passphrase(),
                Size::Small,
                Tone::Danger,
            ));
        }

        all.push(self.answers(words::unlock(), false, seen));
        (words::unlock_the(part_called(part)), Icon::Unlocked, all)
    }

    fn changes_the_passphrase(
        &self,
        part: &Part,
        old: &Secret,
        new: &[Secret; 2],
        seen: &Seen,
    ) -> (String, Icon, Vec<View>) {
        let with = |change: fn(&mut Secret, &mut [Secret; 2], Secret)| {
            let (part, old, new) = (Box::new(part.clone()), old.clone(), new.clone());

            move |secret| {
                let (mut old, mut new) = (old.clone(), new.clone());

                change(&mut old, &mut new, secret);
                Message::Asks(Box::new(Self::ChangesPassphrase {
                    part: part.clone(),
                    old,
                    new,
                }))
            }
        };

        (
            words::change_passphrase_of(part_called(part)),
            Icon::Lock,
            vec![
                secret_field(
                    "old",
                    old,
                    words::passphrase_now(),
                    true,
                    with(|old, _, secret| *old = secret),
                    None,
                ),
                secret_field(
                    "new",
                    &new[0],
                    words::passphrase_new(),
                    false,
                    with(|_, new, secret| new[0] = secret),
                    None,
                ),
                secret_field(
                    "again",
                    &new[1],
                    words::passphrase_again(),
                    false,
                    with(|_, new, secret| new[1] = secret),
                    self.done(seen),
                ),
                self.answers(words::change_it(), false, seen),
            ],
        )
    }
}

pub fn can_be_made(seen: &Seen, format: &str) -> bool {
    seen.abilities
        .of(format)
        .is_some_and(|format| format.is_missing.is_none())
}

fn formats_of(filling: &Filling, seen: &Seen) -> Menus<Message> {
    const OFFERED: [&str; 7] = ["ext4", "btrfs", "exfat", "vfat", "ntfs", "xfs", "f2fs"];

    let entries: Vec<Entry<Message>> = OFFERED
        .into_iter()
        .filter(|format| can_be_made(seen, format))
        .map(|format| Entry {
            means: Message::Asks(Box::new(Asks::Fills(Filling {
                format: format.to_owned(),
                ..filling.clone()
            }))),
            icon: if format == filling.format {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: format_called(format),
            about: format_is_for(format).to_owned(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    Rc::new(move || vec![entries.clone()])
}

fn fitted(name: &str, format: &str) -> String {
    let most = match format {
        "vfat" => 11,
        "exfat" => 15,
        "xfs" => 12,
        "ext2" | "ext3" | "ext4" => 16,
        _ => 32,
    };
    let mut fitted = String::new();

    for letter in name.trim().chars() {
        if fitted.len() + letter.len_utf8() > most {
            break;
        }

        fitted.push(letter);
    }

    if format == "vfat" {
        fitted.to_uppercase()
    } else {
        fitted
    }
}

fn free_after(part: &Part, seen: &Seen) -> u64 {
    fn within(pieces: &[vde_drives::Piece], part: &Part) -> Option<u64> {
        use vde_drives::Piece;

        for (place, piece) in pieces.iter().enumerate() {
            let Piece::Part(found) = piece else {
                continue;
            };

            if found.device == part.device {
                return Some(match pieces.get(place + 1) {
                    Some(Piece::Free(free)) => free.size,
                    _ => 0,
                });
            }

            if let Holds::More(inner) = &found.holds
                && let Some(free) = within(inner, part)
            {
                return Some(free);
            }
        }

        None
    }

    seen.disk_of(part)
        .and_then(|disk| within(&disk.pieces, part))
        .unwrap_or_default()
}

fn lost_with(part: &Part, seen: &Seen) -> Option<Lost> {
    (part.holds != Holds::Nothing).then(|| Lost {
        name: part_called(part),
        bytes: seen.used.get(&part.device).map(|(used, _)| *used),
    })
}

fn warning(lost: &Lost) -> View {
    let head = lost.bytes.map_or_else(
        || words::everything_is_lost().to_owned(),
        |bytes| words::bytes_are_lost(sized(bytes)),
    );
    let told = Element::close(vec![
        prose(head, Size::Plain, Tone::Danger),
        prose(words::is_lost_about(&lost.name), Size::Small, Tone::Plain),
    ]);

    vde_toolkit::Area {
        ground: vde_toolkit::Ground::Warning,
        around: (12.0, 10.0),
        ..vde_toolkit::Area::of("lost", told)
    }
    .into()
}

fn typed_name(
    lost: &Lost,
    typed: &str,
    said: impl Fn(String) -> Message + 'static,
    entered: Option<Message>,
) -> [View; 2] {
    [
        Element::label(words::type_to_allow(&lost.name)),
        field("typed", typed, "", false, said, entered),
    ]
}

fn field(
    key: &str,
    text: &str,
    unless_typed: &str,
    takes_the_keys: bool,
    typed: impl Fn(String) -> Message + 'static,
    entered: Option<Message>,
) -> View {
    Element::Typing(Typing {
        key: key.to_owned(),
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon: None,
        is_wide: true,
        selects: None,
        typed: Rc::new(typed),
        takes_the_keys,
        entered,
    })
}

fn secret_field(
    key: &str,
    text: &Secret,
    unless_typed: &str,
    takes_the_keys: bool,
    typed: impl Fn(Secret) -> Message + 'static,
    entered: Option<Message>,
) -> View {
    Element::Secret(SecretTyping {
        key: key.to_owned(),
        text: text.clone(),
        unless_typed: unless_typed.to_owned(),
        icon: Some(Icon::Lock),
        is_wide: true,
        is_hidden: true,
        typed: Rc::new(typed),
        takes_the_keys,
        entered,
    })
}
