use std::rc::Rc;

pub use vde_toolkit::sheet::{
    Change, Lens, MARKED, POINTS, Reach, field, laid, laid_with_a_part, search, ticked,
    to_choose_from,
};
use vde_toolkit::{
    Drops, Element, Setting,
    widgets::{Entry, Icon},
};

use crate::Message;

pub type Row = vde_toolkit::sheet::Row<Message>;
#[cfg(test)]
pub type Body = vde_toolkit::sheet::Body<Message>;
pub type Fold = vde_toolkit::sheet::Fold<Message>;
pub type Head = vde_toolkit::sheet::Head<Message>;
pub type Group = vde_toolkit::sheet::Group<Message>;
pub type Sheet = vde_toolkit::sheet::Sheet<Message>;

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Change(change)
    }
}

pub fn only_the_value(row: &Row) -> Element<Message> {
    row.element
        .clone()
        .with_its_setting(|name, _, control| {
            name.clear();

            if let Setting::Choice { options, chosen } = control {
                *control = value_of(options.clone(), *chosen);
            }

            if let Setting::Drops {
                drops: drops @ Drops::Menu(_),
                ..
            } = control
                && let Drops::Menu(menu) = drops.clone()
            {
                *drops = Drops::Word(menu);
            }
        })
        .called(row.name.clone())
}

pub fn only_a_switch(name: &str, is_on: bool, turned: Message) -> Element<Message> {
    Element::setting("", "", Setting::Switch { is_on, turned }, None).called(name)
}

pub fn value_of(options: Vec<(String, Message)>, chosen: Option<usize>) -> Setting<Message> {
    let text = chosen
        .and_then(|chosen| options.get(chosen))
        .map_or_else(String::new, |(text, _)| text.clone());
    let entries: Vec<Entry<Message>> = options
        .into_iter()
        .enumerate()
        .map(|(place, (text, means))| Entry {
            means,
            icon: if chosen == Some(place) {
                Icon::Check
            } else {
                Icon::Blank
            },
            text,
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    Setting::Drops {
        text,
        drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
    }
}

#[cfg(test)]
pub fn what_signs_say(element: &Element<Message>) -> Vec<Message> {
    match element {
        Element::Several(_, all) => all.iter().flat_map(what_signs_say).collect(),
        Element::Around(_, inner) | Element::Told(_, inner) => what_signs_say(inner),
        Element::Sign(sign) => sign.means.clone().into_iter().collect(),
        _ => Vec::new(),
    }
}
