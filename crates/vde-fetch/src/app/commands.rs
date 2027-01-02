use vde_core::{Chord, Key, Modifiers};
use vde_services::Services;
use vde_toolkit::{Command, widgets::Icon};
use vde_words::common;

use super::{FetchApp, Message, Place};
use crate::words;

pub const PAUSE: Chord = Chord::new(Modifiers::NONE, Key::Letter(' '));
pub const COPY_LINK: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('c'));
pub const PASTE: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('v'));
pub const DETAILS: Chord = Chord::new(Modifiers::ALT, Key::Enter);
pub const REMOVE: Chord = Chord::new(Modifiers::NONE, Key::Delete);
pub const ADD: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('n'));
pub const SEARCH: Chord = Chord::new(Modifiers::CONTROL, Key::Letter('f'));
pub const UP: Chord = Chord::new(Modifiers::ALT, Key::Up);
pub const DOWN: Chord = Chord::new(Modifiers::ALT, Key::Down);

impl FetchApp {
    pub(super) fn all_commands(&self) -> Vec<Command<Message>> {
        let mut all = vec![
            Command::new(Icon::Close, common::close(), Message::CloseTheTab)
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('w'))),
        ];

        if !self.own.is_in_front() {
            all.extend([
                Command::new(Icon::Close, common::cancel(), Message::StepBack)
                    .on(Chord::new(Modifiers::NONE, Key::Escape)),
                Command::new(Icon::Plus, words::add(), Message::Adds).on(ADD),
                Command::new(Icon::Paste, common::paste(), Message::Pastes).on(PASTE),
                Command::new(Icon::Search, common::search(), Message::Search).on(SEARCH),
                Command::new(
                    Icon::Gauge,
                    words::speed_limits(),
                    Message::Goes(Place::Speed),
                ),
            ]);

            if self.place != Place::Speed {
                all.extend(self.commands_of_the_list());
            }
        }

        let back = self
            .services
            .as_ref()
            .filter(|_| self.own.is_in_front())
            .and_then(Services::goes_back);

        match back {
            Some(back) => all.push(
                Command::new(Icon::Back, words::back(), back)
                    .on(Chord::new(Modifiers::NONE, Key::Escape)),
            ),
            None => all.extend(self.own.commands()),
        }

        all
    }

    fn commands_of_the_list(&self) -> Vec<Command<Message>> {
        let mut all = Vec::new();

        if self.chosen_downloads().is_empty() {
            return all;
        }

        if self.can_be_paused_or_go_on() {
            let (icon, name) = if self.goes_on_next() {
                (Icon::Play, words::go_on())
            } else {
                (Icon::Pause, words::pause())
            };

            all.push(Command::new(icon, name, Message::PausesOrGoesOn).on(PAUSE));
        }

        if self.can_be_limited() {
            all.push(Command::new(
                Icon::Gauge,
                words::speed_limit(),
                Message::AsksForALimit,
            ));
        }

        all.extend([
            Command::new(Icon::Copy, words::copy_link(), Message::CopiesTheLink).on(COPY_LINK),
            Command::new(Icon::Trash, words::remove(), Message::Removes).on(REMOVE),
        ]);

        if self.only_chosen().is_some() && self.opened.is_none() {
            all.extend([
                Command::new(Icon::Info, words::details(), Message::TellsDetails).on(DETAILS),
                Command::new(Icon::Above, common::move_up(), Message::Moves(-1)).on(UP),
                Command::new(Icon::Below, common::move_down(), Message::Moves(1)).on(DOWN),
            ]);
        }

        all
    }
}
