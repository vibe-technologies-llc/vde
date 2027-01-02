use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{Command, widgets::Icon};
use vde_words::common;

use super::{ArchiveApp, Message, Where};
use crate::words;

pub const OPEN: Chord = Chord::new(Modifiers::NONE, Key::Enter);
pub const EXTRACT: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('e'));
pub const COPY: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('c'));
pub const PASTE: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('v'));
pub const PREVIEW: Chord = Chord::new(Modifiers::NONE, Key::Letter(' '));
pub const RENAME: Chord = Chord::new(Modifiers::NONE, Key::Function(2));
pub const DELETE: Chord = Chord::new(Modifiers::NONE, Key::Delete);
pub const PROPERTIES: Chord = Chord::new(Modifiers::ALT, Key::Enter);
pub const SEARCH: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('f'));
pub const OPEN_ARCHIVE: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('o'));
pub const NEW_ARCHIVE: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('n'));
pub const GO_BACK: Chord = Chord::new(Modifiers::ALT, Key::Left);
pub const GO_FORWARD: Chord = Chord::new(Modifiers::ALT, Key::Right);
pub const GO_UP: Chord = Chord::new(Modifiers::ALT, Key::Up);

impl ArchiveApp {
    pub(super) fn all_commands(&self) -> Vec<Command<Message>> {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let step_back = Command::new(Icon::Close, common::cancel(), Message::StepBack)
            .on(Chord::new(Modifiers::NONE, Key::Escape));

        let mut all = vec![
            Command::new(
                Icon::FolderOpen,
                words::open_archive(),
                Message::OpenArchiveChooser,
            )
            .on(OPEN_ARCHIVE),
            Command::new(Icon::File, words::new_archive(), Message::StartNewArchive)
                .on(NEW_ARCHIVE),
            Command::new(Icon::Plus, words::new_tab(), Message::NewTab)
                .on(control(Key::Letter('t'))),
            Command::new(Icon::Close, words::close_tab(), Message::CloseTheTab)
                .on(control(Key::Letter('w'))),
            Command::new(Icon::Arrow, words::next_tab(), Message::NextTab)
                .on(control(Key::PageDown)),
            Command::new(Icon::Left, words::previous_tab(), Message::PreviousTab)
                .on(control(Key::PageUp)),
        ];

        if !self.own.is_in_front() {
            all.push(step_back);
            all.extend(self.commands_of_the_archive());
        }

        all.extend(self.own.commands());
        all
    }

    fn commands_of_the_archive(&self) -> Vec<Command<Message>> {
        let archive = self.shown();
        let undo = Command::new(Icon::Undo, common::undo(), Message::UndoLast)
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('z')));

        if archive.path.is_none() {
            let paste = Command::new(Icon::Paste, common::paste(), Message::Paste).on(PASTE);

            let mut all = vec![undo, paste];

            if archive.making.is_some() {
                all.push(Command::new(
                    Icon::Plus,
                    words::menu_add_files(),
                    Message::AddToTheNew,
                ));

                if !archive.chosen.is_empty() {
                    all.push(
                        Command::new(Icon::Minus, words::remove(), Message::RemoveFromTheNew)
                            .on(DELETE),
                    );
                }

                if !archive.folder.as_os_str().is_empty() {
                    all.push(Command::new(Icon::Above, words::go_up(), Message::GoUp).on(GO_UP));
                }
            }

            return all;
        }

        let mut all = vec![
            undo,
            Command::new(
                Icon::Fetch,
                self.extract_there(),
                Message::Extract(Where::There, false),
            )
            .on(EXTRACT),
            Command::new(
                Icon::FolderOpen,
                words::menu_unpack_to(),
                Message::Extract(Where::Choose, false),
            )
            .on(extract_to()),
            Command::new(Icon::Search, words::search_placeholder(), Message::Search).on(SEARCH),
            Command::new(Icon::Back, words::go_back(), Message::GoBack).on(GO_BACK),
            Command::new(Icon::Arrow, words::go_forward(), Message::GoForward).on(GO_FORWARD),
            Command::new(Icon::Above, words::go_up(), Message::GoUp).on(GO_UP),
            Command::new(Icon::Plus, words::menu_add_files(), Message::AddFiles),
            Command::new(
                Icon::Folder,
                words::menu_new_folder(),
                Message::StartNewFolder,
            )
            .on(with_control_and_shift('n')),
            Command::new(Icon::Paste, common::paste(), Message::Paste).on(PASTE),
            Command::new(Icon::Shield, words::menu_test(), Message::TestArchive),
            Command::new(Icon::Info, words::menu_properties(), Message::TellAbout).on(PROPERTIES),
        ];

        if archive.only_chosen_file().is_some() {
            all.push(
                Command::new(Icon::Eye, words::menu_preview(), Message::ShowPreview).on(PREVIEW),
            );
        }

        if archive.only_chosen().is_some() {
            all.push(Command::new(Icon::Pencil, common::rename(), Message::StartRename).on(RENAME));
        }

        if !archive.chosen.is_empty() {
            all.extend([
                Command::new(Icon::Copy, common::copy(), Message::Copy).on(COPY),
                Command::new(Icon::Trash, words::menu_delete(), Message::Delete).on(DELETE),
            ]);
        }

        all
    }

    pub fn extract_there(&self) -> String {
        words::extract_to_folder(vde_work::name_of(self.destination()))
    }
}

pub fn extract_to() -> Chord {
    with_control_and_shift('e')
}

fn with_control_and_shift(letter: char) -> Chord {
    Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, Key::Letter(letter))
}
