use std::rc::Rc;

use vde_core::{Chord, Key, Keypad, Modifiers};
use vde_toolkit::{
    Command, Desk, Look, TitleButton,
    config::Sorted,
    is_leftward_now,
    widgets::{Entry, Icon},
};
use vde_words::common;
use vde_work::Sorting;

use super::{Message, Viewer};
use crate::{crop, turning::Side, words};

type Menu = Vec<Vec<Entry<Message>>>;
type Label = fn() -> &'static str;

const SORTED: [(Label, Sorted); 4] = [
    (words::sort_name, Sorted::Name),
    (words::sort_changed, Sorted::Changed),
    (words::sort_size, Sorted::Size),
    (words::sort_kind, Sorted::Kind),
];

fn entry(icon: Icon, text: &str, chord: Chord, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: vec![chord.to_string()],
        marked: None,
    }
}

pub(super) fn checked(is_so: bool, text: String, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon: if is_so { Icon::Check } else { Icon::Blank },
        text,
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

pub(super) const fn plain(key: Key) -> Chord {
    Chord::new(Modifiers::NONE, key)
}

const fn control(letter: char) -> Chord {
    Chord::new(Modifiers::CONTROL, Key::Letter(letter))
}

impl Viewer {
    pub(super) fn entries(&self) -> Menu {
        if self.crop.is_some() || self.shown().is_none() {
            return Vec::new();
        }

        let shows_it = entry(
            Icon::Folder,
            words::show_in_folder(),
            Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('o')),
            Message::ShowInItsFolder,
        );
        let bins_it = entry(
            Icon::Trash,
            words::move_to_the_bin(),
            plain(Key::Delete),
            Message::ThrowAway,
        );

        if self.is_broken() {
            return vec![vec![shows_it], vec![bins_it]];
        }

        let plays = self.player.as_ref().map(|player| {
            let (icon, text) = if player.is_paused() {
                (Icon::Play, words::play())
            } else {
                (Icon::Paused, words::pause())
            };

            entry(icon, text, plain(Key::Letter('p')), Message::PlayOrPause)
        });

        let changes = vec![
            entry(
                Icon::Restart,
                words::turn_right(),
                plain(Key::Letter('r')),
                Message::Turn(Side::Right),
            ),
            entry(
                Icon::TurnBack,
                words::turn_left(),
                Chord::new(Modifiers::SHIFT, Key::Letter('r')),
                Message::Turn(Side::Left),
            ),
            entry(
                Icon::Crop,
                words::crop(),
                plain(Key::Letter('c')),
                Message::Crop(crop::Told::Begins),
            ),
            entry(
                Icon::Pencil,
                words::add_marks(),
                control('e'),
                Message::Mark,
            ),
        ];

        vec![
            plays.into_iter().collect(),
            changes,
            vec![
                entry(Icon::Copy, common::copy(), control('c'), Message::Copy),
                entry(
                    Icon::Image,
                    words::use_as_wallpaper(),
                    control('b'),
                    Message::HangUp,
                ),
                shows_it,
            ],
            vec![
                entry(
                    Icon::Play,
                    words::slide_show(),
                    plain(Key::Function(5)),
                    Message::ShowOneAfterAnother,
                ),
                entry(
                    Icon::Fill,
                    words::full_screen(),
                    plain(Key::Function(11)),
                    Message::FillTheScreen,
                ),
                entry(
                    Icon::Info,
                    words::facts(),
                    plain(Key::Letter('i')),
                    Message::Details,
                ),
            ],
            vec![bins_it],
        ]
        .into_iter()
        .filter(|group: &Vec<_>| !group.is_empty())
        .collect()
    }

    pub(super) fn sortings(&self) -> Menu {
        let now = self.sorting();
        let sorted_by = |(name, sorted): (Label, Sorted)| {
            checked(
                now.sorted == sorted,
                name().to_owned(),
                Message::Sort(Sorting { sorted, ..now }),
            )
        };
        let falls = |is_falling: bool, name: &str| {
            checked(
                now.is_falling == is_falling,
                name.to_owned(),
                Message::Sort(Sorting { is_falling, ..now }),
            )
        };

        vec![
            SORTED.map(sorted_by).into(),
            vec![
                falls(false, words::ascending()),
                falls(true, words::descending()),
            ],
        ]
    }

    pub(super) fn title_commands(&self) -> Vec<TitleButton<Message>> {
        let does = |icon, name, chord, means| TitleButton {
            means: Some(means),
            chord: Some(chord),
            said: self.has_room_for_words().then_some(name),
            ..TitleButton::of(icon, name)
        };
        let entries = self.entries();
        let more = TitleButton {
            menu: Some(Rc::new(move || entries.clone())),
            ..TitleButton::of(Icon::More, words::more())
        };

        if self.crop.is_some() || self.shown().is_none() {
            return Vec::new();
        }

        if self.is_in_the_folder {
            let sortings = self.sortings();
            let sorts = TitleButton {
                menu: Some(Rc::new(move || sortings.clone())),
                said: self.has_room_for_words().then_some(words::sort()),
                ..TitleButton::of(Icon::Sort, words::sort())
            };
            let slides = does(
                Icon::Play,
                words::slide_show(),
                plain(Key::Function(5)),
                Message::ShowOneAfterAnother,
            );

            return (!self.is_narrow())
                .then_some(slides)
                .into_iter()
                .chain([sorts, more])
                .collect();
        }

        if self.is_broken() {
            let chord = Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter('o'));

            return vec![
                does(
                    Icon::FolderOpen,
                    words::show_in_folder(),
                    chord,
                    Message::ShowInItsFolder,
                ),
                more,
            ];
        }

        let plays = self.player.as_ref().map(|player| {
            let (icon, name) = if player.is_paused() {
                (Icon::Play, words::play())
            } else {
                (Icon::Paused, words::pause())
            };

            does(icon, name, plain(Key::Letter('p')), Message::PlayOrPause)
        });
        let crops = self.player.is_none().then(|| {
            does(
                Icon::Crop,
                words::crop(),
                plain(Key::Letter('c')),
                Message::Crop(crop::Told::Begins),
            )
        });
        let edits = does(
            Icon::Pencil,
            words::add_marks(),
            control('e'),
            Message::Mark,
        );

        let mut buttons: Vec<_> = plays.into_iter().chain([edits]).chain(crops).collect();

        if !self.is_narrow() {
            buttons.extend([
                does(
                    Icon::Restart,
                    words::rotate(),
                    plain(Key::Letter('r')),
                    Message::Turn(Side::Right),
                ),
                TitleButton {
                    is_on: self.shows_the_details,
                    ..does(
                        Icon::Info,
                        words::facts(),
                        plain(Key::Letter('i')),
                        Message::Details,
                    )
                },
            ]);
        }

        buttons.push(more);
        buttons
    }

    pub(super) fn all_commands(&self) -> Vec<Command<Message>> {
        let on = |chord, icon, name: &str, means| Command::new(icon, name, means).on(chord);

        let mut commands: Vec<Command<Message>> = vec![
            on(control('z'), Icon::Undo, common::undo(), Message::Undo),
            on(control('w'), Icon::Close, common::close(), Message::Close),
            on(
                control('o'),
                Icon::FolderOpen,
                words::choose_a_picture(),
                Message::Choose,
            ),
        ];

        if self.crop.is_none() && self.shown().is_some() {
            commands.push(on(
                plain(Key::Letter('g')),
                Icon::Grid,
                words::folder(),
                Message::TurnsToTheFolder,
            ));
        }

        for entry in self.entries().into_iter().flatten() {
            let command = Command::new(entry.icon, entry.text, entry.means);

            commands.push(
                match entry.chords.first().and_then(|chord| chord.parse().ok()) {
                    Some(chord) => command.on(chord),
                    None => command,
                },
            );
        }

        commands
    }

    pub(super) fn crops_by_key(&self, key: Key, is_shifted: bool) -> Option<Message> {
        const FAR: i32 = 10;

        let goes = |right: i32, down: i32| {
            if is_shifted {
                crop::Told::Grows(right * FAR, down * FAR)
            } else {
                crop::Told::Moves(right * FAR, down * FAR)
            }
        };

        self.crop.as_ref()?;

        Some(Message::Crop(match key {
            Key::Right => goes(1, 0),
            Key::Left => goes(-1, 0),
            Key::Down => goes(0, 1),
            Key::Up => goes(0, -1),
            Key::Enter => crop::Told::Saves(crop::Keeps::Both),
            Key::Escape | Key::Letter('c') => crop::Told::GivesUp,
            _ => return None,
        }))
    }

    pub(super) fn does_in_the_folder_by_key(&self, key: Key) -> Option<Message> {
        Some(match key {
            Key::Letter('+' | '=') | Key::Keypad(Keypad::Add) => Message::Look(Look::Closer(1.0)),
            Key::Letter('0') | Key::Keypad(Keypad::Digit(0)) => Message::Look(Look::Fitted),
            Key::Letter('1') | Key::Keypad(Keypad::Digit(1)) => Message::Look(Look::PixelByPixel),
            Key::Letter('f') => Message::FillTheScreen,
            Key::Escape => Message::Leave,
            _ => return None,
        })
    }

    pub(super) fn does_by_key(&self, key: Key, desk: &mut Desk<Message>) -> Option<Message> {
        const PART_OF_THE_VIEW: f32 = 0.2;

        let aside = |by: (f32, f32), step: Option<i32>, desk: &mut Desk<Message>| {
            let otherwise = step.map_or(Message::Step(0), Message::Step);

            desk.look_aside(self.canvas(), by, otherwise);
            Message::Step(0)
        };
        let forward = if is_leftward_now() { -1 } else { 1 };

        Some(match key {
            Key::Right => aside((PART_OF_THE_VIEW, 0.0), Some(forward), desk),
            Key::Left => aside((-PART_OF_THE_VIEW, 0.0), Some(-forward), desk),
            Key::Down => aside((0.0, PART_OF_THE_VIEW), None, desk),
            Key::Up => aside((0.0, -PART_OF_THE_VIEW), None, desk),

            Key::Letter(' ') if self.slides.is_some() => Message::ShowOneAfterAnother,
            Key::PageDown | Key::Letter(' ') => Message::Step(1),
            Key::PageUp | Key::Backspace => Message::Step(-1),
            Key::Home => Message::First,
            Key::End => Message::Last,

            Key::Letter('+' | '=') | Key::Keypad(Keypad::Add) => Message::Look(Look::Closer(1.0)),
            Key::Letter('-') | Key::Keypad(Keypad::Subtract) => Message::Look(Look::Closer(-1.0)),
            Key::Letter('0') | Key::Keypad(Keypad::Digit(0)) => Message::Look(Look::Fitted),
            Key::Letter('1') | Key::Keypad(Keypad::Digit(1)) => Message::Look(Look::PixelByPixel),
            Key::Letter('.') => Message::OneFrame,
            Key::Letter('f') => Message::FillTheScreen,
            Key::Escape => Message::Leave,
            _ => return None,
        })
    }
}
