use std::rc::Rc;

use vde_core::Picture;
use vde_toolkit::{
    Area, Drawn, Element, Ground, Text, Tone, Way, Wide,
    widgets::{Rect, Size},
};
use vde_words::{common, sized};

use super::{bold, day_of, joined_with_dots, small, stretched};
use crate::{
    app::{ArchiveApp, Message, PreviewState},
    words,
    worker::PreviewContent,
};

const TALL: f32 = 142.0;

pub(super) fn view(app: &ArchiveApp, preview: &PreviewState) -> Element<Message> {
    let sight = match &preview.content {
        PreviewContent::Image(picture) => covering(picture.clone()),

        PreviewContent::Text(text) => in_a_well(
            true,
            Element::no_taller_than(
                TALL - 16.0,
                "archive-preview-text",
                Element::Prose(Text {
                    text: text.clone(),
                    size: Size::Code,
                    tone: Tone::Plain,
                    is_bold: false,
                }),
            ),
        ),

        PreviewContent::Unavailable if preview.loading => in_a_well(false, Element::Spread),

        PreviewContent::Unavailable => in_a_well(
            false,
            Element::middle(Element::toned(words::preview_unavailable(), Tone::Faint)),
        ),
    };
    let about = joined_with_dots([
        Some(sized(preview.size)),
        preview.changed.map(|changed| day_of(changed, &app.dates)),
    ]);
    let named = Element::Several(
        Way::Flush,
        vec![
            bold(preview.name.as_str(), Tone::Plain),
            small(about, Tone::Faint),
        ],
    );

    Element::stacked(vec![
        sight,
        Element::gap(10.0),
        Element::row(vec![
            stretched("previewed", named),
            quiet(common::open(), Message::OpenThePreviewed),
        ]),
        Element::gap(6.0),
        Element::Edge,
        Element::gap(7.0),
    ])
}

fn quiet(text: &str, means: Message) -> Element<Message> {
    Element::from(Area {
        wide: Wide::Snug,
        around: (9.0, 4.0),
        least: 30.0,
        means: Some(means),
        ..Area::of("open what is previewed", Element::text(text))
    })
}

fn in_a_well(is_read_from_the_top: bool, inner: Element<Message>) -> Element<Message> {
    Element::from(Area {
        ground: Ground::Well,
        least: TALL,
        around: (10.0, 8.0),
        is_from_the_top: is_read_from_the_top,
        ..Area::of("archive preview", inner)
    })
}

fn covering(picture: Picture) -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            const ROUND: f32 = 8.0;
            const PAST_THE_CORNERS: f32 = 4.0;

            let (wide, tall) = (
                picture.size.width.max(1) as f32,
                picture.size.height.max(1) as f32,
            );

            let share = (rect.width / wide).max(rect.height / tall);
            let whole = Rect::new(rect.x, rect.y, wide * share, tall * share);
            let shown = whole.moved(
                (rect.width - whole.width) / 2.0,
                (rect.height - whole.height) / 2.0,
            );

            let outer = on.clip_within(rect);

            let (radius, past) = (on.of(ROUND), on.of(PAST_THE_CORNERS));
            let behind = on.wear.bar;

            on.picture(shown, &picture);
            on.border(rect.inset(-past), behind, radius + past, past);
            on.clip_to(outer);
        }),
    })
}
