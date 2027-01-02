use std::{
    cell::Cell,
    env,
    fs::{self, File},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, Instant},
};

use vde_picture::write_a_png;
use vde_toolkit::{
    App, Desk, GridAt, GridSaid, Offscreen, OwnAsked,
    config::{Settings, TerminalTabs},
    render::Renderer,
    theme::Appearance,
    wayland::{Pointed, PointerButton},
    widgets::Side,
};
use vde_vt::Scroll;

use crate::{
    app::{Find, Message, Paning, Reach, Terminals},
    asked::Start,
    keybinds::Keying,
};

const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look/terminal-a");
const WORDS: &str = r#"
p() { printf '\033]133;A\007\033[1;34m~/tidewatch\033[0m \033[35mmain\033[0m \033[3%sm❯\033[0m \033]133;B\007%s' "$1" "$2"; }
c() { printf '\r\n\033]133;C\007'; }
d() { printf '\033]133;D;%s\007' "$1"; }
o() { printf "$1\r\n"; }
printf '\033]2;%s\007' "$NAME"
"#;
const AT_REST: &str = r#"
p 2 ls; c
o '\033[1;34mdata\033[0m   Cargo.lock  \033[32mdeploy.sh\033[0m  readme.md'
o '\033[1;34msrc\033[0m    Cargo.toml  notes.txt  \033[1;34mtarget\033[0m'
d 0; p 2 'cargo build --release'; c
o '\033[1;32m   Compiling\033[0m jiff v0.2.15'
o '\033[1;32m   Compiling\033[0m parking_lot v0.12.4'
o '\033[1;32m   Compiling\033[0m tidewatch v0.4.2 (~/tidewatch)'
o '\033[1;32m    Finished\033[0m `release` profile [optimized] target(s) in 38.20s'
sleep 2.1
d 0; p 2 'cargo test'; c
o '\033[1;32m     Running\033[0m unittests src/lib.rs'
o ''
o 'running 4 tests'
o 'test timetable::the_last_ferry_is_found ... \033[32mok\033[0m'
o 'test timetable::the_low_pier_is_closed ... \033[31mFAILED\033[0m'
o 'test tide::the_gauge_is_read ... \033[32mok\033[0m'
o 'test harbour::every_pier_has_a_name ... \033[32mok\033[0m'
o ''
o '\033[1;31merror\033[0m\033[1m: 1 of 4 tests failed\033[0m, see \033[4mhttps://docs.example.org/tidewatch/tests\033[0m'
sleep 1.1
d 101; p 1 ''
read word
"#;
const WARNINGS: &str = r#"
p 2 ls; c; o 'Cargo.toml'; d 0
p 1 'cargo clippy --all-targets'; c
i=0
while [ $i -lt 60 ]; do
o "\033[1;33mwarning\033[0m: unused variable: \`pier\` at \033[90msrc/tide.rs:$((12 + i * 7)):9\033[0m"
i=$((i + 1))
done
sleep 1.1; d 101; p 1 ''
read word
"#;
const LOG: &str = r#"
p 2 'tidewatch serve --port 8080'; c
i=0
while [ $i -lt 23 ]; do
o "\033[90m14:02:$((10 + i))\033[0m  \033[36mferry\033[0m   Skagerrak left the east pier, 148 on board"
i=$((i + 1))
done
read word
"#;
const STATUS: &str = r#"
p 2 'git status --short'; c
o ' \033[31mM\033[0m src/tide.rs'
o ' \033[31mM\033[0m src/timetable.rs'
d 0; p 2 ''
read word
"#;
const HTOP: &str = r#"
o '  \033[36m1\033[0m[\033[32m||||||||\033[33m|||\033[0m           \033[90m 42%%\033[0m]'
o '  \033[36m2\033[0m[\033[32m||||\033[33m|\033[0m                 \033[90m 18%%\033[0m]'
o '  \033[36mMem\033[0m[\033[32m|||||||||||\033[0m         \033[90m5.8G\033[0m]'
o ''
o '\033[30;42m    PID  CPU%%  MEM%%  Command            \033[0m'
o '   4121  38.2   4.1  rustc --crate-name tidewatch'
o '   2208   6.4   2.2  tidewatch serve'
read word
"#;
const BUILDS: &str = "printf '\\033]9;4;1;64\\007'; read word";
const ASKS: &str = "printf '\\033]777;notify;apt;asks\\007\\007'; read word";

const EMPTY: &str = "printf '\\033]2;~\\007\\033[1;34m~\\033[0m \\033[32m❯\\033[0m '; read word";

struct Studio {
    renderer: Renderer,
    folder: PathBuf,
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn start(name: &str, script: &str) -> Start {
    let script = format!("NAME='{name}'\n{WORDS}\n{script}");

    Start {
        folder: Some("/".into()),
        command: ["/bin/sh", "-c", &script].map(Into::into).to_vec(),
        ..Start::default()
    }
}

fn settled(window: &mut Offscreen<Terminals>, so_long: u64) {
    let begun = Instant::now();

    while begun.elapsed() < Duration::from_millis(so_long) {
        window.hears_what_is_posted();
        window.waits(Duration::from_millis(16));
        thread::sleep(Duration::from_millis(4));
    }
}

fn point_at(window: &mut Offscreen<Terminals>, x: f32, y: f32) {
    let (x, y) = window.on_the_surface((x, y));

    window.points(Pointed::Moved { x: x - 9.0, y });
    window.points(Pointed::Moved { x, y });
}

fn press(window: &mut Offscreen<Terminals>, button: PointerButton) {
    window.points(Pointed::Pressed { button, at: 0 });
    window.points(Pointed::Released { button });
}

impl Studio {
    fn new(turn: usize) -> Self {
        let folder =
            env::temp_dir().join(format!("vde-terminal-designed-{}-{turn}", process::id()));

        fs::create_dir_all(INTO).unwrap();
        fs::create_dir_all(&folder).unwrap();
        symlink("/bin/sh", folder.join("ssh")).unwrap();

        Self {
            renderer: Renderer::open_to_draw().unwrap(),
            folder,
        }
    }

    fn there(&self, script: &str) -> Start {
        let script = format!(
            "{} -c \"{script}\" me@lighthouse",
            self.folder.join("ssh").display()
        );

        Start {
            command: ["/bin/sh", "-c", &script].map(Into::into).to_vec(),
            ..Start::default()
        }
    }

    fn draws(
        &self,
        name: &str,
        settings: &Settings,
        (width, height): (u32, u32),
        (script, others): (&str, bool),
        asked: impl FnOnce(&mut Offscreen<Terminals>),
    ) {
        let measure = Offscreen::<Terminals>::measure_of(&self.renderer, settings);
        let first = Terminals::starting(start("~/tidewatch", script));

        let mut window = Offscreen::of(first, settings, measure);

        window.is_sized(width, height);

        if others {
            window.app_mut().opens_a_tab(start("htop", HTOP));
            window.says(Message::UsualZoom);
            settled(&mut window, 250);
            window
                .app_mut()
                .opens_a_tab(self.there("printf '\\033]2;me@lighthouse: ~\\007'; read word"));
            window.says(Message::UsualZoom);
            settled(&mut window, 250);
            window.says(Message::NextTab);
        }

        window.app_mut().keys_came(&mut Desk::default());
        settled(&mut window, 4200);
        asked(&mut window);
        settled(&mut window, 700);

        let pixels = window.pictured(&self.renderer).unwrap();
        let into = Path::new(INTO).join(format!("{name}.png"));

        write_a_png(&pixels, File::create(into).unwrap()).unwrap();
    }
}

fn splits(window: &mut Offscreen<Terminals>) {
    for (script, side) in [(HTOP, Side::Right), (STATUS, Side::Below)] {
        window
            .app_mut()
            .splits_to_run(side, start("~/tidewatch", script));
        window.says(Message::UsualZoom);
        settled(window, 300);
    }
}

fn every_state(look: &str, settings: &Settings, size: (u32, u32)) {
    let mut settings = settings.clone();

    settings.text.fixed_font = Some("JetBrains Mono".to_owned());

    let settings = &settings;

    const AT_ONCE: usize = 5;

    thread::scope(|scope| {
        for turn in 0..AT_ONCE {
            scope.spawn(move || some_states(look, settings, size, (turn, AT_ONCE)));
        }
    });
}

fn some_states(look: &str, settings: &Settings, size: (u32, u32), (turn, of): (usize, usize)) {
    let studio = Studio::new(turn);
    let place = Cell::new(0);
    let (width, height) = (size.0 as f32, size.1 as f32);
    let all = (AT_REST, true);

    let draws = |state: &str,
                 settings: &Settings,
                 shown: (&str, bool),
                 asked: &dyn Fn(&mut Offscreen<Terminals>)| {
        let is_mine = place.replace(place.get() + 1) % of == turn;

        if is_mine {
            studio.draws(&format!("{state}-{look}"), settings, size, shown, asked);
        }
    };

    let running = LOG.replace("read word", "set -m; sleep 60");
    let mut at_the_side = settings.clone();

    at_the_side.terminal.tabs = TerminalTabs::Side;

    draws("at-rest", settings, all, &|_| {});
    draws("right-click", settings, all, &|window| {
        point_at(window, width * 0.49, 362.0);
        settled(window, 300);
        press(window, PointerButton::Right);
    });
    draws("scrolled-up", settings, (WARNINGS, true), &|window| {
        window.says(Message::Scroll(Scroll::Up(14)));
    });
    draws("find", settings, all, &|window| {
        window.says(Message::Find(Find::Open));
        window.says(Message::Find(Find::Sought("pier".to_owned())));
    });
    draws("split", settings, (LOG, true), &|window| {
        splits(window);
        point_at(window, width * 0.72, 50.0);
    });
    draws("typing-in-all-panes", settings, (STATUS, true), &|window| {
        window.says(Message::Panes(Paning::Split(Side::Right)));
        window.says(Message::Panes(Paning::TypeInAll));
    });
    draws("tabs-at-the-side", &at_the_side, all, &|_| {});
    draws("tabs-doing", &at_the_side, all, &|window| {
        for (name, script) in [("cargo build", BUILDS), ("apt upgrade", ASKS)] {
            window.app_mut().opens_a_tab(start(name, script));
            window.says(Message::UsualZoom);
            settled(window, 300);
        }

        window.says(Message::PreviousTab);
        window.says(Message::Panes(Paning::Split(Side::Right)));
        window.says(Message::PreviousTab);
    });
    draws("links-by-keyboard", settings, all, &|window| {
        window.says(Message::Reach(Reach::ByLetters));
    });
    draws("settings", settings, all, &|window| {
        window.says(Message::Own(OwnAsked::Open));
    });
    draws("settings-below", settings, all, &|window| {
        window.says(Message::Own(OwnAsked::Open));
        window.says(Message::ShowAllSchemes(true));
        settled(window, 300);
        point_at(window, width * 0.5, height * 0.6);
        window.points(Pointed::Scrolled {
            across: 0.0,
            down: 340.0,
            is_smooth: true,
        });
    });
    draws("keyboard-shortcuts", settings, all, &|window| {
        window.says(Message::Own(OwnAsked::Open));
        window.says(Message::Keys(Keying::Open));
    });
    draws("still-running", settings, (&running, true), &|window| {
        window.says(Message::CloseTheTab);
    });
    draws("new-tab", settings, (EMPTY, false), &|_| {});
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_design_is_drawn_dark_to_be_held_beside_the_drawing() {
    every_state("dark", &Settings::default(), (880, 560));
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_design_is_drawn_light_to_be_held_beside_the_drawing() {
    let light = Settings {
        appearance: Appearance::Light,
        ..Settings::default()
    };

    every_state("light", &light, (880, 560));
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_design_is_drawn_with_large_text_to_be_looked_at() {
    let mut large = Settings::default();

    large.text.size = 1.5;
    every_state("large", &large, (880, 560));
}

#[test]
#[ignore = "draws pictures to look at"]
fn the_design_is_drawn_narrow_to_be_held_beside_the_drawing() {
    every_state("narrow", &Settings::default(), (560, 480));
}

#[test]
fn the_pointer_at_the_top_of_a_pane_brings_out_its_bar_and_elsewhere_it_is_gone() {
    let settings = Settings::default();
    let measure = vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0);

    let mut window = Offscreen::of(
        Terminals::starting(start("~", "read word")),
        &settings,
        measure,
    );

    let pane = window.app().tabs.focused().focused();
    let at = |row: f32| GridAt {
        column: 2.0,
        row,
        pixels: (16.0, row * 17.0),
        held: vde_core::Modifiers::NONE,
    };

    window.says(Message::Grid(pane, GridSaid::Pointed(Some(at(0.2)))));

    assert!(!window.app().has_its_bar_out(pane));

    window.says(Message::Panes(Paning::Split(Side::Right)));
    window.says(Message::Grid(pane, GridSaid::Pointed(Some(at(0.2)))));

    assert!(window.app().has_its_bar_out(pane));

    window.says(Message::Grid(pane, GridSaid::Pointed(Some(at(3.0)))));

    assert!(!window.app().has_its_bar_out(pane));

    window.says(Message::Grid(pane, GridSaid::Pointed(Some(at(0.2)))));
    window.says(Message::Panes(Paning::BarOf(pane, false)));

    assert!(!window.app().has_its_bar_out(pane));
}
