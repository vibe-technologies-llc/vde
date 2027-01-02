use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use vde_core::{Picture, Rgb};
use vde_toolkit::{
    Pen,
    widgets::{Icon, Ink, Rect, Shape, Sketch, mixed},
};

use crate::{marking::Marking, paper::Drawn, words};

const WHITE: Rgb = Rgb::new(255, 255, 255);
const BLACK: Rgb = Rgb::new(0, 0, 0);

#[derive(Clone, Copy)]
struct Mark {
    colour: Rgb,
    on_white: f32,
    on_dark: f32,
}

pub fn pages(
    drawn: Vec<Drawn>,
    paper: Option<Rgb>,
    lies_at: Rc<Cell<Rect>>,
    marking: Rc<RefCell<Marking>>,
) -> Pen {
    Rc::new(move |rect, on| {
        let ground = on.wear.ground;
        let mut marking = marking.borrow_mut();

        lies_at.set(rect);
        on.fill(rect, ground, 0.0);
        marking.begins();

        for page in &drawn {
            draw_a_page(page, paper, rect, &mut marking, on);
        }

        marking.ends();
    })
}

pub fn page_preview(
    (wide, tall): (f32, f32),
    picture: Option<Picture>,
    paper: Option<Rgb>,
    radius: f32,
) -> Pen {
    Rc::new(move |rect, on| {
        let share = (rect.width / wide.max(1.0)).min(rect.height / tall.max(1.0));
        let (width, height) = ((wide * share).round(), (tall * share).round());
        let (thin, line, round) = (on.thin(), on.wear.line, on.of(radius));

        let page = Rect::new(
            (rect.x + (rect.width - width) / 2.0).round(),
            (rect.y + (rect.height - height) / 2.0).round(),
            width.max(1.0),
            height.max(1.0),
        );

        on.fill(page, paper.unwrap_or(WHITE), round);

        if let Some(picture) = &picture {
            rounded_picture((page, picture), (round, on.wear.raised), on);
        }

        on.border(page, line, round, thin);
    })
}

pub fn rounded_picture(
    (rect, picture): (Rect, &Picture),
    (round, behind): (f32, Rgb),
    on: &mut Sketch<'_>,
) {
    let outer = on.clip_within(rect);
    let past_the_corner = (round / 2.0).ceil();

    on.shapes.push(Shape::Picture {
        rect,
        picture: picture.clone(),
        opacity: 1.0,
    });
    on.border(
        rect.inset(-past_the_corner),
        behind,
        round + past_the_corner,
        past_the_corner,
    );
    on.clip_to(outer);
}

fn draw_a_page(
    page: &Drawn,
    dark: Option<Rgb>,
    rect: Rect,
    marking: &mut Marking,
    on: &mut Sketch<'_>,
) {
    const ROUND: f32 = 2.0;
    const EDGE: f32 = 1.5;

    let of = |[left, top, width, height]: [f32; 4]| {
        Rect::new(rect.x + left, rect.y + top, width, height)
    };
    let paper = dark.unwrap_or(WHITE);
    let whole = of([page.left, page.top, page.width, page.height]);
    let (thin, accent, warning) = (on.thin(), on.wear.accent, on.wear.warning);
    let (line, round) = (on.wear.line, on.of(ROUND));

    on.fill(whole.inset(-thin), line, 0.0);
    on.fill(whole, paper, 0.0);

    if page.is_broken {
        draw_what_cannot_be_shown(whole, paper, on);
        return;
    }

    let outer = on.clip_within(whole);

    for (place, picture) in &page.pictures {
        on.shapes.push(Shape::Picture {
            rect: of(*place),
            picture: picture.clone(),
            opacity: 1.0,
        });
    }

    let marks = [
        (
            &page.hits,
            Mark {
                colour: warning,
                on_white: 0.5,
                on_dark: 0.12,
            },
        ),
        (
            &page.hit,
            Mark {
                colour: warning,
                on_white: 0.85,
                on_dark: 0.2,
            },
        ),
        (
            &page.chosen,
            Mark {
                colour: accent,
                on_white: 0.5,
                on_dark: 0.2,
            },
        ),
    ];

    for (bands, mark) in marks {
        for band in bands {
            let band = of(*band);

            if dark.is_some() {
                on.faded(band, mark.colour, mark.on_dark, 0.0);
                continue;
            }

            let colour = mixed(WHITE, as_bright_as_paper(mark.colour), mark.on_white);

            for (place, picture) in &page.pictures {
                if let Some((rect, picture)) = marking.marked((picture, of(*place)), band, colour) {
                    on.shapes.push(Shape::Picture {
                        rect,
                        picture,
                        opacity: 1.0,
                    });
                }
            }
        }
    }

    for hit in &page.hit {
        let edge = on.of(EDGE).max(1.0);

        on.border(of(*hit).inset(-edge), warning, round + edge, edge);
    }

    on.clip_to(outer);
}

fn as_bright_as_paper(colour: Rgb) -> Rgb {
    let parts = [colour.red, colour.green, colour.blue];
    let brightest = u16::from(parts.into_iter().max().unwrap_or_default().max(1));

    let [red, green, blue] = parts.map(|part| (u16::from(part) * 255 / brightest) as u8);

    Rgb::new(red, green, blue)
}

fn draw_what_cannot_be_shown(whole: Rect, paper: Rgb, on: &mut Sketch<'_>) {
    const SIGN: f32 = 28.0;
    const BELOW: f32 = 30.0;
    const TOWARDS_THE_INK: f32 = 0.62;

    let ink = if paper == WHITE { BLACK } else { WHITE };
    let ink = mixed(paper, ink, TOWARDS_THE_INK);
    let (sign, below) = (on.of(SIGN), on.of(BELOW));
    let middle = whole.centered(whole.width, sign);

    on.icon_within(
        middle.moved(0.0, -below / 2.0),
        SIGN,
        Icon::Trouble,
        ink,
        paper,
    );
    on.middle(
        middle.moved(0.0, below),
        words::page_cannot_be_shown(),
        Ink::of(ink, paper),
    );
}
