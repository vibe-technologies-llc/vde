use std::rc::Rc;

use vde_programs::Entry as Program;
use vde_toolkit::{
    Menus,
    config::{Bindings, Does, Hiding, OwnSign, Panel as Taskbar, Settings, Shows},
    wayland::{OpenWindow, screens_here},
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{Customised, Message, arranging, stacks::Stack, title_of, words};

const SIZES: [u32; 4] = [36, 48, 60, 76];

type Menu = Vec<Vec<Entry<Message>>>;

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
    let shapes = shaping(&settings.panel);
    let opens = vec![settings_of_the_taskbar()];

    [watches, shows, shapes, opens].into()
}

pub fn settings_of_the_taskbar() -> Entry<Message> {
    entry(
        Icon::Settings,
        words::taskbar_settings().to_owned(),
        Message::OpenTheSettings("Panel"),
    )
}

fn shaping(taskbar: &Taskbar) -> Vec<Entry<Message>> {
    let ticked = |is_on: bool, text: &str, customised| {
        let icon = if is_on { Icon::Check } else { Icon::Blank };

        entry(icon, text.to_owned(), Message::Customise(customised))
    };
    let size = Entry {
        chords: vec![
            name_of_a_size(taskbar.thick()),
            Entry::<Message>::LEADS_ON.to_owned(),
        ],
        ..entry(
            Icon::Blank,
            words::taskbar_size().to_owned(),
            Message::Offer(vec![sizes(taskbar.thick())]),
        )
    };
    let hides = taskbar.hides != Hiding::Never;
    let hiding = if hides { Hiding::Never } else { Hiding::Always };

    let shows_the_player = taskbar.shows(OwnSign::Music.id()) != Shows::Never;

    let arranges = (!taskbar.is_locked).then(|| {
        entry(
            Icon::Edit,
            words::customise_the_taskbar().to_owned(),
            Message::Parts(arranging::Asked::Begin),
        )
    });
    let quick = [
        size,
        ticked(hides, words::hide_by_itself(), Customised::Hides(hiding)),
        ticked(
            taskbar.floats,
            words::taskbar_floats(),
            Customised::Floats(!taskbar.floats),
        ),
        ticked(
            shows_the_player,
            words::taskbar_shows_the_player(),
            Customised::ShowsThePlayer(!shows_the_player),
        ),
        ticked(
            taskbar.is_locked,
            words::lock_the_taskbar(),
            Customised::Locked(!taskbar.is_locked),
        ),
    ];

    arranges.into_iter().chain(quick).collect()
}

fn sizes(thick: u32) -> Vec<Entry<Message>> {
    SIZES
        .into_iter()
        .map(|size| {
            let icon = if size == thick {
                Icon::Check
            } else {
                Icon::Blank
            };

            entry(
                icon,
                name_of_a_size(size),
                Message::Customise(Customised::Thick(size)),
            )
        })
        .collect()
}

fn name_of_a_size(thick: u32) -> String {
    let [slim, medium, large, extra_large] = SIZES;

    match thick {
        _ if thick == slim => words::size_slim().to_owned(),
        _ if thick == medium => words::size_medium().to_owned(),
        _ if thick == large => words::size_large().to_owned(),
        _ if thick == extra_large => words::size_extra_large().to_owned(),
        _ => words::size_in_pixels(thick),
    }
}

pub fn menu_of_a_window(window: &OpenWindow, desks: u32, keys: &Bindings) -> Menu {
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
        (Icon::Screen, words::to_another_screen(), screens(window)),
        (
            Icon::Windows,
            words::to_another_desktop(),
            desktops(std::slice::from_ref(window), desks),
        ),
    ]
    .into_iter()
    .filter(|(.., places)| !places.is_empty())
    .map(|(icon, text, places)| Entry {
        chords: vec![Entry::<Message>::LEADS_ON.to_owned()],
        ..entry(icon, text.to_owned(), Message::Offer(vec![places]))
    })
    .collect();
    let close = vec![with_a_key(
        Does::Close,
        entry(
            Icon::Close,
            if window.is_hung {
                words::end_it()
            } else {
                common::close()
            }
            .to_owned(),
            Message::Close(vec![window.clone()]),
        ),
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

fn tiles(window: &OpenWindow) -> Vec<Entry<Message>> {
    [
        (words::to_left_half(), "left"),
        (words::to_right_half(), "right"),
        (words::to_upper_half(), "top"),
        (words::to_lower_half(), "bottom"),
        (words::to_upper_left(), "top-left"),
        (words::to_upper_right(), "top-right"),
        (words::to_lower_left(), "bottom-left"),
        (words::to_lower_right(), "bottom-right"),
    ]
    .into_iter()
    .map(|(text, tile)| {
        entry(
            Icon::Window,
            text.to_owned(),
            Message::Put(window.clone(), tile),
        )
    })
    .collect()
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

fn desktops(windows: &[OpenWindow], desks: u32) -> Vec<Entry<Message>> {
    let on = windows.first().and_then(|window| window.desk);

    (1..=desks)
        .filter(|desk| Some(*desk) != on)
        .map(|desk| (words::to_desktop(desk), Some(desk)))
        .chain(on.map(|_| (words::to_all_desktops().to_owned(), None)))
        .filter(|_| desks > 1 && !windows.is_empty())
        .map(|(text, desk)| entry(Icon::Arrow, text, Message::Send(windows.to_vec(), desk)))
        .collect()
}

pub fn menu_of(stack: Stack<OpenWindow>, program: Option<Program>, desks: u32) -> Menus<Message> {
    Rc::new(move || {
        let windows = stack
            .windows
            .iter()
            .map(|window| {
                let (icon, text) = match stack.windows.as_slice() {
                    [_] if window.is_active => (Icon::Minimize, words::minimize().to_owned()),
                    [_] => (Icon::Window, words::bring_to_front().to_owned()),
                    _ => (Icon::Window, title_of(window).to_owned()),
                };

                entry(icon, text, Message::Pressed(window.clone()))
            })
            .chain(match stack.windows.as_slice() {
                [window] => vec![maximize(window), more(window)],
                _ => Vec::new(),
            })
            .collect();
        let start = program.iter().map(|program| {
            let text = if stack.windows.is_empty() {
                common::open()
            } else {
                words::open_another()
            };

            entry(
                Icon::Plus,
                text.to_owned(),
                Message::Begin(Box::new(program.clone())),
            )
        });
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
        let close = (!stack.windows.is_empty()).then(|| {
            let text = match stack.windows.as_slice() {
                [window] if window.is_hung => words::end_it(),
                [_] => common::close(),
                _ => words::close_all(),
            };

            entry(
                Icon::Close,
                text.to_owned(),
                Message::Close(stack.windows.clone()),
            )
        });

        [
            windows,
            start.chain(pin).collect(),
            if stack.windows.len() > 1 {
                desktops(&stack.windows, desks)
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
    use vde_programs::Entry as Program;
    use vde_toolkit::{
        config::{Hiding, Settings},
        widgets::{Entry, Icon},
    };

    use super::{menu_of_the_desktop, menu_of_the_panel};
    use crate::{Customised, Message};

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
    fn the_bar_offers_the_task_manager_the_desktop_its_own_shape_and_its_settings() {
        let manager = Program::of_a_command("btop".to_owned(), "btop".to_owned());
        let menu = menu_of_the_panel(&Settings::default(), Some(&manager));

        assert_eq!(
            shown(&menu),
            [
                vec![(Icon::Gauge, "Task manager", "ctrl+shift+escape".to_owned())],
                vec![
                    (Icon::Screen, "Show the desktop", "super+d".to_owned()),
                    (Icon::Windows, "Show all windows", "super+w".to_owned()),
                ],
                vec![
                    (Icon::Edit, "Customize the taskbar", String::new()),
                    (Icon::Blank, "Size", "Medium \u{203a}".to_owned()),
                    (Icon::Blank, "Hide by itself", String::new()),
                    (Icon::Check, "Floats", String::new()),
                    (Icon::Check, "Media player", String::new()),
                    (Icon::Blank, "Lock the taskbar", String::new()),
                ],
                vec![(Icon::Settings, "Taskbar settings", String::new())],
            ]
        );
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
                vec!["Files", "Open a terminal"],
                vec!["Show all windows"],
                vec!["Change the wallpaper", "Set up the screens", "Settings"],
            ]
        );
    }

    #[test]
    fn without_a_task_manager_the_bar_does_not_offer_one_and_ticks_follow_the_settings() {
        let mut settings = Settings::default();

        for customised in [
            Customised::Thick(50),
            Customised::Hides(Hiding::Always),
            Customised::Floats(false),
            Customised::ShowsThePlayer(false),
            Customised::Locked(true),
        ] {
            customised.make(&mut settings.panel);
        }

        let menu = menu_of_the_panel(&settings, None);
        let groups = shown(&menu);

        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups[1],
            [
                (Icon::Blank, "Size", "50 px \u{203a}".to_owned()),
                (Icon::Check, "Hide by itself", String::new()),
                (Icon::Blank, "Floats", String::new()),
                (Icon::Blank, "Media player", String::new()),
                (Icon::Check, "Lock the taskbar", String::new()),
            ]
        );
    }
}
