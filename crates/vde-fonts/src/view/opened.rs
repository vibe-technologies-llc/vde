use std::{rc::Rc, sync::Arc};

use jiff::{Timestamp, tz::TimeZone};
use vde_dates::Dates;
use vde_faces::{EmbeddingLevel, Family, KnownLicence, NamedStyle, Off, Origin, Slant};
use vde_toolkit::{
    Area, Choice, Drawn, Element, Ground, Room as Padding, Setting, Text, Tone, Way, Wide,
    widgets::{Icon, Ink, Number, Size, mixed},
};

use super::{
    Lettering, Room, TABS, View, card_of, drawn, effective_sample, letters, split_missing_pieces,
    style_count_label,
};
use crate::{
    app::{FontsApp, Message},
    filter::{MAX_DISPLAY_CHARS, safe_http_url, sanitize_text},
    kept::Tab,
    menu, words,
};

struct StyleItem {
    label: String,
    weight: u16,
    is_slanted: bool,
    axes: Arc<[([u8; 4], f32)]>,
    index: usize,
    is_named: bool,
}

pub fn card(app: &FontsApp, family: &Family, room: Room) -> View {
    let display_name = sanitize_text(&family.name, MAX_DISPLAY_CHARS);
    let is_pinned = app.kept.pinned.as_deref() == Some(family.name.as_str());
    let pin_msg = if is_pinned {
        Message::Unpin
    } else {
        Message::Pin(family.name.clone())
    };
    let pin_label = if is_pinned {
        words::unpin()
    } else {
        words::pin_to_top()
    };

    let pin_button = Area {
        key: format!("opened-pin-{}", family.name),
        ground: Ground::Clear,
        wide: Wide::Fixed(22.0),
        least: 22.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(pin_msg),
        menu: None,
        told: Some(pin_label.to_owned()),
        inner: drawn(22.0, move |rect, on| {
            let ink = if is_pinned {
                on.wear.accent_ink
            } else {
                on.wear.faint
            };

            on.icon_within(rect, 14.0, Icon::Pin, ink, on.wear.raised);
        }),
    };
    let collapse_button = Area {
        key: format!("opened-collapse-{}", family.name),
        ground: Ground::Clear,
        wide: Wide::Fixed(22.0),
        least: 22.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: Some(Message::ToggleOpen(family.name.clone())),
        menu: None,
        told: Some(words::collapse().to_owned()),
        inner: drawn(22.0, |rect, on| {
            on.icon_within(rect, 13.0, Icon::Up, on.wear.faint, on.wear.raised);
        }),
    };

    let header = Area {
        key: format!("opened-head-{}", family.name),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 22.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: Some(app.line_menu(family)),
        told: None,
        inner: Element::apart(
            10,
            vec![
                Element::Text(Text {
                    text: display_name,
                    size: Size::Plain,
                    tone: Tone::Plain,
                    is_bold: true,
                }),
                pin_button.into(),
                Element::Spread,
                Element::Text(Text {
                    text: style_count_label(family),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
                collapse_button.into(),
            ],
        ),
    };

    let sample_pixels = (app.kept.size + 6) as f32;
    let sample_height = (sample_pixels * 1.42).ceil().max(54.0);
    let sample_text = effective_sample(app);
    let (weight, is_slanted) = selected_style_weight_slant(app, family);

    let lettering = Lettering {
        weight,
        is_slanted,
        axes: app.current_axes_slice(),
        features: app.current_features_slice(),
        ..Lettering::of(family, sample_pixels)
    };
    let can_draw = app.can_draw_family(family);
    let is_off = family.is_disabled();
    let pieces =
        (!family.covers_text(&sample_text)).then(|| split_missing_pieces(family, &sample_text));
    let shaper = Rc::clone(&app.shaper);

    let preview = drawn(sample_height, move |rect, on| {
        let behind = on.wear.raised;
        let ink = if is_off {
            mixed(behind, on.wear.text, 0.5)
        } else {
            on.wear.text
        };

        if !can_draw {
            on.left(
                rect,
                words::preview_unavailable(),
                Ink::of(on.wear.faint, behind),
            );
        } else if let Some(pieces) = &pieces {
            lettering.write_with_boxes(pieces, rect, (ink, behind), &shaper, on);
        } else {
            lettering.write(sample_text.as_str(), rect, (ink, behind), on);
        }
    });

    let tabs = Area {
        key: TABS.to_owned(),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: 34.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner: Element::Segmented(
            vec![
                Choice {
                    text: words::tab_styles().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::Styles),
                },
                Choice {
                    text: words::tab_letters().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::Letters),
                },
                Choice {
                    text: words::tab_features().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::Features),
                },
                Choice {
                    text: words::tab_details().to_owned(),
                    tone: Tone::Plain,
                    means: Message::SelectTab(Tab::Details),
                },
            ],
            Some(app.kept.tab.index()),
        ),
    };

    let tab_body = match app.kept.tab {
        Tab::Styles => styles_tab(app, family, room),
        Tab::Letters => letters::tab(app, family),
        Tab::Features => features_tab(app, family, room),
        Tab::Details => details_tab(app, family),
    };

    let inner = Element::with_room(
        Padding {
            before: 12.0,
            after: 12.0,
            above: 10.0,
            below: 14.0,
        },
        Element::Several(
            Way::Flush,
            vec![header.into(), preview, tabs.into(), tab_body],
        ),
    );

    let card_area = Element::from(Area {
        key: card_of(&family.name),
        ground: Ground::Card,
        wide: Wide::Stretched,
        least: 0.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: None,
        menu: None,
        told: None,
        inner,
    });

    Element::with_room(
        Padding {
            before: 0.0,
            after: 0.0,
            above: 4.0,
            below: 4.0,
        },
        Element::gliding(format!("opened-{}", family.name), card_area),
    )
}

fn styles_tab(app: &FontsApp, family: &Family, room: Room) -> View {
    let has_axes = !family.axes.is_empty();
    let axes_col = has_axes.then(|| build_axes_column(app, family));
    let styles_col = build_styles_column(app, family);

    let content = match (axes_col, styles_col) {
        (Some(axes), Some(styles)) if !room.is_narrow => Element::Several(
            Way::Joined,
            vec![
                Area {
                    key: "styles-axes".to_owned(),
                    wide: Wide::Stretched,
                    is_from_the_top: true,
                    ..Area::of("styles-axes", axes)
                }
                .into(),
                Element::blank(36.0, 1.0),
                Area {
                    key: "styles-named".to_owned(),
                    wide: Wide::Stretched,
                    is_from_the_top: true,
                    ..Area::of("styles-named", styles)
                }
                .into(),
            ],
        ),

        (Some(axes), Some(styles)) => {
            Element::Several(Way::Flush, vec![axes, Element::gap(8.0), styles])
        }

        (Some(axes), None) => axes,
        (None, Some(styles)) => styles,
        (None, None) => Element::toned(words::no_axes_or_features(), Tone::Faint),
    };

    Element::with_room(
        Padding {
            above: 10.0,
            ..Padding::default()
        },
        content,
    )
}

fn build_axes_column(app: &FontsApp, family: &Family) -> View {
    let mut rows: Vec<View> = Vec::new();
    let hidden_count = family.axes.iter().filter(|axis| axis.is_hidden).count();

    for axis in &family.axes {
        if axis.is_hidden && !app.show_all_axes {
            continue;
        }

        let tag = axis.tag;
        let value = app.axis_values.get(&tag).copied().unwrap_or(axis.default);
        let axis_name = sanitize_text(&axis.name, 40);
        let is_binary = axis.min.abs() < 0.001 && (axis.max - 1.0).abs() < 0.001;

        let row = if is_binary {
            let is_on = value >= 0.5;
            let next = if is_on { 0.0 } else { 1.0 };

            Element::switch(axis_name, is_on, Message::SetAxis(tag, next))
        } else {
            let step = if (axis.max - axis.min) <= 10.0 {
                0.1
            } else {
                1.0
            };

            Element::setting(
                axis_name,
                "",
                Setting::Slider {
                    of: family.name.clone(),
                    number: Number {
                        value: f64::from(value),
                        least: f64::from(axis.min),
                        most: f64::from(axis.max),
                        step,
                        unit: "",
                        is_whole: step >= 1.0,
                        is_slid: true,
                        is_said_at_the_end: false,
                    },
                    slid: Rc::new(move |next_value| Message::SetAxis(tag, next_value)),
                },
                None,
            )
        };

        rows.push(
            Area {
                key: format!("axis-row-{}", axis.tag_str()),
                least: 34.0 * app.text_share(),
                ..Area::of(format!("axis-row-{}", axis.tag_str()), row)
            }
            .into(),
        );
    }

    if hidden_count > 0 {
        let toggle_text = if app.show_all_axes {
            words::fewer_axes().to_owned()
        } else {
            words::more_axes(hidden_count as u64)
        };

        rows.push(Element::gap(4.0));
        rows.push(Element::link(toggle_text, Message::ToggleMoreAxes));
    }

    let reset_icon = Element::Drawn(Drawn {
        wide: Some(15.0),
        tall: 15.0,
        draw: Rc::new(|rect, on| {
            on.icon_within(rect, 15.0, Icon::TurnBack, on.wear.faint, on.wear.raised);
        }),
    });
    let reset_row = Area {
        key: "axes-reset".to_owned(),
        ground: Ground::Clear,
        wide: Wide::Snug,
        least: 30.0,
        around: (0.0, 0.0),
        is_chosen: false,
        is_from_the_top: false,
        means: app.axes_are_modified().then_some(Message::ResetAxes),
        menu: None,
        told: None,
        inner: Element::apart(8, vec![reset_icon, Element::text(words::reset())]),
    };

    rows.push(Element::with_room(
        Padding {
            above: 4.0,
            ..Padding::default()
        },
        reset_row.into(),
    ));

    Element::Several(Way::Flush, rows)
}

fn build_styles_column(app: &FontsApp, family: &Family) -> Option<View> {
    let (upright, italic) = collect_style_columns(family);

    if upright.is_empty() && italic.is_empty() {
        return None;
    }

    let build_col = |items: Vec<StyleItem>, side: &str| -> View {
        let rows: Vec<View> = items
            .into_iter()
            .map(|item| style_row(app, family, item))
            .collect();

        Area {
            key: format!("styles-col-{side}"),
            wide: Wide::Stretched,
            is_from_the_top: true,
            ..Area::of(
                format!("styles-col-{side}"),
                Element::Several(Way::Flush, rows),
            )
        }
        .into()
    };

    if italic.is_empty() {
        return Some(build_col(upright, "upright"));
    }

    if upright.is_empty() {
        return Some(build_col(italic, "italic"));
    }

    Some(Element::Several(
        Way::Joined,
        vec![
            build_col(upright, "upright"),
            Element::blank(8.0, 1.0),
            build_col(italic, "italic"),
        ],
    ))
}

fn collect_style_columns(family: &Family) -> (Vec<StyleItem>, Vec<StyleItem>) {
    let mut upright = Vec::new();
    let mut italic = Vec::new();

    if !family.named_styles.is_empty() {
        for (index, style) in family.named_styles.iter().enumerate() {
            let is_slanted = is_named_style_italic(style);
            let weight = style
                .coordinates
                .iter()
                .find(|(tag, _)| tag == b"wght")
                .map_or(400, |(_, value)| value.round().clamp(100.0, 1000.0) as u16);

            let item = StyleItem {
                label: sanitize_text(&style.name, 40),
                weight,
                is_slanted,
                axes: Arc::from(style.coordinates.clone()),
                index,
                is_named: true,
            };

            if is_slanted {
                italic.push(item);
            } else {
                upright.push(item);
            }
        }
    } else if !family.styles.is_empty() {
        for (index, style) in family.styles.iter().enumerate() {
            let is_slanted = style.slant != Slant::Normal;
            let item = StyleItem {
                label: sanitize_text(&style.subfamily, 40),
                weight: style.weight,
                is_slanted,
                axes: Arc::default(),
                index,
                is_named: false,
            };

            if is_slanted {
                italic.push(item);
            } else {
                upright.push(item);
            }
        }
    }

    (upright, italic)
}

fn is_named_style_italic(style: &NamedStyle) -> bool {
    let lower = style.name.to_lowercase();

    lower.contains("italic")
        || lower.contains("oblique")
        || style.coordinates.iter().any(|(tag, value)| {
            (tag == b"ital" && *value > 0.5) || (tag == b"slnt" && value.abs() > 0.5)
        })
}

fn style_row(app: &FontsApp, family: &Family, item: StyleItem) -> View {
    let is_chosen = app.active_style_index == Some(item.index);
    let can_draw = app.can_draw_family(family);
    let label = item.label.clone();
    let lettering = Lettering {
        weight: item.weight,
        is_slanted: item.is_slanted,
        axes: item.axes,
        ..Lettering::of(family, 16.0)
    };
    let height = 31.0 * app.text_share();

    let inner = drawn(height, move |rect, on| {
        let (ink, behind) = if is_chosen {
            (
                on.wear.accent_ink,
                mixed(on.wear.raised, on.wear.accent, 0.19),
            )
        } else {
            (on.wear.text, on.wear.raised)
        };

        if can_draw {
            lettering.write(label.as_str(), rect, (ink, behind), on);
        } else {
            on.left(rect, &label, Ink::of(ink, behind));
        }
    });

    let means = if item.is_named {
        Message::ApplyNamedStyle(item.index)
    } else {
        Message::SelectStaticStyle(item.index)
    };

    Area {
        key: format!("style-item-{}-{}", item.is_named, item.index),
        ground: Ground::Clear,
        wide: Wide::Stretched,
        least: height,
        around: (10.0, 0.0),
        is_chosen,
        is_from_the_top: false,
        means: Some(means),
        menu: None,
        told: None,
        inner,
    }
    .into()
}

fn features_tab(app: &FontsApp, family: &Family, room: Room) -> View {
    if family.features.is_empty() {
        return Element::with_room(
            Padding {
                above: 12.0,
                ..Padding::default()
            },
            Element::toned(words::no_features(), Tone::Faint),
        );
    }

    let name_wide = if room.is_narrow { 120.0 } else { 170.0 };
    let before_wide = if room.is_narrow { 76.0 } else { 110.0 };
    let can_draw = app.can_draw_family(family);
    let mut rows = Vec::with_capacity(family.features.len());

    for feature in &family.features {
        let tag = feature.tag;
        let is_on = app.active_features.get(&tag).copied().unwrap_or(false);
        let demo = feature_demo_text(tag);
        let name_area = Area {
            key: format!("feat-name-{}", feature.tag_str()),
            wide: Wide::Fixed(name_wide),
            least: 36.0,
            ..Area::of(
                format!("feat-name-{}", feature.tag_str()),
                Element::text(sanitize_text(&feature.name, 40)),
            )
        };

        let with = |value: u16| Lettering {
            features: Arc::from([(tag, value)]),
            ..Lettering::of(family, 20.0)
        };
        let before = feature_sample(with(0), demo, Some(before_wide), can_draw);
        let arrow = Element::Drawn(Drawn {
            wide: Some(13.0),
            tall: 36.0,
            draw: Rc::new(|rect, on| {
                on.icon_within(rect, 13.0, Icon::Arrow, on.wear.faint, on.wear.raised);
            }),
        });
        let after = feature_sample(with(1), demo, None, can_draw);
        let switch = Area {
            key: format!("feat-switch-{}", feature.tag_str()),
            wide: Wide::Fixed(42.0),
            least: 36.0,
            ..Area::of(
                format!("feat-switch-{}", feature.tag_str()),
                Element::switch("", is_on, Message::ToggleFeature(tag)),
            )
        };

        rows.push(
            Area {
                key: format!("feat-row-{}", feature.tag_str()),
                least: 36.0 * app.text_share(),
                ..Area::of(
                    format!("feat-row-{}", feature.tag_str()),
                    Element::apart(
                        16,
                        vec![name_area.into(), before, arrow, after, switch.into()],
                    ),
                )
            }
            .into(),
        );
    }

    Element::with_room(
        Padding {
            above: 8.0,
            ..Padding::default()
        },
        Element::Several(Way::Flush, rows),
    )
}

fn feature_sample(
    lettering: Lettering,
    text: &'static str,
    wide: Option<f32>,
    can_draw: bool,
) -> View {
    let is_after = lettering.features.iter().any(|(_, value)| *value > 0);

    Element::Drawn(Drawn {
        wide,
        tall: 36.0,
        draw: Rc::new(move |rect, on| {
            let behind = on.wear.raised;
            let ink = if is_after {
                on.wear.text
            } else {
                on.wear.faint
            };

            if can_draw {
                lettering.write(text, rect, (ink, behind), on);
            } else {
                on.left(rect, text, Ink::of(ink, behind));
            }
        }),
    })
}

fn feature_demo_text(tag: [u8; 4]) -> &'static str {
    match &tag {
        b"frac" | b"afrc" => "1/2 3/4",
        b"zero" => "2070",
        b"ss01" => "4 6 9",
        b"ss02" => "Il1 O0",
        b"case" => "(A) → B",
        b"sups" => "x2 + y3",
        b"subs" | b"sinf" => "H2O CO2",
        b"smcp" | b"c2sc" | b"pcap" => "Harbour 1894",
        b"onum" | b"lnum" | b"tnum" | b"pnum" => "0123456789",
        b"liga" | b"dlig" | b"hlig" | b"clig" => "fi fl ff ->",
        b"calt" => "-> != == <=",
        b"ordn" => "1st 2nd 3rd",
        b"swsh" | b"cswh" => "Quill & Star",
        _ => "AaBb 0123",
    }
}

fn details_tab(app: &FontsApp, family: &Family) -> View {
    let mut rows: Vec<View> = Vec::new();
    let share = app.text_share();

    let add_row = |rows: &mut Vec<View>, key: &str, label: &str, value: View| {
        let name_col = Area {
            key: format!("detail-label-{key}"),
            wide: Wide::Fixed(120.0),
            least: 32.0 * share,
            ..Area::of(
                format!("detail-label-{key}"),
                Element::toned(label, Tone::Faint),
            )
        };

        rows.push(
            Area {
                key: format!("detail-row-{key}"),
                least: 32.0 * share,
                ..Area::of(
                    format!("detail-row-{key}"),
                    Element::apart(12, vec![name_col.into(), value]),
                )
            }
            .into(),
        );
    };

    let designer = family
        .about
        .designer
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            family
                .about
                .manufacturer
                .as_deref()
                .filter(|text| !text.trim().is_empty())
        });
    let designer_url = family
        .about
        .designer_url
        .as_deref()
        .or(family.about.vendor_url.as_deref())
        .and_then(safe_http_url);

    if let Some(designer) = designer {
        let clean = sanitize_text(designer, MAX_DISPLAY_CHARS);
        let value = match &designer_url {
            Some(url) => Element::apart(
                10,
                vec![
                    Element::text(clean),
                    Element::link(words::open_designer_site(), Message::OpenUrl(url.clone()))
                        .linked_to(url.clone()),
                ],
            ),
            None => Element::text(clean),
        };

        add_row(&mut rows, "designer", words::designer(), value);
    }

    if let Some(version) = &family.about.version
        && !version.trim().is_empty()
    {
        let trimmed = version.trim();
        let stripped = trimmed
            .strip_prefix("Version ")
            .or_else(|| trimmed.strip_prefix("version "))
            .unwrap_or(trimmed);

        add_row(
            &mut rows,
            "version",
            words::version(),
            Element::text(sanitize_text(stripped, MAX_DISPLAY_CHARS)),
        );
    }

    let licence_title = family.about.known_licence.map_or_else(
        || words::license_unknown().to_owned(),
        |licence| licence.label().to_owned(),
    );
    let licence_url = family.about.licence_url.as_deref().and_then(safe_http_url);
    let has_full_licence = family
        .about
        .licence_text
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty())
        || licence_url.is_some();

    let licence_value = if has_full_licence {
        let link = Element::link(
            words::read_the_license(),
            Message::OpenLicence(family.name.clone()),
        );
        let link = match licence_url {
            Some(url) => link.linked_to(url),
            None => link,
        };

        Element::apart(10, vec![Element::text(licence_title), link])
    } else {
        Element::text(licence_title)
    };

    add_row(
        &mut rows,
        "license",
        words::license_heading(),
        licence_value,
    );

    if let Some(licence) = family.about.known_licence {
        rows.push(Element::with_room(
            Padding {
                before: 132.0,
                below: 6.0,
                ..Padding::default()
            },
            Element::prose(licence_summary(licence), Tone::Faint),
        ));
    }

    if let Some(embedding) = family.about.embedding {
        let embed_text = match embedding.level {
            EmbeddingLevel::Installable => words::embed_installable(),
            EmbeddingLevel::Editable => words::embed_editable(),
            EmbeddingLevel::PreviewAndPrint => words::embed_preview_print(),
            EmbeddingLevel::Restricted => words::embed_restricted(),
        };

        add_row(
            &mut rows,
            "documents",
            words::in_documents(),
            Element::text(embed_text),
        );
    }

    if !family.scripts.is_empty() {
        let script_list: String = family
            .scripts
            .iter()
            .map(|script| script.name())
            .collect::<Vec<_>>()
            .join(", ");

        add_row(
            &mut rows,
            "languages",
            words::languages(),
            Element::text(script_list),
        );
    }

    if let Some(first) = family.styles.first() {
        let name = first
            .path
            .file_name()
            .and_then(|file_name| file_name.to_str())
            .unwrap_or("font");

        add_row(
            &mut rows,
            "file",
            words::file(),
            Element::text(sanitize_text(name, MAX_DISPLAY_CHARS)),
        );
    }

    let installed_for = if app.can_remove_family(family) {
        Element::apart(
            10,
            vec![
                Element::text(installed_for(family)),
                Element::link(
                    menu::removes(family),
                    Message::AskRemove(family.name.clone()),
                ),
            ],
        )
    } else {
        Element::text(installed_for(family))
    };

    add_row(
        &mut rows,
        "installed",
        words::installed_for(),
        installed_for,
    );

    let (about, can_be_turned) = if family.off == Off::ByOtherRule {
        (words::turned_off_by_other(), false)
    } else if app.is_protected_family(family) {
        (words::cannot_disable_interface(), false)
    } else {
        (words::available_in_apps_about(), true)
    };
    let availability = Element::setting(
        words::available_in_apps(),
        about,
        Setting::Switch {
            is_on: !family.is_disabled(),
            turned: Message::ToggleAvailable(family.name.clone()),
        },
        None,
    );

    rows.push(Element::gap(6.0));
    rows.push(if can_be_turned {
        availability
    } else {
        availability.off()
    });

    Element::with_room(
        Padding {
            above: 6.0,
            ..Padding::default()
        },
        Element::Several(Way::Flush, rows),
    )
}

fn installed_for(family: &Family) -> String {
    let since = family
        .styles
        .first()
        .and_then(|style| Timestamp::from_second(style.modified_sec).ok());

    match (family.origin, since) {
        (Origin::System, _) => words::everyone().to_owned(),
        (Origin::User, None) => words::only_me().to_owned(),

        (Origin::User, Some(since)) => {
            let day = since.to_zoned_datetime(TimeZone::system()).date();

            words::only_me_since(Dates::default().date_in_short(day))
        }
    }
}

fn licence_summary(licence: KnownLicence) -> &'static str {
    match licence {
        KnownLicence::SilOfl11 => words::license_sil_ofl_summary(),
        KnownLicence::Apache2 => words::license_apache_summary(),
        KnownLicence::Mit => words::license_mit_summary(),
        KnownLicence::Ubuntu => words::license_ubuntu_summary(),
        KnownLicence::GplWithFontException => words::license_gpl_summary(),
        KnownLicence::BitstreamVera => words::license_vera_summary(),
    }
}

fn selected_style_weight_slant(app: &FontsApp, family: &Family) -> (u16, bool) {
    if let Some(index) = app.active_style_index {
        if let Some(named) = family.named_styles.get(index) {
            let weight = named
                .coordinates
                .iter()
                .find(|(tag, _)| tag == b"wght")
                .map_or(400, |(_, value)| value.round().clamp(100.0, 1000.0) as u16);

            return (weight, is_named_style_italic(named));
        }

        if let Some(style) = family.styles.get(index) {
            return (style.weight, style.slant != Slant::Normal);
        }
    }

    (400, false)
}
