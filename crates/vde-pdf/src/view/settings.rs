use vde_toolkit::{
    Element, Rows,
    config::{PageColours, PageFit, PageLayout},
};

use crate::{
    app::{Message, Reader},
    words,
};

pub fn page(reader: &Reader) -> Element<Message> {
    reader.own.page(settings)
}

fn settings(rows: &mut Rows<'_, Message>) {
    let fits = [
        (words::fit_width(), PageFit::Width),
        (words::fit_page(), PageFit::Page),
        (words::actual_size(), PageFit::ActualSize),
    ];
    let layouts = [
        (words::one_page(), PageLayout::One),
        (words::two_pages(), PageLayout::Two),
        (words::two_pages_cover_first(), PageLayout::TwoAfterTheCover),
    ];
    let colours = [
        (words::original_page_colors(), PageColours::Original),
        (words::dark_pages(), PageColours::Dark),
        (words::same_as_system(), PageColours::LikeTheDesktop),
    ];

    let opened = vec![
        rows.sheet
            .choice(words::zoom_at_first(), "", &fits, |settings| {
                &mut settings.pdf.fit
            }),
        rows.sheet
            .choice(words::layout(), "", &layouts, |settings| {
                &mut settings.pdf.layout
            }),
        rows.sheet.choice(
            words::page_colors(),
            words::page_colors_about(),
            &colours,
            |settings| &mut settings.pdf.colours,
        ),
        rows.sheet.switch(
            words::continue_reading(),
            words::continue_reading_about(),
            |settings| &mut settings.pdf.goes_on_where_it_was,
        ),
    ];
    let around = vec![rows.font(), rows.text_size()];

    rows.sheet.card(words::documents(), None, opened);
    rows.sheet.card(words::interface(), None, around);
}
