use std::time::{Duration, Instant};

use vde_status::{Missed, Notice};
use vde_toolkit::{
    Crew, Offscreen,
    config::{Buttons, Settings},
    render::Renderer,
    wayland::{Open, OpenWindow, Pointed},
    widgets::Measure,
};

use crate::{Message, Panel, missed, quick, status::News};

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

fn many_missed() -> Missed {
    const PROGRAMS: [&str; 5] = ["Parley", "Mailbox", "Calendar", "Downloads", "Backups"];

    let notices = (0..100u32).map(|id| Notice {
        id,
        program: PROGRAMS[id as usize % PROGRAMS.len()].to_owned(),
        summary: format!("Sound check number {id}"),
        body: "17:00, Small stage behind the old customs house".to_owned(),
        came: 1_773_480_000,
        ..Notice::default()
    });

    Missed {
        count: 100,
        notices: notices.collect(),
        quiet_suppressed_until: 0,
    }
}

#[test]
#[ignore = "measures how long quick settings and the notification centre take and says it"]
fn how_long_quick_settings_and_the_notification_centre_take() {
    const TIMES: usize = 60;
    const SCROLLS: usize = 400;

    let settings = Settings::default();
    let renderer = Renderer::open_to_draw().unwrap();

    let measure = Offscreen::<Panel>::measure_of(&renderer, &settings);

    for leaf in [quick::NAME, missed::NAME] {
        let begun = || {
            let mut bar = a_busy_bar(&settings, measure.clone());

            bar.raises_what_opens();
            bar.says(Message::Heard(News::Network(None)));
            bar.says(Message::Missed(missed::Asked::Heard(Some(many_missed()))));
            bar.pictured(&renderer).unwrap();
            bar
        };
        let opening = (0..TIMES).map(|_| {
            let mut bar = begun();
            let began = Instant::now();

            bar.raises(leaf);
            bar.says(Message::Missed(missed::Asked::Heard(Some(many_missed()))));
            bar.pictured_raised(&renderer)
                .unwrap()
                .expect("nothing opened");
            began.elapsed()
        });
        let opens = middle(opening.collect());
        let mut bar = begun();

        bar.raises(leaf);
        bar.says(Message::Missed(missed::Asked::Heard(Some(many_missed()))));
        bar.waits(Duration::from_secs(1));

        let card = bar.raised().unwrap();
        let x = f64::from(card.x + card.width / 2.0);

        let scrolled = taken(SCROLLS, |nth| {
            let down = if nth % 40 < 20 { 30.0 } else { -30.0 };

            bar.points(Pointed::Moved {
                x,
                y: f64::from(card.y) + 120.0,
            });
            bar.points(Pointed::Scrolled {
                across: 0.0,
                down,
                is_smooth: false,
            });
        });
        let pointed = taken(SCROLLS, |nth| {
            bar.points(Pointed::Moved {
                x,
                y: f64::from(card.y) + (nth * 37 % card.height as usize) as f64,
            });
        });
        let picture = taken(TIMES, |_| {
            bar.pictured_raised(&renderer).unwrap();
        });

        println!(
            "{leaf}: opens {opens:?}, scrolls {scrolled:?}, pointed at {pointed:?}, one picture \
             {picture:?}"
        );
    }
}
