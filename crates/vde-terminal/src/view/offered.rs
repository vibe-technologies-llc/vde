use vde_toolkit::widgets::{Entry, Icon};
use vde_vt::laid_bare;
use vde_words::common;

use super::entry;
use crate::{
    app::{Carry, Message, Reach},
    pane::Offered,
    things::{Opens, Thing},
    words,
};

pub fn menu(offered: &Offered) -> Vec<Vec<Entry<Message>>> {
    let mut groups = super::menu(offered.has_a_selection);

    if let Some(output) = offered.output() {
        groups.insert(
            0,
            vec![
                entry(
                    Icon::Copy,
                    words::copy_output(),
                    "",
                    Message::Reach(Reach::CopyOutput(output)),
                ),
                entry(
                    Icon::List,
                    words::select_output(),
                    "",
                    Message::Reach(Reach::SelectOutput(output)),
                ),
            ],
        );
    }

    if offered.is_connected_by_ssh() {
        groups.insert(0, over_the_line(offered));
    }

    if let Some(thing) = &offered.thing {
        groups.insert(0, about_a(thing));
    }

    groups
}

fn over_the_line(offered: &Offered) -> Vec<Entry<Message>> {
    let fetches = offered.path_there().map(|path| Entry {
        about: laid_bare(&path),
        ..entry(
            Icon::Fetch,
            words::download(),
            "",
            Message::Carry(Carry::Fetch(offered.pane, path)),
        )
    });
    let sends = entry(
        Icon::Upload,
        words::send_files(),
        "",
        Message::Carry(Carry::ChooseFiles),
    );

    fetches.into_iter().chain([sends]).collect()
}

fn about_a(thing: &Thing) -> Vec<Entry<Message>> {
    let opens = Message::Reach(Reach::Open(thing.clone()));
    let copies = Message::Reach(Reach::CopyText(thing.copied()));
    let (icon, open, copy) = match &thing.opens {
        Opens::Address | Opens::OddAddress => (Icon::Globe, words::open_link(), words::copy_link()),
        Opens::Host(_) => (Icon::Terminal, common::connect(), words::copy_link()),
        Opens::Path(_) => (Icon::Open, common::open(), words::copy_path()),
    };

    let mut entries = vec![
        Entry {
            about: laid_bare(&thing.link.address),
            ..entry(icon, open, "", opens)
        },
        entry(Icon::Copy, copy, "", copies),
    ];

    if let Opens::Path(spot) = &thing.opens {
        entries.insert(
            1,
            entry(
                Icon::Folder,
                words::show_in_folder(),
                "",
                Message::Reach(Reach::Show(spot.path.clone())),
            ),
        );
    }

    entries
}
