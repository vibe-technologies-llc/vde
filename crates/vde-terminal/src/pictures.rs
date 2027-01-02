use std::{
    env,
    fs::{self, File},
    os::unix::fs::symlink,
    path::Path,
    process, thread,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers};
use vde_picture::write_a_png;
use vde_toolkit::{
    GridAt, GridSaid, Offscreen, OwnAsked,
    config::Settings,
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::{Shape, Side},
};
use vde_vt::Scroll;

use crate::{
    app::{Carry, Find, Message, Paning, Reach, Terminals},
    asked::Start,
    keybinds::Keying,
    pane::Pane,
    paned,
    remote::tests::made_by,
    transfer::{Transfer, What},
};

const ENDED: &str = "printf 'me@lakehouse: Permission denied (publickey).\\r\\n'; exit 255";
const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/terminal");
const SHOWN: &str = r#"
printf '\033[1;34m~/lake\033[0m \033[35mmain\033[0m \033[32m❯\033[0m ls --color\r\n'
printf '\033[1;34mboats\033[0m  \033[32mferry.sh\033[0m  timetable.txt\r\n'
printf 'plain \033[1mbold\033[0m \033[3mitalic\033[0m \033[2mdim\033[0m \033[7minverse\033[0m '
printf '\033[4monce\033[0m \033[4:2mtwice\033[0m \033[4:3mwavy\033[0m \033[9mstruck\033[0m\r\n'
for n in 0 1 2 3 4 5 6 7; do printf "\033[4${n}m  \033[10${n}m  \033[0m"; done; printf '\r\n'
printf '╭─────────┬───────╮\r\n│ 湖の北岸│ 👋🏽 🇵🇱 │\r\n╰─────────┴───────╯\r\n'
printf '▁▂▃▄▅▆▇█ ░▒▓ ⠋⠙⠹ \r\n'
printf 'docs at https://vde.org/terminal and /etc/hostname\r\n'
printf '\033]133;A\007\033[32m❯\033[0m \033]133;B\007cargo build --release\r\n\033]133;C\007'; seq 1 30
printf '\033]133;D;1\007\033]133;A\007\033[32m❯\033[0m '
read word
"#;

fn drawn(name: &str, settings: &Settings, asked: impl FnOnce(&mut Offscreen<Terminals>)) {
    fs::create_dir_all(INTO).unwrap();

    let start = Start {
        folder: None,
        command: ["/bin/sh", "-c", SHOWN].map(Into::into).to_vec(),
        ..Start::default()
    };
    let renderer = Renderer::open_to_draw().unwrap();
    let measure = Offscreen::<Terminals>::measure_of(&renderer, settings);

    let mut window = Offscreen::of(Terminals::starting(start), settings, measure);
    let begun = Instant::now();

    window.is_sized(760, 420);

    while begun.elapsed() < Duration::from_millis(600) {
        window.hears_what_is_posted();
        thread::sleep(Duration::from_millis(5));
    }

    asked(&mut window);

    for _ in 0..50 {
        window.hears_what_is_posted();
        window.waits(Duration::from_millis(20));
        thread::sleep(Duration::from_millis(5));
    }

    window.hears_what_is_posted();

    let pixels = window.pictured(&renderer).unwrap();
    let into = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(&pixels, File::create(into).unwrap()).unwrap();
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_terminal_is_drawn_to_be_looked_at() {
    let light = Settings {
        appearance: Appearance::Light,
        ..Settings::default()
    };
    let mut chosen = Settings::default();

    chosen.terminal.colours = Some("catppuccin-mocha".to_owned());
    chosen.terminal.zoom = 140;

    drawn("dark", &Settings::default(), |_| {});
    drawn("light", &light, |_| {});
    drawn("chosen", &chosen, |window| window.says(Message::SelectAll));
    drawn("labels", &Settings::default(), |window| {
        window.says(Message::Scroll(Scroll::ToTheTop));
        window.says(Message::Reach(Reach::ByLetters));
    });
    drawn("find", &Settings::default(), |window| {
        window.says(Message::Find(Find::Open));
        window.says(Message::Find(Find::Sought("o".to_owned())));
    });
    drawn("find-light", &light, |window| {
        window.says(Message::Find(Find::Pattern(true)));
        window.says(Message::Find(Find::Open));
        window.says(Message::Find(Find::Sought("(".to_owned())));
    });
    drawn("above", &Settings::default(), |window| {
        window.says(Message::Scroll(Scroll::Up(3)));
    });
    drawn("link", &Settings::default(), |window| {
        let pane = window.app().focused().unwrap().id;
        let at = GridAt {
            column: 12.5,
            row: 8.5,
            pixels: (0.0, 0.0),
            held: Modifiers::CONTROL,
        };

        window.says(Message::Scroll(Scroll::ToTheTop));
        window.says(Message::Grid(pane, GridSaid::Pointed(Some(at))));
    });

    for (name, settings) in [("panes", &Settings::default()), ("panes-light", &light)] {
        drawn(name, settings, |window| {
            window.says(Message::Panes(Paning::Split(Side::Right)));
            window.says(Message::Panes(Paning::Split(Side::Below)));
            window.says(Message::Panes(Paning::TypeInAll));
            window.says(Message::Find(Find::Open));
        });
    }

    drawn("settings", &Settings::default(), |window| {
        window.says(Message::Own(OwnAsked::Open));
    });
}

fn click_row(window: &mut Offscreen<Terminals>, label: &str) {
    let shapes = window.shapes();
    let label_y = shapes
        .iter()
        .find_map(|shape| match shape {
            Shape::Text { y, text, .. } if text == label => Some(*y),
            _ => None,
        })
        .unwrap();

    let (x, y) = shapes
        .iter()
        .filter_map(|shape| match shape {
            Shape::Text { x, y, .. } if (*y - label_y).abs() < 12.0 => Some((*x, *y)),
            _ => None,
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .unwrap();

    let (x, y) = window.on_the_surface((x + 4.0, y + 6.0));

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 0,
    });
    window.points(Pointed::Released {
        button: PointerButton::Left,
    });
}

fn drawn_keys(name: &str, settings: &Settings, asked: impl FnOnce(&mut Offscreen<Terminals>)) {
    fs::create_dir_all(INTO).unwrap();

    let start = Start {
        folder: None,
        command: ["/bin/sh", "-c", "read word"].map(Into::into).to_vec(),
        ..Start::default()
    };
    let renderer = Renderer::open_to_draw().unwrap();
    let measure = Offscreen::<Terminals>::measure_of(&renderer, settings);

    let mut window = Offscreen::of(Terminals::starting(start), settings, measure);

    window.is_sized(760, 620);
    window.says(Message::Own(OwnAsked::Open));
    window.says(Message::Keys(Keying::Open));
    asked(&mut window);

    let pixels = window.pictured(&renderer).unwrap();
    let into = Path::new(INTO).join(format!("{name}.png"));

    write_a_png(&pixels, File::create(into).unwrap()).unwrap();
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_keyboard_shortcuts_are_drawn_to_be_looked_at() {
    let mut dark = Settings::default();

    dark.terminal
        .keys
        .insert("copy".to_owned(), "ctrl+alt+c".parse().unwrap());
    dark.terminal
        .keys
        .insert("select-output".to_owned(), "f9".parse().unwrap());

    let light = Settings {
        appearance: Appearance::Light,
        ..dark.clone()
    };

    for (suffix, settings) in [("dark", &dark), ("light", &light)] {
        drawn_keys(&format!("keys-list-{suffix}"), settings, |_| {});
        drawn_keys(&format!("keys-waiting-{suffix}"), settings, |window| {
            click_row(window, "Paste");
        });
        drawn_keys(&format!("keys-question-{suffix}"), settings, |window| {
            click_row(window, "Copy");
            window.types(&KeyEvent::pressed(
                Key::Letter('v'),
                Modifiers::CONTROL | Modifiers::SHIFT,
            ));
        });
    }
}

#[test]
#[ignore = "draws pictures to look at"]
fn a_tab_on_another_computer_is_drawn_to_be_looked_at() {
    let folder = env::temp_dir().join(format!("vde-terminal-drawn-ssh-{}", process::id()));
    let light = Settings {
        appearance: Appearance::Light,
        ..Settings::default()
    };

    fs::create_dir_all(&folder).unwrap();
    symlink("/bin/sh", folder.join("ssh")).unwrap();

    let there = format!(
        "{} -c \"printf 'me@lakehouse:~$ \\033]2;vim notes\\007'; read word\" me@lakehouse",
        folder.join("ssh").display()
    );

    for (suffix, settings) in [("dark", &Settings::default()), ("light", &light)] {
        drawn(&format!("elsewhere-tabs-{suffix}"), settings, |window| {
            opens_there(window, &there);
        });
        drawn(&format!("elsewhere-ended-{suffix}"), settings, |window| {
            window.app_mut().opens_a_tab(Start {
                command: ["/bin/sh", "-c", ENDED].map(Into::into).to_vec(),
                reaches: Some("lakehouse".to_owned()),
                ..Start::default()
            });
            window.says(Message::UsualZoom);

            let begun = Instant::now();

            while window.app().focused().and_then(Pane::lost).is_none() {
                assert!(begun.elapsed() < Duration::from_secs(5));

                window.hears_what_is_posted();
                thread::sleep(Duration::from_millis(5));
            }
        });
        drawn(&format!("elsewhere-menu-{suffix}"), settings, |window| {
            opens_there(window, &there);

            let pane = window.app().focused().unwrap();
            let menu = paned::menu_of(window.app(), pane)();

            window.offers(menu);
        });
    }

    let second = format!(
        "{} -c \"printf 'me@boathouse:~$ '; read word\" me@boathouse",
        folder.join("ssh").display()
    );

    for (suffix, settings) in [("dark", &Settings::default()), ("light", &light)] {
        drawn(
            &format!("elsewhere-tab-menu-{suffix}"),
            settings,
            |window| {
                opens_there(window, &there);
                opens_on(window, &second, "boathouse");
                right_click_beside(window, "lakehouse · vim notes", 0.0);
            },
        );
        drawn(
            &format!("elsewhere-new-menu-{suffix}"),
            settings,
            |window| {
                opens_there(window, &there);
                opens_on(window, &second, "boathouse");
                right_click_beside(window, "boathouse", 178.0);
            },
        );
    }

    fs::remove_dir_all(&folder).unwrap();
}

fn right_click_beside(window: &mut Offscreen<Terminals>, title: &str, further: f32) {
    window.hears_what_is_posted();

    let (x, y) = window
        .shapes()
        .iter()
        .find_map(|shape| match shape {
            Shape::Text { x, y, text, .. } if text == title && *y < 40.0 => Some((*x, *y)),
            _ => None,
        })
        .unwrap();

    let (x, y) = window.on_the_surface((x + 6.0 + further, y + 6.0));

    window.points(Pointed::Moved { x, y });
    window.points(Pointed::Pressed {
        button: PointerButton::Right,
        at: 0,
    });
    window.points(Pointed::Released {
        button: PointerButton::Right,
    });
}

fn opens_on(window: &mut Offscreen<Terminals>, script: &str, title: &str) {
    window.app_mut().opens_a_tab(Start {
        command: ["/bin/sh", "-c", script].map(Into::into).to_vec(),
        ..Start::default()
    });
    window.says(Message::UsualZoom);

    let begun = Instant::now();

    while window.app().tabs.focused().title() != title {
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "{}",
            window.app().tabs.focused().title()
        );

        window.hears_what_is_posted();
        thread::sleep(Duration::from_millis(5));
    }
}

fn opens_there(window: &mut Offscreen<Terminals>, script: &str) {
    window.app_mut().opens_a_tab(Start {
        command: ["/bin/sh", "-c", script].map(Into::into).to_vec(),
        ..Start::default()
    });
    window.says(Message::UsualZoom);

    let begun = Instant::now();

    while window.app().tabs.focused().title() != "lakehouse · vim notes" {
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "{}",
            window.app().tabs.focused().title()
        );

        window.hears_what_is_posted();
        thread::sleep(Duration::from_millis(5));
    }
}

fn sent(files: &[&str]) -> Transfer {
    Transfer {
        connection: made_by("ssh mara@lakehouse"),
        what: What::Send {
            files: files.iter().map(Into::into).collect(),
            to: Some("~/boats".to_owned()),
        },
    }
}

#[test]
#[ignore = "draws pictures to look at"]
fn files_sent_to_another_computer_are_drawn_to_be_looked_at() {
    let light = Settings {
        appearance: Appearance::Light,
        ..Settings::default()
    };

    let folder = env::temp_dir().join(format!("vde-terminal-drawn-files-{}", process::id()));

    fs::create_dir_all(&folder).unwrap();
    symlink("/bin/sh", folder.join("ssh")).unwrap();

    let there = format!(
        "{} -c \"printf 'me@lakehouse:~$ \\033]2;vim notes\\007'; read word\" me@lakehouse",
        folder.join("ssh").display()
    );

    for (look, settings) in [("dark", &Settings::default()), ("light", &light)] {
        drawn(&format!("files-sent-{look}"), settings, |window| {
            window.app_mut().path = folder.clone().into_os_string();
            opens_there(window, &there);

            let pane = window.app().focused().unwrap().id;
            let files = [
                "timetable.txt",
                "a very long name of a boat that never sails.odt",
            ];

            window.says(Message::Carry(Carry::Chosen(
                pane,
                files.map(Into::into).to_vec(),
            )));
        });

        drawn(&format!("files-lost-{look}"), settings, |window| {
            let start = Start {
                command: ["/bin/sh", "-c", "echo Connection refused; exit 1"]
                    .map(Into::into)
                    .to_vec(),
                ..sent(&["/home/mara/timetable.txt"]).start()
            };

            window.app_mut().opens_a_tab(start);
            window.says(Message::UsualZoom);
        });
    }

    fs::remove_dir_all(&folder).unwrap();
}
