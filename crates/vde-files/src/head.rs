use std::{env, path::Path, rc::Rc};

use vde_toolkit::{
    Crumb, Element, Setting, Tone, Trail, Typing,
    config::Arranged,
    page_head::{PageHead, Quiet},
    widgets::{Icon, Size},
};
use vde_words::{numbers, sized};
use vde_work::Entry;

use crate::{
    beside::Siding,
    completing,
    doing::{Deed, Naming},
    files::{Arranging, Files, Message},
    finding::Scope,
    menus::{self, Around},
    seen::{Seen, Step},
    sidebar::name_of_a_joined,
    telling::counted,
    view::Side,
    words,
};

const ROOM_FOR_WORDS: f32 = 760.0;
const ROOM_FOR_PARENTS: f32 = 560.0;
const ROOM_FOR_STEPS: f32 = 380.0;

pub fn of(files: &Files, side: Side) -> Element<Message> {
    let seen = &files.seen[&side.id];
    let room = files.room_of_a_page() / if side.is_one_of_two { 2.0 } else { 1.0 };

    let is_typed_at = side.is_in_use && files.typed.is_some();
    let is_sought_here = side.is_in_use && files.is_narrow() && seen.sought.is_some();
    let steps = if room >= ROOM_FOR_STEPS {
        vec![
            step_to(seen, side, Step::Back),
            step_to(seen, side, Step::Forward),
        ]
    } else {
        Vec::new()
    };

    let name = if is_typed_at {
        path_typed(files)
    } else if is_sought_here {
        sought_in(files)
    } else {
        name_of(files, side, room)
    };

    PageHead {
        before: steps,
        name,
        about: String::new(),
        commands: commands_of(files, side, room),
    }
    .element()
}

pub fn sought_in(files: &Files) -> Element<Message> {
    let seen = files.shown();

    Element::Typing(Typing {
        key: "sought".to_owned(),
        text: seen.sought.clone().unwrap_or_default(),
        unless_typed: words::toolbar_find_in_folder().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: seen.sought.is_some(),
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Seek),
        entered: (!seen.listing.order.is_empty())
            .then_some(Message::Picked(vde_toolkit::Pick::Open(0))),
    })
}

fn step_to(seen: &Seen, side: Side, step: Step) -> Element<Message> {
    let (icon, told) = if step == Step::Back {
        (Icon::Back, words::toolbar_back())
    } else {
        (Icon::Arrow, words::toolbar_forward())
    };
    let means = seen.can_go(step).then(|| side.says(Message::Step(step)));

    Element::icon(icon, means).told(told)
}

fn path_typed(files: &Files) -> Element<Message> {
    let typed = files.typed.clone().unwrap_or_default();
    let field = Element::Typing(Typing {
        key: "path".to_owned(),
        selects: Some(typed.len()),
        text: typed,
        unless_typed: words::toolbar_type_path().to_owned(),
        icon: Some(Icon::Folder),
        takes_the_keys: true,
        is_wide: true,
        typed: Rc::new(Message::Typed),
        entered: Some(
            files
                .path_marked()
                .map_or(Message::GoToWhatIsTyped, Message::Go),
        ),
    });

    match completing::shown(files) {
        Some(folders) => field.drops(folders),
        None => field,
    }
}

fn name_of(files: &Files, side: Side, room: f32) -> Element<Message> {
    let seen = &files.seen[&side.id];
    let (about, about_tone) = told_about(files, side, room);
    let is_sought = seen.is_sought();

    let mut crumbs = if is_sought {
        Vec::new()
    } else {
        crumbs(seen.path(), files, seen)
    };

    let own = crumbs.pop();

    if side.is_one_of_two || room < ROOM_FOR_PARENTS * files.text.max(1.0) {
        crumbs.clear();
    }

    let means = match files.chooser {
        _ if is_sought => None,
        None if !side.is_in_use => Some(Message::Side(Siding::TurnTo(side.id))),
        _ => Some(Message::TypeAPath),
    };

    let trail = Element::Trail(Box::new(Trail {
        parents: crumbs,
        name: if is_sought {
            words::search_results().to_owned()
        } else {
            own.as_ref()
                .map_or_else(|| seen.title(), |crumb| crumb.text.clone())
        },
        about,
        about_tone,
        parents_as: Size::Plain,
        leads_to_others: false,
        means,
        menu: own.and_then(|crumb| crumb.menu),
    }));

    if is_sought {
        trail
    } else {
        trail.told(seen.path().display().to_string())
    }
}

fn told_about(files: &Files, side: Side, room: f32) -> (String, Tone) {
    let is_brief = room < ROOM_FOR_PARENTS * files.text.max(1.0);
    let seen = &files.seen[&side.id];
    let whole = seen.listing.count();
    let chosen: Vec<&Entry> = seen.listing.chosen_entries().collect();

    if !chosen.is_empty() && (side.is_in_use || !side.is_one_of_two) {
        let of_files = || chosen.iter().filter(|entry| !entry.is_folder);
        let count = chosen.len() as u64;
        let is_told_by_the_column = files.by.arranged == Arranged::List && !side.is_one_of_two;

        let told = if is_brief {
            words::status_chosen_brief(count, whole as u64)
        } else if is_told_by_the_column || of_files().next().is_none() {
            words::status_chosen(count, whole as u64)
        } else {
            let size = of_files().map(|entry| entry.size).sum();

            words::status_chosen_size(count, sized(size), whole as u64)
        };

        return (told, Tone::Accent);
    }

    let told = match &seen.search {
        Some(search) if search.is_cut_short => words::found_most(whole as u64),
        Some(search) if search.is_going => words::found_looking(whole as u64),
        Some(_) => words::found_count(whole as u64),

        None if seen.is_sought() => words::found_count(whole as u64),

        None if seen.asked.is_some() && seen.listing.folder.entries.is_empty() => {
            words::folder_reading().to_owned()
        }

        None if is_brief => numbers().whole(whole as u64),
        None => counted(whole),
    };

    (told, Tone::Faint)
}

fn commands_of(files: &Files, side: Side, room: f32) -> Vec<Element<Message>> {
    let seen = &files.seen[&side.id];
    let has_words = room >= ROOM_FOR_WORDS * files.text.max(1.0);
    let quiet = |key, icon, text: &str, means| {
        Quiet {
            has_words,
            ..Quiet::of(key, icon, text, means)
        }
        .element()
    };
    let sort = |has_words| {
        Quiet {
            has_words,
            ..Quiet::of(
                "sort",
                Icon::Sort,
                words::command_sort(),
                Some(side.says(Message::OfferSorting)),
            )
        }
        .element()
    };

    if side.is_one_of_two {
        return vec![
            sort(false),
            Element::icon(Icon::Close, Some(Message::Side(Siding::Close(side.id))))
                .told(words::side_close_this()),
        ];
    }

    if let Some(scope) = files.scope_in(seen).filter(|_| seen.is_sought()) {
        return vec![scope_of(scope), more(files, side)];
    }

    if files.chooser.is_some() {
        return vec![sort(false), shown_as(files)];
    }

    let mut commands = if files.is_in_the_bin() {
        let chosen = seen.listing.chosen_paths();
        let restores =
            (!chosen.is_empty()).then(|| Message::Do(Deed::Start(vde_work::Work::PutBack(chosen))));
        let empties = (!seen.listing.order.is_empty()).then_some(Message::Do(Deed::EmptyTheBin));
        let tone = if empties.is_some() {
            Tone::Danger
        } else {
            Tone::Plain
        };

        vec![
            quiet("restore", Icon::Undo, words::menu_put_back(), restores),
            Quiet {
                has_words,
                tone,
                ..Quiet::of("empty", Icon::Trash, words::status_empty_bin(), empties)
            }
            .element(),
        ]
    } else {
        vec![
            quiet(
                "new folder",
                Icon::Plus,
                words::command_new_folder(),
                Some(Message::Do(Deed::Name(Naming::AFolder))),
            ),
            sort(has_words),
        ]
    };

    commands.push(shown_as(files));

    if room >= ROOM_FOR_PARENTS {
        commands.push(
            Element::icon(Icon::Halves, Some(Message::Side(Siding::Turn))).told(words::side_open()),
        );
    }

    commands.push(more(files, side));
    commands
}

fn more(files: &Files, side: Side) -> Element<Message> {
    let around = Around::of(files, side.id);

    Quiet {
        has_words: false,
        menu: Some(Rc::new(move || menus::of_everything_else(&around))),
        ..Quiet::of("more", Icon::More, words::command_more(), None)
    }
    .element()
}

fn shown_as(files: &Files) -> Element<Message> {
    const TALL: f32 = 28.0;

    let arranged = |icon, arranged| (icon, Message::Arrange(Arranging::As(arranged)));

    Element::as_tall_as(
        TALL,
        Element::setting(
            "",
            "",
            Setting::Icons {
                options: vec![
                    arranged(Icon::Grid, Arranged::Grid),
                    arranged(Icon::List, Arranged::List),
                ],
                chosen: Some(match files.by.arranged {
                    Arranged::Grid => 0,
                    Arranged::List => 1,
                }),
            },
            None,
        ),
    )
}

fn scope_of(chosen: Scope) -> Element<Message> {
    let named = |scope| match scope {
        Scope::Here => words::scope_here(),
        Scope::Below => words::scope_below(),
        Scope::Inside => words::scope_inside(),
    };

    Element::setting(
        "",
        "",
        Setting::Choice {
            options: Scope::ALL
                .into_iter()
                .map(|scope| (named(scope).to_owned(), Message::SearchIn(scope)))
                .collect(),
            chosen: Scope::ALL.iter().position(|scope| *scope == chosen),
        },
        None,
    )
}

fn crumbs(path: &Path, files: &Files, seen: &Seen) -> Vec<Crumb<Message>> {
    const MOST_TOLD: usize = 4;

    let shown = &seen.listing.folder;
    let bin = shown.bin.as_deref().filter(|bin| path.starts_with(bin));
    let drives = files
        .plugged
        .drives
        .iter()
        .filter_map(|drive| Some((drive.at.as_deref()?, drive.called())));
    let shares = files
        .shares
        .joined
        .iter()
        .map(|joined| (joined.at(), name_of_a_joined(files, joined)));

    let drive = drives
        .chain(shares)
        .filter(|(at, _)| path.starts_with(at))
        .max_by_key(|(at, _)| at.components().count());
    let of_the_drive = drive.as_ref().map(|(at, _)| *at);
    let home = env::home_dir().filter(|home| path.starts_with(home));

    let mut folders: Vec<&Path> = path
        .ancestors()
        .take_while(|folder| {
            bin.or(of_the_drive)
                .or(home.as_deref())
                .is_none_or(|first| folder.starts_with(first))
        })
        .filter(|folder| Some(*folder) != home.as_deref() || *folder == path)
        .collect();

    folders.truncate(MOST_TOLD);
    folders.reverse();
    folders
        .into_iter()
        .map(|folder| {
            let path = files.as_the_one_bin(folder);

            Crumb {
                picture: None,
                text: drive
                    .as_ref()
                    .filter(|(at, _)| *at == folder)
                    .map_or_else(|| shown.title_of(folder), |(_, name)| name.clone()),
                means: Message::Go(path.clone()),
                menu: Some(Rc::new(move || menus::of_a_place(path.clone(), false))),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::crumbs;
    use crate::files::Files;

    #[test]
    fn a_path_is_told_from_where_it_begins() {
        let files = Files::new(PathBuf::from("/usr/share"));
        let told: Vec<String> = crumbs(Path::new("/usr/share"), &files, files.shown())
            .into_iter()
            .map(|crumb| crumb.text)
            .collect();

        assert_eq!(told, ["This computer", "usr", "share"]);
    }
}
