use vde_config::{
    Buttons, Panel, Part,
    taskbar::{OwnItem, ProgressLook},
};
use vde_core::{Edge, Picture};
use vde_toolkit::{
    Docked, Menus, Running, Sign, Small, Tile, Tone,
    soft_graph::{Kept, SoftGraph},
    widgets::Icon,
};
use vde_words::common;

use crate::words;

pub struct Own<M> {
    pub name: String,
    pub picture: Option<Picture>,
    pub means: M,
    pub menu: Option<Menus<M>>,
}

pub fn name_of(part: Part) -> &'static str {
    match part {
        Part::Start => words::part_start(),
        Part::Desks => words::part_desks(),
        Part::Windows => words::part_apps(),
        Part::Space | Part::SecondSpace | Part::Spacer(_) => words::part_space(),
        Part::Line | Part::Separator(_) => words::part_line(),
        Part::Search => common::search(),
        Part::ShowTheDesktop => words::part_desktop(),
        Part::AllWindows => words::part_all_windows(),
        Part::StaysLit => words::part_stays_lit(),
        Part::Clipboard => words::part_clipboard(),
        Part::Keyboard => words::part_keyboard(),
        Part::Progress => words::part_progress(),
        Part::Player => words::part_player(),
        Part::Signs => words::part_signs(),
        Part::Status => words::part_status(),
        Part::Day | Part::Time => words::part_time(),
        Part::Own(_) => words::part_command(),
    }
}

pub const fn icon_of(part: Part) -> Icon {
    match part {
        Part::Start => Icon::Start,
        Part::Desks => Icon::Halves,
        Part::Windows => Icon::Window,
        Part::Space | Part::SecondSpace | Part::Spacer(_) => Icon::Exchange,
        Part::Line | Part::Separator(_) => Icon::Minus,
        Part::Search => Icon::Search,
        Part::ShowTheDesktop => Icon::Screen,
        Part::AllWindows => Icon::Windows,
        Part::StaysLit => Icon::Sun,
        Part::Clipboard => Icon::Paste,
        Part::Keyboard => Icon::Keys,
        Part::Progress => Icon::Copy,
        Part::Player => Icon::Music,
        Part::Signs => Icon::Up,
        Part::Status => Icon::Sliders,
        Part::Day | Part::Time => Icon::Clock,
        Part::Own(_) => Icon::Command,
    }
}

pub const fn icon_of_the_arrow(edge: Edge, unfolds: bool, is_open: bool) -> Icon {
    match (edge, unfolds, is_open) {
        (Edge::Bottom, false, false)
        | (Edge::Left | Edge::Right, true, false)
        | (Edge::Top, false, true) => Icon::Up,

        (Edge::Top, false, false)
        | (Edge::Left | Edge::Right, true, true)
        | (Edge::Bottom, false, true) => Icon::Down,

        (Edge::Left, false, false)
        | (Edge::Top | Edge::Bottom, true, true)
        | (Edge::Right, false, true) => Icon::Right,

        (Edge::Right, false, false)
        | (Edge::Top | Edge::Bottom, true, false)
        | (Edge::Left, false, true) => Icon::Left,
    }
}

pub fn shows_the_title_of(taskbar: &Panel, program: &str, is_active: bool) -> bool {
    let usual = match taskbar.buttons {
        Buttons::OnlyTheActive => is_active,
        Buttons::Names => true,
        Buttons::Icons => false,
    };

    taskbar
        .own_apps
        .get(program)
        .and_then(|own| own.shows_its_title)
        .unwrap_or(usual)
}

pub fn pressed<M>(
    part: Part,
    key: &str,
    told: &str,
    means: M,
    menu: Option<Menus<M>>,
) -> Docked<M> {
    Docked::Small(Box::new(Small {
        key: key.to_owned(),
        sign: Sign {
            tone: Tone::Plain,
            means: Some(means),
            menu,
            ..Sign::of(icon_of(part))
        },
        told: told.to_owned(),
        leaf: None,
        order: None,
    }))
}

pub fn running<M>(
    look: ProgressLook,
    (told, percent): (String, String),
    curve: (SoftGraph, Kept),
    leaf: &'static str,
    menu: Option<Menus<M>>,
) -> Docked<M> {
    Docked::Running(Box::new(Running {
        key: leaf.to_owned(),
        curve: (look != ProgressLook::Percent).then_some(curve),
        text: if look == ProgressLook::Curve {
            String::new()
        } else {
            percent
        },
        told,
        leaf,
        menu,
    }))
}

pub fn icon_of_an_own(item: &OwnItem) -> &str {
    const A_FOLDER: &str = "folder";

    if item.icon.is_empty() && item.is_a_folder {
        A_FOLDER
    } else {
        &item.icon
    }
}

pub fn name_of_an_own(item: &OwnItem, known: Option<&str>) -> String {
    let opens = item.opens.trim_end_matches('/');

    [Some(item.name.as_str()), known, opens.rsplit('/').next()]
        .into_iter()
        .flatten()
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| {
            if item.is_a_folder {
                words::part_folder()
            } else {
                words::part_command()
            }
        })
        .to_owned()
}

pub fn own_tile<M>(item: &OwnItem, is_upright: bool, own: Own<M>) -> Docked<M> {
    Docked::Program(Box::new(Tile {
        key: format!("own {}", item.number),
        name: own.name.clone(),
        title: own.name,
        shows_its_name: item.shows_its_name && !is_upright,
        icon: if item.is_a_folder {
            Icon::Folder
        } else {
            Icon::Command
        },
        picture: own.picture,
        windows: Vec::new(),
        is_chosen: false,
        is_put_away: false,
        is_beginning: false,
        asks_to_be_seen: false,
        is_hung: false,
        count: None,
        percent: None,
        means: Some(own.means),
        another: None,
        menu: own.menu,
        shuffled: None,
        peek: None,
    }))
}

#[cfg(test)]
mod tests {
    use vde_config::{
        Buttons, Panel,
        taskbar::{OwnApp, OwnItem},
    };

    use super::{name_of_an_own, shows_the_title_of};

    #[test]
    fn a_title_is_shown_by_what_is_said_for_the_app_and_else_for_all() {
        let mut taskbar = Panel {
            buttons: Buttons::OnlyTheActive,
            ..Panel::default()
        };

        taskbar.own_apps.insert(
            "heron".to_owned(),
            OwnApp {
                shows_its_title: Some(false),
                ..OwnApp::default()
            },
        );

        assert!(shows_the_title_of(&taskbar, "files", true));
        assert!(!shows_the_title_of(&taskbar, "files", false));
        assert!(!shows_the_title_of(&taskbar, "heron", true));
    }

    #[test]
    fn an_item_of_ones_own_is_called_as_it_was_named_or_by_what_it_opens() {
        let mut item = OwnItem {
            opens: "/home/me/Photos/".to_owned(),
            is_a_folder: true,
            ..OwnItem::default()
        };

        assert_eq!(name_of_an_own(&item, None), "Photos");
        assert_eq!(name_of_an_own(&item, Some("Gallery")), "Gallery");

        item.name = "Summer".to_owned();

        assert_eq!(name_of_an_own(&item, Some("Gallery")), "Summer");
        assert_eq!(
            name_of_an_own(
                &OwnItem {
                    is_a_folder: true,
                    ..OwnItem::default()
                },
                None
            ),
            "Folder"
        );
    }
}
