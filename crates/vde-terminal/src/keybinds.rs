use std::collections::BTreeMap;

use vde_core::Chord;
use vde_toolkit::{
    Command,
    widgets::{Entry, Side},
};
use vde_vt::Scroll;

use crate::{
    app::{Find, Message, Paning, Reach},
    pane::Output,
};

pub type Keys = BTreeMap<String, Chord>;

const fn name_of(message: &Message) -> Option<&'static str> {
    Some(match message {
        Message::Copy => "copy",
        Message::Paste => "paste",
        Message::PastePrimary => "paste-selection",
        Message::SelectAll => "select-all",
        Message::NewTab => "open-tab",
        Message::NewWindow => "open-window",
        Message::CloseTheTab => "close-tab",
        Message::NextTab => "next-tab",
        Message::PreviousTab => "previous-tab",
        Message::ClearTheScrollback => "clear-scrollback",
        Message::Scroll(Scroll::PageUp) => "scroll-page-up",
        Message::Scroll(Scroll::PageDown) => "scroll-page-down",
        Message::Scroll(Scroll::ToTheTop) => "scroll-to-the-top",
        Message::Scroll(Scroll::ToTheBottom) => "scroll-to-the-bottom",
        Message::Zoom(1) => "larger-text",
        Message::Zoom(-1) => "smaller-text",
        Message::UsualZoom => "text-as-set",
        Message::Find(Find::Open) => "search",
        Message::Reach(Reach::ByLetters) => "open-by-letters",
        Message::Reach(Reach::OlderPrompt) => "previous-prompt",
        Message::Reach(Reach::NewerPrompt) => "next-prompt",
        Message::Reach(Reach::CopyOutput(Output::Last)) => "copy-output",
        Message::Reach(Reach::SelectOutput(Output::Last)) => "select-output",
        Message::Panes(paning) => return name_of_paning(paning),
        _ => return None,
    })
}

const fn name_of_paning(paning: &Paning) -> Option<&'static str> {
    Some(match paning {
        Paning::Split(Side::Right) => "split-right",
        Paning::Split(Side::Below) => "split-down",
        Paning::TurnTo(Side::Left) => "pane-left",
        Paning::TurnTo(Side::Right) => "pane-right",
        Paning::TurnTo(Side::Above) => "pane-up",
        Paning::TurnTo(Side::Below) => "pane-down",
        Paning::Grow(Side::Left) => "divider-left",
        Paning::Grow(Side::Right) => "divider-right",
        Paning::Grow(Side::Above) => "divider-up",
        Paning::Grow(Side::Below) => "divider-down",
        Paning::EvenOut => "even-panes",
        Paning::Fill(_) => "fill-the-tab",
        Paning::MoveToATab(_) => "pane-to-tab",
        Paning::TypeInAll => "type-in-all",
        Paning::Close(_) => "close-tab",
        _ => return None,
    })
}

fn chosen_for(message: &Message, keys: &Keys) -> Option<Chord> {
    keys.get(name_of(message)?).copied()
}

pub fn as_chosen(commands: Vec<Command<Message>>, keys: &Keys) -> Vec<Command<Message>> {
    let is_taken = |chord: &Chord| keys.values().any(|taken| taken == chord);

    commands
        .into_iter()
        .map(|command| Command {
            chord: chosen_for(&command.means, keys)
                .or_else(|| command.chord.filter(|chord| !is_taken(chord))),
            ..command
        })
        .collect()
}

pub fn in_a_menu(mut menu: Vec<Vec<Entry<Message>>>, keys: &Keys) -> Vec<Vec<Entry<Message>>> {
    for entry in menu.iter_mut().flatten() {
        if let Some(chord) = chosen_for(&entry.means, keys) {
            entry.chords = vec![chord.told().replace(" + ", "+")];
        }
    }

    menu
}

#[cfg(test)]
mod tests {
    use vde_core::Chord;
    use vde_toolkit::{Command, widgets::Icon};

    use super::{Keys, as_chosen, in_a_menu};
    use crate::app::Message;

    fn chord(text: &str) -> Chord {
        text.parse().unwrap()
    }

    #[test]
    fn a_chosen_key_takes_the_place_of_the_usual_one_everywhere() {
        let keys = Keys::from([("copy".to_owned(), chord("ctrl+shift+v"))]);
        let command = |means, usual| Command::new(Icon::Copy, "", means).on(chord(usual));

        let chosen: Vec<Option<Chord>> = as_chosen(
            vec![
                command(Message::Copy, "ctrl+shift+c"),
                command(Message::Paste, "ctrl+shift+v"),
                command(Message::NewTab, "ctrl+shift+t"),
            ],
            &keys,
        )
        .into_iter()
        .map(|command| command.chord)
        .collect();

        assert_eq!(
            chosen,
            [
                Some(chord("ctrl+shift+v")),
                None,
                Some(chord("ctrl+shift+t"))
            ]
        );

        let menu = in_a_menu(
            vec![vec![command(Message::Copy, "ctrl+shift+c").into()]],
            &keys,
        );

        assert_eq!(menu[0][0].chords, ["Ctrl+Shift+V"]);
    }
}
