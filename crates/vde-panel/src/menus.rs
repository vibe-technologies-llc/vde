use std::rc::Rc;

use vde_programs::Entry as Program;
use vde_taskbar::{Chosen, name_of};
use vde_toolkit::{
    Menus,
    config::{Bindings, Does, Part, Settings},
    wayland::{OpenWindow, screens_here},
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{Message, said_of, stacks::Stack, words};

pub type Menu = Vec<Vec<Entry<Message>>>;

#[derive(Clone)]
pub struct NamedDesks {
    pub count: u32,
    pub names: Rc<[String]>,
}

impl NamedDesks {
    pub fn name_of(&self, desk: u32) -> String {
        self.names
            .get(desk as usize - 1)
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map_or_else(|| common::desktop_numbered(desk), str::to_owned)
    }
}

pub const fn entry(icon: Icon, text: String, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text,
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn with_a_key(keys: &Bindings, does: Does, entry: Entry<Message>) -> Entry<Message> {
    Entry {
        chords: keys
            .of(does)
            .iter()
            .take(1)
            .map(ToString::to_string)
            .collect(),
        ..entry
    }
}

fn all_windows(keys: &Bindings) -> Entry<Message> {
    with_a_key(
        keys,
        Does::ShowAllWindows,
        entry(
            Icon::Windows,
            words::show_all_windows().to_owned(),
            Message::ShowAllWindows,
        ),
    )
}

pub fn menu_of_the_desktop(settings: &Settings, files: Option<&Program>) -> Menu {
    let files = files.map(|files| {
        with_a_key(
            &settings.keys,
            Does::Files,
            entry(
                Icon::Folder,
                common::files().to_owned(),
                Message::Begin(Box::new(files.clone())),
            ),
        )
    });
    let terminal = with_a_key(
        &settings.keys,
        Does::Terminal,
        entry(
            Icon::Terminal,
            words::open_a_terminal().to_owned(),
            Message::OpenATerminal,
        ),
    );

    let opens = files.into_iter().chain([terminal]).collect();
    let shows = vec![all_windows(&settings.keys)];
    let changes = vec![
        entry(
            Icon::Image,
            words::change_the_wallpaper().to_owned(),
            Message::OpenTheSettings("Appearance"),
        ),
        entry(
            Icon::Screen,
            words::set_up_the_screens().to_owned(),
            Message::OpenTheSettings("Screens"),
        ),
        with_a_key(
            &settings.keys,
            Does::Settings,
            entry(
                Icon::Settings,
                common::settings().to_owned(),
                Message::OpenTheSettings(""),
            ),
        ),
    ];

    [opens, shows, changes].into()
}

pub fn menu_of_the_panel(settings: &Settings, task_manager: Option<&Program>) -> Menu {
    let watches = task_manager
        .map(|program| {
            with_a_key(
                &settings.keys,
                Does::TaskManager,
                entry(
                    Icon::Gauge,
                    words::task_manager().to_owned(),
                    Message::Begin(Box::new(program.clone())),
                ),
            )
        })
        .into_iter()
        .collect();
    let shows = vec![
        with_a_key(
            &settings.keys,
            Does::ShowTheDesktop,
            entry(
                Icon::Screen,
                words::show_the_desktop().to_owned(),
                Message::ShowTheDesktop,
            ),
        ),
        all_windows(&settings.keys),
    ];
    let shapes = vec![settings_of_the_taskbar()];

    [watches, shows, shapes].into()
}

pub fn menu_of_an_item(part: Part, of_the_bar: &Rc<Menu>) -> Menus<Message> {
    let of_the_bar = Rc::clone(of_the_bar);

    Rc::new(move || {
        std::iter::once(vec![settings_of_an_item(part)])
            .chain(of_the_bar.iter().cloned())
            .collect()
    })
}

pub fn settings_of_an_item(part: Part) -> Entry<Message> {
    entry(
        Icon::Sliders,
        words::item_settings(name_of(part)),
        Message::SetUp(Chosen::Item(part)),
    )
}

pub fn settings_of_the_taskbar() -> Entry<Message> {
    entry(
        Icon::Settings,
        words::taskbar_settings().to_owned(),
        Message::OpenTheSettings("Panel"),
    )
}

pub fn menu_of_a_window(window: &OpenWindow, desks: &NamedDesks, keys: &Bindings) -> Menu {
    let with_a_key = |does, entry: Entry<Message>| Entry {
        chords: keys.of(does).iter().map(ToString::to_string).collect(),
        ..entry
    };
    let fill = if window.is_filling {
        words::unfill_screen()
    } else {
        words::fill_screen()
    };

    let sizes = vec![
        with_a_key(
            Does::Minimize,
            entry(
                Icon::Minimize,
                words::minimize().to_owned(),
                Message::Minimize(window.clone()),
            ),
        ),
        with_a_key(Does::Maximize, maximize(window)),
        with_a_key(
            Does::FillTheScreen,
            entry(Icon::Fill, fill.to_owned(), Message::Fill(window.clone())),
        ),
    ];
    let on_top = if window.stays_on_top {
        (Icon::Check, words::stays_on_top())
    } else {
        (Icon::Pin, words::stay_on_top())
    };
    let of_the_program = (!window.app_id.is_empty()).then(|| {
        let is_kept = if window.is_kept_from_captures {
            Icon::Check
        } else {
            Icon::EyeShut
        };

        [
            entry(
                is_kept,
                words::black_in_captures().to_owned(),
                Message::KeepFromCaptures(window.clone()),
            ),
            entry(
                Icon::Rows,
                words::rules_menu().to_owned(),
                Message::RulesFor(window.identifier.clone()),
            ),
        ]
    });
    let mut does = vec![
        with_a_key(
            Does::StayOnTop,
            entry(
                on_top.0,
                on_top.1.to_owned(),
                Message::StayOnTop(window.clone()),
            ),
        ),
        entry(
            Icon::Camera,
            words::take_a_picture().to_owned(),
            Message::TakeAPicture(window.clone()),
        ),
    ];

    does.extend(of_the_program.into_iter().flatten());

    let places = [
        (Icon::Halves, words::place_it(), tiles(window)),
        (
            Icon::Screen,
            words::to_another_screen(),
            vec![screens(window)],
        ),
        (
            Icon::Windows,
            words::to_another_desktop(),
            vec![desktops(std::slice::from_ref(window), desks, str::to_owned)],
        ),
    ]
    .into_iter()
    .filter(|(.., places)| places.iter().any(|group| !group.is_empty()))
    .map(|(icon, text, places)| Entry {
        chords: vec![Entry::<Message>::LEADS_ON.to_owned()],
        ..entry(icon, text.to_owned(), Message::Offer(places))
    })
    .collect();
    let close = vec![with_a_key(
        Does::Close,
        if window.is_hung {
            entry(
                Icon::Close,
                words::end_it().to_owned(),
                Message::EndTheApp(window.clone()),
            )
        } else {
            entry(
                Icon::Close,
                common::close().to_owned(),
                Message::Close(vec![window.clone()]),
            )
        },
    )];

    [sizes, does, places, close].into()
}

fn more(window: &OpenWindow) -> Entry<Message> {
    entry(
        Icon::Right,
        words::more().to_owned(),
        Message::More(window.clone()),
    )
}

fn maximize(window: &OpenWindow) -> Entry<Message> {
    let (icon, text) = if window.is_maximized {
        (Icon::Restore, words::as_it_was())
    } else {
        (Icon::Maximize, words::maximize())
    };

    entry(icon, text.to_owned(), Message::Maximize(window.clone()))
}

fn tiles(window: &OpenWindow) -> Vec<Vec<Entry<Message>>> {
    let put = |(icon, text, tile): (Icon, &str, &'static str)| {
        entry(icon, text.to_owned(), Message::Put(window.clone(), tile))
    };
    let side_by_side = [
        (Icon::LeftHalf, words::to_left_half(), "left"),
        (Icon::RightHalf, words::to_right_half(), "right"),
    ];
    let one_above_the_other = [
        (Icon::UpperHalf, words::to_upper_half(), "top"),
        (Icon::LowerHalf, words::to_lower_half(), "bottom"),
    ];
    let quarters = [
        (Icon::UpperLeft, words::to_upper_left(), "top-left"),
        (Icon::UpperRight, words::to_upper_right(), "top-right"),
        (Icon::LowerLeft, words::to_lower_left(), "bottom-left"),
        (Icon::LowerRight, words::to_lower_right(), "bottom-right"),
    ];

    vec![
        side_by_side.map(put).to_vec(),
        one_above_the_other.map(put).to_vec(),
        quarters.map(put).to_vec(),
    ]
}

fn screens(window: &OpenWindow) -> Vec<Entry<Message>> {
    screens_here()
        .unwrap_or_default()
        .into_iter()
        .filter(|screen| screen.name != window.screen)
        .map(|screen| {
            entry(
                Icon::Window,
                words::to_screen(&screen.name),
                Message::MoveTo(window.clone(), screen.name),
            )
        })
        .collect()
}

fn desktops(
    windows: &[OpenWindow],
    desks: &NamedDesks,
    told: fn(&str) -> String,
) -> Vec<Entry<Message>> {
    let on = windows.first().and_then(|window| window.desk);

    (1..=desks.count)
        .filter(|desk| Some(*desk) != on)
        .map(|desk| (told(&desks.name_of(desk)), Some(desk)))
        .chain(on.map(|_| (words::to_all_desktops().to_owned(), None)))
        .filter(|_| desks.count > 1 && !windows.is_empty())
        .map(|(text, desk)| entry(Icon::Arrow, text, Message::Send(windows.to_vec(), desk)))
        .collect()
}

fn what_begins(program: &Program, is_open: bool) -> Vec<Entry<Message>> {
    let text = if is_open {
        words::open_another()
    } else {
        common::open()
    };
    let is_offered_by_itself = program
        .actions
        .iter()
        .any(|action| action.name.to_lowercase() == text.to_lowercase());

    let plainly = (!is_offered_by_itself).then(|| {
        entry(
            Icon::Plus,
            text.to_owned(),
            Message::Begin(Box::new(program.clone())),
        )
    });
    let actions = program.actions.iter().map(|action| {
        entry(
            Icon::Plus,
            action.name.clone(),
            Message::Begin(Box::new(program.doing(action))),
        )
    });

    plainly.into_iter().chain(actions).collect()
}

pub fn menu_of(
    stack: Stack<OpenWindow>,
    program: Option<Program>,
    desks: NamedDesks,
) -> Menus<Message> {
    Rc::new(move || {
        let windows = stack
            .windows
            .iter()
            .map(|window| {
                let (icon, text) = match stack.windows.as_slice() {
                    [_] if window.is_active => (Icon::Minimize, words::minimize().to_owned()),
                    [_] => (Icon::Window, words::bring_to_front().to_owned()),
                    _ => (Icon::Window, said_of(window)),
                };

                entry(icon, text, Message::Pressed(window.clone()))
            })
            .chain(match stack.windows.as_slice() {
                [window] => vec![maximize(window), more(window)],
                _ => Vec::new(),
            })
            .collect();
        let begins = program
            .as_ref()
            .map(|program| what_begins(program, !stack.windows.is_empty()))
            .unwrap_or_default();
        let pin = (stack.is_pinned || program.is_some()).then(|| {
            let text = if stack.is_pinned {
                words::take_off_panel()
            } else {
                words::keep_on_panel()
            };

            entry(
                Icon::Pin,
                text.to_owned(),
                Message::Pin(stack.program.clone(), !stack.is_pinned),
            )
        });
        let own = (!stack.program.is_empty()).then(|| {
            entry(
                Icon::Settings,
                words::taskbar_settings().to_owned(),
                Message::SetUp(Chosen::App(stack.program.clone())),
            )
        });
        let close = (!stack.windows.is_empty()).then(|| {
            let (text, means) = match stack.windows.as_slice() {
                [window] if window.is_hung => (words::end_it(), Message::EndTheApp(window.clone())),
                [_] => (common::close(), Message::Close(stack.windows.clone())),
                _ => (words::close_all(), Message::Close(stack.windows.clone())),
            };

            entry(Icon::Close, text.to_owned(), means)
        });

        [
            windows,
            begins,
            pin.into_iter().chain(own).collect(),
            if stack.windows.len() > 1 {
                desktops(&stack.windows, &desks, |name| words::to_desktop(name))
            } else {
                Vec::new()
            },
            close.into_iter().collect(),
        ]
        .into_iter()
        .filter(|group: &Vec<Entry<Message>>| !group.is_empty())
        .collect()
    })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use vde_programs::{Action, Entry as Program};
    use vde_taskbar::Chosen;
    use vde_toolkit::{
        config::{Part, Settings},
        widgets::{Entry, Icon},
    };

    use super::{NamedDesks, menu_of_an_item, menu_of_the_desktop, menu_of_the_panel, what_begins};
    use crate::Message;

    fn shown(groups: &[Vec<Entry<Message>>]) -> Vec<Vec<(Icon, &str, String)>> {
        groups
            .iter()
            .filter(|group| !group.is_empty())
            .map(|group| {
                group
                    .iter()
                    .map(|entry| (entry.icon, entry.text.as_str(), entry.chords.join(" ")))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn desktops_are_called_by_their_names_and_by_their_numbers_without_one() {
        let desks = NamedDesks {
            count: 3,
            names: ["Work", "  "].map(str::to_owned).into(),
        };

        assert_eq!(
            [1, 2, 3].map(|desk| desks.name_of(desk)),
            ["Work", "Desktop 2", "Desktop 3"]
        );
    }

    #[test]
    fn the_bar_offers_the_task_manager_the_desktop_and_its_settings() {
        let manager = Program::of_a_command("btop".to_owned(), "btop".to_owned());
        let menu = menu_of_the_panel(&Settings::default(), Some(&manager));

        assert_eq!(
            shown(&menu),
            [
                vec![(Icon::Gauge, "Task manager", "ctrl+shift+escape".to_owned())],
                vec![
                    (Icon::Screen, "Show desktop", "super+d".to_owned()),
                    (Icon::Windows, "Show all windows", "super+w".to_owned()),
                ],
                vec![(Icon::Settings, "Taskbar settings", String::new())],
            ]
        );
    }

    #[test]
    fn an_item_offers_its_own_settings_before_what_the_bar_offers() {
        let of_the_bar = Rc::new(menu_of_the_panel(&Settings::default(), None));
        let menu = menu_of_an_item(Part::Time, &of_the_bar)();
        let first = &menu[0][0];

        assert_eq!(first.text, "Clock settings");
        assert!(matches!(
            first.means,
            Message::SetUp(Chosen::Item(Part::Time))
        ));
        assert_eq!(shown(&menu)[1..], shown(&of_the_bar));
    }

    #[test]
    fn the_desktop_offers_files_a_terminal_all_windows_and_how_it_looks() {
        let files = Program::of_a_command("vde-files".to_owned(), "vde-files".to_owned());
        let menu = menu_of_the_desktop(&Settings::default(), Some(&files));
        let texts: Vec<Vec<&str>> = shown(&menu)
            .into_iter()
            .map(|group| group.into_iter().map(|(_, text, _)| text).collect())
            .collect();

        assert_eq!(
            texts,
            [
                vec!["Files", "Open terminal"],
                vec!["Show all windows"],
                vec!["Change wallpaper", "Display settings", "Settings"],
            ]
        );
    }

    #[test]
    fn a_button_offers_what_its_program_offers_and_a_new_window_only_once() {
        let action = |name: &str, command: &str| Action {
            name: name.to_owned(),
            command: command.to_owned(),
        };
        let browser = Program {
            actions: vec![
                action("New Window", "browser --new-window"),
                action("New Private Window", "browser --private-window"),
            ],
            ..Program::of_a_command("browser".to_owned(), "browser".to_owned())
        };
        let begun = |is_open| -> Vec<(String, String)> {
            what_begins(&browser, is_open)
                .into_iter()
                .map(|entry| match entry.means {
                    Message::Begin(program) => (entry.text, program.command),
                    other => panic!("{other:?} begins nothing"),
                })
                .collect()
        };
        let said = |name: &str, command: &str| (name.to_owned(), command.to_owned());
        let offered = [
            said("New Window", "browser --new-window"),
            said("New Private Window", "browser --private-window"),
        ];

        assert_eq!(begun(true), offered);
        assert_eq!(begun(false)[0], said("Open", "browser"));
        assert_eq!(begun(false)[1..], offered);
    }

    #[test]
    fn without_a_task_manager_the_bar_does_not_offer_one() {
        let menu = menu_of_the_panel(&Settings::default(), None);

        assert_eq!(shown(&menu).len(), 2);
    }
}
