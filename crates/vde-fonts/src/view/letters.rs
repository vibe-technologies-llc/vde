use std::{rc::Rc, sync::Arc};

use vde_faces::Family;
use vde_toolkit::{
    Afloat, Area, Drawn, Element, Ground, Many, Room as Padding, Text, Tone, Typing, Way, Wide,
    columns_within,
    widgets::{Entry, Icon, Ink, Sample, Shape, SharedText, Size, Tint, mixed},
};
use vde_words::common;

use super::{View, drawn, family_file_for_drawing};
use crate::{
    app::{FontsApp, Message, sentence_case_unicode_name},
    filter::sanitize_text,
    words,
};

const SEARCH_HEIGHT: f32 = 34.0;
const CELL_WIDE: f32 = 33.0;
const CELL_TALL: f32 = 40.0;
const GRID_MAX_HEIGHT: f32 = 214.0;

pub fn tab(app: &FontsApp, family: &Family) -> View {
    let total_letters = family.codepoints.len() as u64;
    let search = Element::with_room(
        Padding {
            above: 10.0,
            ..Padding::default()
        },
        Element::Typing(Typing {
            key: format!("search-letters-{}", family.name),
            text: app.letter_query.clone(),
            unless_typed: words::search_letters(total_letters),
            icon: Some(Icon::Search),
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::SearchLetters),
            entered: None,
        })
        .as_tall(SEARCH_HEIGHT),
    );

    if app.letters.is_empty() {
        return Element::Several(
            Way::Flush,
            vec![
                search,
                Element::toned(
                    words::no_letters_found(sanitize_text(&app.letter_query, 60)),
                    Tone::Faint,
                ),
            ],
        );
    }

    let letters_rc = Rc::clone(&app.letters);
    let family_arc: Arc<str> = Arc::from(family.name.as_str());
    let file_arc = family_file_for_drawing(family);
    let selected = app.selected_letter;
    let hovered = app.hovered_letter;
    let hovered_rect = Rc::clone(&app.hovered_letter_rect);
    let can_draw = app.can_draw_family(family);

    let grid = Element::no_taller_than(
        GRID_MAX_HEIGHT,
        format!("letters-grid-{}", family.name),
        Element::Many(Many {
            count: letters_rc.len(),
            wide: Some(CELL_WIDE),
            tall: CELL_TALL,
            is_a_table: false,
            made: Rc::new(move |place| {
                let Some(letter) = letters_rc.get(place) else {
                    return Element::Spread;
                };
                let is_hovered = hovered == Some(place);
                let is_marked = is_hovered || (hovered.is_none() && place == selected);
                let char_shared = SharedText::from(letter.ch.to_string());
                let family_name = Arc::clone(&family_arc);
                let file = file_arc.clone();
                let label = sentence_case_unicode_name(&letter.name);
                let hovered_rect_cell = Rc::clone(&hovered_rect);

                let cell = Element::Drawn(Drawn {
                    wide: Some(CELL_WIDE),
                    tall: CELL_TALL,
                    draw: Rc::new(move |rect, on| {
                        if is_hovered {
                            hovered_rect_cell.set(rect);
                        }

                        let behind = if is_marked {
                            mixed(on.wear.raised, on.wear.accent, 0.19)
                        } else {
                            on.wear.raised
                        };

                        if is_marked {
                            on.fill(rect, behind, on.of(6.0));
                        }

                        let ink = if is_marked {
                            on.wear.accent_ink
                        } else {
                            on.wear.text
                        };

                        if can_draw {
                            on.shapes.push(Shape::Sample(Box::new(Sample {
                                rect,
                                text: char_shared.clone(),
                                family: Arc::clone(&family_name),
                                pixels: 20.0,
                                weight: 400,
                                is_slanted: false,
                                axes: Arc::default(),
                                features: Arc::default(),
                                file: file.clone(),
                                tint: Tint::solid(ink),
                                behind,
                                centred: true,
                            })));
                        } else {
                            on.middle(rect, char_shared.as_str(), Ink::of(ink, behind));
                        }
                    }),
                });

                let menu = Rc::new(move || {
                    vec![vec![
                        Entry {
                            means: Message::CopyLetterAt(place),
                            icon: Icon::Copy,
                            text: common::copy().to_owned(),
                            about: String::new(),
                            chords: Vec::new(),
                            marked: None,
                        },
                        Entry {
                            means: Message::CopyLetterCodeAt(place),
                            icon: Icon::Code,
                            text: words::copy_code().to_owned(),
                            about: String::new(),
                            chords: Vec::new(),
                            marked: None,
                        },
                    ]]
                });

                let area = Element::from(Area {
                    key: format!("letter-cell-{place}"),
                    ground: Ground::Clear,
                    wide: Wide::Stretched,
                    least: CELL_TALL,
                    around: (0.0, 0.0),
                    is_chosen: false,
                    is_from_the_top: false,
                    means: Some(Message::ClickLetter(place)),
                    menu: Some(menu),
                    told: None,
                    inner: cell.called(label),
                });

                Element::LookedAt(
                    Rc::new(move |lit| Message::HoverLetter(lit.then_some(place))),
                    Box::new(area),
                )
            }),
            picks: None,
            naming: None,
            named: None,
        }),
    );

    let columns = Rc::clone(&app.letter_columns);
    let between = drawn(8.0, move |rect, on| {
        columns.set(columns_within(rect.width, CELL_WIDE, on.measure));
    });

    Element::Several(Way::Flush, vec![search, between, grid])
}

pub fn hover_hint(app: &FontsApp) -> Option<Afloat<Message>> {
    let index = app.hovered_letter?;
    let letter = app.letters.get(index)?;
    let family = app.opened_family()?;
    let pointed_at = Rc::clone(&app.hovered_letter_rect);
    let char_shared = SharedText::from(letter.ch.to_string());
    let family_arc: Arc<str> = Arc::from(family.name.as_str());
    let file = family_file_for_drawing(family);
    let can_draw = app.can_draw_family(family);
    let name = sentence_case_unicode_name(&letter.name);
    let code_line = words::letter_hint_sub(format!("{:04X}", letter.code));

    let glyph = Element::Drawn(Drawn {
        wide: Some(36.0),
        tall: 40.0,
        draw: Rc::new(move |rect, on| {
            let behind = on.wear.ground;

            if can_draw {
                on.shapes.push(Shape::Sample(Box::new(Sample {
                    rect,
                    text: char_shared.clone(),
                    family: Arc::clone(&family_arc),
                    pixels: 34.0,
                    weight: 400,
                    is_slanted: false,
                    axes: Arc::default(),
                    features: Arc::default(),
                    file: file.clone(),
                    tint: Tint::solid(on.wear.text),
                    behind,
                    centred: true,
                })));
            } else {
                on.middle(
                    rect,
                    char_shared.as_str(),
                    Ink::of(on.wear.text, behind).sized(Size::Large),
                );
            }
        }),
    });

    let words_col = Element::Several(
        Way::Flush,
        vec![
            Element::Text(Text {
                text: name,
                size: Size::Plain,
                tone: Tone::Plain,
                is_bold: false,
            }),
            Element::Text(Text {
                text: code_line,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ],
    );

    let inner = Element::around(4.0, 2.0, Element::apart(12, vec![glyph, words_col]));

    Some(Afloat {
        inner,
        place: Rc::new(move |over, (wide, tall), measure| {
            let letter = pointed_at.get();
            let gap = measure.of(6.0);
            let edge = measure.of(8.0);

            let most_left = (over.right() - wide - edge).max(over.x + edge);
            let left = (letter.x + (letter.width - wide) / 2.0).clamp(over.x + edge, most_left);
            let below = letter.bottom() + gap;
            let top = if below + tall + edge > over.bottom() {
                letter.y - gap - tall
            } else {
                below
            };

            (left.round(), top.round())
        }),
    })
}
