use std::rc::Rc;

use vde_config::StartPlace;
use vde_core::{Picture, Rgb};
use vde_scenery::Scenery;
use vde_start::name_of_a_place;
use vde_toolkit::{
    Drawn, Element, Sample,
    widgets::{Icon, Ink, Rect, Shape, Size, Sketch, mixed},
};

use crate::{Message, SettingsApp};

pub const ROUND: f32 = 10.0;

const BAR: f32 = 44.0;
const KEPT_AS: (f32, f32) = (960.0, 540.0);
const KEPT_SOFTLY_AS: (f32, f32) = (48.0, 27.0);

#[derive(Clone)]
pub struct Scene {
    wall: Scenery,
    soft: Scenery,
    icons: Rc<[Picture]>,
    time: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Ghost {
    pub at: (f32, f32),
    pub size: (f32, f32),
    pub seen_by: f32,
}

impl Scene {
    pub fn of(app: &SettingsApp) -> Self {
        const SHOWN: [&str; 6] = [
            vde_programs::own_icons::FILES,
            vde_programs::own_icons::TERMINAL,
            vde_programs::own_icons::EDITOR,
            vde_programs::own_icons::VIEW,
            vde_programs::own_icons::CALCULATOR,
            vde_programs::own_icons::SETTINGS,
        ];

        let dates = vde_dates::Dates::of_the_person(app.settings.time.hours);

        Self {
            wall: app.walls.hanging().clone(),
            soft: app.walls.soft().clone(),
            icons: SHOWN
                .iter()
                .filter_map(|name| app.faces.named(name))
                .collect(),
            time: dates.time_of_day(vde_config::OfDay::at(14, 32)),
        }
    }

    pub fn view(
        self,
        tall: f32,
        draw: impl Fn(&Self, Rect, &mut Sketch<'_>) + 'static,
    ) -> Element<Message> {
        Element::Drawn(Drawn {
            wide: None,
            tall,
            draw: Rc::new(move |within, on| {
                let outer = on.clip_within(within);

                self.hang(within, on);
                draw(&self, within, on);
                rounded(within, on);
                on.clip_to(outer);
            }),
        })
    }

    pub fn hang(&self, within: Rect, on: &mut Sketch<'_>) {
        let floor = on.wear.floor;

        on.fill(within, floor, 0.0);

        self.wall.draw_covering(within, KEPT_AS, on);
    }

    pub fn lie_softly_behind(&self, at: Rect, within: Rect, window: Rect, on: &mut Sketch<'_>) {
        let outer = on.clip_within(at);
        let (ground, around) = (on.wear.ground, on.of(12.0));

        self.soft.draw_covering(within, KEPT_SOFTLY_AS, on);

        for step in 0..4_u8 {
            let less = around * (1.0 - f32::from(step) / 2.0);

            on.faded(window.inset(-less), ground, 0.5, around);
        }

        on.clip_to(outer);
    }

    pub fn icons(&self) -> &[Picture] {
        &self.icons
    }

    pub fn bar_within(&self, within: Rect, share: f32, on: &mut Sketch<'_>) -> Rect {
        self.bar_seen_through(within, (share, 1.0), on, |_, _| {})
    }

    pub fn bar_seen_through(
        &self,
        within: Rect,
        (share, seen_by): (f32, f32),
        on: &mut Sketch<'_>,
        behind: impl FnOnce(Rect, &mut Sketch<'_>),
    ) -> Rect {
        let tall = on.of(BAR * share).round();
        let bar = Rect {
            y: within.bottom() - tall,
            height: tall,
            ..within
        };
        let (ground, line) = (on.wear.bar, on.wear.line);

        behind(bar, on);
        on.faded(bar, ground, seen_by, 0.0);

        let edge = Rect {
            height: on.thin(),
            ..bar
        };

        on.fill(edge, mixed(ground, line, 0.5), 0.0);
        self.what_lies_on_a_bar(bar, share, on);
        bar
    }

    pub fn what_lies_on_a_bar(&self, bar: Rect, share: f32, on: &mut Sketch<'_>) {
        let (ground, ink, faint) = (on.wear.bar, on.wear.text, on.wear.faint);
        let of = |on: &Sketch<'_>, length: f32| on.of(length * share);

        let mut left = bar.x + of(on, 4.0);

        let cell = of(on, 36.0);

        let start = Rect {
            x: left,
            width: cell,
            ..bar
        };

        on.icon_within(start, 18.0 * share, Icon::Start, ink, ground);
        left += cell + of(on, 2.0);

        for (place, icon) in self.icons.iter().enumerate() {
            let side = of(on, 22.0);
            let at = Rect {
                x: left,
                width: cell,
                ..bar
            };

            if place == 1 {
                let lit = at.centered(cell, of(on, 36.0));

                on.fill(lit, mixed(ground, ink, 0.09), of(on, 8.0));
            }

            on.picture_amid(at, side, icon);
            left += cell + of(on, 2.0);
        }

        let mut right = bar.right() - of(on, 13.0);

        let time = Ink::of(ink, ground).sized(Size::OfASmallPicture).bold();
        let room = Rect {
            width: right - bar.x,
            ..bar
        };

        right -= on.right(room, &self.time, time) + of(on, 18.0);

        for icon in [Icon::Full, Icon::Loud, Icon::Strong] {
            let side = of(on, 16.0);
            let at = Rect {
                x: right - side,
                width: side,
                ..bar
            };

            on.icon_within(at, 16.0 * share, icon, ink, ground);
            right -= side + of(on, 13.0);
        }

        let side = of(on, 15.0);
        let more = Rect {
            x: right - side,
            width: side,
            ..bar
        };

        on.icon_within(more, 15.0 * share, Icon::Up, faint, ground);
    }

    pub fn window_at(&self, window: Rect, on: &mut Sketch<'_>) {
        const TITLE: f32 = 18.0;
        const ASIDE: f32 = 0.25;
        const ROW: f32 = 15.0;
        const SIGN: f32 = 8.0;
        const LEAST_FOR_A_FOLDER: f32 = 26.0;

        let wear = *on.wear;
        let radius = on.of(6.0);
        let thin = on.thin();
        let title = on.of(TITLE).round();

        on.shade(window, on.of(14.0), 0.28);
        on.fill(window, wear.bar, radius);

        let page = Rect::new(
            window.x + (window.width * ASIDE).round(),
            window.y + title,
            window.width - (window.width * ASIDE).round(),
            window.height - title,
        );

        on.fill(page, wear.ground, on.of(4.0));
        on.border(window, wear.line, radius, thin);

        for (place, sign) in [Icon::Close, Icon::Maximize, Icon::Minimize]
            .into_iter()
            .enumerate()
        {
            let side = on.of(SIGN);
            let at = Rect::new(
                window.right() - on.of(8.0) - side - place as f32 * on.of(15.0),
                window.y,
                side,
                title,
            );

            on.icon_within(at, SIGN, sign, wear.faint, wear.bar);
        }

        let places = [
            (Icon::House, StartPlace::Home),
            (Icon::Page, StartPlace::Documents),
            (Icon::Fetch, StartPlace::Downloads),
            (Icon::Image, StartPlace::Pictures),
            (Icon::Music, StartPlace::Music),
            (Icon::Strip, StartPlace::Videos),
        ];
        let row = on.of(ROW);

        for (place, (sign, folder)) in places.into_iter().enumerate() {
            let name = name_of_a_place(&folder);
            let top = window.y + title + on.of(6.0) + place as f32 * row;

            if top + row > window.bottom() {
                break;
            }

            let aside = Rect::new(window.x + on.of(6.0), top, page.x - window.x, row);
            let at = Rect {
                x: aside.x + on.of(3.0),
                width: on.of(SIGN),
                ..aside
            };

            if place == 1 {
                let chosen = Rect {
                    width: page.x - window.x - on.of(12.0),
                    ..aside
                };

                on.fill(chosen, mixed(wear.bar, wear.accent, 0.19), on.of(3.0));
            }

            let ink = if place == 1 {
                wear.accent_ink
            } else {
                wear.text
            };

            on.icon_within(at, SIGN, sign, ink, wear.bar);
            on.left(
                Rect {
                    x: at.right() + on.of(4.0),
                    width: page.x - at.right() - on.of(8.0),
                    ..aside
                },
                &name,
                Ink::of(ink, wear.bar).sized(Size::OfASmallPicture),
            );
        }

        let side = on.of(20.0);
        let room = page.width - on.of(12.0);
        let columns = (room / on.of(LEAST_FOR_A_FOLDER)).floor().clamp(1.0, 4.0) as u8;

        let across = (room / f32::from(columns)).floor();
        let down = on.of(38.0);

        for place in 0..2 * columns {
            let (column, line) = (f32::from(place % columns), f32::from(place / columns));

            let cell = Rect::new(
                page.x + on.of(6.0) + column * across,
                page.y + on.of(10.0) + line * down,
                across,
                down,
            );

            if cell.bottom() > window.bottom() {
                break;
            }

            let folder = Rect::new(
                cell.x + (cell.width - side) / 2.0,
                cell.y,
                side,
                (side * 0.78).round(),
            );
            let tab = Rect {
                y: folder.y - on.of(2.0),
                width: (folder.width * 0.42).round(),
                height: on.of(4.0),
                ..folder
            };
            let shade = mixed(wear.accent, wear.ground, 0.35);

            on.fill(tab, shade, on.of(1.5));
            on.fill(folder, mixed(wear.accent, wear.ground, 0.15), on.of(2.5));

            let name = Rect::new(
                cell.x + (cell.width * 0.28).round(),
                folder.bottom() + on.of(5.0),
                (cell.width * 0.44).round(),
                on.of(3.0),
            );

            on.fill(name, wear.lifted, on.of(1.5));
        }
    }
}

impl Ghost {
    pub fn draw(self, within: Rect, on: &mut Sketch<'_>) {
        const EDGE: f32 = 1.25;

        let accent = on.wear.accent;
        let radius = on.of(7.0);
        let at = Rect::new(
            within.x + on.of(self.at.0),
            within.y + on.of(self.at.1),
            on.of(self.size.0),
            on.of(self.size.1),
        );

        on.faded(at, accent, self.seen_by * 0.7, radius);

        let edge = mixed(on.wear.ground, accent, (self.seen_by * 3.0).min(1.0));

        on.border(at, edge, radius, on.of(EDGE).max(on.thin()));
    }
}

pub fn draw_only_within(strip: Rect, shapes: &[Shape], on: &mut Sketch<'_>) {
    let outer = on.clip_within(strip);
    let strip = on.clip.unwrap_or(strip);
    let taller = on.measure.large.height;

    let is_seen = |shape: &Shape| match shape {
        Shape::Fill { rect, .. }
        | Shape::Border { rect, .. }
        | Shape::Picture { rect, .. }
        | Shape::Icon { rect, .. } => rect.y < strip.bottom() && rect.bottom() > strip.y,

        Shape::Shadow { rect, reach, .. } => {
            rect.y - reach < strip.bottom() && rect.bottom() + reach > strip.y
        }

        Shape::Text { y, .. } => *y - taller < strip.bottom() && y + 2.0 * taller > strip.y,

        _ => true,
    };

    for shape in shapes {
        match shape {
            Shape::ClipTo(inner) => on.shapes.push(Shape::ClipTo(Some(
                inner.map_or(strip, |inner| inner.shared_with(&strip)),
            ))),
            _ if is_seen(shape) => on.shapes.push(shape.clone()),
            _ => {}
        }
    }

    on.clip_to(outer);
}

pub fn plain(tall: f32, draw: impl Fn(Rect, &mut Sketch<'_>) + 'static) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |within, on| {
            let ground = on.wear.bar;
            let radius = on.of(ROUND);

            on.fill(within, ground, radius);
            draw(within, on);
        }),
    })
}

pub fn rounded(within: Rect, on: &mut Sketch<'_>) {
    rounded_on(within, on.wear.ground, on);
}

pub fn rounded_on(within: Rect, ground: Rgb, on: &mut Sketch<'_>) {
    let line = on.wear.line;
    let (radius, corner, thin) = (on.of(ROUND), on.of(ROUND), on.thin());

    on.border(within.inset(-corner), ground, radius + corner, corner);
    on.border(within, line, radius, thin);
}

pub fn pick(
    name: &str,
    tall: f32,
    is_chosen: bool,
    means: Message,
    draw: impl Fn(Rect, &mut Sketch<'_>) + 'static,
) -> Element<Message> {
    pick_with_room_below(name, (tall, 0.0), is_chosen, means, draw)
}

pub fn pick_with_room_below(
    name: &str,
    (tall, below): (f32, f32),
    is_chosen: bool,
    means: Message,
    draw: impl Fn(Rect, &mut Sketch<'_>) + 'static,
) -> Element<Message> {
    const CAPTION: f32 = 30.0;

    Element::Sample(Sample {
        name: name.to_owned(),
        sign: None,
        tall,
        caption: CAPTION,
        below,
        draw: Rc::new(draw),
        is_chosen,
        means: Some(means),
    })
}
