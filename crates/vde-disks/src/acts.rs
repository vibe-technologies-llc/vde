use std::{rc::Rc, sync::Arc};

use vde_core::{Chord, Key, Modifiers};
use vde_drives::{Deed, Disk, Free, Holds, Kind, Part, Piece, Table};
use vde_toolkit::{
    Menus,
    widgets::{Entry, Icon},
};

use crate::{
    app::{Message, Page, Source},
    asking::{Asks, Erase, Erasing, Filling, Moving, OwnErasing, Place, Resizing},
    bench::{Errand, Seen},
    draft::Draft,
    words,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Standing {
    pub is_busy: bool,
    pub has_a_move_left: bool,
    pub reads_at: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct OnAPart {
    pub unlocks: Option<Message>,
    pub opens: Option<Message>,
    pub unmounts: Option<Message>,
    pub locks: Option<Message>,
    pub resizes: Option<Message>,
    pub moves: Option<Message>,
    pub renames: Option<Message>,
    pub changes_the_passphrase: Option<Message>,
    pub checks: Option<Message>,
    pub mends: Option<Message>,
    pub saves: Option<Message>,
    pub formats: Option<Message>,
    pub removes: Option<Message>,
    pub shows: Option<Message>,
}

#[derive(Clone, Debug, Default)]
pub struct OnADrive {
    pub takes_out: Option<Message>,
    pub saves: Option<Message>,
    pub writes: Option<Message>,
    pub copies_the_serial: Option<Message>,
    pub erases_for_gpt: Option<Message>,
    pub erases_for_mbr: Option<Message>,
    pub erases_itself: Option<Message>,
}

impl OnAPart {
    pub fn of(seen: &Seen, disk: &Disk, part: &Part, standing: Standing) -> Self {
        let Standing {
            is_busy,
            has_a_move_left,
            reads_at,
        } = standing;

        let is_still = !is_busy && !has_a_move_left;
        let can_be_changed = is_still && !part.is_read_only;
        let is_free = can_be_changed && !part.is_of_the_machine();

        let does = |deed: Deed| Message::Begins(Box::new(Errand::Does(deed)));
        let asks = |asks: Asks| Message::Asks(Box::new(asks));
        let drafts = |draft: Draft| Message::Drafts(Some(Box::new(draft)));
        let boxed = || Box::new(part.clone());

        let holds_files = matches!(part.holds, Holds::Files(_));
        let is_open = !part.at.is_empty();
        let format = match &part.holds {
            Holds::Files(format) => seen.abilities.of(format),
            _ => None,
        };

        Self {
            unlocks: (part.holds == Holds::Locked && !has_a_move_left).then(|| {
                asks(Asks::Unlocks {
                    part: boxed(),
                    secret: vde_core::Secret::default(),
                    is_wrong: false,
                })
            }),

            opens: (holds_files && !has_a_move_left).then(|| Message::OpensInFiles(boxed())),
            unmounts: (holds_files && is_open && is_free).then(|| does(Deed::Close(boxed()))),

            locks: (part.is_encrypted && part.holds != Holds::Locked && is_free)
                .then(|| does(Deed::Lock(boxed()))),

            resizes: (is_free && part.number.is_some())
                .then(|| Resizing::of(part, seen))
                .flatten()
                .map(|resizing| drafts(Draft::Resizes(resizing))),

            moves: can_be_changed
                .then(|| Moving::of(disk, part, reads_at))
                .flatten()
                .map(|moving| drafts(Draft::Moves(moving))),

            renames: (can_be_changed && format.is_some()).then(|| {
                asks(Asks::Names {
                    part: boxed(),
                    name: part.label.clone(),
                })
            }),

            changes_the_passphrase: (can_be_changed && part.is_encrypted).then(|| {
                asks(Asks::ChangesPassphrase {
                    part: boxed(),
                    old: vde_core::Secret::default(),
                    new: Default::default(),
                })
            }),

            checks: (is_free && !is_open && format.is_some_and(|format| format.is_checked))
                .then(|| does(Deed::Check(boxed()))),

            mends: (is_free && !is_open && format.is_some_and(|format| format.is_mended))
                .then(|| does(Deed::Mend(boxed()))),

            saves: is_free.then(|| Message::SavesAnImage(Box::new(Source::Part(boxed())))),

            formats: (is_free && !matches!(part.holds, Holds::More(_)))
                .then(|| asks(Asks::Fills(Filling::of(Place::Part(boxed()), seen)))),

            removes: (is_free && part.number.is_some()).then(|| {
                asks(Asks::Erases(Erasing {
                    what: Erase::Part(boxed()),
                    typed: String::new(),
                }))
            }),

            shows: Some(Message::ShowsTheProperties(Some(part.device.clone()))),
        }
    }

    pub fn menu(self) -> Vec<Vec<Entry<Message>>> {
        let plain = Modifiers::NONE;

        of_what_can_be_done([
            vec![
                (Icon::Unlocked, words::unlock(), self.unlocks, None),
                (
                    Icon::FolderOpen,
                    words::open_in_files(),
                    self.opens,
                    Some(Chord::new(plain, Key::Enter)),
                ),
                (Icon::Eject, words::unmount(), self.unmounts, None),
                (Icon::Lock, words::lock_it(), self.locks, None),
            ],
            vec![
                (Icon::Exchange, words::resize_ellipsis(), self.resizes, None),
                (Icon::Arrow, words::move_ellipsis(), self.moves, None),
                (
                    Icon::Pencil,
                    words::rename_ellipsis(),
                    self.renames,
                    Some(Chord::new(plain, Key::Function(2))),
                ),
                (
                    Icon::Key,
                    words::change_passphrase_ellipsis(),
                    self.changes_the_passphrase,
                    None,
                ),
            ],
            vec![
                (Icon::Look, words::check_the_files(), self.checks, None),
                (Icon::Settings, words::mend_the_files(), self.mends, None),
                (Icon::Save, words::save_part_image(), self.saves, None),
                (
                    Icon::Info,
                    words::properties(),
                    self.shows,
                    Some(Chord::new(Modifiers::ALT, Key::Enter)),
                ),
            ],
            vec![
                (Icon::Broom, words::format_ellipsis(), self.formats, None),
                (
                    Icon::Trash,
                    words::remove_part(),
                    self.removes,
                    Some(Chord::new(plain, Key::Delete)),
                ),
            ],
        ])
    }
}

impl OnADrive {
    pub fn of(disk: &Disk, is_busy: bool) -> Self {
        let is_an_image = matches!(disk.kind, Kind::Image(_));
        let is_free = !is_busy && !disk.is_of_the_machine();
        let can_be_erased = is_free && !disk.is_read_only;
        let boxed = || Box::new(disk.clone());
        let does = |deed: Deed| Message::Begins(Box::new(Errand::Does(deed)));
        let asks = |asks: Asks| Message::Asks(Box::new(asks));

        let erases = |table: Table| {
            can_be_erased.then(|| {
                asks(Asks::Erases(Erasing {
                    what: Erase::Disk(boxed(), Some(table)),
                    typed: String::new(),
                }))
            })
        };

        Self {
            takes_out: (disk.is_plugged_in && !is_busy).then(|| {
                does(if is_an_image {
                    Deed::CloseTheImage(boxed())
                } else {
                    Deed::TakeOut(boxed())
                })
            }),

            saves: (is_free && !is_an_image)
                .then(|| Message::SavesAnImage(Box::new(Source::Disk(boxed())))),

            writes: (can_be_erased && !is_an_image).then(|| Message::WritesAnImage(boxed())),

            copies_the_serial: (!disk.serial.is_empty())
                .then(|| Message::Copies(disk.serial.clone())),

            erases_for_gpt: erases(Table::Gpt),
            erases_for_mbr: erases(Table::Mbr),

            erases_itself: OwnErasing::of(disk)
                .filter(|_| can_be_erased)
                .map(|erasing| asks(Asks::ErasesItself(erasing))),
        }
    }

    pub fn menu(self, disk: &str) -> Vec<Vec<Entry<Message>>> {
        let goes = |page| Some(Message::GoesOn(disk.to_owned(), page));

        of_what_can_be_done([
            vec![
                (
                    Icon::Eject,
                    words::take_out(),
                    self.takes_out,
                    Some(Chord::new(Modifiers::CONTROL, Key::Letter('e'))),
                ),
                (Icon::Save, words::save_an_image(), self.saves, None),
                (Icon::Fetch, words::write_an_image(), self.writes, None),
            ],
            vec![
                (Icon::Shield, words::health(), goes(Page::Health), None),
                (Icon::Gauge, words::speed(), goes(Page::Speed), None),
                (
                    Icon::Copy,
                    words::copy_the_serial(),
                    self.copies_the_serial,
                    None,
                ),
            ],
            vec![
                (
                    Icon::Trash,
                    words::erase_for_gpt(),
                    self.erases_for_gpt,
                    None,
                ),
                (
                    Icon::Trash,
                    words::erase_for_mbr(),
                    self.erases_for_mbr,
                    None,
                ),
                (
                    Icon::Broom,
                    words::erase_itself_ellipsis(),
                    self.erases_itself,
                    None,
                ),
            ],
        ])
    }
}

type Act = (Icon, &'static str, Option<Message>, Option<Chord>);

pub fn menu_of_a_part(
    seen: &Arc<Seen>,
    disk: &Disk,
    part: &Part,
    standing: Standing,
) -> Menus<Message> {
    let (seen, disk, device) = (Arc::clone(seen), disk.id().to_owned(), part.device.clone());

    Rc::new(move || {
        seen.disk(&disk)
            .and_then(|disk| {
                let part = disk
                    .parts()
                    .into_iter()
                    .find(|part| part.device == device)?;

                Some(OnAPart::of(&seen, disk, part, standing).menu())
            })
            .unwrap_or_default()
    })
}

pub fn menu_of_a_drive(seen: &Arc<Seen>, disk: &Disk, is_busy: bool) -> Menus<Message> {
    let (seen, id) = (Arc::clone(seen), disk.id().to_owned());

    Rc::new(move || {
        seen.disk(&id)
            .map(|disk| OnADrive::of(disk, is_busy).menu(&id))
            .unwrap_or_default()
    })
}

pub fn makes_a_part_in(
    seen: &Seen,
    disk: &Disk,
    chosen: Option<Free>,
    standing: Standing,
) -> Option<Message> {
    fn free_in(pieces: &[Piece]) -> Vec<Free> {
        pieces
            .iter()
            .flat_map(|piece| match piece {
                Piece::Free(free) => vec![*free],
                Piece::Part(part) => match &part.holds {
                    Holds::More(inner) => free_in(inner),
                    _ => Vec::new(),
                },
            })
            .collect()
    }

    let can_be_made = disk.table.is_some()
        && !disk.is_read_only
        && !standing.is_busy
        && !standing.has_a_move_left;
    let free = chosen.or_else(|| {
        free_in(&disk.pieces)
            .into_iter()
            .max_by_key(|free| free.size)
    })?;

    can_be_made.then(|| {
        Message::Asks(Box::new(Asks::Fills(Filling::of(
            Place::Free(Box::new(disk.clone()), free),
            seen,
        ))))
    })
}

fn entry(icon: Icon, text: &str, means: Message, chord: Option<Chord>) -> Entry<Message> {
    Entry {
        text: text.to_owned(),
        about: String::new(),
        chords: chord.into_iter().map(|chord| chord.to_string()).collect(),
        marked: None,
        icon,
        means,
    }
}

fn of_what_can_be_done<const GROUPS: usize>(
    groups: [Vec<Act>; GROUPS],
) -> Vec<Vec<Entry<Message>>> {
    groups
        .into_iter()
        .map(|group| {
            group
                .into_iter()
                .filter_map(|(icon, text, means, chord)| Some(entry(icon, text, means?, chord)))
                .collect::<Vec<_>>()
        })
        .filter(|group| !group.is_empty())
        .collect()
}
