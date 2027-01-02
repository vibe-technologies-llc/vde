use std::{collections::HashMap, rc::Rc, thread};

use jiff::ZonedDateTime;
use vde_config::{
    Day, Fitting, FocusRing, Icons, LetterSpacing, LineSpacing, OfDay, Painted, Settings, Text,
    Turns, Wall, Wallpaper,
};
use vde_core::{Edge, Picture, Rgb};
use vde_dates::{Dates, Place, is_light_at, light_changes_after};
use vde_programs::{Dress, Shelf};
use vde_scenery::Scenery;
use vde_theme::{Appearance, FOLDERS, Wear};
use vde_toolkit::{
    Choice, Desk, Drops, Element, Footed, Pen, Post, Setting, Shown, Tone,
    widgets::{Entry, Icon, Ink, Rect, Sketch},
};

use crate::{
    Choices, Message, SettingsApp,
    pages::{accent, glass, times::Moment, windows},
    sheet::{Body, Change, POINTS, Reach, Row, Sheet},
    words,
};

pub const FONT: &str = "font";
pub const FIXED_FONT: &str = "fixed font";
pub const POINTER: &str = "pointer";
pub const ICONS: &str = "icons";

const PAPIRUS: &str = "Papirus";
const WALLS: [Painted; 4] = [
    Painted::Hills,
    Painted::Dusk,
    Painted::Lagoon,
    Painted::Ember,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    #[default]
    Look,
    Glass,
    TextAndIcons,
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    OnThePage,
    InASearch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Changes {
    Never,
    WithTheSun,
    AtChosenHours,
}

#[derive(Clone, Copy)]
struct Look {
    wall: Rgb,
    window: Rgb,
    bar: Rgb,
    line: Rgb,
}

#[derive(Default)]
pub struct Walls {
    painted: Vec<Scenery>,
    own: Scenery,
}

#[derive(Default)]
pub struct Packs {
    pictures: HashMap<String, Vec<Picture>>,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::Look, Self::Glass, Self::TextAndIcons, Self::Windows];

    fn name(self) -> &'static str {
        match self {
            Self::Look => words::appearance_tab_look(),
            Self::Glass => words::glass_tab(),
            Self::TextAndIcons => words::appearance_tab_text(),
            Self::Windows => words::appearance_windows_and_pointer(),
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Look => "appearance look",
            Self::Glass => "appearance glass",
            Self::TextAndIcons => "appearance text and icons",
            Self::Windows => "appearance windows and pointer",
        }
    }

    pub fn beside(self, by: isize) -> Self {
        let last = Self::ALL.len() - 1;
        let place = Self::ALL.iter().position(|part| *part == self).unwrap_or(0);

        Self::ALL[place.saturating_add_signed(by).min(last)]
    }
}

impl Look {
    const DARK: Self = Self {
        wall: Rgb::new(0x26, 0x23, 0x2e),
        window: Rgb::new(0x17, 0x17, 0x1a),
        bar: Rgb::new(0x22, 0x22, 0x27),
        line: Rgb::new(0x4a, 0x4a, 0x54),
    };
    const LIGHT: Self = Self {
        wall: Rgb::new(0xd9, 0xd3, 0xe6),
        window: Rgb::new(0xfa, 0xfa, 0xfa),
        bar: Rgb::new(0xec, 0xec, 0xef),
        line: Rgb::new(0xc9, 0xc9, 0xd0),
    };

    fn draw(self, within: Rect, on: &mut Sketch<'_>) {
        let radius = on.of(5.0);
        let window = Rect::new(
            within.x + within.width * 0.18,
            within.y + within.height * 0.16,
            within.width * 0.64,
            within.height * 0.6,
        );
        let bar = on.of(12.0);
        let foot = on.of(10.0);
        let thick = on.of(5.0);

        on.fill(within, self.wall, 0.0);
        on.fill(window, self.window, radius);
        on.fill(
            Rect {
                height: bar,
                ..window
            },
            self.bar,
            radius,
        );
        on.fill(
            Rect {
                y: window.y + bar / 2.0,
                height: bar / 2.0,
                ..window
            },
            self.bar,
            0.0,
        );

        for (place, share) in [0.55, 0.36].into_iter().enumerate() {
            let line = Rect::new(
                window.x + bar * 0.8,
                window.y + bar * 1.7 + place as f32 * thick * 2.6,
                window.width * share,
                thick,
            );

            on.fill(line, self.line, thick / 2.0);
        }

        on.fill(
            Rect {
                y: within.bottom() - foot,
                height: foot,
                ..within
            },
            self.bar,
            0.0,
        );
    }

    fn draw_a_window(self, within: Rect, accent: Rgb, on: &mut Sketch<'_>) {
        const ABOVE: f32 = 34.0;
        const BELOW: f32 = 22.0;
        const TITLE: f32 = 16.0;
        const ASIDE: f32 = 14.0;
        const THICK: f32 = 5.0;
        const BUTTON: (f32, f32) = (46.0, 14.0);

        let radius = on.of(6.0);
        let window = Rect::new(
            (within.x + within.width * 0.14).round(),
            within.y + on.of(ABOVE),
            (within.width * 0.72).round(),
            (within.height - on.of(ABOVE) - on.of(BELOW)).max(0.0),
        );
        let title = on.of(TITLE);
        let aside = on.of(ASIDE);
        let thick = on.of(THICK);
        let thin = on.thin();

        on.shade(window, on.of(14.0), 0.28);
        on.fill(window, self.window, radius);
        on.fill(
            Rect {
                height: title,
                ..window
            },
            self.bar,
            radius,
        );
        on.fill(
            Rect {
                y: window.y + title / 2.0,
                height: title / 2.0,
                ..window
            },
            self.bar,
            0.0,
        );
        on.border(window, self.bar, radius, thin);

        let mut top = window.y + title + on.of(10.0);

        for share in [0.62, 0.44, 0.52] {
            let line = Rect::new(
                window.x + aside,
                top,
                ((window.width - 2.0 * aside) * share).round(),
                thick,
            );

            on.fill(line, self.line, thick / 2.0);
            top += thick + on.of(8.0);
        }

        let (wide, tall) = (on.of(BUTTON.0), on.of(BUTTON.1));

        let button = Rect::new(
            window.right() - on.of(10.0) - wide,
            window.bottom() - on.of(8.0) - tall,
            wide,
            tall,
        );

        on.fill(button, accent, on.of(4.0));
    }

    fn draw_a_taskbar(self, within: Rect, accent: Rgb, on: &mut Sketch<'_>) {
        const TALL: f32 = 14.0;
        const SIGN: f32 = 6.0;
        const APART: f32 = 5.0;

        let bar = Rect {
            y: within.bottom() - on.of(TALL),
            height: on.of(TALL),
            ..within
        };
        let side = on.of(SIGN);
        let mut left = bar.x + on.of(8.0);

        on.fill(bar, self.bar, 0.0);

        for colour in [self.line, accent, self.line] {
            let sign = Rect::new(left, bar.y + (bar.height - side) / 2.0, side, side);

            on.fill(sign, colour, on.of(2.0));
            left += side + on.of(APART);
        }
    }
}

impl Walls {
    pub fn look(&mut self, settings: &Settings, screen: Option<&str>, post: &Post<Message>) {
        let ready = || {
            let post = post.clone();

            move || post.send(Message::Ready)
        };

        self.painted.resize_with(WALLS.len(), Scenery::default);

        for (scenery, painted) in self.painted.iter_mut().zip(WALLS) {
            let wall = Wall {
                picture: None,
                painted,
                fitting: Fitting::Filled,
            };

            scenery.show(&wall, ready());
        }

        let shown = Wall {
            fitting: Fitting::Filled,
            ..settings.wallpaper.for_screen(screen)
        };

        self.own.show(&shown, ready());
    }

    pub fn accent(&self, wallpaper: &Wallpaper) -> Option<Rgb> {
        if wallpaper.picture.is_some() {
            return self.own.accent();
        }

        self.painted
            .iter()
            .zip(WALLS)
            .find(|(_, painted)| *painted == wallpaper.painted)
            .and_then(|(scenery, _)| scenery.accent())
    }
}

impl Packs {
    pub fn forget(&mut self) {
        self.pictures.clear();
    }

    pub fn learn(&mut self, theme: String, pictures: Vec<Picture>) {
        self.pictures.insert(theme, pictures);
    }

    pub fn look(&self, app: &SettingsApp, desk: &Desk<Message>) {
        const NAMES: [&str; 4] = ["folder", "image-x-generic", "application-pdf", "firefox"];
        const SIDE: u32 = 64;

        let wanted: Vec<String> = packs_of(&app.choices.icon_themes)
            .into_iter()
            .filter(|theme| !self.pictures.contains_key(theme))
            .collect();
        let folders = app.settings.folders();
        let is_on_dark = app.settings.appearance == Appearance::Dark;
        let accent = app.settings.theme().accent;
        let post = desk.post();

        if wanted.is_empty() {
            return;
        }

        thread::spawn(move || {
            for theme in wanted {
                let mut shelf = Shelf::default();

                let icons = shelf.icons(&Dress {
                    theme: Some(theme.clone()),
                    folders: folders.clone(),
                    is_on_dark,
                    accent: Some(accent),
                });
                let pictures = NAMES
                    .iter()
                    .filter_map(|name| icons.drawn(name, SIDE))
                    .collect();

                if !post.send(Message::Pack(theme, pictures)) {
                    return;
                }
            }
        });
    }
}

fn packs_of(themes: &[String]) -> Vec<String> {
    const MOST: usize = 6;
    const KINDS: [&str; 6] = ["-dark", "-light", "-Dark", "-Light", "_dark", "_light"];

    let of_their_own = themes
        .iter()
        .filter(|theme| {
            !theme.starts_with(PAPIRUS)
                && *theme != Icons::OWN
                && KINDS
                    .iter()
                    .filter_map(|kind| theme.strip_suffix(kind))
                    .all(|base| !themes.iter().any(|other| other == base))
        })
        .cloned();

    let papirus = themes.iter().any(|theme| theme.starts_with(PAPIRUS));

    [Icons::OWN.to_owned()]
        .into_iter()
        .chain(papirus.then(|| PAPIRUS.to_owned()))
        .chain(of_their_own)
        .take(MOST)
        .collect()
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    for part in Part::ALL {
        fill_part(sheet, app, part, Wanted::InASearch);
    }
}

pub fn fill_part(sheet: &mut Sheet, app: &SettingsApp, part: Part, wanted: Wanted) {
    match part {
        Part::Look => of_the_look(sheet, app, wanted),
        Part::Glass => glass::fill(sheet),

        Part::TextAndIcons => {
            sheet.free(words::icons(), packs(app));

            let icons = of_icons(sheet, app);
            let text = of_text(sheet, &app.choices);

            sheet.group("", icons);
            sheet.group(words::appearance_text(), text);
        }

        Part::Windows => {
            let windows = windows::title_bars(sheet)
                .into_iter()
                .chain(of_the_pointer(sheet, &app.choices))
                .collect();
            let others = sheet.switch(
                words::appearance_dress_others(),
                words::appearance_dress_others_about(),
                |settings| &mut settings.dresses_others,
            );

            sheet.group("", windows);
            sheet.group("", vec![others]);
        }
    }
}

pub fn part_with(app: &SettingsApp, is_it: impl Fn(&str, &Row) -> bool) -> Option<Part> {
    Part::ALL.into_iter().find(|part| {
        let mut sheet = Sheet::of(&app.settings);

        fill_part(&mut sheet, app, *part, Wanted::InASearch);
        sheet.groups.iter().any(|group| match &group.body {
            Body::Rows(rows) => rows.iter().any(|row| is_it(&group.name, row)),
            Body::Free(_) => false,
        })
    })
}

pub fn parts(shown: Part) -> Element<Message> {
    let choices = Part::ALL
        .map(|part| Choice {
            text: part.name().to_owned(),
            tone: Tone::Plain,
            means: Message::Part(part),
        })
        .into();

    Element::Segmented(choices, Part::ALL.iter().position(|part| *part == shown))
}

fn of_the_look(sheet: &mut Sheet, app: &SettingsApp, wanted: Wanted) {
    let now = ZonedDateTime::now();
    let lit = lit_at(&app.settings, app.place.as_ref(), &now);
    let has_times = matches!(
        changes_of(&app.settings.day, app.place.as_ref()),
        Changes::AtChosenHours
    );

    if wanted == Wanted::OnThePage {
        sheet.free("", cards(app, lit, &now));
    }

    let mut day = vec![changes_row(app, lit, &now)];

    if wanted == Wanted::InASearch && has_times {
        day.extend(
            [Moment::LightFrom, Moment::DarkFrom].map(|moment| moment.row(sheet, &app.settings)),
        );
    }

    let colours = accent::row(sheet, app, true);

    sheet.group("", day);
    sheet.group("", vec![colours]);
    sheet.free(words::appearance_wallpaper(), walls(app));

    let wallpaper = of_the_wallpaper(sheet, app);

    sheet.group("", wallpaper);
}

fn changes_of(day: &Day, place: Option<&Place>) -> Changes {
    match (day.follows, day.when, place) {
        (false, ..) => Changes::Never,
        (true, Turns::Sun, Some(_)) => Changes::WithTheSun,
        (true, ..) => Changes::AtChosenHours,
    }
}

fn lit_at(settings: &Settings, place: Option<&Place>, now: &ZonedDateTime) -> Appearance {
    if !settings.day.follows {
        settings.appearance
    } else if is_light_at(&settings.day, place, now) {
        Appearance::Light
    } else {
        Appearance::Dark
    }
}

fn always(appearance: Appearance) -> Change {
    Change::by(move |settings| {
        settings.day.follows = false;
        settings.appearance = appearance;
    })
}

fn turning(when: Turns) -> Change {
    Change::by(move |settings| {
        settings.day.follows = true;
        settings.day.when = when;
    })
}

fn told_of_the_day(
    settings: &Settings,
    place: Option<&Place>,
    lit: Appearance,
    now: &ZonedDateTime,
) -> String {
    if !settings.day.follows {
        return match lit {
            Appearance::Dark => words::appearance_always_dark(),
            Appearance::Light => words::appearance_always_light(),
        }
        .to_owned();
    }

    let next = light_changes_after(&settings.day, place, now)
        .map(|at| at.to_zoned_datetime(now.time_zone().clone()).time())
        .map(|time| Dates::of_the_person(settings.time.hours).time(time));

    match (lit, next) {
        (Appearance::Dark, Some(time)) => words::appearance_dark_now_turns(time),
        (Appearance::Light, Some(time)) => words::appearance_light_now_turns(time),
        (Appearance::Dark, None) => words::appearance_dark_now().to_owned(),
        (Appearance::Light, None) => words::appearance_light_now().to_owned(),
    }
}

fn changes_row(app: &SettingsApp, lit: Appearance, now: &ZonedDateTime) -> Row {
    let name = words::appearance_changes_by_itself();
    let place = app.place.as_ref();

    let told = told_of_the_day(&app.settings, place, lit, now);
    let mut options = vec![
        (words::appearance_never(), Changes::Never, always(lit)),
        (
            words::night_light_chosen_hours(),
            Changes::AtChosenHours,
            turning(Turns::Times),
        ),
    ];

    if place.is_some() {
        let with_the_sun = (
            words::appearance_with_the_sun(),
            Changes::WithTheSun,
            turning(Turns::Sun),
        );

        options.insert(1, with_the_sun);
    }

    let current = changes_of(&app.settings.day, place);
    let chosen = options
        .iter()
        .position(|(_, changes, _)| *changes == current);
    let options = options
        .into_iter()
        .map(|(name, _, change)| (name.to_owned(), change.into()))
        .collect();
    let sought = [words::appearance_light(), words::appearance_dark()].join(", ");

    Row::of(
        name,
        &sought,
        Element::setting(name, told, Setting::Choice { options, chosen }, None),
    )
}

fn cards(app: &SettingsApp, lit: Appearance, now: &ZonedDateTime) -> Element<Message> {
    const TALL: f32 = 146.0;

    let settings = &app.settings;
    let place = app.place.as_ref();

    let changes = changes_of(&settings.day, place);
    let sun = place
        .filter(|_| changes == Changes::WithTheSun)
        .map(|place| sun_of_the_day(place, now))
        .unwrap_or_default();
    let dates = Dates::of_the_person(settings.time.hours);

    let card = |appearance: Appearance| {
        let (icon, name, word, moment, look) = match appearance {
            Appearance::Light => (
                Icon::Sun,
                words::appearance_light(),
                words::appearance_always_light(),
                Moment::LightFrom,
                Look::LIGHT,
            ),
            Appearance::Dark => (
                Icon::Moon,
                words::appearance_dark(),
                words::appearance_always_dark(),
                Moment::DarkFrom,
                Look::DARK,
            ),
        };
        let is_lit = appearance == lit;
        let foot = match changes {
            Changes::Never => None,

            Changes::AtChosenHours => Some(Element::row(vec![
                Element::toned(words::from(), Tone::Faint),
                Element::setting("", "", Setting::Stepped(moment.stepper(settings)), None),
            ])),

            Changes::WithTheSun => {
                let told = match appearance {
                    Appearance::Light => sun
                        .0
                        .map(|time| words::appearance_from_sunrise(dates.time_of_day(time))),
                    Appearance::Dark => sun
                        .1
                        .map(|time| words::appearance_from_sunset(dates.time_of_day(time))),
                };

                Some(Element::toned(told.unwrap_or_default(), Tone::Faint))
            }
        };

        Footed {
            picture: a_desktop_in(Wear::of(settings.theme_in(appearance)), look),
            tall: TALL,
            icon,
            name: name.to_owned(),
            is_lit,
            chip: (settings.day.follows && is_lit).then(|| words::appearance_on_now().to_owned()),
            word: settings.day.follows.then(|| word.to_owned()),
            means: always(appearance).into(),
            foot,
        }
    };

    Element::Footed(vec![card(Appearance::Light), card(Appearance::Dark)])
}

fn sun_of_the_day(place: &Place, now: &ZonedDateTime) -> (Option<OfDay>, Option<OfDay>) {
    let day = Day {
        follows: true,
        when: Turns::Sun,
        ..Day::default()
    };
    let mut times = (None, None);
    let Ok(mut from) = now.start_of_day() else {
        return times;
    };

    for _ in 0..2 {
        let Some(at) = light_changes_after(&day, Some(place), &from) else {
            break;
        };

        from = at.to_zoned_datetime(now.time_zone().clone());

        if from.date() != now.date() {
            break;
        }

        let time = OfDay::at(
            u16::from(from.hour().unsigned_abs()),
            u16::from(from.minute().unsigned_abs()),
        );

        if is_light_at(&day, Some(place), &from) {
            times.0 = Some(time);
        } else {
            times.1 = Some(time);
        }
    }

    times
}

fn a_desktop_in(wear: Wear, look: Look) -> Pen {
    Rc::new(move |within, on| {
        let mut hills = Sketch::new(&wear, on.measure);

        Scenery::default().draw(within, &mut hills);
        on.shapes.append(&mut hills.shapes);
        look.draw_a_window(within, wear.accent, on);
        look.draw_a_taskbar(within, wear.accent, on);
    })
}

pub fn looks(settings: &Settings) -> Element<Message> {
    const TALL: f32 = 112.0;

    let look = |name: &str, is_chosen, draw: Pen, change| {
        Element::Shown(Shown {
            name: name.to_owned(),
            tall: TALL,
            draw,
            is_chosen,
            is_open: false,
            means: Some(Message::Change(change)),
            menu: None,
        })
    };
    let always = |appearance: Appearance| {
        Change::by(move |settings| {
            settings.day.follows = false;
            settings.appearance = appearance;
        })
    };
    let follows = settings.day.follows;
    let is = |appearance| !follows && settings.appearance == appearance;

    Element::row(vec![
        look(
            words::appearance_dark(),
            is(Appearance::Dark),
            Rc::new(|within, on| Look::DARK.draw(within, on)),
            always(Appearance::Dark),
        ),
        look(
            words::appearance_light(),
            is(Appearance::Light),
            Rc::new(|within, on| Look::LIGHT.draw(within, on)),
            always(Appearance::Light),
        ),
        look(
            words::appearance_follow_day(),
            follows,
            Rc::new(|within, on| {
                let half = Rect {
                    width: (within.width / 2.0).round(),
                    ..within
                };

                Look::LIGHT.draw(half, on);
                Look::DARK.draw(half.moved(half.width, 0.0), on);
            }),
            Change::to(|settings: &mut Settings| &mut settings.day.follows, true),
        ),
    ])
}

pub fn desk_with_its_bar(edge: Edge, is_on_dark: bool) -> Pen {
    const THICK: f32 = 9.0;
    const SIGN: f32 = 4.0;
    const SIGNS: usize = 3;

    Rc::new(move |within, on| {
        let look = if is_on_dark { Look::DARK } else { Look::LIGHT };
        let thick = on.of(THICK);
        let bar = match edge {
            Edge::Top => Rect {
                height: thick,
                ..within
            },
            Edge::Bottom => Rect {
                y: within.bottom() - thick,
                height: thick,
                ..within
            },
            Edge::Left => Rect {
                width: thick,
                ..within
            },
            Edge::Right => Rect {
                x: within.right() - thick,
                width: thick,
                ..within
            },
        };
        let is_upright = matches!(edge, Edge::Left | Edge::Right);
        let sign = on.of(SIGN);

        let inside = (thick - sign) / 2.0;

        on.fill(within, look.wall, 0.0);
        on.fill(bar, look.window, 0.0);

        for place in 0..SIGNS {
            let along = inside + place as f32 * sign * 1.8;
            let (across, down) = if is_upright {
                (inside, along)
            } else {
                (along, inside)
            };
            let ink = if place == 0 {
                on.wear.accent
            } else {
                look.line
            };

            on.fill(
                Rect::new(bar.x + across, bar.y + down, sign, sign),
                ink,
                sign / 4.0,
            );
        }
    })
}

pub fn wall_that_hangs(app: &SettingsApp) -> Option<Scenery> {
    let hangs = app.settings.wallpaper.for_screen(None);

    if hangs.picture.is_some() {
        return Some(app.walls.own.clone());
    }

    app.walls
        .painted
        .iter()
        .zip(WALLS)
        .find(|(_, kind)| *kind == hangs.painted)
        .map(|(scenery, _)| scenery.clone())
}

fn walls(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 84.0;
    const LEAST_WIDE: f32 = 96.0;

    let settings = &app.settings;
    let screen = app.wallpaper_screen.clone();

    let shown = settings.wallpaper.for_screen(screen.as_deref());
    let is_own = shown.picture.is_some();
    let wall = |name: &str, scenery: Scenery, is_chosen, means| {
        Element::Shown(Shown {
            name: String::new(),
            tall: TALL,
            draw: Rc::new(move |within, on| {
                let ground = on.wear.floor;

                on.fill(within, ground, 0.0);
                scenery.draw(within, on);
            }),
            is_chosen,
            is_open: false,
            means,
            menu: None,
        })
        .called(name)
    };

    let painted = app.walls.painted.iter().zip(WALLS).map(|(scenery, kind)| {
        let change = match screen.clone() {
            None => accent::hung(kind, scenery.accent()),
            Some(name) => Change::by(move |settings| {
                let entry = settings.wallpaper.screens.entry(name.clone()).or_default();

                entry.picture = None;
                entry.painted = Some(kind);
            }),
        };

        wall(
            name_of_a_painting(kind),
            scenery.clone(),
            !is_own && shown.painted == kind,
            Some(Message::Change(change)),
        )
    });
    let own = is_own.then(|| wall(words::your_picture(), app.walls.own.clone(), true, None));
    let choose = Element::Shown(Shown {
        name: String::new(),
        tall: TALL,
        draw: Rc::new(|within, on| {
            let choose = words::choose_ellipsis();

            let faint = on.wear.faint;
            let ground = on.wear.ground;
            let side = on.of(16.0);
            let written = on.measure.width_of(choose);

            let left = within.x + (within.width - written - side * 1.5) / 2.0;
            let sign = Rect {
                x: left,
                width: side,
                ..within
            };
            let text = Rect {
                x: left + side * 1.5,
                width: written + side,
                ..within
            };

            on.icon_within(sign, 16.0, Icon::Plus, faint, ground);
            on.left(text, choose, Ink::of(faint, ground));
        }),
        is_chosen: false,
        is_open: true,
        means: Some(Message::ChooseAWallpaper),
        menu: None,
    })
    .called(words::choose_wallpaper());

    let tiles: Vec<Element<Message>> = painted.chain(own).chain([choose]).collect();

    Element::Wrapped(tiles.len(), LEAST_WIDE, tiles)
}

fn of_the_wallpaper(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    const SIDE_BY_SIDE: usize = 3;

    let fittings = [
        (words::fit_filled(), Fitting::Filled),
        (words::fit_fitted(), Fitting::Fitted),
        (words::fit_centred(), Fitting::Centred),
        (words::fit_tiled(), Fitting::Tiled),
    ];

    let mut rows = Vec::new();
    let has_many_screens = app.screens.here.len() > 1 || !app.settings.wallpaper.screens.is_empty();

    if has_many_screens {
        let mut options: Vec<(String, Option<String>)> =
            vec![(words::appearance_all_screens().to_owned(), None)];

        for screen in &app.screens.here {
            options.push((screen.label(), Some(screen.name().to_owned())));
        }

        for name in app.settings.wallpaper.screens.keys() {
            if !app.screens.here.iter().any(|screen| screen.name() == name) {
                options.push((name.clone(), Some(name.clone())));
            }
        }

        let current = app.wallpaper_screen.clone();
        let text = options
            .iter()
            .find(|(_, value)| *value == current)
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| words::appearance_all_screens().to_owned());

        let control = if options.len() <= SIDE_BY_SIDE {
            Setting::Choice {
                chosen: options.iter().position(|(_, value)| *value == current),
                options: options
                    .into_iter()
                    .map(|(name, value)| (name, Message::WallpaperScreen(value)))
                    .collect(),
            }
        } else {
            let menu = Rc::new(move || {
                let entries = options
                    .iter()
                    .map(|(name, value)| Entry {
                        means: Message::WallpaperScreen(value.clone()),
                        icon: if *value == current {
                            Icon::Check
                        } else {
                            Icon::Blank
                        },
                        text: name.clone(),
                        about: String::new(),
                        chords: Vec::new(),
                        marked: None,
                    })
                    .collect();

                vec![entries]
            });

            Setting::Drops {
                text,
                drops: Drops::Menu(menu),
            }
        };

        rows.push(Row::of(
            words::screen(),
            words::appearance_wallpaper_screen_about(),
            Element::setting(
                words::screen(),
                words::appearance_wallpaper_screen_about(),
                control,
                None,
            ),
        ));

        if let Some(screen) = app.wallpaper_screen.clone()
            && app.settings.wallpaper.screens.contains_key(&screen)
        {
            let clear = Change::by(move |settings| {
                settings.wallpaper.screens.remove(&screen);
            });

            rows.push(Row::of(
                words::appearance_same_as_all_screens(),
                words::appearance_same_as_all_screens_about(),
                Element::setting(
                    words::appearance_same_as_all_screens(),
                    words::appearance_same_as_all_screens_about(),
                    Setting::Switch {
                        is_on: false,
                        turned: clear.into(),
                    },
                    None,
                ),
            ));
        }
    }

    let fit_row = match app.wallpaper_screen.clone() {
        None => sheet.choice(
            words::appearance_fit(),
            words::appearance_fit_about(),
            &fittings,
            |settings| &mut settings.wallpaper.fitting,
        ),

        Some(screen) => {
            let current = app.settings.wallpaper.for_screen(Some(&screen)).fitting;
            let has_own = app
                .settings
                .wallpaper
                .screens
                .get(&screen)
                .and_then(|own| own.fitting)
                .is_some();
            let options = fittings
                .into_iter()
                .map(|(name, fitting)| {
                    let screen = screen.clone();
                    let change = Change::by(move |settings| {
                        let entry = settings
                            .wallpaper
                            .screens
                            .entry(screen.clone())
                            .or_default();

                        entry.fitting = Some(fitting);
                    });

                    (name.to_owned(), change.into())
                })
                .collect();
            let undo = has_own.then(|| {
                let screen = screen.clone();

                Change::by(move |settings| {
                    if let Some(entry) = settings.wallpaper.screens.get_mut(&screen) {
                        entry.fitting = None;

                        if entry.is_empty() {
                            settings.wallpaper.screens.remove(&screen);
                        }
                    }
                })
                .into()
            });

            Row::of(
                words::appearance_fit(),
                words::appearance_fit_about(),
                Element::setting(
                    words::appearance_fit(),
                    words::appearance_fit_about(),
                    Setting::Choice {
                        chosen: fittings.iter().position(|(_, value)| *value == current),
                        options,
                    },
                    undo,
                ),
            )
        }
    };

    rows.push(fit_row);
    rows
}

fn packs(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 64.0;
    const IN_A_ROW: usize = 3;
    const LEAST_WIDE: f32 = 150.0;

    let chosen = app.settings.icons.theme.clone();
    let shown = |theme: String| {
        let is_usual = theme == Icons::OWN;
        let is_chosen = match &chosen {
            Some(chosen) => *chosen == theme,
            None => is_usual,
        };
        let pictures = app.packs.pictures.get(&theme).cloned().unwrap_or_default();

        Element::Shown(Shown {
            name: capitalised(&theme),
            tall: TALL,
            draw: Rc::new(move |within, on| {
                let count = pictures.len().max(1) as f32;
                let room = within.width - on.of(16.0) - on.of(12.0) * (count - 1.0);

                let side = on.of(34.0).min((room / count).floor());
                let step = side + on.of(12.0);
                let whole = step * pictures.len() as f32 - on.of(12.0);
                let left = within.x + (within.width - whole) / 2.0;

                for (place, picture) in pictures.iter().enumerate() {
                    let at = Rect::new(
                        (left + step * place as f32).round(),
                        (within.y + (within.height - side) / 2.0).round(),
                        side,
                        side,
                    );

                    on.picture(at, picture);
                }
            }),
            is_chosen,
            is_open: false,
            means: Some(Message::Change(Change::to(
                |settings: &mut Settings| &mut settings.icons.theme,
                (!is_usual).then_some(theme),
            ))),
            menu: None,
        })
    };
    let all = packs_of(&app.choices.icon_themes)
        .into_iter()
        .map(shown)
        .collect();

    Element::Wrapped(IN_A_ROW, LEAST_WIDE, all)
}

fn capitalised(name: &str) -> String {
    let mut letters = name.chars();

    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

fn of_icons(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    let ready = FOLDERS
        .iter()
        .map(|(name, _)| ((*name).to_owned(), name.to_lowercase()));
    let colours = [(
        words::appearance_as_accent().to_owned(),
        Icons::AS_THE_ACCENT.to_owned(),
    )]
    .into_iter()
    .chain(ready)
    .chain([(
        words::appearance_as_icons_have_them().to_owned(),
        String::new(),
    )])
    .collect();
    let theme = app
        .settings
        .icons
        .theme
        .clone()
        .unwrap_or_else(|| Icons::OWN.to_owned());

    vec![
        sheet.dotted_drops(
            (words::appearance_folder_colour(), ""),
            dot_of_the_folders(&app.settings),
            colours,
            |settings| &mut settings.icons.folders,
        ),
        sheet.leaf(
            words::appearance_all_icons(),
            "",
            (theme, ICONS),
            |settings| &mut settings.icons.theme,
        ),
    ]
}

fn dot_of_the_folders(settings: &Settings) -> Option<Rgb> {
    let folders = settings.icons.folders.as_str();

    if folders == Icons::AS_THE_ACCENT {
        return Some(settings.theme().accent);
    }

    FOLDERS
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(folders))
        .map(|(_, colour)| *colour)
}

fn of_text(sheet: &mut Sheet, choices: &Choices) -> Vec<Row> {
    let size = |settings: &mut Settings, size: f64| settings.text.size = size;
    let font = sheet
        .now(|settings| &mut settings.text.font)
        .unwrap_or_else(|| choices.usual_font.clone());
    let fixed = sheet
        .now(|settings| &mut settings.text.fixed_font)
        .unwrap_or_else(|| choices.usual_fixed_font.clone());
    let share = sheet.now(|settings| &mut settings.text).share();
    let usual = Text::default().size;

    let undo = (share.total_cmp(&usual).is_ne())
        .then(|| Change::by(move |settings| size(settings, usual)));

    let fixed_share = sheet.now(|settings| &mut settings.text).fixed_share();
    let as_all_text = sheet
        .now(|settings| &mut settings.text.fixed_size)
        .map(|_| Change::by(|settings| settings.text.fixed_size = None));

    let letter_spacing = [
        (words::speed_normal(), LetterSpacing::Usual),
        (words::spacing_wider(), LetterSpacing::Wider),
        (words::spacing_widest(), LetterSpacing::Widest),
    ];
    let line_spacing = [
        (words::speed_normal(), LineSpacing::Usual),
        (words::spacing_wider(), LineSpacing::Wider),
        (words::spacing_widest(), LineSpacing::Widest),
    ];
    let focus_ring = [
        (words::speed_normal(), FocusRing::Usual),
        (words::focus_ring_heavier(), FocusRing::Heavier),
    ];

    vec![
        sheet.leaf(words::appearance_font(), "", (font, FONT), |settings| {
            &mut settings.text.font
        }),
        Sheet::slid(
            (words::appearance_text_size(), ""),
            (share * POINTS, Reach::OF_LETTERS),
            undo,
            move |points| Change::by(move |settings| size(settings, points / POINTS)),
        ),
        sheet.choice(
            words::appearance_letter_spacing(),
            words::appearance_letter_spacing_about(),
            &letter_spacing,
            |settings| &mut settings.text.letter_spacing,
        ),
        sheet.choice(
            words::appearance_line_spacing(),
            words::appearance_line_spacing_about(),
            &line_spacing,
            |settings| &mut settings.text.line_spacing,
        ),
        sheet.choice(
            words::ease_focus_ring(),
            words::ease_focus_ring_about(),
            &focus_ring,
            |settings| &mut settings.ease.focus_ring,
        ),
        sheet.leaf(
            words::appearance_font_for_code(),
            "",
            (fixed, FIXED_FONT),
            |settings| &mut settings.text.fixed_font,
        ),
        Sheet::slid(
            (words::appearance_size_for_code(), ""),
            (fixed_share * POINTS, Reach::OF_LETTERS),
            as_all_text,
            |points| Change::by(move |settings| settings.text.fixed_size = Some(points / POINTS)),
        ),
    ]
}

fn of_the_pointer(sheet: &mut Sheet, choices: &Choices) -> Vec<Row> {
    let sizes = [
        (words::size_small(), Some(18)),
        (words::speed_normal(), None),
        (words::size_large(), Some(32)),
        (words::size_huge(), Some(48)),
    ];

    let theme = sheet
        .now(|settings| &mut settings.pointer.theme)
        .unwrap_or_else(|| choices.usual_pointer.clone());

    vec![
        sheet.leaf(
            words::appearance_pointer(),
            "",
            (theme, POINTER),
            |settings| &mut settings.pointer.theme,
        ),
        sheet.choice(words::appearance_pointer_size(), "", &sizes, |settings| {
            &mut settings.pointer.size
        }),
    ]
}

fn as_delivered(usual: &str) -> String {
    words::appearance_as_delivered(usual)
}

pub fn chosen_of(leaf: &str, app: &SettingsApp) -> Option<String> {
    let (settings, choices) = (&app.settings, &app.choices);

    let (chosen, usual) = match leaf {
        FONT => (&settings.text.font, choices.usual_font.as_str()),
        FIXED_FONT => (&settings.text.fixed_font, choices.usual_fixed_font.as_str()),
        POINTER => (&settings.pointer.theme, choices.usual_pointer.as_str()),
        ICONS => (&settings.icons.theme, Icons::OWN),
        _ => return None,
    };

    Some(chosen.clone().unwrap_or_else(|| as_delivered(usual)))
}

pub fn options_of(leaf: &str, app: &SettingsApp) -> Vec<(String, Change)> {
    fn named(
        usual: &str,
        names: &[String],
        change: impl Fn(Option<String>) -> Change,
    ) -> Vec<(String, Change)> {
        [(as_delivered(usual), change(None))]
            .into_iter()
            .chain(
                names
                    .iter()
                    .map(|name| (name.clone(), change(Some(name.clone())))),
            )
            .collect()
    }

    let choices = &app.choices;

    match leaf {
        FONT => named(&choices.usual_font, &choices.fonts, |font| {
            Change::to(|settings: &mut Settings| &mut settings.text.font, font)
        }),
        FIXED_FONT => named(&choices.usual_fixed_font, &choices.fixed_fonts, |font| {
            Change::to(
                |settings: &mut Settings| &mut settings.text.fixed_font,
                font,
            )
        }),
        POINTER => named(&choices.usual_pointer, &choices.pointer_themes, |theme| {
            Change::to(|settings: &mut Settings| &mut settings.pointer.theme, theme)
        }),

        ICONS => {
            let others: Vec<String> = choices
                .icon_themes
                .iter()
                .filter(|theme| *theme != Icons::OWN)
                .cloned()
                .collect();

            named(Icons::OWN, &others, |theme| {
                Change::to(|settings: &mut Settings| &mut settings.icons.theme, theme)
            })
        }

        _ => Vec::new(),
    }
}

fn name_of_a_painting(painted: Painted) -> &'static str {
    match painted {
        Painted::Hills => words::painting_of_hills(),
        Painted::Dusk => words::painting_of_dusk(),
        Painted::Lagoon => words::painting_of_a_lagoon(),
        Painted::Ember => words::painting_of_embers(),
    }
}

#[cfg(test)]
mod tests {
    use jiff::{ZonedDateTime, tz::TimeZone};
    use vde_config::{Fitting, OfDay, Painted, ScreenWallpaper, Settings, Turns};
    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_dates::Place;
    use vde_theme::Appearance;
    use vde_toolkit::{
        App, Desk, Element, Footed, Heeded, Input, Setting,
        widgets::{Measure, Rect},
    };

    use super::{
        Part, cards, changes_row, of_the_wallpaper, packs_of, part_with, sun_of_the_day,
        told_of_the_day,
    };
    use crate::{Message, SettingsApp, sheet::Sheet};

    fn at_nine_in_the_evening() -> ZonedDateTime {
        "2026-12-31T21:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .to_zoned_datetime(TimeZone::UTC)
    }

    fn lisbon() -> Place {
        Place::of_the_zone("Europe/Lisbon").unwrap()
    }

    fn following(when: Turns) -> SettingsApp {
        let mut app = SettingsApp::default();

        app.settings.day.follows = true;
        app.settings.day.when = when;
        app.place = Some(lisbon());
        app
    }

    fn footed(app: &SettingsApp, lit: Appearance) -> Vec<Footed<Message>> {
        match cards(app, lit, &at_nine_in_the_evening()) {
            Element::Footed(all) => all,
            other => panic!("no cards: {other:?}"),
        }
    }

    fn made(app: &SettingsApp, message: &Message) -> Settings {
        let mut settings = app.settings.clone();

        match message {
            Message::Change(change) => change.make(&mut settings),
            other => panic!("no change: {other:?}"),
        }

        settings
    }

    #[test]
    fn the_card_of_the_look_that_is_on_says_so_while_the_looks_change_by_themselves() {
        let app = following(Turns::Times);
        let [light, dark] = &footed(&app, Appearance::Dark)[..] else {
            panic!("two cards");
        };

        assert!(!light.is_lit && dark.is_lit);
        assert_eq!(light.chip, None);
        assert_eq!(dark.chip.as_deref(), Some("Active"));
        assert_eq!(light.word.as_deref(), Some("Always light"));
        assert!(light.foot.is_some() && dark.foot.is_some());

        let [light, dark] = &footed(&SettingsApp::default(), Appearance::Dark)[..] else {
            panic!("two cards");
        };

        assert!(dark.is_lit);
        assert_eq!((dark.chip.as_deref(), dark.word.as_deref()), (None, None));
        assert!(light.foot.is_none() && dark.foot.is_none());
    }

    #[test]
    fn a_press_on_a_picture_keeps_that_look_for_good() {
        let app = following(Turns::Times);

        let cards = footed(&app, Appearance::Dark);
        let settings = made(&app, &cards[0].means);

        assert!(!settings.day.follows);
        assert_eq!(settings.appearance, Appearance::Light);
    }

    #[test]
    fn never_keeps_the_look_that_is_on_and_the_others_let_it_change() {
        let app = following(Turns::Times);
        let row = changes_row(&app, Appearance::Light, &at_nine_in_the_evening());
        let Element::Setting {
            control: Setting::Choice { options, chosen },
            ..
        } = row.element
        else {
            panic!("no choice");
        };
        let names: Vec<&str> = options.iter().map(|(name, _)| name.as_str()).collect();

        assert_eq!(names, ["Never", "Sunrise and sunset", "Custom hours"]);
        assert_eq!(chosen, Some(2));

        let never = made(&app, &options[0].1);
        let sun = made(&app, &options[1].1);

        assert!(!never.day.follows);
        assert_eq!(never.appearance, Appearance::Light);
        assert!(sun.day.follows);
        assert_eq!(sun.day.when, Turns::Sun);
    }

    #[test]
    fn what_is_on_and_when_it_turns_is_said_below_change_by_itself() {
        let mut settings = following(Turns::Times).settings;
        let now = at_nine_in_the_evening();

        settings.time.hours = vde_config::Hours::TwentyFour;

        assert_eq!(
            told_of_the_day(&settings, None, Appearance::Dark, &now),
            "Dark now, light from 07:00"
        );

        settings.day.follows = false;

        assert_eq!(
            told_of_the_day(&settings, None, Appearance::Dark, &now),
            "Always dark"
        );

        settings.day.follows = true;
        settings.day.dark_from = settings.day.light_from;

        assert_eq!(
            told_of_the_day(&settings, None, Appearance::Dark, &now),
            "Dark now"
        );
    }

    #[test]
    fn the_sun_rises_before_it_sets_where_the_time_zone_has_its_city() {
        let (rise, set) = sun_of_the_day(&lisbon(), &at_nine_in_the_evening());

        let (rise, set) = (rise.unwrap(), set.unwrap());

        assert!(
            rise.is_between(OfDay::at(7, 30), OfDay::at(8, 30)),
            "{rise}"
        );
        assert!(set.is_between(OfDay::at(17, 0), OfDay::at(18, 0)), "{set}");
    }

    #[test]
    fn every_setting_is_still_found_and_the_search_leads_into_its_part() {
        let app = following(Turns::Times);
        let found = |sought: &str| {
            let sought: Vec<String> = sought.split_whitespace().map(str::to_owned).collect();

            part_with(&app, |_, row| row.is_about(&sought))
        };
        let listed: Vec<String> = app
            .all_single_settings()
            .into_iter()
            .filter(|setting| setting.page == "Appearance")
            .map(|setting| setting.name)
            .collect();

        assert_eq!(
            listed,
            [
                "Change automatically",
                "Light mode from",
                "Dark mode from",
                "Accent color",
                "Scaling",
                "Background blur",
                "Strength",
                "Transparency",
                "Noise",
                "Taskbar",
                "Start menu and taskbar panels",
                "Menus",
                "Notifications",
                "Search, clipboard and emoji",
                "Folder color",
                "All icons",
                "Font",
                "Font size",
                "Letter spacing",
                "Line spacing",
                "Focus outline",
                "Monospace font",
                "Monospace font size",
                "Title bar height",
                "Title bar buttons",
                "App icon in title bar",
                "Pointer",
                "Pointer size",
                "Apply theme to other apps",
            ]
        );
        assert_eq!(found("accent colour"), Some(Part::Look));
        assert_eq!(found("wallpaper"), Some(Part::Look));
        assert_eq!(found("color"), Some(Part::Look));
        assert_eq!(found("light mode from"), Some(Part::Look));
        assert_eq!(found("noise"), Some(Part::Glass));
        assert_eq!(found("font"), Some(Part::TextAndIcons));
        assert_eq!(found("folder"), Some(Part::TextAndIcons));
        assert_eq!(found("pointer size"), Some(Part::Windows));
        assert_eq!(found("other apps"), Some(Part::Windows));
        assert_eq!(found("printer"), None);
    }

    #[test]
    fn a_single_setting_asked_for_is_shown_in_its_part() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();

        app.show("Appearance\n\tPointer size", &mut desk);

        assert_eq!(app.part, Part::Windows);

        app.update(Message::Seek("monospace font".to_owned()), &mut desk);

        assert_eq!(app.part, Part::TextAndIcons);
    }

    #[test]
    fn control_with_page_up_and_page_down_goes_from_part_to_part_and_stops_at_the_ends() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();
        let measure = Measure::like(1.0, 8.0, 17.0);

        let mut struck = |app: &mut SettingsApp, key, held| {
            let event = KeyEvent::pressed(key, held);

            app.hears(Input::Key(&event), Rect::default(), &measure, &mut desk)
        };

        assert_eq!(
            struck(&mut app, Key::PageDown, Modifiers::CONTROL),
            Heeded::Anew
        );
        assert_eq!(app.part, Part::Glass);

        for _ in 0..3 {
            struck(&mut app, Key::PageDown, Modifiers::CONTROL);
        }

        assert_eq!(app.part, Part::Windows);

        struck(&mut app, Key::PageUp, Modifiers::CONTROL);

        assert_eq!(app.part, Part::TextAndIcons);
        assert_eq!(struck(&mut app, Key::PageUp, Modifiers::NONE), Heeded::Not);
    }

    #[test]
    fn a_pack_is_offered_once_and_not_again_for_dark_and_light() {
        let themes = [
            "breeze",
            "breeze-dark",
            "Papirus-Dark",
            "Qogir",
            "Qogir-Light",
            "Lone-dark",
        ]
        .map(str::to_owned);

        assert_eq!(
            packs_of(&themes),
            ["VDE", "Papirus", "breeze", "Qogir", "Lone-dark"]
        );
    }

    #[test]
    fn wallpaper_rows_offer_fit_and_per_screen_choices_when_needed() {
        let app = SettingsApp {
            settings: Settings::default(),
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&app.settings);

        let rows = of_the_wallpaper(&mut sheet, &app);

        assert_eq!(rows.len(), 1);
        assert!(rows[0].is_about(&["scaling".to_owned()]));

        let mut settings = Settings::default();

        settings.wallpaper.screens.insert(
            "DP-1".to_owned(),
            ScreenWallpaper {
                picture: None,
                painted: Some(Painted::Dusk),
                fitting: Some(Fitting::Tiled),
            },
        );

        let per_screen = SettingsApp {
            settings,
            wallpaper_screen: Some("DP-1".to_owned()),
            ..SettingsApp::default()
        };
        let mut sheet = Sheet::of(&per_screen.settings);

        let rows = of_the_wallpaper(&mut sheet, &per_screen);

        assert_eq!(rows.len(), 3);
        assert!(rows[0].is_about(&["display".to_owned()]));
        assert!(rows[1].is_about(&["same".to_owned()]));
        assert!(rows[2].is_about(&["scaling".to_owned()]));
    }
}
