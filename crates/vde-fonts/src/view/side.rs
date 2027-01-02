use std::{rc::Rc, sync::Arc};

use vde_faces::Kind;
use vde_toolkit::{
    Area, Element, Ground, Room as Padding, Setting, Typing, Way, Wide,
    widgets::{Icon, Ink, Rect, Sample, Shape, SharedText, Size, Tint},
};

use super::{View, drawn, family_file_for_drawing, kind_icon};
use crate::{
    app::{FontsApp, Message, SEARCH_KEY},
    filter::SidePage,
    words,
};

pub const SIDE: f32 = 240.0;
pub const FOLDED: f32 = 52.0;
const ROW: f32 = 34.0;
const AROUND: f32 = 10.0;
const NAV_SIGN: f32 = 18.0;
const SEARCH_SIGN: f32 = 16.0;

pub fn full(app: &FontsApp, wide: Option<f32>) -> View {
    let mut items = Vec::new();
    let is_searching = !app.filters.query.trim().is_empty();

    items.push(nav_row(
        app,
        SidePage::All,
        Icon::Font,
        words::all_fonts(),
        app.families.len(),
        !is_searching,
    ));
    items.push(nav_row(
        app,
        SidePage::InstalledByYou,
        Icon::Person,
        words::installed_by_you(),
        app.user_count,
        !is_searching,
    ));
    items.push(nav_row(
        app,
        SidePage::TurnedOff,
        Icon::EyeShut,
        words::turned_off(),
        app.disabled_count,
        !is_searching,
    ));
    items.push(nav_row(
        app,
        SidePage::Duplicates,
        Icon::Restore,
        words::duplicates(),
        app.duplicates.len(),
        !is_searching,
    ));

    items.push(heading(words::kind_heading()));

    for kind in [
        Kind::SansSerif,
        Kind::Serif,
        Kind::Monospace,
        Kind::Display,
        Kind::Handwriting,
        Kind::Symbols,
    ] {
        items.push(kind_row(app, kind, !is_searching));
    }

    if app.kind_count(Kind::Other) > 0 {
        items.push(kind_row(app, Kind::Other, !is_searching));
    }

    items.push(heading(words::show_only()));
    items.push(language_row(app));
    items.push(variable_row(app));

    if !app.features_all.is_empty() {
        items.push(features_row(app));
    }

    let search = Element::Typing(Typing {
        key: SEARCH_KEY.to_owned(),
        text: app.filters.query.clone(),
        unless_typed: words::search_fonts().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: app.is_unfolded,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::SearchedFonts),
        entered: app.is_unfolded.then_some(Message::ShowsWhatIsFound),
    });

    let all = vec![
        search,
        Element::gap(8.0),
        Element::with_one_mark(
            "fonts-side",
            Element::scrolled("side", Element::Several(Way::Close, items)),
        ),
        Element::gap(8.0),
        install_foot(app, false),
    ];

    Area {
        ground: Ground::Bar,
        wide: wide.map_or(Wide::Stretched, Wide::Fixed),
        around: (AROUND, AROUND),
        ..Area::of("side-ground", Element::stacked(all))
    }
    .into()
}

pub fn rail(app: &FontsApp) -> View {
    let share = app.text_share();
    let search = Area {
        around: (0.0, 0.0),
        least: ROW * share,
        means: Some(Message::Seeks),
        told: Some(words::search_fonts().to_owned()),
        ..Area::of(
            "rail-search",
            drawn(ROW * share, |rect, on| {
                on.icon_within(rect, SEARCH_SIGN, Icon::Search, on.wear.faint, on.wear.bar);
            }),
        )
    };

    let mut list = vec![
        rail_row(app, SidePage::All, Icon::Font, words::all_fonts()),
        rail_row(
            app,
            SidePage::InstalledByYou,
            Icon::Person,
            words::installed_by_you(),
        ),
        rail_row(app, SidePage::TurnedOff, Icon::EyeShut, words::turned_off()),
        rail_row(
            app,
            SidePage::Duplicates,
            Icon::Restore,
            words::duplicates(),
        ),
        rail_divider(),
    ];

    for kind in [
        Kind::SansSerif,
        Kind::Serif,
        Kind::Monospace,
        Kind::Display,
        Kind::Handwriting,
        Kind::Symbols,
    ] {
        list.push(rail_row(
            app,
            SidePage::Kind(kind),
            kind_icon(kind),
            kind.label(),
        ));
    }

    if app.kind_count(Kind::Other) > 0 {
        list.push(rail_row(
            app,
            SidePage::Kind(Kind::Other),
            kind_icon(Kind::Other),
            Kind::Other.label(),
        ));
    }

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(FOLDED),
        around: (6.0, 6.0),
        ..Area::of(
            "side-ground",
            Element::stacked(vec![
                search.into(),
                Element::gap(2.0),
                Element::with_one_mark(
                    "fonts-side",
                    Element::scrolled("side", Element::Several(Way::Close, list)),
                ),
                Element::gap(8.0),
                install_foot(app, true),
            ]),
        )
    }
    .into()
}

fn nav_row(
    app: &FontsApp,
    page: SidePage,
    icon: Icon,
    label: &str,
    count: usize,
    highlight: bool,
) -> View {
    let is_chosen = highlight && !app.own.is_in_front() && app.filters.page == page;
    let share = app.text_share();
    let text = label.to_owned();
    let count_text = count.to_string();

    let inner = drawn(ROW * share, move |rect, on| {
        let (ink, faint) = if is_chosen {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;
        let side = on.of(NAV_SIGN);
        let between = on.of(12.0);

        on.icon(
            Rect::new(
                rect.x,
                rect.y + ((rect.height - side) / 2.0).round(),
                side,
                side,
            ),
            icon,
            faint,
            behind,
        );

        let count_w = on
            .measure
            .width_as(Size::Small, false, &count_text)
            .ceil()
            .max(on.of(14.0));
        let left = rect.x + side + between;

        let name_w = (rect.right() - left - count_w - on.of(8.0)).max(0.0);

        let name_rect = Rect::new(left, rect.y, name_w, rect.height);
        let name_ink = Ink::of(ink, behind);

        on.left(name_rect, &text, name_ink);
        on.tell_if_cut(name_rect, &text, name_ink);
        on.right(
            Rect::new(rect.right() - count_w, rect.y, count_w, rect.height),
            &count_text,
            Ink::of(faint, behind).small(),
        );
    });

    let row: View = Area {
        around: (11.0, 0.0),
        least: ROW * share,
        is_chosen,
        means: Some(Message::SelectPage(page)),
        ..Area::of(format!("side-{}", page.key()), inner)
    }
    .into();

    row.called(format!("{label}, {count}"))
}

fn kind_row(app: &FontsApp, kind: Kind, highlight: bool) -> View {
    let page = SidePage::Kind(kind);
    let is_chosen = highlight && !app.own.is_in_front() && app.filters.page == page;
    let share = app.text_share();
    let label = kind.label().to_owned();
    let count_text = app.kind_count(kind).to_string();
    let fallback_icon = kind_icon(kind);
    let sample_family = app.kind_sample(kind).map(Arc::<str>::from);
    let sample_file = app
        .kind_sample(kind)
        .and_then(|name| app.family_by_name(name))
        .and_then(family_file_for_drawing);
    let sample_pixels = if kind == Kind::Handwriting {
        17.0
    } else {
        14.0
    };
    let sample_weight = match kind {
        Kind::Display => 400,
        Kind::Handwriting => 700,
        _ => 600,
    };

    let inner = drawn(ROW * share, move |rect, on| {
        let (ink, faint) = if is_chosen {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;
        let side = on.of(NAV_SIGN);
        let between = on.of(12.0);
        let sign_rect = Rect::new(
            rect.x,
            rect.y + ((rect.height - side) / 2.0).round(),
            side,
            side,
        );

        if let Some(family) = &sample_family {
            on.shapes.push(Shape::Sample(Box::new(Sample {
                rect: sign_rect,
                text: SharedText::from("Aa"),
                family: Arc::clone(family),
                pixels: sample_pixels,
                weight: sample_weight,
                is_slanted: false,
                axes: Arc::default(),
                features: Arc::default(),
                file: sample_file.clone(),
                tint: Tint::solid(faint),
                behind,
                centred: true,
            })));
        } else {
            on.icon(sign_rect, fallback_icon, faint, behind);
        }

        let count_w = on
            .measure
            .width_as(Size::Small, false, &count_text)
            .ceil()
            .max(on.of(14.0));
        let left = rect.x + side + between;

        let name_w = (rect.right() - left - count_w - on.of(8.0)).max(0.0);

        let name_rect = Rect::new(left, rect.y, name_w, rect.height);
        let name_ink = Ink::of(ink, behind);

        on.left(name_rect, &label, name_ink);
        on.tell_if_cut(name_rect, &label, name_ink);
        on.right(
            Rect::new(rect.right() - count_w, rect.y, count_w, rect.height),
            &count_text,
            Ink::of(faint, behind).small(),
        );
    });

    let count = app.kind_count(kind);
    let label_for_name = kind.label();
    let row: View = Area {
        around: (11.0, 0.0),
        least: ROW * share,
        is_chosen,
        means: Some(Message::SelectPage(page)),
        ..Area::of(format!("side-{}", page.key()), inner)
    }
    .into();

    row.called(format!("{label_for_name}, {count}"))
}

fn rail_row(app: &FontsApp, page: SidePage, icon: Icon, label: &str) -> View {
    let is_chosen = !app.own.is_in_front() && app.filters.page == page;
    let share = app.text_share();

    let inner = drawn(ROW * share, move |rect, on| {
        let ink = if is_chosen {
            on.wear.accent_ink
        } else {
            on.wear.faint
        };

        on.icon_within(rect, NAV_SIGN, icon, ink, on.wear.bar);
    });

    Area {
        around: (0.0, 0.0),
        least: ROW * share,
        is_chosen,
        means: Some(Message::SelectPage(page)),
        told: Some(label.to_owned()),
        ..Area::of(format!("rail-{}", page.key()), inner)
    }
    .into()
}

fn rail_divider() -> View {
    Element::with_room(
        Padding {
            before: 4.0,
            after: 4.0,
            above: 6.0,
            below: 6.0,
        },
        drawn(1.0, |rect, on| {
            on.fill(rect, on.wear.line, 0.0);
        }),
    )
}

fn heading(text: &str) -> View {
    Element::with_room(
        Padding {
            before: 11.0,
            after: 11.0,
            above: 12.0,
            below: 6.0,
        },
        Element::label(text),
    )
}

fn language_row(app: &FontsApp) -> View {
    let mut options = vec![(words::any().to_owned(), Message::SetScript(None))];

    for script in &app.scripts {
        options.push((script.name().to_owned(), Message::SetScript(Some(*script))));
    }

    let chosen = match app.filters.script {
        None => Some(0),
        Some(script) => app
            .scripts
            .iter()
            .position(|entry| *entry == script)
            .map(|position| position + 1),
    };

    Area {
        around: (11.0, 0.0),
        least: ROW * app.text_share(),
        ..Area::of(
            "side-language",
            Element::setting(
                words::language_label(),
                "",
                Setting::Choice { options, chosen },
                None,
            ),
        )
    }
    .into()
}

fn variable_row(app: &FontsApp) -> View {
    Area {
        around: (11.0, 0.0),
        least: ROW * app.text_share(),
        ..Area::of(
            "side-variable",
            Element::switch(
                words::variable_fonts(),
                app.filters.variable_only,
                Message::ToggleVariableOnly,
            ),
        )
    }
    .into()
}

fn features_row(app: &FontsApp) -> View {
    let mut options = vec![(words::any().to_owned(), Message::SetFeature(None))];

    for feature in &app.features_all {
        options.push((feature.name.clone(), Message::SetFeature(Some(feature.tag))));
    }

    let chosen = match app.filters.feature {
        None => Some(0),
        Some(tag) => app
            .features_all
            .iter()
            .position(|feature| feature.tag == tag)
            .map(|position| position + 1),
    };

    Area {
        around: (11.0, 0.0),
        least: ROW * app.text_share(),
        ..Area::of(
            "side-features",
            Element::setting(
                words::features_label(),
                "",
                Setting::Choice { options, chosen },
                None,
            ),
        )
    }
    .into()
}

fn install_foot(app: &FontsApp, is_rail: bool) -> View {
    let share = app.text_share();
    let label = words::install_fonts_ellipsis().to_owned();

    let inner = drawn(ROW * share, move |rect, on| {
        let behind = on.wear.bar;

        if is_rail {
            on.icon_within(rect, NAV_SIGN, Icon::Plus, on.wear.faint, behind);
            return;
        }

        let side = on.of(NAV_SIGN);

        on.icon(
            Rect::new(
                rect.x,
                rect.y + ((rect.height - side) / 2.0).round(),
                side,
                side,
            ),
            Icon::Plus,
            on.wear.faint,
            behind,
        );

        let left = rect.x + side + on.of(12.0);
        let label_rect = Rect::new(left, rect.y, (rect.right() - left).max(0.0), rect.height);
        let label_ink = Ink::of(on.wear.text, behind);

        on.left(label_rect, &label, label_ink);
        on.tell_if_cut(label_rect, &label, label_ink);
    });

    let row: View = Area {
        around: if is_rail { (0.0, 0.0) } else { (11.0, 0.0) },
        least: ROW * share,
        means: Some(Message::ChooseToInstall),
        told: is_rail.then(|| words::install_fonts_ellipsis().to_owned()),
        ..Area::of("side-install", inner)
    }
    .into();

    row.called(words::install_fonts_ellipsis())
}
