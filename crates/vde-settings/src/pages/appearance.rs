use std::{collections::HashMap, rc::Rc, thread};

use jiff::ZonedDateTime;
use vde_config::{
    Day, Fitting, Icons, LetterSpacing, LineSpacing, OfDay, Painted, Settings, Text, Turns, Wall,
    Wallpaper,
};
use vde_core::{Edge, Picture, Rgb};
use vde_dates::{Dates, Place, is_light_at, light_changes_after};
use vde_programs::{Dress, Shelf};
use vde_scenery::Scenery;
use vde_theme::{Appearance, FOLDERS, Wear};
use vde_toolkit::{
    Desk, Drops, Element, Pen, Post, Setting, Shown,
    widgets::{Entry, Icon, Ink, Rect, Size, Sketch, mixed},
};

use crate::{
    Choices, Message, SettingsApp,
    pages::{accent, glass, parts::Part, times::Moment},
    scenes::{self, Scene},
    sheet::{Change, POINTS, Reach, Row, Sheet},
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
    hanging: Scenery,
    soft: Scenery,
}

#[derive(Default)]
pub struct Packs {
    pictures: HashMap<String, Vec<Picture>>,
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

        for scenery in [&mut self.own, &mut self.hanging, &mut self.soft] {
            scenery.show(&shown, ready());
        }
    }

    pub const fn hanging(&self) -> &Scenery {
        &self.hanging
    }

    pub const fn soft(&self) -> &Scenery {
        &self.soft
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

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    match part {
        Some(Part::Wallpaper) => of_the_walls(sheet, app),
        Some(Part::Blur) => glass::fill(sheet, app),
        Some(Part::Text) => of_the_text(sheet, app),
        Some(Part::IconsAndPointer) => of_icons_and_pointer(sheet, app),
        _ => of_the_theme(sheet, app),
    }
}

fn of_the_theme(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 16.0;

    let now = ZonedDateTime::now();
    let colours = vec![
        accent::row(sheet, app, accent::Offers::OnesOwn),
        accent::of_the_wallpaper(sheet, app),
    ];
    let others = sheet.switch(
        words::appearance_dress_others(),
        words::appearance_dress_others_about(),
        |settings| &mut settings.dresses_others,
    );

    sheet.picture("", BELOW, looks_to_pick(app));
    sheet.found(
        "",
        vec![changes_row(
            app,
            lit_at(&app.settings, app.place.as_ref(), &now),
        )],
    );
    sheet.group("", colours);

    if app.settings.day.follows {
        let times = Moment::OF_THE_DAY
            .map(|moment| of_a_moment(app, moment, &now))
            .into();

        sheet.group(words::appearance_follow_day(), times);
    }

    sheet.group(words::appearance_other_programs(), vec![others]);
}

fn of_the_walls(sheet: &mut Sheet, app: &SettingsApp) {
    const TALL: f32 = 270.0;
    const BELOW_THE_SCENE: f32 = 12.0;
    const BELOW: f32 = 16.0;
    const BAR: f32 = 0.46;

    let scene = Scene::of(app);
    let rows = of_the_wallpaper(sheet, app);

    sheet.picture(
        "",
        BELOW_THE_SCENE,
        scene.view(TALL, |scene, within, on| {
            scene.bar_within(within, BAR, on);
        }),
    );
    sheet.picture("", BELOW, walls(app));
    sheet.group("", rows);
}

fn of_the_text(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 16.0;

    let (text, fixed) = of_text(sheet, &app.choices);

    sheet.picture("", BELOW, written(app));
    sheet.group("", text);
    sheet.group(words::appearance_monospace(), fixed);
}

fn of_icons_and_pointer(sheet: &mut Sheet, app: &SettingsApp) {
    const BELOW: f32 = 12.0;

    let icons = of_icons(sheet, app);
    let pointer = of_the_pointer(sheet, &app.choices);

    sheet.picture(words::icons(), BELOW, packs(app));
    sheet.group("", icons);
    sheet.picture(words::appearance_pointer(), BELOW, pointers());
    sheet.group("", pointer);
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

fn follows(app: &SettingsApp) -> Change {
    let has_a_place = app.place.is_some();
    let was = app.settings.day.follows;

    Change::by(move |settings| {
        settings.day.follows = true;

        if !was && has_a_place {
            settings.day.when = Turns::Sun;
        }
    })
}

fn changes_row(app: &SettingsApp, lit: Appearance) -> Row {
    let is_on = app.settings.day.follows;
    let turned = if is_on { always(lit) } else { follows(app) };
    let sought = [words::appearance_light(), words::appearance_dark()].join(", ");

    Row::of(
        words::appearance_changes_by_itself(),
        &sought,
        Element::switch(words::appearance_changes_by_itself(), is_on, turned.into()),
    )
}

pub fn goes_with_the_sun(settings: &Settings, place: Option<&Place>) -> bool {
    settings.day.when == Turns::Sun && place.is_some()
}

fn of_a_moment(app: &SettingsApp, moment: Moment, now: &ZonedDateTime) -> Row {
    let settings = &app.settings;
    let with_the_sun = app
        .place
        .as_ref()
        .filter(|place| goes_with_the_sun(settings, Some(place)));

    let text = match with_the_sun {
        Some(place) => told_with_the_sun(moment, place, settings, now),
        None => Dates::of_the_person(settings.time.hours).time_of_day(moment.now(settings)),
    };
    let control = Setting::Drops {
        text,
        drops: Drops::Leaf(moment.leaf()),
    };

    Row::of(
        moment.name(),
        words::appearance_with_the_sun(),
        Element::setting(moment.name(), "", control, None),
    )
}

pub fn told_with_the_sun(
    moment: Moment,
    place: &Place,
    settings: &Settings,
    now: &ZonedDateTime,
) -> String {
    let (rise, set) = sun_of_the_day(place, now);
    let dates = Dates::of_the_person(settings.time.hours);

    let (time, told): (_, fn(String) -> String) = match moment {
        Moment::LightFrom => (rise, |time| words::appearance_sunrise(time)),
        _ => (set, |time| words::appearance_sunset(time)),
    };

    time.map_or_else(
        || words::appearance_with_the_sun().to_owned(),
        |time| told(dates.time_of_day(time)),
    )
}

fn looks_to_pick(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 142.0;
    const LEAST_WIDE: f32 = 150.0;
    const SPLIT: (f32, f32) = (0.58, 0.42);

    let settings = &app.settings;
    let scene = Scene::of(app);

    let desk_in = |appearance| a_desk_in(Wear::of(settings.theme_in(appearance)), scene.clone());

    let (light, dark) = (desk_in(Appearance::Light), desk_in(Appearance::Dark));

    let (left, right) = (light.clone(), dark.clone());
    let follows_the_day = settings.day.follows;
    let is = |appearance| !follows_the_day && settings.appearance == appearance;

    let all = vec![
        scenes::pick(
            words::appearance_light(),
            TALL,
            is(Appearance::Light),
            always(Appearance::Light).into(),
            move |within, on| light(within, on),
        ),
        scenes::pick(
            words::appearance_dark(),
            TALL,
            is(Appearance::Dark),
            always(Appearance::Dark).into(),
            move |within, on| dark(within, on),
        ),
        scenes::pick(
            words::appearance_follow_day(),
            TALL,
            follows_the_day,
            follows(app).into(),
            move |within, on| {
                let mut inner = Sketch::new(on.wear, on.measure);

                inner.clip = on.clip;
                left(within, on);
                right(within, &mut inner);

                let (begins, ends) = (within.width * SPLIT.0, within.width * SPLIT.1);
                let steps = (begins - ends).ceil().max(1.0);
                let tall = within.height / steps;

                for step in 0..steps as usize {
                    let (top, bottom) = (
                        (within.y + tall * step as f32).round(),
                        (within.y + tall * (step + 1) as f32).round(),
                    );
                    let from = (within.x + begins - step as f32).round();
                    let strip = Rect::new(from, top, within.right() - from, bottom - top);

                    scenes::draw_only_within(strip, &inner.shapes, on);
                }
            },
        ),
    ];

    Element::Wrapped(all.len(), LEAST_WIDE, all)
}

fn a_desk_in(wear: Wear, scene: Scene) -> Pen {
    const WINDOW: (f32, f32) = (26.0, 18.0);
    const BAR: f32 = 0.3;

    Rc::new(move |within, on| {
        let mut inner = Sketch::new(&wear, on.measure);

        inner.clip = on.clip;
        scene.hang(within, &mut inner);

        let (across, down) = (inner.of(WINDOW.0), inner.of(WINDOW.1));

        let window = Rect::new(
            within.x + across,
            within.y + down,
            within.width - across - inner.of(44.0),
            within.height,
        );

        scene.window_at(window, &mut inner);
        scene.bar_within(within, BAR, &mut inner);
        on.shapes.append(&mut inner.shapes);
    })
}

fn written(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 104.0;
    const BESIDE: f32 = 20.0;
    const ABOVE: f32 = 20.0;
    const SHARE: f32 = 0.52;

    let has_room = !app.is_narrow();
    let tall = if has_room { TALL } else { TALL + 76.0 };
    let most_lines = if app.grown() > 1.2 { 3 } else { 2 };

    scenes::plain(tall * app.grown(), move |within, on| {
        let (text, accent, ground) = (on.wear.text, on.wear.accent_ink, on.wear.bar);
        let inner = Rect::new(
            within.x + on.of(BESIDE),
            within.y + on.of(ABOVE),
            within.width - 2.0 * on.of(BESIDE),
            within.height - 2.0 * on.of(ABOVE),
        );
        let wide = if has_room {
            (inner.width * SHARE).round()
        } else {
            inner.width
        };

        let title = Rect {
            height: on.measure.large.height,
            width: wide,
            ..inner
        };

        on.left(
            title,
            words::appearance_sample_title(),
            Ink::of(text, ground).sized(Size::Large).bold(),
        );

        let line = on.measure.plain.height + on.of(1.0);
        let lines = on.measure.wrapped(
            Size::Plain,
            words::appearance_sample_text(),
            wide,
            most_lines,
        );
        let below = title.bottom() + on.of(6.0);

        for (place, text_of_the_line) in lines.iter().enumerate() {
            let at = Rect::new(inner.x, below + place as f32 * line, wide, line);

            on.left(
                at,
                text_of_the_line,
                Ink::of(mixed(ground, text, 0.82), ground),
            );
        }

        let code = [
            ("", "fn", " tide(hour: u8) -> f32 {"),
            ("    ", "match", " hour { 4 | 16 => 3.8, _ => 1.1 }"),
            ("}", "", ""),
        ];
        let (left, top) = if has_room {
            (inner.x + wide + on.of(34.0), inner.y)
        } else {
            (inner.x, below + 2.0 * line + on.of(14.0))
        };
        let line = on.measure.code.height + on.of(1.0);

        for (place, written) in code.into_iter().enumerate() {
            let (before, keyword, after) = written;

            let mut at = Rect::new(
                left,
                top + place as f32 * line,
                (inner.right() - left).max(0.0),
                line,
            );

            for (part, ink) in [(before, text), (keyword, accent), (after, text)] {
                let wide = on.measure.width_as(Size::Code, false, part);

                on.left(at, part, Ink::of(ink, ground).sized(Size::Code));
                at.x += wide;
                at.width = (at.width - wide).max(0.0);
            }
        }
    })
}

fn pointers() -> Element<Message> {
    const TALL: f32 = 96.0;
    const SIGN: f32 = 30.0;
    const BETWEEN: f32 = 56.0;
    const SIGNS: [Icon; 4] = [Icon::Pointer, Icon::Hand, Icon::Cursor, Icon::UpAndDown];

    scenes::plain(TALL, |within, on| {
        let (ink, ground) = (on.wear.text, on.wear.bar);
        let (side, between) = (on.of(SIGN), on.of(BETWEEN));

        let taken = SIGNS.len() as f32 * (side + between) - between;
        let mut left = within.x + (within.width - taken) / 2.0;

        for sign in SIGNS {
            let at = Rect {
                x: left,
                width: side,
                ..within
            };

            on.icon_within(at, SIGN, sign, ink, ground);
            left += side + between;
        }
    })
}

pub fn sun_of_the_day(place: &Place, now: &ZonedDateTime) -> (Option<OfDay>, Option<OfDay>) {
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

fn walls(app: &SettingsApp) -> Element<Message> {
    const TALL: f32 = 82.0;
    const LEAST_WIDE: f32 = 96.0;
    const IN_A_ROW: usize = 5;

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
            let ground = on.wear.raised;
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
        is_open: false,
        means: Some(Message::ChooseAWallpaper),
        menu: None,
    })
    .called(words::choose_wallpaper());

    let tiles: Vec<Element<Message>> = painted.chain(own).chain([choose]).collect();

    Element::Wrapped(IN_A_ROW, LEAST_WIDE, tiles)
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
        None => sheet
            .choice(
                words::appearance_fit(),
                words::appearance_fit_about(),
                &fittings,
                |settings| &mut settings.wallpaper.fitting,
            )
            .briefly(),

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
                    "",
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
    const TALL: f32 = 84.0;
    const IN_A_ROW: usize = 4;
    const LEAST_WIDE: f32 = 150.0;
    const SIDE: f32 = 28.0;
    const BETWEEN: f32 = 9.0;

    let chosen = app.settings.icons.theme.clone();
    let shown = |theme: String| {
        let is_usual = theme == Icons::OWN;
        let is_chosen = match &chosen {
            Some(chosen) => *chosen == theme,
            None => is_usual,
        };
        let pictures = app.packs.pictures.get(&theme).cloned().unwrap_or_default();
        let name = capitalised(&theme);
        let change = Change::to(
            |settings: &mut Settings| &mut settings.icons.theme,
            (!is_usual).then_some(theme),
        );

        scenes::pick(&name, TALL, is_chosen, change.into(), move |within, on| {
            let (ground, between) = (on.wear.bar, on.of(BETWEEN));
            let count = pictures.len().max(1) as f32;

            let room = within.width - 2.0 * between - between * (count - 1.0);

            let side = on.of(SIDE).min((room / count).floor());
            let whole = (side + between) * count - between;
            let left = within.x + (within.width - whole) / 2.0;

            on.fill(within, ground, 0.0);

            for (place, picture) in pictures.iter().enumerate() {
                let at = Rect::new(
                    (left + (side + between) * place as f32).round(),
                    (within.y + (within.height - side) / 2.0).round(),
                    side,
                    side,
                );

                on.picture(at, picture);
            }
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
        sheet.leaf(
            words::appearance_all_icons(),
            "",
            (theme, ICONS),
            |settings| &mut settings.icons.theme,
        ),
        sheet.dotted_drops(
            (words::appearance_folder_colour(), ""),
            dot_of_the_folders(&app.settings),
            colours,
            |settings| &mut settings.icons.folders,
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

pub fn size_row(sheet: &mut Sheet) -> Row {
    let size = |settings: &mut Settings, size: f64| settings.text.size = size;
    let share = sheet.now(|settings| &mut settings.text).share();
    let usual = Text::default().size;

    let undo = (share.total_cmp(&usual).is_ne())
        .then(|| Change::by(move |settings| size(settings, usual)));

    Sheet::slid(
        (words::appearance_text_size(), ""),
        (share * POINTS, Reach::OF_LETTERS),
        undo,
        move |points| Change::by(move |settings| size(settings, points / POINTS)),
    )
}

fn of_text(sheet: &mut Sheet, choices: &Choices) -> (Vec<Row>, Vec<Row>) {
    let font = sheet
        .now(|settings| &mut settings.text.font)
        .unwrap_or_else(|| choices.usual_font.clone());
    let fixed = sheet
        .now(|settings| &mut settings.text.fixed_font)
        .unwrap_or_else(|| choices.usual_fixed_font.clone());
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

    let text = vec![
        sheet.leaf(words::appearance_font(), "", (font, FONT), |settings| {
            &mut settings.text.font
        }),
        size_row(sheet),
        sheet
            .choice(
                words::appearance_letter_spacing(),
                words::appearance_letter_spacing_about(),
                &letter_spacing,
                |settings| &mut settings.text.letter_spacing,
            )
            .briefly(),
        sheet
            .choice(
                words::appearance_line_spacing(),
                words::appearance_line_spacing_about(),
                &line_spacing,
                |settings| &mut settings.text.line_spacing,
            )
            .briefly(),
    ];
    let code = vec![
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
        )
        .shown_as(words::appearance_text_size()),
    ];

    (text, code)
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
        sheet
            .leaf(
                words::appearance_pointer(),
                "",
                (theme, POINTER),
                |settings| &mut settings.pointer.theme,
            )
            .shown_as(words::appearance_pointer_theme()),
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
        App, Desk, Element, Heeded, Input, Setting,
        widgets::{Measure, Rect},
    };

    use super::{
        Part, always, changes_row, follows, looks_to_pick, of_the_wallpaper, packs_of,
        sun_of_the_day, told_with_the_sun,
    };
    use crate::{
        Message, SettingsApp,
        pages::times::Moment,
        sheet::{Change, Sheet},
    };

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

    fn made(app: &SettingsApp, change: &Change) -> Settings {
        let mut settings = app.settings.clone();

        change.make(&mut settings);
        settings
    }

    fn picked(app: &SettingsApp) -> Vec<(String, bool)> {
        let Element::Wrapped(_, _, all) = looks_to_pick(app) else {
            panic!("no pictures to pick from");
        };

        all.into_iter()
            .filter_map(|one| match one {
                Element::Sample(sample) => Some((sample.name, sample.is_chosen)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn light_dark_and_automatic_are_picked_from_and_one_of_them_is_chosen() {
        let chosen_in = |app: &SettingsApp| {
            let all = picked(app);
            let chosen: Vec<String> = all
                .iter()
                .filter(|(_, is_chosen)| *is_chosen)
                .map(|(name, _)| name.clone())
                .collect();

            assert_eq!(all.len(), 3);
            chosen
        };
        let mut light = SettingsApp::default();

        light.settings.appearance = Appearance::Light;

        assert_eq!(chosen_in(&following(Turns::Times)), ["Automatic"]);
        assert_eq!(chosen_in(&light), ["Light"]);
        assert_eq!(chosen_in(&SettingsApp::default()), ["Dark"]);
    }

    #[test]
    fn a_press_on_a_picture_keeps_that_look_for_good() {
        let app = following(Turns::Times);
        let settings = made(&app, &always(Appearance::Light));

        assert!(!settings.day.follows);
        assert_eq!(settings.appearance, Appearance::Light);
    }

    #[test]
    fn what_changes_by_itself_keeps_the_look_that_is_on_once_it_is_turned_off() {
        let app = following(Turns::Times);
        let row = changes_row(&app, Appearance::Light);
        let Element::Setting {
            control:
                Setting::Switch {
                    is_on: true,
                    turned: Message::Change(change),
                },
            ..
        } = row.element
        else {
            panic!("no switch");
        };

        let settings = made(&app, &change);

        assert!(!settings.day.follows);
        assert_eq!(settings.appearance, Appearance::Light);
    }

    #[test]
    fn what_changes_by_itself_goes_with_the_sun_at_first_where_the_place_is_known() {
        let mut app = following(Turns::Times);

        app.settings.day.follows = false;

        let settings = made(&app, &follows(&app));

        assert!(settings.day.follows);
        assert_eq!(settings.day.when, Turns::Sun);

        app.place = None;

        assert_eq!(made(&app, &follows(&app)).day.when, Turns::Times);
    }

    #[test]
    fn a_time_that_goes_with_the_sun_says_when_it_rises_and_sets() {
        let mut settings = following(Turns::Sun).settings;
        let now = at_nine_in_the_evening();

        settings.time.hours = vde_config::Hours::TwentyFour;

        let told = |moment| told_with_the_sun(moment, &lisbon(), &settings, &now);

        assert!(told(Moment::LightFrom).starts_with("Sunrise, 07:"));
        assert!(told(Moment::DarkFrom).starts_with("Sunset, 17:"));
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
    fn a_single_setting_asked_for_is_shown_in_its_part() {
        let mut app = SettingsApp::default();
        let mut desk = Desk::default();

        app.show("Appearance\n\tPointer size", &mut desk);

        assert_eq!(shown(&app), Some(Part::IconsAndPointer));

        app.update(Message::Seek("monospace font".to_owned()), &mut desk);
        app.update(Message::ShowTheFirst, &mut desk);

        assert_eq!(shown(&app), Some(Part::Text));
    }

    fn shown(app: &SettingsApp) -> Option<Part> {
        app.parts.of(app.page, app)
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
        assert_eq!(shown(&app), Some(Part::Wallpaper));

        for _ in 0..5 {
            struck(&mut app, Key::PageDown, Modifiers::CONTROL);
        }

        assert_eq!(shown(&app), Some(Part::IconsAndPointer));

        struck(&mut app, Key::PageUp, Modifiers::CONTROL);

        assert_eq!(shown(&app), Some(Part::Text));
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
