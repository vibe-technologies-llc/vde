use std::{
    fs::{self, File},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use vde_core::Modifiers;
use vde_picture::write_a_png;
use vde_toolkit::{
    GridAt, GridSaid, Offscreen, OwnAsked, config::Settings, render::Renderer, theme::Appearance,
    widgets::Side,
};
use vde_vt::Scroll;

use crate::{
    app::{Find, Message, Paning, Reach, Terminals},
    asked::Start,
};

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
