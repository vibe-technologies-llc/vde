use std::{rc::Rc, sync::Arc};

use jiff::{Timestamp, tz::TimeZone};
use vde_core::FontFile;
use vde_dates::Dates;
use vde_faces::{Family, Kind, Origin, Slant};
use vde_toolkit::{
    Area, Button, Choice, Drawn, DropDown, Element, Ground, Many, Offer, Offers, Ruled, Setting,
    Text, Tone, Typing, Way, Wide,
    widgets::{Icon, Ink, Number, Rect, Sample, Shape, SharedText, Size, Tint, mixed},
};
use vde_words::{common, sized};

use crate::{
    app::{FontsApp, Message, sentence_case_unicode_name},
    filter::{FeatureFilter, MAX_DISPLAY_CHARS, safe_http_url, sanitize_text},
    kept::{MAX_SIZE, MIN_SIZE, Tab},
    words,
};

const TOOLBAR_HEIGHT: f32 = 44.0;
const FILTERBAR_HEIGHT: f32 = 40.0;
const FOOTER_HEIGHT: f32 = 30.0;
const MISSING_LINE_HEIGHT: f32 = 66.0;

struct SampleSpec<'a> {
    family: &'a Family,
    text: &'a str,
    pixels: f32,
    height: f32,
    weight: u16,
    is_slanted: bool,
    axes: Arc<[([u8; 4], f32)]>,
    features: Arc<[([u8; 4], u16)]>,
    centred: bool,
    on_raised: bool,
    can_draw: bool,
}

pub fn window(app: &FontsApp) -> Element<Message> {
    let mut parts = vec![toolbar(app), filter_bar(app), hairline()];

    if let Some(pinned) = app.pinned_family() {
        parts.push(pinned_strip(app, pinned));
    }

    let is_empty = app.filtered.matching.is_empty() && app.filtered.missing.is_empty();

    if is_empty && !app.is_loading {
        parts.push(empty_state(app));
    } else {
        parts.push(font_list(app));
    }

    parts.push(footer(app));
    Element::Several(Way::Flush, parts)
}

fn hairline() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: None,
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            on.fill(rect, on.wear.line, 0.0);
        }),
    })
}

fn vertical_hairline() -> Element<Message> {
    Element::from(Area {
        key: "column-divider".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Fixed(1.0),
        least: 1.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: true,
        means: None,
        menu: None,
        told: None,
        inner: Element::Drawn(Drawn {
            wide: Some(1.0),
            tall: 1.0,
            draw: Rc::new(|rect, on| {
                on.fill(rect, on.wear.line, 0.0);
            }),
        }),
    })
}

fn toolbar(app: &FontsApp) -> Element<Message> {
    let install_button = Element::Button(Button {
        text: words::install_ellipsis().to_owned(),
        icon: Some(Icon::Plus),
        is_main: true,
        means: Some(Message::ChooseToInstall),
    });
    let sample_field = Element::Typing(Typing {
        key: "sample-words".to_owned(),
        text: app.kept.sample.clone(),
        unless_typed: words::sample_placeholder().to_owned(),
        icon: Some(Icon::Font),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::TypedSample),
        entered: None,
    });
    let slider = Element::Slider(
        Number {
            value: f64::from(app.kept.size),
            least: f64::from(MIN_SIZE),
            most: f64::from(MAX_SIZE),
            step: 1.0,
            unit: "",
            is_whole: true,
            is_slid: true,
            is_said_at_the_end: false,
        },
        Rc::new(Message::SizedSample),
    )
    .called(words::size_label());
    let size_box = Element::from(Area {
        key: "size-control".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Fixed(150.0),
        least: 28.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: slider,
    });

    Element::from(Area {
        key: "toolbar".to_owned(),
        ground: Ground::Ruled(Ruled::Rail),
        wide: Wide::Stretched,
        least: TOOLBAR_HEIGHT,
        around: (8.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(
            Way::Joined,
            vec![
                install_button,
                Element::blank(8.0, 1.0),
                sample_field,
                Element::blank(8.0, 1.0),
                size_box,
            ],
        ),
    })
}

fn filter_bar(app: &FontsApp) -> Element<Message> {
    let mut kind_offers = vec![Offer {
        text: words::all_kinds().to_owned(),
        picture: None,
        means: Message::SetKind(None),
    }];

    for kind in Kind::ALL {
        kind_offers.push(Offer {
            text: kind.label().to_owned(),
            picture: None,
            means: Message::SetKind(Some(kind)),
        });
    }

    let kind_chosen = match app.filters.kind {
        None => Some(0),
        Some(kind) => Kind::ALL
            .iter()
            .position(|entry| *entry == kind)
            .map(|position| position + 1),
    };
    let kind_dropdown = Element::DropDown(DropDown {
        name: "filter-kind".to_owned(),
        wide: 112.0,
        offers: Offers {
            all: kind_offers,
            chosen: kind_chosen,
            unless_chosen: words::all_kinds().to_owned(),
        },
    });

    let mut script_offers = vec![Offer {
        text: words::any_language().to_owned(),
        picture: None,
        means: Message::SetScript(None),
    }];

    for script in &app.scripts {
        script_offers.push(Offer {
            text: script.name().to_owned(),
            picture: None,
            means: Message::SetScript(Some(*script)),
        });
    }

    let script_chosen = match app.filters.script {
        None => Some(0),
        Some(script) => app
            .scripts
            .iter()
            .position(|entry| *entry == script)
            .map(|position| position + 1),
    };
    let script_dropdown = Element::DropDown(DropDown {
        name: "filter-language".to_owned(),
        wide: 122.0,
        offers: Offers {
            all: script_offers,
            chosen: script_chosen,
            unless_chosen: words::any_language().to_owned(),
        },
    });

    let mut feature_offers = vec![
        Offer {
            text: words::any_feature().to_owned(),
            picture: None,
            means: Message::SetFeature(FeatureFilter::Any),
        },
        Offer {
            text: words::feature_variable().to_owned(),
            picture: None,
            means: Message::SetFeature(FeatureFilter::Variable),
        },
    ];

    for feature in &app.features_all {
        feature_offers.push(Offer {
            text: feature.name.clone(),
            picture: None,
            means: Message::SetFeature(FeatureFilter::Tag(feature.tag)),
        });
    }

    let feature_chosen = match app.filters.feature {
        FeatureFilter::Any => Some(0),
        FeatureFilter::Variable => Some(1),
        FeatureFilter::Tag(tag) => app
            .features_all
            .iter()
            .position(|feature| feature.tag == tag)
            .map(|position| position + 2),
    };
    let feature_dropdown = Element::DropDown(DropDown {
        name: "filter-feature".to_owned(),
        wide: 122.0,
        offers: Offers {
            all: feature_offers,
            chosen: feature_chosen,
            unless_chosen: words::any_feature().to_owned(),
        },
    });

    let search_field = Element::from(Area {
        key: "search-box".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Fixed(220.0),
        least: 28.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Typing(Typing {
            key: "search-fonts".to_owned(),
            text: app.filters.query.clone(),
            unless_typed: words::search_fonts().to_owned(),
            icon: Some(Icon::Search),
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::SearchedFonts),
            entered: None,
        }),
    });

    Element::from(Area {
        key: "filter-bar".to_owned(),
        ground: Ground::Ruled(Ruled::Rail),
        wide: Wide::Stretched,
        least: FILTERBAR_HEIGHT,
        around: (8.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(
            Way::Joined,
            vec![
                kind_dropdown,
                Element::blank(8.0, 1.0),
                script_dropdown,
                Element::blank(8.0, 1.0),
                feature_dropdown,
                Element::Spread,
                search_field,
            ],
        ),
    })
}

fn pinned_strip(app: &FontsApp, family: &Family) -> Element<Message> {
    let sample_text = effective_sample(app);
    let size = app.kept.size as f32;
    let line_height = (size * 1.38).max(36.0);
    let meta = family_meta(family);
    let display_name = sanitize_text(&family.name, MAX_DISPLAY_CHARS);

    let header = Element::Several(
        Way::Joined,
        vec![
            Element::Text(Text {
                text: display_name,
                size: Size::Small,
                tone: Tone::Plain,
                is_bold: true,
            }),
            Element::blank(8.0, 1.0),
            Element::Text(Text {
                text: meta,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
            Element::Spread,
            Element::Alone(Icon::Pin, 14.0),
            Element::blank(6.0, 1.0),
            Element::Text(Text {
                text: words::stays_here().to_owned(),
                size: Size::Small,
                tone: Tone::Accent,
                is_bold: false,
            }),
            Element::blank(6.0, 1.0),
            Element::icon(Icon::Close, Some(Message::Unpin))
                .called(words::unpin())
                .told(words::unpin()),
        ],
    );
    let preview = sample_drawn(SampleSpec {
        family,
        text: &sample_text,
        pixels: size,
        height: line_height,
        weight: 400,
        is_slanted: false,
        axes: Arc::default(),
        features: Arc::default(),
        centred: false,
        on_raised: true,
        can_draw: app.can_draw_family(family),
    });

    let strip = Element::from(Area {
        key: format!("pinned-{}", family.name),
        ground: Ground::Ruled(Ruled::Written),
        wide: Wide::Stretched,
        least: 0.0,
        around: (16.0, 8.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(Way::Flush, vec![header, preview]),
    });

    Element::Several(Way::Flush, vec![strip, hairline()])
}

fn font_list(app: &FontsApp) -> Element<Message> {
    let sample_height = ((app.kept.size as f32) * 1.38).max(36.0);
    let closed_height = 20.0 + sample_height + 17.0;
    let opened_name = app.kept.opened.as_deref();
    let mut sections: Vec<Element<Message>> = Vec::new();

    let matching_indices: Vec<usize> = app
        .filtered
        .matching
        .iter()
        .copied()
        .filter(|index| {
            app.kept
                .pinned
                .as_deref()
                .is_none_or(|pinned| app.families[*index].name != pinned)
        })
        .collect();

    if let Some(open_pos) = opened_name.and_then(|name| {
        matching_indices
            .iter()
            .position(|index| app.families[*index].name == name)
    }) {
        if open_pos > 0 {
            sections.push(closed_many(
                app,
                matching_indices[..open_pos].to_vec(),
                closed_height,
                false,
            ));
        }

        sections.push(opened_card(app, &app.families[matching_indices[open_pos]]));

        if open_pos + 1 < matching_indices.len() {
            sections.push(closed_many(
                app,
                matching_indices[open_pos + 1..].to_vec(),
                closed_height,
                false,
            ));
        }
    } else if !matching_indices.is_empty() {
        sections.push(closed_many(app, matching_indices, closed_height, false));
    }

    if !app.filtered.missing.is_empty() {
        let count = app.filtered.missing.len() as u64;

        sections.push(Element::around(
            16.0,
            10.0,
            Element::heading(words::fonts_without_letters(count)),
        ));

        let missing_indices = app.filtered.missing.clone();

        if let Some(open_pos) = opened_name.and_then(|name| {
            missing_indices
                .iter()
                .position(|index| app.families[*index].name == name)
        }) {
            if open_pos > 0 {
                sections.push(closed_many(
                    app,
                    missing_indices[..open_pos].to_vec(),
                    MISSING_LINE_HEIGHT,
                    true,
                ));
            }

            sections.push(opened_card(app, &app.families[missing_indices[open_pos]]));

            if open_pos + 1 < missing_indices.len() {
                sections.push(closed_many(
                    app,
                    missing_indices[open_pos + 1..].to_vec(),
                    MISSING_LINE_HEIGHT,
                    true,
                ));
            }
        } else {
            sections.push(closed_many(app, missing_indices, MISSING_LINE_HEIGHT, true));
        }
    }

    Element::scrolled("font-list", Element::Several(Way::Flush, sections))
}

fn closed_many(
    app: &FontsApp,
    indices: Vec<usize>,
    row_height: f32,
    missing: bool,
) -> Element<Message> {
    let families = Rc::clone(&app.families);
    let indices = Rc::new(indices);
    let sample = Rc::new(effective_sample(app));
    let size = app.kept.size as f32;
    let hovered = Rc::new(app.hovered.clone());
    let shaped_count = Rc::clone(&app.shaped_count);
    let installed_families = Rc::new(app.installed_families.clone());

    Element::Many(Many {
        count: indices.len(),
        wide: None,
        tall: row_height,
        is_a_table: true,
        made: Rc::new(move |place| {
            let Some(&family_index) = indices.get(place) else {
                return Element::Spread;
            };
            let Some(family) = families.get(family_index) else {
                return Element::Spread;
            };

            shaped_count.set(shaped_count.get() + 1);

            let is_lit = hovered.as_deref() == Some(family.name.as_str());
            let can_draw = (!installed_families.is_empty()
                && installed_families.contains(&family.name))
                || family.styles.iter().any(|style| style.path.is_file());

            closed_line(family, &sample, size, row_height, missing, is_lit, can_draw)
        }),
        picks: None,
        naming: None,
        named: None,
    })
}

fn closed_line(
    family: &Family,
    sample: &str,
    size: f32,
    row_height: f32,
    missing: bool,
    is_lit: bool,
    can_draw: bool,
) -> Element<Message> {
    let display_name = sanitize_text(&family.name, MAX_DISPLAY_CHARS);
    let meta = family_meta(family);
    let family_name = family.name.clone();
    let sample_arc: Arc<str> = Arc::from(sample);
    let family_arc: Arc<str> = Arc::from(family.name.as_str());
    let file_arc = family_file_for_drawing(family);
    let missing_text = words::has_no_letters().to_owned();
    let unavailable_text = words::preview_unavailable().to_owned();
    let compare_text = words::compare_with_this().to_owned();

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: row_height,
        draw: Rc::new(move |rect, on| {
            let behind = if is_lit {
                on.wear.raised
            } else {
                on.wear.ground
            };

            if is_lit {
                on.fill(rect, on.wear.raised, 0.0);
            }

            let pad_x = on.of(16.0);
            let pad_top = on.of(9.0);
            let header_h = on.of(20.0);
            let inner_w = (rect.width - pad_x * 2.0).max(0.0);

            let header_rect = Rect::new(rect.x + pad_x, rect.y + pad_top, inner_w, header_h);

            let name_ink = Ink::of(on.wear.text, behind).small().bold();
            let name_w = on.left(header_rect, &display_name, name_ink);
            let meta_x = header_rect.x + name_w + on.of(8.0);
            let meta_w = (header_rect.right() - meta_x).max(0.0);

            if meta_w > on.of(20.0) {
                let meta_rect = Rect::new(meta_x, header_rect.y, meta_w, header_h);

                on.left(meta_rect, &meta, Ink::of(on.wear.faint, behind).small());
            }

            if is_lit {
                let compare_rect = Rect::new(
                    header_rect.x,
                    header_rect.y,
                    (header_rect.width - on.of(20.0)).max(0.0),
                    header_h,
                );

                on.right(
                    compare_rect,
                    &compare_text,
                    Ink::of(on.wear.text, behind).small(),
                );
                on.icon(
                    Rect::new(
                        header_rect.right() - on.of(14.0),
                        header_rect.y + (header_h - on.of(14.0)) / 2.0,
                        on.of(14.0),
                        on.of(14.0),
                    ),
                    Icon::Down,
                    on.wear.text,
                    behind,
                );
            }

            let body_y = header_rect.bottom() + on.of(2.0);
            let body_h = (rect.bottom() - body_y - on.of(8.0)).max(1.0);

            let body_rect = Rect::new(rect.x + pad_x, body_y, inner_w, body_h);

            if missing {
                on.left(body_rect, &missing_text, Ink::of(on.wear.faint, behind));
            } else if !can_draw {
                on.left(body_rect, &unavailable_text, Ink::of(on.wear.faint, behind));
            } else {
                let outer = on.clip;
                let clipped = outer.map_or(body_rect, |clip| clip.shared_with(&body_rect));

                on.clip_to(Some(clipped));
                on.shapes.push(Shape::Sample(Box::new(Sample {
                    rect: body_rect,
                    text: SharedText::from(Arc::clone(&sample_arc)),
                    family: Arc::clone(&family_arc),
                    pixels: size,
                    weight: 400,
                    is_slanted: false,
                    axes: Arc::default(),
                    features: Arc::default(),
                    file: file_arc.clone(),
                    tint: Tint::solid(on.wear.text),
                    behind,
                    centred: false,
                })));
                on.clip_to(outer);
            }

            let line_h = on.thin();

            on.fill(
                Rect::new(rect.x, rect.bottom() - line_h, rect.width, line_h),
                on.wear.line,
                0.0,
            );
        }),
    });

    let spoken = if missing {
        format!("{}, {}", family.name, words::has_no_letters())
    } else {
        format!("{}, {}", family.name, family_meta(family))
    };

    let hover_name = family_name.clone();
    let area = Element::from(Area {
        key: format!("font-line-{family_name}"),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: row_height,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::ToggleOpen(family_name)),
        menu: None,
        told: None,
        inner: drawn.spoken(spoken),
    });

    Element::LookedAt(
        Rc::new(move |lit| Message::HoverLine(lit.then(|| hover_name.clone()))),
        Box::new(area),
    )
}

fn opened_card(app: &FontsApp, family: &Family) -> Element<Message> {
    let display_name = sanitize_text(&family.name, MAX_DISPLAY_CHARS);
    let meta = family_meta(family);
    let is_pinned = app.kept.pinned.as_deref() == Some(family.name.as_str());

    let tabs = Element::from(Area {
        key: "opened-tabs".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Snug,
        least: 26.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Segmented(
            vec![
                Choice {
                    text: words::tab_try().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::Try),
                },
                Choice {
                    text: words::tab_letters().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::Letters),
                },
                Choice {
                    text: words::tab_about().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::About),
                },
            ],
            Some(app.kept.tab.index()),
        ),
    });
    let pin_msg = if is_pinned {
        Message::Unpin
    } else {
        Message::Pin(family.name.clone())
    };
    let pin_label = if is_pinned {
        words::unpin()
    } else {
        words::compare_with_this()
    };

    let pin_button = Element::icon(Icon::Pin, Some(pin_msg))
        .called(pin_label)
        .told(pin_label);
    let more_button = Element::icon(Icon::More, Some(Message::OpenLineMenu(family.name.clone())))
        .called(words::more_actions())
        .told(words::more_actions());
    let collapse_button = Element::icon(Icon::Up, Some(Message::ToggleOpen(family.name.clone())))
        .called(words::collapse())
        .told(words::collapse());

    let title_part = Element::Several(
        Way::Joined,
        vec![
            Element::Text(Text {
                text: display_name,
                size: Size::Plain,
                tone: Tone::Plain,
                is_bold: true,
            }),
            Element::blank(8.0, 1.0),
            Element::Text(Text {
                text: meta,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ],
    );
    let controls_part = Element::Several(
        Way::Joined,
        vec![
            tabs,
            Element::blank(8.0, 1.0),
            pin_button,
            more_button,
            collapse_button,
        ],
    );

    let header = if app.text_scale > 1.15 {
        Element::Several(
            Way::Flush,
            vec![
                title_part,
                Element::gap(4.0),
                Element::Several(Way::Joined, vec![Element::Spread, controls_part]),
            ],
        )
    } else {
        Element::Several(
            Way::Joined,
            vec![title_part, Element::Spread, controls_part],
        )
    };

    let mut top_parts = vec![header];

    if app.kept.tab != Tab::Letters {
        let (weight, is_slanted) = selected_style_weight_slant(app, family);
        let axes = if app.kept.tab == Tab::Try {
            app.current_axes_slice()
        } else {
            Arc::default()
        };
        let features = if app.kept.tab == Tab::Try {
            app.current_features_slice()
        } else {
            Arc::default()
        };

        top_parts.push(sample_drawn(SampleSpec {
            family,
            text: &effective_sample(app),
            pixels: 48.0,
            height: 68.0,
            weight,
            is_slanted,
            axes,
            features,
            centred: false,
            on_raised: true,
            can_draw: app.can_draw_family(family),
        }));
    }

    let tab_body = match app.kept.tab {
        Tab::Try => try_tab(app, family),
        Tab::Letters => letters_tab(app, family),
        Tab::About => about_tab(app, family),
    };

    let card_inner = Element::Several(
        Way::Flush,
        vec![
            Element::around(12.0, 6.0, Element::Several(Way::Flush, top_parts)),
            hairline(),
            tab_body,
        ],
    );

    let accent_card = Element::from(Area {
        key: format!("opened-card-{}", family.name),
        ground: Ground::Card,
        wide: Wide::Stretched,
        least: 0.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: card_inner,
    });

    Element::around(8.0, 6.0, accent_card)
}

fn try_tab(app: &FontsApp, family: &Family) -> Element<Message> {
    let mut left_parts: Vec<Element<Message>> = Vec::new();

    if !family.axes.is_empty() {
        let mut axes_head = vec![Element::heading(words::axes()), Element::Spread];

        if app.axes_are_modified() {
            axes_head.push(Element::Button(Button {
                text: words::reset().to_owned(),
                icon: Some(Icon::TurnBack),
                is_main: false,
                means: Some(Message::ResetAxes),
            }));
        }

        left_parts.push(Element::from(Area {
            key: "axes-head".to_owned(),
            ground: Ground::Clear,
            wide: Wide::Stretched,
            least: 28.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: Element::Several(Way::Joined, axes_head),
        }));

        let hidden_count = family.axes.iter().filter(|axis| axis.is_hidden).count();

        for axis in &family.axes {
            if axis.is_hidden && !app.show_all_axes {
                continue;
            }

            let tag = axis.tag;
            let value = app.axis_values.get(&tag).copied().unwrap_or(axis.default);
            let step = if (axis.max - axis.min) <= 10.0 {
                0.1
            } else {
                1.0
            };
            let axis_name = sanitize_text(&axis.name, 40);

            left_parts.push(Element::from(Area {
                key: format!("axis-row-{}", axis.tag_str()),
                ground: Ground::Clear,
                wide: Wide::Stretched,
                least: 30.0,
                around: (0.0, 0.0),
                is_chosen: false,
                is_from_the_top: false,
                means: None,
                menu: None,
                told: None,
                inner: Element::Several(
                    Way::Joined,
                    vec![
                        Element::from(Area {
                            key: format!("axis-label-{}", axis.tag_str()),
                            ground: Ground::Clear,
                            wide: Wide::Fixed(84.0),
                            least: 24.0,
                            around: (0.0, 0.0),
                            is_chosen: false,
                            is_from_the_top: false,
                            means: None,
                            menu: None,
                            told: None,
                            inner: Element::Text(Text {
                                text: axis_name.clone(),
                                size: Size::Small,
                                tone: Tone::Faint,
                                is_bold: false,
                            }),
                        }),
                        Element::blank(8.0, 1.0),
                        Element::Slider(
                            Number {
                                value: f64::from(value),
                                least: f64::from(axis.min),
                                most: f64::from(axis.max),
                                step,
                                unit: "",
                                is_whole: step >= 1.0,
                                is_slid: true,
                                is_said_at_the_end: false,
                            },
                            Rc::new(move |next_value| Message::SetAxis(tag, next_value)),
                        )
                        .called(axis_name),
                    ],
                ),
            }));
        }

        if hidden_count > 0 {
            let toggle_text = if app.show_all_axes {
                words::fewer_axes().to_owned()
            } else {
                words::more_axes(hidden_count as u64)
            };

            left_parts.push(Element::gap(4.0));
            left_parts.push(Element::link(toggle_text, Message::ToggleMoreAxes));
        }
    }

    let mut right_parts: Vec<Element<Message>> = Vec::new();

    if !family.features.is_empty() {
        right_parts.push(Element::from(Area {
            key: "features-head".to_owned(),
            ground: Ground::Clear,
            wide: Wide::Stretched,
            least: 28.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: Element::heading(words::features()),
        }));

        let chips: Vec<Element<Message>> = family
            .features
            .iter()
            .map(|feature| {
                let is_on = app
                    .active_features
                    .get(&feature.tag)
                    .copied()
                    .unwrap_or(false);
                let tag = feature.tag;

                Element::Button(Button {
                    text: sanitize_text(&feature.name, 48),
                    icon: None,
                    is_main: is_on,
                    means: Some(Message::ToggleFeature(tag)),
                })
            })
            .collect();

        right_parts.push(Element::gap(4.0));
        right_parts.push(Element::Flowing(6.0, chips));
    }

    if !family.named_styles.is_empty() {
        if !right_parts.is_empty() {
            right_parts.push(Element::gap(12.0));
        }

        right_parts.push(Element::heading(words::ready_styles()));

        let style_chips: Vec<Element<Message>> = family
            .named_styles
            .iter()
            .enumerate()
            .map(|(index, style)| {
                let is_on = app.active_style_index == Some(index);

                Element::Button(Button {
                    text: sanitize_text(&style.name, 48),
                    icon: None,
                    is_main: is_on,
                    means: Some(Message::ApplyNamedStyle(index)),
                })
            })
            .collect();

        right_parts.push(Element::gap(4.0));
        right_parts.push(Element::Flowing(6.0, style_chips));
    } else if family.styles.len() > 1 {
        if !right_parts.is_empty() {
            right_parts.push(Element::gap(12.0));
        }

        right_parts.push(Element::heading(words::ready_styles()));

        let style_chips: Vec<Element<Message>> = family
            .styles
            .iter()
            .enumerate()
            .map(|(index, style)| {
                let is_on = app.active_style_index == Some(index);

                Element::Button(Button {
                    text: sanitize_text(&style.subfamily, 48),
                    icon: None,
                    is_main: is_on,
                    means: Some(Message::SelectStaticStyle(index)),
                })
            })
            .collect();

        right_parts.push(Element::gap(4.0));
        right_parts.push(Element::Flowing(6.0, style_chips));
    }

    if left_parts.is_empty() && right_parts.is_empty() {
        return Element::around(
            14.0,
            12.0,
            Element::toned(words::no_axes_or_features(), Tone::Faint),
        );
    }

    if left_parts.is_empty() {
        return Element::around(14.0, 10.0, Element::Several(Way::Flush, right_parts));
    }

    if right_parts.is_empty() {
        return Element::around(14.0, 10.0, Element::Several(Way::Flush, left_parts));
    }

    let left_column = Element::from(Area {
        key: "try-left".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 0.0,
        around: (14.0, 10.0),
        is_chosen: false,
        is_from_the_top: true,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(Way::Flush, left_parts),
    });
    let right_column = Element::from(Area {
        key: "try-right".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 0.0,
        around: (14.0, 10.0),
        is_chosen: false,
        is_from_the_top: true,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(Way::Flush, right_parts),
    });

    Element::Several(
        Way::Joined,
        vec![left_column, vertical_hairline(), right_column],
    )
}

fn letters_tab(app: &FontsApp, family: &Family) -> Element<Message> {
    let total_letters = family.codepoints.len() as u64;
    let search = Element::from(Area {
        key: "letters-search-box".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Fixed(240.0),
        least: 30.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: true,
        means: None,
        menu: None,
        told: None,
        inner: Element::Typing(Typing {
            key: format!("search-letters-{}", family.name),
            text: app.letter_query.clone(),
            unless_typed: words::search_letters(total_letters),
            icon: Some(Icon::Search),
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::SearchLetters),
            entered: None,
        }),
    });

    let detail = if let Some(letter) = app.letters.get(app.selected_letter) {
        let char_text = letter.ch.to_string();
        let big_square = Element::from(Area {
            key: "selected-letter-square".to_owned(),
            ground: Ground::Well,
            wide: Wide::Fixed(84.0),
            least: 84.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: sample_drawn(SampleSpec {
                family,
                text: &char_text,
                pixels: 52.0,
                height: 84.0,
                weight: 400,
                is_slanted: false,
                axes: Arc::default(),
                features: Arc::default(),
                centred: true,
                on_raised: false,
                can_draw: app.can_draw_family(family),
            }),
        });
        let block = unicode_block_label(letter.ch);
        let code_line = words::letter_code_and_block(block, format!("{:04X}", letter.code));
        let nice_name = sentence_case_unicode_name(&letter.name);
        let buttons = Element::Several(
            Way::Joined,
            vec![
                Element::Button(Button {
                    text: common::copy().to_owned(),
                    icon: Some(Icon::Copy),
                    is_main: true,
                    means: Some(Message::CopyLetter),
                }),
                Element::blank(8.0, 1.0),
                Element::button(words::copy_code(), Message::CopyLetterCode),
            ],
        );

        Element::from(Area {
            key: "letter-detail".to_owned(),
            ground: Ground::Clear,
            wide: Wide::Stretched,
            least: 84.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: true,
            means: None,
            menu: None,
            told: None,
            inner: Element::Several(
                Way::Joined,
                vec![
                    big_square,
                    Element::blank(14.0, 1.0),
                    Element::Several(
                        Way::Flush,
                        vec![
                            Element::Text(Text {
                                text: nice_name,
                                size: Size::Plain,
                                tone: Tone::Plain,
                                is_bold: true,
                            }),
                            Element::gap(3.0),
                            Element::Text(Text {
                                text: code_line,
                                size: Size::Small,
                                tone: Tone::Faint,
                                is_bold: false,
                            }),
                            Element::gap(8.0),
                            buttons,
                        ],
                    ),
                ],
            ),
        })
    } else {
        Element::from(Area {
            key: "letter-empty".to_owned(),
            ground: Ground::Clear,
            wide: Wide::Stretched,
            least: 30.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: true,
            means: None,
            menu: None,
            told: None,
            inner: Element::toned(
                words::no_letters_found(sanitize_text(&app.letter_query, 60)),
                Tone::Faint,
            ),
        })
    };

    let top_row = Element::Several(Way::Joined, vec![detail, Element::blank(16.0, 1.0), search]);
    let letters_rc = Rc::new(app.letters.clone());
    let family_arc: Arc<str> = Arc::from(family.name.as_str());
    let file_arc = family_file_for_drawing(family);
    let selected = app.selected_letter;
    let can_draw = app.can_draw_family(family);

    let grid = Element::no_taller_than(
        310.0,
        format!("letters-grid-{}", family.name),
        Element::Many(Many {
            count: letters_rc.len(),
            wide: Some(42.0),
            tall: 40.0,
            is_a_table: false,
            made: Rc::new(move |place| {
                let Some(letter) = letters_rc.get(place) else {
                    return Element::Spread;
                };
                let is_selected = place == selected;
                let char_shared: SharedText = SharedText::from(letter.ch.to_string());
                let family_name = Arc::clone(&family_arc);
                let file = file_arc.clone();
                let label = sentence_case_unicode_name(&letter.name);

                let cell = Element::Drawn(Drawn {
                    wide: Some(42.0),
                    tall: 40.0,
                    draw: Rc::new(move |rect, on| {
                        let behind = if is_selected {
                            mixed(on.wear.ground, on.wear.accent, 0.2)
                        } else {
                            on.wear.raised
                        };

                        if is_selected {
                            on.fill(rect, behind, on.of(7.0));
                        }

                        if can_draw {
                            on.shapes.push(Shape::Sample(Box::new(Sample {
                                rect,
                                text: char_shared.clone(),
                                family: Arc::clone(&family_name),
                                pixels: 21.0,
                                weight: 400,
                                is_slanted: false,
                                axes: Arc::default(),
                                features: Arc::default(),
                                file: file.clone(),
                                tint: Tint::solid(if is_selected {
                                    on.wear.accent_ink
                                } else {
                                    on.wear.text
                                }),
                                behind,
                                centred: true,
                            })));
                        }
                    }),
                });

                Element::from(Area {
                    key: format!("letter-cell-{place}"),
                    ground: Ground::Clear,
                    wide: Wide::Stretched,
                    least: 40.0,
                    around: (0.0, 0.0),
                    is_chosen: is_selected,
                    is_from_the_top: false,
                    means: Some(Message::SelectLetter(place)),
                    menu: None,
                    told: Some(format!("{label} (U+{:04X})", letter.code)),
                    inner: cell.called(label),
                })
            }),
            picks: None,
            naming: None,
            named: None,
        }),
    );

    Element::around(
        12.0,
        12.0,
        Element::Several(Way::Flush, vec![top_row, Element::gap(12.0), grid]),
    )
}

fn about_tab(app: &FontsApp, family: &Family) -> Element<Message> {
    let mut fact_rows: Vec<Element<Message>> = Vec::new();
    let add_fact = |rows: &mut Vec<Element<Message>>, label: &str, value: String| {
        rows.push(Element::from(Area {
            key: format!("fact-{label}"),
            ground: Ground::Clear,
            wide: Wide::Stretched,
            least: 34.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: Element::Several(
                Way::Joined,
                vec![
                    Element::from(Area {
                        key: format!("fact-label-{label}"),
                        ground: Ground::Clear,
                        wide: Wide::Fixed(116.0),
                        least: 24.0,
                        around: (0.0, 0.0),
                        is_chosen: false,
                        is_from_the_top: false,
                        means: None,
                        menu: None,
                        told: None,
                        inner: Element::Text(Text {
                            text: label.to_owned(),
                            size: Size::Small,
                            tone: Tone::Faint,
                            is_bold: false,
                        }),
                    }),
                    Element::text(value),
                ],
            ),
        }));
    };

    if let Some(designer) = &family.about.designer
        && !designer.trim().is_empty()
    {
        add_fact(
            &mut fact_rows,
            words::made_by(),
            sanitize_text(designer, MAX_DISPLAY_CHARS),
        );
    } else if let Some(maker) = &family.about.manufacturer
        && !maker.trim().is_empty()
    {
        add_fact(
            &mut fact_rows,
            words::made_by(),
            sanitize_text(maker, MAX_DISPLAY_CHARS),
        );
    }

    if let Some(version) = &family.about.version
        && !version.trim().is_empty()
    {
        add_fact(
            &mut fact_rows,
            words::version(),
            sanitize_text(version, MAX_DISPLAY_CHARS),
        );
    }

    let installed_for = match family.origin {
        Origin::System => words::everyone().to_owned(),

        Origin::User => {
            if let Some(first) = family.styles.first()
                && let Ok(timestamp) = Timestamp::from_second(first.modified_sec)
            {
                let date = Dates::default()
                    .date_in_short(timestamp.to_zoned_datetime(TimeZone::system()).date());

                words::only_me_since(date)
            } else {
                words::only_me().to_owned()
            }
        }
    };

    add_fact(&mut fact_rows, words::installed_for(), installed_for);

    if let Some(first) = family.styles.first() {
        let name = first
            .path
            .file_name()
            .and_then(|file_name| file_name.to_str())
            .unwrap_or("font");
        let file_info = format!(
            "{}, {}",
            sanitize_text(name, MAX_DISPLAY_CHARS),
            sized(first.file_size)
        );

        add_fact(&mut fact_rows, words::file(), file_info);
    }

    if !family.scripts.is_empty() {
        let script_list: String = family
            .scripts
            .iter()
            .map(|script| script.name())
            .collect::<Vec<_>>()
            .join(", ");

        add_fact(&mut fact_rows, words::scripts(), script_list);
    }

    if let Some(url) = family
        .about
        .designer_url
        .as_deref()
        .or(family.about.vendor_url.as_deref())
        .and_then(safe_http_url)
    {
        fact_rows.push(Element::gap(6.0));
        fact_rows.push(
            Element::link(words::open_designer_site(), Message::OpenUrl(url.clone()))
                .linked_to(url),
        );
    }

    let mut right_parts: Vec<Element<Message>> = Vec::new();
    let licence_title = family.about.known_licence.map_or_else(
        || words::license_unknown().to_owned(),
        |licence| licence.label().to_owned(),
    );

    right_parts.push(Element::Text(Text {
        text: licence_title,
        size: Size::Plain,
        tone: Tone::Plain,
        is_bold: true,
    }));

    if let Some(known) = family.about.known_licence {
        right_parts.push(Element::gap(4.0));
        right_parts.push(Element::prose(
            FontsApp::licence_summary(known),
            Tone::Faint,
        ));
    } else if let Some(text) = &family.about.licence_text
        && !text.trim().is_empty()
    {
        right_parts.push(Element::gap(4.0));
        right_parts.push(Element::prose(sanitize_text(text, 160), Tone::Faint));
    }

    let licence_url = family.about.licence_url.as_deref().and_then(safe_http_url);
    let has_full_licence = family
        .about
        .licence_text
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty())
        || licence_url.is_some();

    if has_full_licence {
        right_parts.push(Element::gap(8.0));

        let link = Element::link(
            words::read_the_license(),
            Message::OpenLicence(family.name.clone()),
        );

        right_parts.push(match licence_url {
            Some(url) => link.linked_to(url),
            None => link,
        });
    }

    right_parts.push(Element::gap(14.0));

    let is_protected = app.is_protected_family(family);
    let is_other_rule = family.off == vde_faces::Off::ByOtherRule;

    let about_toggle = if is_other_rule {
        words::turned_off_by_other()
    } else if is_protected {
        words::cannot_disable_interface()
    } else {
        words::available_in_apps_about()
    };
    let switch = Element::setting(
        words::available_in_apps(),
        about_toggle,
        Setting::Switch {
            is_on: !family.is_disabled(),
            turned: Message::ToggleAvailable(family.name.clone()),
        },
        None,
    );

    right_parts.push(if is_protected || is_other_rule {
        switch.off()
    } else {
        switch
    });

    let left_column = Element::from(Area {
        key: "about-left".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 0.0,
        around: (12.0, 10.0),
        is_chosen: false,
        is_from_the_top: true,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(Way::Flush, fact_rows),
    });
    let right_column = Element::from(Area {
        key: "about-right".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 0.0,
        around: (14.0, 12.0),
        is_chosen: false,
        is_from_the_top: true,
        means: None,
        menu: None,
        told: None,
        inner: Element::Several(Way::Flush, right_parts),
    });

    Element::Several(
        Way::Joined,
        vec![left_column, vertical_hairline(), right_column],
    )
}

fn empty_state(app: &FontsApp) -> Element<Message> {
    let query = sanitize_text(app.filters.query.trim(), 60);
    let subtitle = if !query.is_empty() {
        match app.filters.kind {
            Some(kind) => words::no_kind_font_called(kind.label().to_lowercase(), query),
            None => words::no_font_called(query),
        }
    } else {
        words::no_fonts_match_filters().to_owned()
    };
    let mut parts = vec![Element::Hollow(
        Icon::Font,
        words::no_results().to_owned(),
        subtitle,
    )];

    if app.filters.kind.is_some() {
        parts.push(Element::gap(12.0));
        parts.push(Element::middle(Element::button(
            words::show_all_kinds(),
            Message::ShowAllKinds,
        )));
    } else if !app.filters.is_empty() {
        parts.push(Element::gap(12.0));
        parts.push(Element::middle(Element::button(
            words::clear_filters(),
            Message::ClearFilters,
        )));
    }

    Element::scrolled(
        "empty-room",
        Element::middle(Element::Several(Way::Flush, parts)),
    )
}

fn footer(app: &FontsApp) -> Element<Message> {
    let text = if app.is_loading && app.families.is_empty() {
        words::loading_fonts().to_owned()
    } else if !app.filtered.missing.is_empty() {
        let have = app.filtered.matching.len() as u64;
        let total = (app.filtered.matching.len() + app.filtered.missing.len()) as u64;

        words::footer_matching(have, total)
    } else if app.disabled_count > 0 {
        words::footer_with_off(app.families.len() as u64, app.disabled_count as u64)
    } else {
        words::footer_all(app.families.len() as u64)
    };

    Element::from(Area {
        key: "footer".to_owned(),
        ground: Ground::Foot,
        wide: Wide::Stretched,
        least: FOOTER_HEIGHT,
        around: (12.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Text(Text {
            text,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    })
}

fn sample_drawn(spec: SampleSpec<'_>) -> Element<Message> {
    let text_shared = SharedText::from(spec.text.to_owned());
    let family_arc: Arc<str> = Arc::from(spec.family.name.as_str());
    let file_arc = family_file_for_drawing(spec.family);
    let unavailable = words::preview_unavailable().to_owned();
    let height = spec.height;
    let pixels = spec.pixels;
    let weight = spec.weight;
    let is_slanted = spec.is_slanted;
    let axes = spec.axes;
    let features = spec.features;
    let centred = spec.centred;
    let on_raised = spec.on_raised;
    let can_draw = spec.can_draw;

    Element::Drawn(Drawn {
        wide: None,
        tall: height,
        draw: Rc::new(move |rect, on| {
            let behind = if on_raised {
                on.wear.raised
            } else {
                on.wear.ground
            };

            if !can_draw {
                on.left(rect, &unavailable, Ink::of(on.wear.faint, behind));
                return;
            }

            let outer = on.clip;
            let clipped = outer.map_or(rect, |clip| clip.shared_with(&rect));

            on.clip_to(Some(clipped));
            on.shapes.push(Shape::Sample(Box::new(Sample {
                rect,
                text: text_shared.clone(),
                family: Arc::clone(&family_arc),
                pixels,
                weight,
                is_slanted,
                axes: Arc::clone(&axes),
                features: Arc::clone(&features),
                file: file_arc.clone(),
                tint: Tint::solid(on.wear.text),
                behind,
                centred,
            })));
            on.clip_to(outer);
        }),
    })
}

fn family_file_for_drawing(family: &Family) -> Option<FontFile> {
    family
        .styles
        .first()
        .filter(|style| style.path.is_file())
        .map(|style| FontFile {
            path: Arc::from(style.path.as_path()),
            index: style.index,
            size: style.file_size,
            modified_sec: style.modified_sec,
        })
}

fn effective_sample(app: &FontsApp) -> String {
    if app.kept.sample.trim().is_empty() {
        words::default_sample().to_owned()
    } else {
        app.kept.sample.clone()
    }
}

fn family_meta(family: &Family) -> String {
    let mut parts = vec![family.kind.label().to_owned()];

    if family.is_variable {
        parts.push(words::variable().to_owned());
    } else {
        parts.push(words::style_count(family.style_count() as u64));
    }

    let extra_scripts: Vec<&str> = family
        .scripts
        .iter()
        .filter(|script| **script != vde_faces::Script::Latin)
        .map(|script| script.name())
        .collect();

    if !extra_scripts.is_empty() {
        let mut all_scripts: Vec<&str> =
            family.scripts.iter().map(|script| script.name()).collect();

        all_scripts.truncate(6);
        parts.push(all_scripts.join(", "));
    }

    if family.is_disabled() {
        parts.push(words::turned_off().to_owned());
    }

    parts.join(" · ")
}

fn selected_style_weight_slant(app: &FontsApp, family: &Family) -> (u16, bool) {
    if let Some(index) = app.active_style_index
        && let Some(style) = family.styles.get(index)
    {
        return (style.weight, style.slant != Slant::Normal);
    }

    (400, false)
}

fn unicode_block_label(ch: char) -> &'static str {
    let codepoint = ch as u32;

    match codepoint {
        0x0000..=0x007F => "Basic Latin",
        0x0080..=0x00FF => "Latin-1 Supplement",
        0x0100..=0x017F => "Latin Extended-A",
        0x0180..=0x024F => "Latin Extended-B",
        0x0370..=0x03FF => "Greek and Coptic",
        0x0400..=0x04FF => "Cyrillic",
        0x0600..=0x06FF => "Arabic",
        0x0900..=0x097F => "Devanagari",
        0x3040..=0x309F => "Hiragana",
        0x30A0..=0x30FF => "Katakana",
        0x4E00..=0x9FFF => "CJK Unified Ideographs",
        _ => "Unicode",
    }
}
