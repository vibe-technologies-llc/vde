use std::time::{Duration, Instant};

use vde_toolkit::{
    Crew, Offscreen,
    config::{Buttons, Settings},
    render::Renderer,
    wayland::{Open, OpenWindow, Pointed},
    widgets::Measure,
};

use crate::{Message, Panel};

const LONG: u32 = 1920;
const TITLES: [&str; 8] = [
    "Tide tables – Northport Harbour",
    "Harbour festival",
    "build – ~/skerry",
    "ferry.rs",
    "Inbox – Mailbox",
    "Long way to the light",
    "Downloads",
    "Settings",
];

fn opened(active: usize) -> Open {
    let windows = TITLES.iter().enumerate().filter_map(|(at, title)| {
        let program = format!("program-{at}");
        let mut window = OpenWindow::without_a_desktop(&at.to_string(), &program, title)?;

        window.is_active = at == active;
        Some(window)
    });

    Open {
        windows: windows.collect(),
        ..Open::default()
    }
}

fn a_busy_bar(settings: &Settings, measure: Measure) -> Offscreen<Panel> {
    let panel = Panel::new(settings.clone(), Crew::default(), None, None, None);
    let mut bar = Offscreen::of(panel, settings, measure);

    bar.is_sized(LONG, settings.panel.thick());
    crate::pictures::fill(&mut bar);
    bar.says(Message::Open(opened(0)));
    bar
}

fn middle(mut all: Vec<Duration>) -> Duration {
    all.sort();
    all[all.len() / 2]
}

fn taken(times: usize, mut done: impl FnMut(usize)) -> Duration {
    let all = (0..times).map(|nth| {
        let began = Instant::now();

        done(nth);
        began.elapsed()
    });

    middle(all.collect())
}

#[test]
#[ignore = "measures how long the taskbar takes and says it"]
fn how_long_the_taskbar_takes() {
    const TIMES: usize = 400;

    let mut settings = Settings::default();

    settings.panel.buttons = Buttons::Names;
    settings.panel.thickness = 48;

    let renderer = Renderer::open_to_draw().unwrap();
    let measure = Offscreen::<Panel>::measure_of(&renderer, &settings);

    let first = taken(60, |_| {
        a_busy_bar(&settings, measure.clone())
            .pictured(&renderer)
            .unwrap();
    });
    let mut bar = a_busy_bar(&settings, measure);

    let now = bar.app().now.clone();

    let tick = taken(TIMES, |nth| {
        bar.says(Message::Told(&now + jiff::Span::new().minutes(nth as i64)));
    });
    let hover = taken(TIMES, |nth| {
        bar.points(Pointed::Moved {
            x: f64::from((nth as u32 * 37) % LONG),
            y: 20.0,
        });
    });
    let resize = taken(TIMES, |nth| bar.is_sized(LONG - (nth as u32 % 400), 48));
    let another = taken(TIMES, |nth| {
        bar.says(Message::Open(opened(nth % TITLES.len())));
    });
    let picture = taken(60, |_| {
        bar.pictured(&renderer).unwrap();
    });
    let shapes = bar.shapes().len();

    println!(
        "first {first:?}, tick {tick:?}, hover {hover:?}, resize {resize:?}, another window \
         {another:?}, one picture {picture:?}, {shapes} shapes"
    );
}
