mod keypad;
mod programmer;
mod science;
mod sheet;
mod units;

use std::{rc::Rc, sync::Arc};

use vde_core::Rgb;
use vde_toolkit::{
    Area, Drawn, Element, Ground, Menus, Room, Ruled, Text, Tone, Way, Wide, is_leftward_now,
    widgets::{Icon, Rect, Sample, Shape, SharedText, Size, Sketch, Tint},
};

use crate::{
    app::{Calculator, Message, Mode},
    words,
};

pub type View = Element<Message>;

const PAPER_RADIUS: f32 = 10.0;
const PAPER_CAP: f32 = 4.0;
const PAPER_MARGIN: f32 = 8.0;

pub struct SampleStyle {
    pub family: Arc<str>,
    pub pixels: f32,
    pub weight: u16,
    pub colour: Rgb,
    pub behind: Rgb,
    pub centred: bool,
}

pub fn window(app: &Calculator) -> View {
    if app.own.is_in_front() {
        return app.own.view(words::calculator(), |rows| {
            let text = vec![
                rows.font(),
                rows.text_size(),
                rows.fixed_font(words::figures()),
                rows.fixed_text_size(),
            ];

            rows.sheet.group(words::text(), text);
        });
    }

    let place = Mode::ALL.iter().position(|mode| *mode == app.mode);
    let body = if app.sought.is_some() {
        paper(sheet::history(app), PAPER_MARGIN)
    } else {
        let mut parts = Vec::new();

        match app.mode {
            Mode::Sheet => {
                let bottom = if app.has_keys() || app.choices.is_scientific {
                    0.0
                } else {
                    PAPER_MARGIN
                };

                parts.push(paper(sheet::basic(app), bottom));

                if app.has_a_tray_beside_the_keys() {
                    parts.push(Element::Several(
                        Way::Joined,
                        vec![science::wide(app), keypad::keypad(app)],
                    ));
                } else {
                    if app.choices.is_scientific {
                        parts.push(Element::gliding("science", science::stacked(app)));
                    }

                    if app.has_keys() {
                        parts.push(keypad::keypad(app));
                    }
                }
            }

            Mode::Programmer => {
                parts.push(paper(programmer::paper_body(app), 0.0));
                parts.push(programmer::bar(app));

                if app.has_keys() {
                    parts.push(keypad::keypad(app));
                } else {
                    parts.push(Element::gap(PAPER_MARGIN));
                }
            }

            Mode::Units => {
                let bottom = if app.has_keys() { 0.0 } else { PAPER_MARGIN };

                parts.push(units::bar(app));
                parts.push(paper(units::list(app), bottom));

                if app.has_keys() {
                    parts.push(keypad::keypad(app));
                }
            }
        }

        Element::tab_of(
            "modes",
            (place.unwrap_or_default(), format!("{:?}", app.mode)),
            Element::stacked(parts),
        )
    };

    Element::stacked(vec![mode_bar(app), body])
}

fn mode_bar(app: &Calculator) -> View {
    let choices = Mode::ALL
        .into_iter()
        .map(|mode| choice(mode.called(), Message::Goes(mode)))
        .collect();
    let chosen = Mode::ALL.iter().position(|mode| *mode == app.mode);

    let mut row = vec![
        Element::at_most(300.0, Element::Segmented(choices, chosen)),
        Element::Spread,
    ];

    if app.mode == Mode::Sheet {
        let is_open = app.choices.is_scientific && app.sought.is_none();

        row.push(top_icon_button(
            "fx",
            Icon::Function,
            17.0,
            is_open,
            words::scientific_functions(),
            Message::TogglesScience,
        ));
    }

    row.push(top_icon_button(
        "hist",
        Icon::History,
        16.0,
        app.sought.is_some(),
        words::find_in_history(),
        Message::Searches,
    ));

    Area {
        key: "sub-bar".to_owned(),
        least: 40.0,
        inner: Element::with_room(
            Room {
                before: 16.0,
                after: 8.0,
                above: 0.0,
                below: 0.0,
            },
            Element::apart(2, row),
        ),
        ..Area::of("sub-bar", Element::gap(0.0))
    }
    .into()
}

fn top_icon_button(
    key: &str,
    icon: Icon,
    side: f32,
    is_chosen: bool,
    told: &str,
    means: Message,
) -> View {
    let sign = Element::Drawn(Drawn {
        wide: None,
        tall: side,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = if is_chosen {
                (on.wear.accent_ink, on.wear.ground)
            } else {
                (on.wear.text, on.wear.bar)
            };

            on.icon_within(rect, side, icon, ink, behind);
        }),
    });

    Area {
        wide: Wide::Fixed(30.0),
        least: 28.0,
        is_chosen,
        means: Some(means),
        told: Some(told.to_owned()),
        ..Area::of(key, sign)
    }
    .into()
}

pub fn paper(inner: View, bottom_margin: f32) -> View {
    let top_cap = Element::Drawn(Drawn {
        wide: None,
        tall: PAPER_CAP,
        draw: Rc::new(|rect, on| {
            let radius = on.of(PAPER_RADIUS);
            let thin = on.thin();
            let shape = Rect::new(rect.x, rect.y, rect.width, 2.0 * radius + on.of(PAPER_CAP));

            on.fill(shape, on.wear.ground, radius);
            on.border(shape, on.wear.line, radius, thin);
        }),
    });
    let bottom_cap = Element::Drawn(Drawn {
        wide: None,
        tall: PAPER_CAP,
        draw: Rc::new(|rect, on| {
            let radius = on.of(PAPER_RADIUS);
            let thin = on.thin();
            let height = 2.0 * radius + on.of(PAPER_CAP);
            let shape = Rect::new(rect.x, rect.bottom() - height, rect.width, height);

            on.fill(shape, on.wear.ground, radius);
            on.border(shape, on.wear.line, radius, thin);
        }),
    });
    let left_strip = Element::Drawn(Drawn {
        wide: Some(PAPER_CAP),
        tall: 0.0,
        draw: Rc::new(|rect, on| {
            let radius = on.of(PAPER_RADIUS);
            let cap = on.of(PAPER_CAP);
            let thin = on.thin();

            let shape = Rect::new(
                rect.x,
                rect.y - cap,
                2.0 * radius + cap,
                rect.height + 2.0 * cap,
            );

            on.fill(shape, on.wear.ground, radius);
            on.border(shape, on.wear.line, radius, thin);
        }),
    });
    let right_strip = Element::Drawn(Drawn {
        wide: Some(PAPER_CAP),
        tall: 0.0,
        draw: Rc::new(|rect, on| {
            let radius = on.of(PAPER_RADIUS);
            let cap = on.of(PAPER_CAP);
            let thin = on.thin();

            let width = 2.0 * radius + cap;
            let shape = Rect::new(
                rect.right() - width,
                rect.y - cap,
                width,
                rect.height + 2.0 * cap,
            );

            on.fill(shape, on.wear.ground, radius);
            on.border(shape, on.wear.line, radius, thin);
        }),
    });
    let middle = Area {
        ground: Ground::Ruled(Ruled::Page),
        ..Area::of("paper", inner)
    };

    let card = Element::stacked(vec![
        top_cap,
        Element::Several(Way::Joined, vec![left_strip, middle.into(), right_strip]),
        bottom_cap,
    ]);

    Element::with_room(
        Room {
            before: PAPER_MARGIN,
            after: PAPER_MARGIN,
            above: 0.0,
            below: bottom_margin,
        },
        card,
    )
}

pub fn hairline() -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.raised;

            on.fill(
                Rect {
                    height: on.thin(),
                    ..rect
                },
                line,
                0.0,
            );
        }),
    })
}

pub fn menu_button(key: &str, text: String, tall: f32, menu: Menus<Message>) -> View {
    let arrow = Element::Drawn(Drawn {
        wide: Some(12.0),
        tall: 12.0,
        draw: Rc::new(|rect, on| {
            let (ink, behind) = (on.wear.faint, on.wear.bar);

            on.icon_within(rect, 12.0, Icon::Down, ink, behind);
        }),
    });

    Area {
        wide: Wide::Snug,
        least: tall,
        around: (8.0, 0.0),
        menu: Some(menu),
        ..Area::of(key, Element::apart(8, vec![Element::text(text), arrow]))
    }
    .into()
}

pub fn push_sample(
    on: &mut Sketch<'_>,
    rect: Rect,
    text: impl Into<SharedText>,
    style: SampleStyle,
) {
    on.shapes.push(Shape::Sample(Box::new(Sample {
        rect,
        text: text.into(),
        family: style.family,
        pixels: style.pixels,
        weight: style.weight,
        is_slanted: false,
        axes: Arc::default(),
        features: Arc::default(),
        file: None,
        tint: Tint::solid(style.colour),
        behind: style.behind,
        centred: style.centred,
    })));
}

pub fn measure_sample_width(
    on: &Sketch<'_>,
    text: &str,
    pixels: f32,
    is_bold: bool,
    is_fixed: bool,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }

    let (base, base_px) = if is_fixed {
        (Size::Fixed, 13.0)
    } else if pixels >= 18.0 {
        (Size::Large, 20.0)
    } else {
        (Size::Plain, 13.0)
    };

    on.measure.width_as(base, is_bold, text) * (pixels / base_px)
}

pub fn choice(text: &str, means: Message) -> vde_toolkit::Choice<Message> {
    vde_toolkit::Choice {
        text: text.to_owned(),
        tone: Tone::Plain,
        means,
    }
}

pub fn written(text: impl Into<String>, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Text(Text {
        text: text.into(),
        size,
        tone,
        is_bold,
    })
}

pub fn small(text: impl Into<String>, tone: Tone) -> View {
    written(text, Size::Small, tone, false)
}

pub fn from_left_to_right(mut parts: Vec<View>) -> Vec<View> {
    if is_leftward_now() {
        parts.reverse();
    }

    parts
}
