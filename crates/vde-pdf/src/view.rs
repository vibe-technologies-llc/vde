mod contents;
pub mod edge;
mod head;
mod locked;
mod settings;
mod start;

use std::rc::Rc;

use vde_paged::Goal;
use vde_toolkit::{
    Afloat, Element, Leaf, Menus, Pick, Plane, PlaneSpan, Tone, Way,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    app::{Message, Reader},
    paint,
    paper::{Paper, State},
    places::Lately,
    words,
};

pub const CONTENTS: &str = contents::LEAF;

type Group = Vec<Entry<Message>>;

pub fn of(reader: &Reader) -> Element<Message> {
    if reader.own.is_in_front() {
        return settings::page(reader);
    }

    let Some(paper) = reader.paper() else {
        return start::page(reader);
    };

    let shown = match &paper.state {
        State::Reading => Element::stacked(vec![Element::Spread]),
        State::Locked {
            was_wrong,
            is_tried,
        } => locked::password(paper, *was_wrong, *is_tried, reader.shows_the_password),
        State::Unreadable(trouble) => locked::refused(paper, locked::trouble_told(trouble)),
        State::NotThere(why) => locked::refused(paper, why.clone()),
        State::Ready => return read(reader, paper),
    };

    shown.takes(Message::ToOpen)
}

pub fn leaf(reader: &Reader, name: &str) -> Option<Leaf<Message>> {
    let paper = reader.paper()?;

    match name {
        CONTENTS => Some(contents::leaf(reader, paper)),
        _ => None,
    }
}

pub fn lately(files: &[Lately]) -> Vec<Group> {
    if files.is_empty() {
        return vec![vec![Entry {
            about: words::nothing_opened_lately().to_owned(),
            ..offered(Icon::Blank, "", "", Message::ShowLately)
        }]];
    }

    vec![
        files
            .iter()
            .map(|file| Entry {
                about: file.folder.clone(),
                ..offered(
                    Icon::Page,
                    &file.name,
                    "",
                    Message::OpenLately(file.path.clone()),
                )
            })
            .collect(),
    ]
}

pub const fn picked(pick: &Pick) -> Option<usize> {
    match pick {
        Pick::Only(at)
        | Pick::Also(at)
        | Pick::UpTo(at)
        | Pick::AlsoUpTo(at)
        | Pick::Stand(at)
        | Pick::Open(at)
        | Pick::OpenElsewhere(at) => Some(*at),
        _ => None,
    }
}

pub fn tally_of(paper: &Paper) -> String {
    let finding = &paper.finding;
    let count = finding.count();

    if finding.needle.text.trim().is_empty() {
        return String::new();
    }

    match finding.place() {
        Some(place) => words::place_of(count, place),
        None if finding.is_seeking() => "…".to_owned(),
        None if count == 0 => words::not_found().to_owned(),
        None => words::found(count),
    }
}

pub fn offered(icon: Icon, text: &str, key: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: (!key.is_empty())
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        marked: None,
    }
}

pub fn format_number(number: u32) -> String {
    let digits = number.to_string();

    if digits.len() <= 3 {
        return digits;
    }

    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let len = digits.len();

    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (len - index).is_multiple_of(3) {
            out.push(',');
        }

        out.push(ch);
    }

    out
}

fn read(reader: &Reader, paper: &Paper) -> Element<Message> {
    let head = head::bar(reader, paper);
    let pages = pages(reader, paper);
    let edge = edge::bar(reader, paper);

    let mut body = Element::Several(Way::Joined, vec![pages, edge]);
    let floats: Vec<Afloat<Message>> = link_strip(paper)
        .into_iter()
        .chain(edge::preview_card(reader, paper))
        .collect();

    if !floats.is_empty() {
        body = body.under(floats);
    }

    Element::stacked(vec![head, body])
}

fn pages(reader: &Reader, paper: &Paper) -> Element<Message> {
    let (across, _) = paper.spans();
    let pointer = if paper.pointed_link.is_some() {
        "pointer"
    } else if paper.is_over_text {
        "text"
    } else {
        "default"
    };

    Element::Plane(Box::new(Plane {
        key: format!("pages {:?}", reader.focused()),
        name: format!(
            "{}, {}",
            paper.name,
            words::page_of(
                format_number(paper.page() + 1),
                format_number(paper.pages())
            )
        ),
        across,
        down: PlaneSpan::default(),
        takes_the_keys: !paper.finding.is_open && !reader.is_editing_page,
        pointer,
        draw: paint::pages(
            paper.drawn(),
            reader.dark_paper(),
            Rc::clone(&reader.lies_at),
            Rc::clone(&reader.marking),
        ),
        said: Rc::new(Message::Said),
        moved: Rc::new(Message::Moved),
        menu: Some(menu_of_a_page(paper)),
    }))
}

fn link_told(goal: &Goal) -> String {
    match goal {
        Goal::Page { page, .. } => words::link_to_page(page + 1),
        Goal::Address(address) => address.clone(),
    }
}

fn link_strip(paper: &Paper) -> Option<Afloat<Message>> {
    const WIDE: f32 = 480.0;
    const ASIDE: f32 = 8.0;

    let link = paper.pointed_link.as_ref()?;

    Some(Afloat {
        place: Rc::new(|over, (_, height), measure| {
            let aside = measure.of(ASIDE);

            (over.x + aside, over.bottom() - height - aside)
        }),
        inner: Element::at_most(WIDE, Element::toned(link_told(&link.goal), Tone::Faint)),
    })
}

fn menu_of_a_page(paper: &Paper) -> Menus<Message> {
    let has_chosen = paper.has_chosen();
    let selected = has_chosen
        .then(|| paper.text_at_once())
        .flatten()
        .map(|text| collapsed_whitespace(&text))
        .filter(|text| !text.is_empty());
    let link = paper.pointed_link.clone();

    Rc::new(move || {
        let of_the_link: Group = link
            .iter()
            .flat_map(|link| {
                let (told, copies) = match &link.goal {
                    Goal::Page { .. } => (link_told(&link.goal), None),

                    Goal::Address(address) => {
                        (words::open_link().to_owned(), Some(address.clone()))
                    }
                };
                let follows = offered(Icon::Arrow, &told, "", Message::Follow(link.goal.clone()));
                let copies = copies.map(|address| {
                    offered(
                        Icon::Link,
                        words::copy_link(),
                        "",
                        Message::CopyText(address),
                    )
                });

                [follows].into_iter().chain(copies)
            })
            .collect();

        let mut of_selection = Vec::new();

        if has_chosen {
            of_selection.push(offered(Icon::Copy, common::copy(), "ctrl+c", Message::Copy));

            if let Some(text) = &selected {
                let snippet = snippet_for_find(text);

                of_selection.push(offered(
                    Icon::Search,
                    &words::find_selection(snippet),
                    "ctrl+f",
                    Message::FindText(text.clone()),
                ));
            }
        }

        let of_all = vec![offered(
            Icon::Letters,
            common::select_all(),
            "ctrl+a",
            Message::SelectAll,
        )];

        [of_the_link, of_selection, of_all]
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect()
    })
}

fn collapsed_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn snippet_for_find(text: &str) -> String {
    const MOST_WORDS: usize = 3;
    const MOST_CHARS: usize = 18;

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut joined = String::new();
    let mut truncated = false;

    for (index, word) in words.iter().enumerate() {
        if index >= MOST_WORDS {
            truncated = true;
            break;
        }

        let next_len =
            joined.chars().count() + usize::from(!joined.is_empty()) + word.chars().count();

        if !joined.is_empty() && next_len > MOST_CHARS {
            truncated = true;
            break;
        }

        if !joined.is_empty() {
            joined.push(' ');
        }

        joined.push_str(word);
    }

    if joined.chars().count() > MOST_CHARS {
        joined = joined.chars().take(MOST_CHARS).collect();
        truncated = true;
    }

    if truncated {
        joined.push('…');
    }

    joined
}
