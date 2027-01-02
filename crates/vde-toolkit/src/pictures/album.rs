use std::{rc::Rc, sync::Arc};

use vde_core::{Picture, Pixels, Size};
use vde_widgets::Icon;

use super::{Camera, LOOKS};
use crate::{
    album::{Album, Day},
    element::{
        Branch, Column, Crumb, Element, Head, Line, LineEnd, Many, Photo, Spot, Tone, Trail,
    },
    page_head::{PageHead, Quiet, parting},
    picking::{Chosen, Picks},
};

const SHAPES: [f32; 9] = [1.78, 0.67, 1.5, 1.5, 0.67, 1.78, 1.5, 1.0, 1.5];

fn picture(at: usize, shape: f32) -> Picture {
    const TALL: i32 = 180;

    let wide = (TALL as f32 * shape) as i32;
    let size = Size {
        width: wide,
        height: TALL,
    };
    let bytes = (0..wide * TALL)
        .flat_map(|pixel| {
            let (x, y) = (pixel % wide, pixel / wide);
            let sky = (y * 255 / TALL) as u8;
            let side = (x * 120 / wide) as u8;

            [200 - side, 90 + sky / 2, (at * 47 % 200) as u8 + 40, 255]
        })
        .collect();

    Pixels { size, bytes }.into()
}

fn picks(chosen: &[usize]) -> Picks<()> {
    Picks {
        chosen: Rc::new(Chosen::these(chosen.to_vec())),
        has_the_keys: true,
        said: Rc::new(|_| ()),
        menu: None,
        gives: None,
    }
}

fn photos() -> Element<()> {
    let days = vec![
        Day {
            name: "Saturday, 17 October".to_owned(),
            count: 6,
        },
        Day {
            name: "Sunday, 18 October".to_owned(),
            count: 3,
        },
    ];
    let album = Rc::new(Album::of(days, Arc::from(SHAPES), 130.0));
    let chosen = picks(&[1, 3]);

    let many = Many {
        count: SHAPES.len(),
        wide: None,
        tall: 0.0,
        is_a_table: false,
        made: Rc::new(|at| {
            let has_a_picture = at != 7;

            Element::Photo(Box::new(Photo {
                name: format!("IMG_{at}.jpg"),
                about: "14:08".to_owned(),
                picture: has_a_picture.then(|| picture(at, SHAPES[at])),
                stands_for: None,
                icon: Icon::Film,
                tone: Tone::Plain,
                is_chosen: at == 1 || at == 3,
                is_always_named: at == 5,
                menu: None,
                flies: None,
            }))
        }),
        picks: Some(chosen),
        naming: None,
        named: None,
    };

    Element::scrolled(
        "photos",
        Element::around(16.0, 8.0, Element::Album(album, many)),
    )
}

fn head(text: &str, wide: Option<f32>, inset: f32, total: Option<&str>) -> Head<()> {
    Head {
        text: text.to_owned(),
        wide,
        is_at_the_end: wide.is_some(),
        is_falling: wide.is_none().then_some(false),
        inset,
        total: total.map(str::to_owned),
        total_tone: Tone::Accent,
        means: (),
        resized: None,
        menu: None,
    }
}

fn unfolded() -> Element<()> {
    const ROWS: [(&str, usize, Option<bool>); 6] = [
        ("Band applications", 0, Some(false)),
        ("Posters", 0, Some(true)),
        ("Drafts", 1, Some(true)),
        ("Poster draft 2.png", 2, None),
        ("Poster final.png", 1, None),
        ("Budget 2027.ods", 0, None),
    ];

    let crumb = |text: &str| Crumb {
        picture: None,
        text: text.to_owned(),
        means: (),
        menu: None,
    };
    let trail = Trail {
        parents: vec![crumb("Home"), crumb("Documents")],
        name: "Harbour festival".to_owned(),
        about: "1 of 13 selected".to_owned(),
        parents_as: vde_widgets::Size::Plain,
        leads_to_others: false,
        about_tone: Tone::Accent,
        means: Some(()),
        menu: None,
    };
    let many = Many {
        count: ROWS.len(),
        wide: None,
        tall: 34.0,
        is_a_table: true,
        made: Rc::new(|at| {
            let (name, depth, unfolds) = ROWS[at];
            let parent = ROWS[..at].iter().rposition(|row| row.1 < depth);

            Element::branching(
                Branch {
                    name: name.to_owned(),
                    depth,
                    parent,
                    unfolds: unfolds.map(|is_unfolded| (is_unfolded, ())),
                    tick: None,
                },
                Element::Line(Line {
                    icon: if unfolds.is_some() {
                        Icon::Folder
                    } else {
                        Icon::File
                    },
                    picture: None,
                    side: 20.0,
                    text: name.to_owned(),
                    tone: Tone::Plain,
                    after: None,
                    ends_with: (at == 0).then_some(LineEnd::Share(0.4)),
                    columns: vec![Column {
                        text: "8.4 MB".to_owned(),
                        tone: Tone::Faint,
                        wide: 104.0,
                        is_at_the_end: true,
                    }],
                    is_chosen: at == 4,
                    means: None,
                    menu: None,
                }),
            )
        }),
        picks: Some(picks(&[4])),
        naming: None,
        named: None,
    };

    Element::stacked(vec![
        PageHead {
            before: vec![
                Element::icon(Icon::Back, Some(())),
                Element::icon(Icon::Arrow, None),
            ],
            name: Element::Trail(Box::new(trail)),
            commands: vec![
                Quiet::of("new", Icon::Plus, "New folder", Some(())).element(),
                parting(),
                Quiet::of("sort", Icon::Sort, "Sort", Some(())).element(),
            ],
            about: String::new(),
        }
        .element(),
        Element::around(
            8.0,
            0.0,
            Element::Heads(vec![
                head("Name", None, 20.0, None),
                head("Size", Some(104.0), 0.0, Some("77 MB")),
            ]),
        ),
        Element::scrolled("rows", Element::around(8.0, 4.0, Element::Many(many))),
    ])
}

fn spots() -> Element<()> {
    let drive = |name: &str, told: &str, full, soon| {
        Element::Spot(Spot {
            told: told.to_owned(),
            full: Some(full),
            soon,
            end: (name == "Skagerrak").then_some((Icon::Eject, ())),
            ..Spot::of(Icon::Drive, name, ())
        })
    };

    Element::around(
        10.0,
        10.0,
        Element::column(vec![
            Element::Spot(Spot {
                is_chosen: true,
                ..Spot::of(Icon::House, "Home", ())
            }),
            Element::heading_of_a_side("Drives"),
            drive("This computer", "187 GB free", 0.6, None),
            drive("Skagerrak", "1.2 TB free", 0.38, Some(0.5)),
            drive("Nordsjö", "92 GB free", 0.97, None),
        ]),
    )
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn photos_by_day_and_rows_that_unfold_are_drawn_in_every_look() {
    let camera = Camera::new();

    for look in LOOKS {
        camera.takes("photos", look, &mut camera.window(look, (760, 480), photos));
        camera.takes(
            "unfolded",
            look,
            &mut camera.window(look, (760, 340), unfolded),
        );
        camera.takes(
            "unfolded-narrow",
            look,
            &mut camera.window(look, (480, 340), unfolded),
        );
        camera.takes("spots", look, &mut camera.window(look, (240, 260), spots));
        camera.takes(
            "spots-alone",
            look,
            &mut camera.window(look, (60, 260), spots),
        );
    }
}
