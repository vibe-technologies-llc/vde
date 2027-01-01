use std::rc::Rc;

use vde_toolkit::{
    BarButton, Element, Leads, Leaf, Menus, Setting, Tone,
    config::{Backing, Filling, Stroked},
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{
    drawing::Drawing,
    marks::{Brush, Tool},
    tools::{self, Group, Rack, Turn},
    words,
};

pub const PALETTE: &str = "palette";

const BESIDE_A_SEPARATOR: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Use(Tool),
    Turn(Turn),
    Erase,
    Written,
    Undo,
    Redo,
    Copy,
    Save,
    SaveAs,
    Edit,
    Usual,
    Leave,
}

#[derive(Clone, Copy, Debug)]
pub struct Offered {
    pub usual: (Icon, &'static str),
    pub copies: bool,
    pub saves: bool,
    pub opens_the_editor: bool,
    pub is_ready: bool,
}

pub struct Choice<M> {
    pub icon: Icon,
    pub text: String,
    pub chord: Option<String>,
    pub means: M,
}

impl<M> Choice<M> {
    pub fn checked(text: impl Into<String>, is_checked: bool, means: M) -> Self {
        Self {
            icon: if is_checked { Icon::Check } else { Icon::Blank },
            text: text.into(),
            chord: None,
            means,
        }
    }
}

pub fn list<M: Clone + 'static>(choices: Vec<Choice<M>>) -> Menus<M> {
    Rc::new(move || {
        vec![
            choices
                .iter()
                .map(|choice| Entry {
                    means: choice.means.clone(),
                    icon: choice.icon,
                    text: choice.text.clone(),
                    about: String::new(),
                    chords: choice.chord.iter().cloned().collect(),
                    marked: None,
                })
                .collect(),
        ]
    })
}

pub fn separator<M>() -> Element<M> {
    Element::Fence(BESIDE_A_SEPARATOR)
}

pub fn tools<M: From<Act> + Clone + 'static>(
    rack: &Rack,
    drawing: &Drawing,
    offered: Offered,
    besides: Option<Element<M>>,
) -> Element<M> {
    let in_hand = drawing.brush.tool;
    let can = |act: Act| offered.is_ready.then(|| M::from(act));
    let board = drawing.board.as_ref();
    let can_undo = board.is_some_and(|board| board.can_undo());
    let can_redo = board.is_some_and(|board| board.can_redo());

    let mut all: Vec<Element<M>> = rack
        .groups(in_hand)
        .iter()
        .map(|group| button_of(group, in_hand))
        .collect();

    all.extend([
        separator(),
        Element::bar_button(Icon::Undo, can_undo.then(|| M::from(Act::Undo)))
            .told(format!("{}\tCtrl+Z", common::undo())),
        Element::bar_button(Icon::Redo, can_redo.then(|| M::from(Act::Redo)))
            .told(format!("{}\tCtrl+Shift+Z", common::redo())),
        separator(),
    ]);
    all.extend(besides);

    if offered.copies {
        all.push(
            Element::bar_button(Icon::Copy, can(Act::Copy))
                .told(format!("{}\tCtrl+C", common::copy())),
        );
    }

    if offered.saves {
        all.push(
            Element::bar_button(Icon::Save, can(Act::Save))
                .told(format!("{}\tCtrl+S", common::save())),
        );
    }

    let mut more = vec![Choice {
        icon: Icon::SaveAs,
        text: words::save_as_more().to_owned(),
        chord: Some("ctrl+shift+s".to_owned()),
        means: M::from(Act::SaveAs),
    }];

    if offered.opens_the_editor {
        more.push(Choice {
            icon: Icon::Edit,
            text: words::open_in_the_editor().to_owned(),
            chord: Some("ctrl+e".to_owned()),
            means: M::from(Act::Edit),
        });
    }

    let (icon, usual) = offered.usual;

    all.extend([
        Element::BarButton(BarButton {
            icon: Some(Icon::More),
            swatch: None,
            text: String::new(),
            is_chosen: false,
            is_main: false,
            is_small: false,
            leads: Leads::Nowhere,
            means: None,
            menu: offered.is_ready.then(|| list(more)),
        })
        .told(words::more()),
        Element::bar_button(Icon::Close, Some(M::from(Act::Leave)))
            .told(format!("{}\tEsc", common::close())),
        Element::Drawn(vde_toolkit::Drawn {
            wide: Some(2.0),
            tall: 0.0,
            draw: Rc::new(|_, _| {}),
        }),
        Element::BarButton(BarButton {
            icon: Some(icon),
            swatch: None,
            text: usual.to_owned(),
            is_chosen: false,
            is_main: true,
            is_small: false,
            leads: Leads::Nowhere,
            means: can(Act::Usual),
            menu: None,
        })
        .told(format!("{usual}\tEnter")),
    ]);

    Element::Bar(all)
}

fn button_of<M: From<Act> + Clone + 'static>(group: &Group, in_hand: Tool) -> Element<M> {
    let (icon, name, key) = tools::told(group.shown);
    let is_chosen = group.shown == in_hand;
    let is_grouped = group.members.len() > 1;

    let means = match (is_chosen, is_grouped) {
        (false, _) => Some(Act::Use(group.shown)),
        (true, false) => Some(Act::Use(Tool::Select)),
        (true, true) => None,
    };
    let menu = is_grouped.then(|| {
        list(
            group
                .members
                .iter()
                .map(|&tool| {
                    let (_, name, key) = tools::told(tool);

                    Choice {
                        chord: Some(key.to_string()),
                        ..Choice::checked(name, tool == group.shown, M::from(Act::Use(tool)))
                    }
                })
                .collect(),
        )
    });

    Element::BarButton(BarButton {
        icon: Some(icon),
        swatch: None,
        text: String::new(),
        is_chosen,
        is_main: false,
        is_small: false,
        leads: if is_grouped {
            Leads::ToOthers
        } else {
            Leads::Nowhere
        },
        means: means.map(M::from),
        menu,
    })
    .told(format!("{name}\t{}", key.to_ascii_uppercase()))
}

fn small<M>(icon: Icon, is_chosen: bool, means: Option<M>) -> Element<M> {
    Element::BarButton(BarButton {
        icon: Some(icon),
        swatch: None,
        text: String::new(),
        is_chosen,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means,
        menu: None,
    })
}

fn swatch<M>(brush: &Brush, told: &str) -> Element<M> {
    Element::BarButton(BarButton {
        icon: None,
        swatch: Some(brush.colour),
        text: String::new(),
        is_chosen: false,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means: None,
        menu: None,
    })
    .raises(PALETTE)
    .told(told)
}

fn thicknesses<M: From<Act>>(brush: &Brush, names: [&'static str; 3]) -> Vec<Element<M>> {
    [
        (Icon::SmallDot, Stroked::Thin),
        (Icon::MiddleDot, Stroked::Medium),
        (Icon::BigDot, Stroked::Thick),
    ]
    .into_iter()
    .zip(names)
    .map(|((icon, stroke), name)| {
        small(
            icon,
            brush.thickness == stroke,
            Some(M::from(Act::Turn(Turn::Stroke(stroke)))),
        )
        .told(name)
    })
    .collect()
}

fn line_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Element<M> {
    let choices = [(words::solid_line(), false), (words::dashed_line(), true)]
        .map(|(name, is_dashed)| {
            Choice::checked(
                name,
                brush.is_dashed == is_dashed,
                M::from(Act::Turn(Turn::Line { is_dashed })),
            )
        })
        .into();

    Element::BarButton(BarButton {
        icon: Some(if brush.is_dashed {
            Icon::Dashes
        } else {
            Icon::Minus
        }),
        swatch: None,
        text: String::new(),
        is_chosen: false,
        is_main: false,
        is_small: true,
        leads: Leads::Nowhere,
        means: None,
        menu: Some(list(choices)),
    })
    .told(words::line_style())
}

fn shapes_of<M: From<Act>>(brush: &Brush) -> Vec<Element<M>> {
    let mut all: Vec<Element<M>> = [
        (Icon::Maximize, words::outline(), Filling::Outline),
        (Icon::Filled, words::filled(), Filling::Filled),
        (Icon::HalfFilled, words::half_filled(), Filling::Tinted),
    ]
    .into_iter()
    .map(|(icon, name, filling)| {
        small(
            icon,
            brush.filling == filling,
            Some(M::from(Act::Turn(Turn::Filling(filling)))),
        )
        .told(name)
    })
    .collect();

    if brush.tool == Tool::Box {
        all.push(separator());
        all.extend(
            [
                (Icon::SharpCorner, words::sharp_corners(), false),
                (Icon::RoundCorner, words::round_corners(), true),
            ]
            .into_iter()
            .map(|(icon, name, is_rounded)| {
                small(
                    icon,
                    brush.is_rounded == is_rounded,
                    Some(M::from(Act::Turn(Turn::Corners { is_rounded }))),
                )
                .told(name)
            }),
        );
    }

    all
}

fn words_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Vec<Element<M>> {
    let sized =
        |by| tools::stepped(brush.letters, by).map(|to| M::from(Act::Turn(Turn::Letters(to))));
    let backings = [
        (words::plain_text(), Backing::None),
        (words::outlined(), Backing::Outline),
        (words::on_a_card(), Backing::Card),
    ]
    .map(|(name, backing)| {
        Choice::checked(
            name,
            brush.backing == backing,
            M::from(Act::Turn(Turn::Backing(backing))),
        )
    })
    .into();

    vec![
        separator(),
        small(Icon::Minus, false, sized(-1)).told(words::smaller_text()),
        Element::around(
            6.0,
            0.0,
            Element::toned(brush.letters.to_string(), Tone::Plain),
        ),
        small(Icon::Plus, false, sized(1)).told(words::larger_text()),
        separator(),
        small(
            Icon::Bold,
            brush.is_bold,
            Some(M::from(Act::Turn(Turn::Weight {
                is_bold: !brush.is_bold,
            }))),
        )
        .told(words::bold()),
        Element::BarButton(BarButton {
            icon: Some(Icon::Backed),
            swatch: None,
            text: String::new(),
            is_chosen: brush.backing != Backing::None,
            is_main: false,
            is_small: true,
            leads: Leads::Nowhere,
            means: None,
            menu: Some(list(backings)),
        })
        .told(words::behind_the_text()),
    ]
}

pub fn options<M: From<Act> + Clone + 'static>(drawing: &Drawing) -> Option<Element<M>> {
    let brush = drawing.brush_for_options();
    let is_writing = drawing.writing.is_some();

    let mut all: Vec<Element<M>> = match brush.tool {
        Tool::Select | Tool::Crop => return None,

        Tool::Pixelate | Tool::Blur => {
            thicknesses(&brush, [words::fine(), words::medium(), words::coarse()])
        }

        Tool::Number | Tool::Highlighter => vec![swatch(&brush, words::colour_and_thickness())],

        Tool::Pen | Tool::Line | Tool::Arrow => {
            vec![
                swatch(&brush, words::colour_and_thickness()),
                line_of(&brush),
            ]
        }

        Tool::Box | Tool::Ellipse => {
            let mut all = vec![
                swatch(&brush, words::colour_and_thickness()),
                line_of(&brush),
                separator(),
            ];

            all.extend(shapes_of(&brush));
            all
        }

        Tool::Text => {
            let mut all = vec![swatch(&brush, words::colour())];

            all.extend(words_of(&brush));
            all
        }
    };

    if is_writing {
        all.extend([
            separator(),
            small(Icon::Check, false, Some(M::from(Act::Written)))
                .told(format!("{}\tEnter", words::done())),
        ]);
    } else if drawing.has_chosen() {
        all.extend([
            separator(),
            small(Icon::Trash, false, Some(M::from(Act::Erase)))
                .told(format!("{}\tDelete", words::remove())),
        ]);
    }

    Some(Element::Bar(all))
}

pub fn palette<M: From<Act> + Clone + 'static>(drawing: &Drawing) -> Leaf<M> {
    const WIDE: f32 = 262.0;
    const TALLEST: f32 = 130.0;

    let brush = drawing.brush_for_options();
    let colours = tools::colours();

    let mut all = vec![Element::setting(
        "",
        "",
        Setting::Colours {
            chosen: colours.iter().position(|colour| *colour == brush.colour),
            options: colours
                .into_iter()
                .map(|colour| (colour, M::from(Act::Turn(Turn::Colour(colour)))))
                .collect(),
            more: Vec::new(),
        },
        None,
    )];
    let across = match brush.tool {
        Tool::Highlighter => Some(brush.marker()),
        Tool::Number => Some(2.0 * brush.dot()),
        Tool::Text => None,
        _ => Some(brush.width()),
    };

    if let Some(across) = across {
        let mut row = thicknesses(&brush, [words::thin(), words::medium(), words::thick()]);

        row.extend([
            Element::Spread,
            Element::toned(words::pixels(across.round()), Tone::Faint),
        ]);
        all.push(Element::row(row));
    }

    Leaf {
        view: Element::column(all),
        wide: WIDE,
        tallest: TALLEST,
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::{Element, config::Pictures, widgets::Icon};

    use super::{Act, Offered, options, tools};
    use crate::{drawing::Drawing, marks::Tool, tools::Rack};

    #[derive(Clone, Debug, PartialEq)]
    struct Done(Act);

    impl From<Act> for Done {
        fn from(act: Act) -> Self {
            Self(act)
        }
    }

    fn buttons(element: &Element<Done>) -> Vec<(Option<Icon>, Option<Done>, Vec<String>)> {
        let Element::Bar(all) = element else {
            panic!("no bar: {element:?}");
        };

        all.iter()
            .filter_map(|element| {
                let mut element = element;

                while let Element::Told(_, inner) | Element::Raises(_, inner) = element {
                    element = inner;
                }

                let Element::BarButton(button) = element else {
                    return None;
                };
                let listed = button
                    .menu
                    .as_ref()
                    .map(|menu| {
                        menu()
                            .into_iter()
                            .flatten()
                            .map(|entry| entry.text)
                            .collect()
                    })
                    .unwrap_or_default();

                Some((button.icon, button.means.clone(), listed))
            })
            .collect()
    }

    #[test]
    fn the_chosen_button_of_a_group_lists_its_tools_and_a_single_one_is_put_down() {
        let pictures = Pictures::default();
        let rack = Rack::of(&pictures);
        let offered = Offered {
            usual: (Icon::Check, "Save and copy"),
            copies: true,
            saves: true,
            opens_the_editor: true,
            is_ready: true,
        };

        let shown = |tool| buttons(&tools(&rack, &Drawing::by(&pictures, tool), offered, None));
        let of = |all: &[(Option<Icon>, Option<Done>, Vec<String>)], icon| {
            all.iter()
                .find(|(known, ..)| *known == Some(icon))
                .cloned()
                .unwrap()
        };

        let boxed = shown(Tool::Box);
        let (_, means, listed) = of(&boxed, Icon::Maximize);

        assert_eq!(means, None);
        assert_eq!(listed, ["Rectangle", "Ellipse"]);
        assert_eq!(of(&boxed, Icon::Pencil).1, Some(Done(Act::Use(Tool::Pen))));
        assert_eq!(
            of(&shown(Tool::Text), Icon::Letters).1,
            Some(Done(Act::Use(Tool::Select)))
        );
        assert_eq!(of(&boxed, Icon::More).2, ["Save as…", "Open in editor"]);
        assert_eq!(of(&boxed, Icon::Check).1, Some(Done(Act::Usual)));
    }

    #[test]
    fn a_tool_is_offered_what_it_can_be_given() {
        let pictures = Pictures::default();
        let shown = |tool| {
            options::<Done>(&Drawing::by(&pictures, tool))
                .map(|element| buttons(&element))
                .unwrap_or_default()
                .len()
        };

        assert_eq!(shown(Tool::Select), 0);
        assert_eq!(shown(Tool::Crop), 0);
        assert_eq!(shown(Tool::Box), 7);
        assert_eq!(shown(Tool::Ellipse), 5);
        assert_eq!(shown(Tool::Arrow), 2);
        assert_eq!(shown(Tool::Highlighter), 1);
        assert_eq!(shown(Tool::Blur), 3);
        assert_eq!(shown(Tool::Text), 5);
    }
}
