use vde_toolkit::{
    Element, Room, Slab, SlabGround, Tone,
    config::{Backing, Filling, Stroked},
    page_head::parting,
    widgets::Icon,
};
use vde_words::common;

use crate::{
    drawing::Drawing,
    marks::{Brush, Tool},
    parts::{self, Choice, Word, list, value},
    tools::{self, Group, Rack, Turn},
    words,
};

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
    Upload,
    Usual,
    Leave,
}

#[derive(Clone, Copy, Debug)]
pub struct Offered {
    pub usual: (Icon, &'static str),
    pub copies: bool,
    pub saves: bool,
    pub uploads: bool,
    pub opens_the_editor: bool,
    pub has_words: bool,
}

pub struct Options<M> {
    pub colours: Vec<Element<M>>,
    pub lines: Vec<Vec<Vec<Element<M>>>>,
}

impl<M: Clone + 'static> Options<M> {
    pub fn in_one_row(self) -> Vec<Element<M>> {
        let colours = (!self.colours.is_empty()).then(|| Element::apart(0, self.colours));

        parted(
            colours
                .map(|colours| vec![colours])
                .into_iter()
                .chain(self.lines.into_iter().flatten())
                .collect(),
        )
    }

    pub fn on_a_card(self) -> Element<M> {
        const CORNER: f32 = 10.0;
        const AROUND: f32 = 8.0;
        const ABOVE_THE_COLOURS: f32 = 6.0;

        let above = if self.colours.is_empty() {
            AROUND
        } else {
            ABOVE_THE_COLOURS
        };

        Slab {
            ground: SlabGround::Raised,
            corner: CORNER,
            around: Room {
                before: AROUND,
                after: AROUND,
                above,
                below: AROUND,
            },
            inner: self.within_a_leaf(),
        }
        .into()
    }

    pub fn within_a_leaf(self) -> Element<M> {
        const BESIDE_THE_COLOURS: f32 = 3.0;
        const BETWEEN: f32 = 4.0;

        let colours = (!self.colours.is_empty())
            .then(|| Element::around(BESIDE_THE_COLOURS, 0.0, Element::apart(0, self.colours)));
        let lines = self
            .lines
            .into_iter()
            .map(|groups| Element::apart(2, parted(groups)));
        let mut all = Vec::new();

        for line in colours.into_iter().chain(lines) {
            if !all.is_empty() {
                all.push(Element::blank(1.0, BETWEEN));
            }

            all.push(line);
        }

        Element::stacked(all)
    }
}

fn parted<M: 'static>(groups: Vec<Vec<Element<M>>>) -> Vec<Element<M>> {
    let mut all = Vec::new();

    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !all.is_empty() {
            all.push(parting());
        }

        all.extend(group);
    }

    all
}

pub fn tools<M: From<Act> + Clone + 'static>(
    rack: &Rack,
    drawing: &Drawing,
    with_undo: bool,
) -> Vec<Element<M>> {
    let in_hand = drawing.brush.tool;
    let mut all: Vec<Element<M>> = rack
        .groups(in_hand)
        .iter()
        .map(|group| button_of(group, in_hand))
        .collect();

    if with_undo {
        let board = drawing.board.as_ref();
        let can_undo = board.is_some_and(|board| board.can_undo());
        let can_redo = board.is_some_and(|board| board.can_redo());

        all.extend([
            parts::line_across(),
            parts::tool(
                Icon::Undo,
                (common::undo(), format!("{}\tCtrl+Z", common::undo())),
                (false, false),
                can_undo.then(|| M::from(Act::Undo)),
                None,
            ),
            parts::tool(
                Icon::Redo,
                (common::redo(), format!("{}\tCtrl+Shift+Z", common::redo())),
                (false, false),
                can_redo.then(|| M::from(Act::Redo)),
                None,
            ),
        ]);
    }

    all
}

pub fn place_of_the_tool(rack: &Rack, drawing: &Drawing) -> usize {
    let in_hand = drawing.brush.tool;
    let given = drawing.brush_for_options().tool;
    let groups = rack.groups(in_hand);
    let holds = |tool: Tool| {
        groups
            .iter()
            .position(|group| group.members.contains(&tool))
    };

    holds(given).or_else(|| holds(in_hand)).unwrap_or_default()
}

pub fn answers<M: From<Act> + Clone + 'static>(
    offered: Offered,
    besides: Option<Element<M>>,
) -> Vec<Element<M>> {
    let worded = |icon, text: &'static str, keys: &str, act: Act| {
        let told = format!("{text}\t{keys}");

        if offered.has_words {
            Word {
                told,
                ..Word::of(icon, text, Some(M::from(act)))
            }
            .element()
        } else {
            Word::sign(icon, 16.0, told, Some(M::from(act))).element()
        }
    };
    let copies = offered
        .copies
        .then(|| worded(Icon::Copy, common::copy(), "Ctrl+C", Act::Copy));
    let saves = offered
        .saves
        .then(|| worded(Icon::Save, common::save(), "Ctrl+S", Act::Save));
    let uploads = offered
        .uploads
        .then(|| worded(Icon::Upload, words::upload(), "Ctrl+U", Act::Upload));
    let (icon, usual) = offered.usual;

    copies
        .into_iter()
        .chain(saves)
        .chain(uploads)
        .chain(besides)
        .chain([
            Word {
                menu: Some(list(more(offered.opens_the_editor))),
                ..Word::sign(Icon::More, 18.0, words::more(), None)
            }
            .element(),
            leaving(M::from(Act::Leave)),
            Element::blank(2.0, 1.0),
            parts::main(Some(icon), (usual, "Enter"), Some(M::from(Act::Usual))),
        ])
        .collect()
}

pub fn leaving<M: Clone + 'static>(means: M) -> Element<M> {
    Word::sign(
        Icon::Close,
        15.0,
        format!("{}\tEsc", words::take_nothing()),
        Some(means),
    )
    .element()
}

fn more<M: From<Act>>(opens_the_editor: bool) -> Vec<Choice<M>> {
    let saves = Choice {
        icon: Icon::SaveAs,
        text: words::save_as_more().to_owned(),
        chord: Some("ctrl+shift+s".to_owned()),
        means: M::from(Act::SaveAs),
    };
    let edits = opens_the_editor.then(|| Choice {
        icon: Icon::Edit,
        text: words::open_in_the_editor().to_owned(),
        chord: Some("ctrl+e".to_owned()),
        means: M::from(Act::Edit),
    });

    [saves].into_iter().chain(edits).collect()
}

fn members_of<M: From<Act> + Clone + 'static>(group: &Group) -> Vec<Choice<M>> {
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
        .collect()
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

    parts::tool(
        icon,
        (name, format!("{name}\t{}", key.to_ascii_uppercase())),
        (is_chosen, is_grouped),
        means.map(M::from),
        is_grouped.then(|| list(members_of(group))),
    )
}

fn thicknesses<M: From<Act> + Clone + 'static>(
    brush: &Brush,
    names: [&'static str; 3],
) -> Vec<Element<M>> {
    [
        (Icon::SmallDot, Stroked::Thin),
        (Icon::MiddleDot, Stroked::Medium),
        (Icon::BigDot, Stroked::Thick),
    ]
    .into_iter()
    .zip(names)
    .map(|((icon, stroke), name)| {
        Word {
            is_chosen: brush.thickness == stroke,
            ..Word::sign(
                icon,
                18.0,
                name,
                Some(M::from(Act::Turn(Turn::Stroke(stroke)))),
            )
        }
        .element()
    })
    .collect()
}

fn one_of<M: From<Act> + Clone + 'static, const COUNT: usize>(
    about: &'static str,
    choices: [(&'static str, bool, Turn); COUNT],
) -> Element<M> {
    let chosen = choices
        .iter()
        .find(|(_, is_chosen, _)| *is_chosen)
        .map_or("", |(name, ..)| name);
    let choices = choices
        .map(|(name, is_chosen, turn)| Choice::checked(name, is_chosen, M::from(Act::Turn(turn))))
        .into();

    value((about, about), None, chosen, list(choices))
}

fn line_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Element<M> {
    one_of(
        words::line_style(),
        [(words::solid_line(), false), (words::dashed_line(), true)].map(|(name, is_dashed)| {
            (name, brush.is_dashed == is_dashed, Turn::Line { is_dashed })
        }),
    )
}

fn filling_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Element<M> {
    one_of(
        words::fill(),
        [
            (words::outline(), Filling::Outline),
            (words::filled(), Filling::Filled),
            (words::half_filled(), Filling::Tinted),
        ]
        .map(|(name, filling)| (name, brush.filling == filling, Turn::Filling(filling))),
    )
}

fn corners_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Element<M> {
    one_of(
        words::corners(),
        [
            (words::sharp_corners(), false),
            (words::round_corners(), true),
        ]
        .map(|(name, is_rounded)| {
            (
                name,
                brush.is_rounded == is_rounded,
                Turn::Corners { is_rounded },
            )
        }),
    )
}

fn backing_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Element<M> {
    one_of(
        words::behind_the_text(),
        [
            (words::plain_text(), Backing::None),
            (words::outlined(), Backing::Outline),
            (words::on_a_card(), Backing::Card),
        ]
        .map(|(name, backing)| (name, brush.backing == backing, Turn::Backing(backing))),
    )
}

fn kind_of<M: From<Act> + Clone + 'static>(rack: &Rack, tool: Tool) -> Option<Element<M>> {
    let group = rack
        .groups(tool)
        .into_iter()
        .find(|group| group.shown == tool && group.members.len() > 1)?;
    let (_, name, _) = tools::told(tool);

    Some(value(
        (words::kind(), words::kind()),
        None,
        name,
        list(members_of(&group)),
    ))
}

fn letters_of<M: From<Act> + Clone + 'static>(brush: &Brush) -> Vec<Element<M>> {
    const WIDE: f32 = 24.0;

    let sized =
        |by| tools::stepped(brush.letters, by).map(|to| M::from(Act::Turn(Turn::Letters(to))));

    vec![
        Word::sign(Icon::Minus, 14.0, words::smaller_text(), sized(-1)).element(),
        as_wide_as(WIDE, brush.letters.to_string()),
        Word::sign(Icon::Plus, 14.0, words::larger_text(), sized(1)).element(),
    ]
}

fn as_wide_as<M: Clone + 'static>(wide: f32, text: String) -> Element<M> {
    vde_toolkit::Area {
        wide: vde_toolkit::Wide::Fixed(wide),
        ..vde_toolkit::Area::of(
            "size of the text",
            Element::middle(Element::toned(text, Tone::Plain)),
        )
    }
    .into()
}

pub fn options<M: From<Act> + Clone + 'static>(
    rack: &Rack,
    drawing: &Drawing,
    side: f32,
) -> Option<Options<M>> {
    let brush = drawing.brush_for_options();
    let kind = || kind_of(rack, brush.tool).into_iter().collect::<Vec<_>>();
    let weights = || thicknesses(&brush, [words::thin(), words::medium(), words::thick()]);

    let mut lines: Vec<Vec<Vec<Element<M>>>> = match brush.tool {
        Tool::Select | Tool::Crop => return None,

        Tool::Pixelate | Tool::Blur => {
            let weights = thicknesses(&brush, [words::fine(), words::medium(), words::coarse()]);

            vec![vec![weights, kind()]]
        }

        Tool::Number => vec![vec![weights()]],
        Tool::Highlighter => vec![vec![weights(), kind()]],

        Tool::Pen | Tool::Line | Tool::Arrow => {
            let styles = [line_of(&brush)].into_iter().chain(kind()).collect();

            vec![vec![weights(), styles]]
        }

        Tool::Box => vec![
            vec![
                weights(),
                [line_of(&brush)].into_iter().chain(kind()).collect(),
            ],
            vec![vec![filling_of(&brush), corners_of(&brush)]],
        ],

        Tool::Ellipse => vec![
            vec![
                weights(),
                [line_of(&brush)].into_iter().chain(kind()).collect(),
            ],
            vec![vec![filling_of(&brush)]],
        ],

        Tool::Text => {
            let weight = Word {
                is_chosen: brush.is_bold,
                ..Word::sign(
                    Icon::Bold,
                    16.0,
                    words::bold(),
                    Some(M::from(Act::Turn(Turn::Weight {
                        is_bold: !brush.is_bold,
                    }))),
                )
            };

            vec![vec![
                letters_of(&brush),
                vec![weight.element(), backing_of(&brush)],
            ]]
        }
    };
    let last = if drawing.writing.is_some() {
        Some((
            Icon::Check,
            format!("{}\tEnter", words::done()),
            Act::Written,
        ))
    } else if drawing.has_chosen() {
        Some((
            Icon::Trash,
            format!("{}\tDelete", words::remove()),
            Act::Erase,
        ))
    } else {
        None
    };

    if let (Some(line), Some((icon, told, act))) = (lines.last_mut(), last) {
        line.push(vec![
            Word::sign(icon, 16.0, told, Some(M::from(act))).element(),
        ]);
    }

    let colours = if matches!(brush.tool, Tool::Pixelate | Tool::Blur) {
        Vec::new()
    } else {
        dots(&brush, side)
    };

    Some(Options { colours, lines })
}

fn dots<M: From<Act> + Clone + 'static>(brush: &Brush, side: f32) -> Vec<Element<M>> {
    let own = tools::colours()
        .iter()
        .all(|(colour, _)| *colour != brush.colour)
        .then(|| (brush.colour, String::new()));

    tools::colours()
        .map(|(colour, name)| (colour, name.to_owned()))
        .into_iter()
        .chain(own)
        .map(|(colour, name)| {
            let name = if name.is_empty() {
                let vde_core::Rgb { red, green, blue } = colour;

                format!("#{red:02X}{green:02X}{blue:02X}")
            } else {
                name
            };

            parts::dot(
                (colour, &name),
                side,
                colour == brush.colour,
                M::from(Act::Turn(Turn::Colour(colour))),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vde_toolkit::{Element, config::Pictures, widgets::Icon};

    use super::{Act, Offered, answers, options, tools};
    use crate::{drawing::Drawing, marks::Tool, tools::Rack};

    #[derive(Clone, Debug, PartialEq)]
    struct Done(Act);

    #[derive(Clone, Debug, PartialEq)]
    struct Found {
        key: String,
        means: Option<Done>,
        listed: Vec<String>,
    }

    impl From<Act> for Done {
        fn from(act: Act) -> Self {
            Self(act)
        }
    }

    fn buttons(all: &[Element<Done>]) -> Vec<Found> {
        all.iter()
            .filter_map(|element| {
                let mut element = element;

                while let Element::Told(_, inner)
                | Element::Called(_, inner)
                | Element::Off(inner) = element
                {
                    element = inner;
                }

                match element {
                    Element::Area(area) => Some(Found {
                        key: area.key.clone(),
                        means: area.means.clone(),
                        listed: area
                            .menu
                            .as_ref()
                            .map(|menu| {
                                menu()
                                    .into_iter()
                                    .flatten()
                                    .map(|entry| entry.text)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    }),

                    Element::BarButton(button) => Some(Found {
                        key: button.text.clone(),
                        means: button.means.clone(),
                        listed: Vec::new(),
                    }),

                    _ => None,
                }
            })
            .collect()
    }

    fn of(all: &[Found], key: &str) -> Found {
        all.iter()
            .find(|found| found.key.contains(key))
            .cloned()
            .unwrap_or_else(|| panic!("no {key} in {all:?}"))
    }

    #[test]
    fn the_chosen_button_of_a_group_lists_its_tools_and_a_single_one_is_put_down() {
        let pictures = Pictures::default();
        let rack = Rack::of(&pictures);

        let shown = |tool| buttons(&tools(&rack, &Drawing::by(&pictures, tool), true));

        let boxed = shown(Tool::Box);
        let rectangle = of(&boxed, "tool Rectangle");

        assert_eq!(rectangle.means, None);
        assert_eq!(rectangle.listed, ["Rectangle", "Ellipse"]);
        assert_eq!(
            of(&boxed, "tool Pen").means,
            Some(Done(Act::Use(Tool::Pen)))
        );
        assert_eq!(
            of(&shown(Tool::Text), "tool Text").means,
            Some(Done(Act::Use(Tool::Select)))
        );
    }

    #[test]
    fn what_can_be_done_with_the_area_stands_below_it_in_words_and_the_usual_last() {
        let offered = Offered {
            usual: (Icon::Check, "Save and copy"),
            copies: true,
            saves: true,
            uploads: false,
            opens_the_editor: true,
            has_words: true,
        };
        let all = buttons(&answers(offered, None));

        assert_eq!(of(&all, "More").listed, ["Save as…", "Open in editor"]);
        assert_eq!(all.last().unwrap().means, Some(Done(Act::Usual)));
        assert_eq!(all.first().unwrap().means, Some(Done(Act::Copy)));
        assert!(
            all.iter()
                .all(|button| button.means != Some(Done(Act::Upload)))
        );

        let uploads = buttons(&answers(
            Offered {
                uploads: true,
                ..offered
            },
            None,
        ));

        assert_eq!(of(&uploads, "Upload").means, Some(Done(Act::Upload)));
        assert_eq!(uploads.len(), all.len() + 1);
    }

    #[test]
    fn a_tool_is_offered_what_it_can_be_given() {
        let pictures = Pictures::default();
        let rack = Rack::of(&pictures);

        let shown = |tool| {
            options::<Done>(&rack, &Drawing::by(&pictures, tool), 20.0).map_or((0, 0), |options| {
                let lines = options.lines.iter().flatten().flatten().count();

                (options.colours.len(), lines)
            })
        };

        assert_eq!(shown(Tool::Select), (0, 0));
        assert_eq!(shown(Tool::Crop), (0, 0));
        assert_eq!(shown(Tool::Box), (7, 7));
        assert_eq!(shown(Tool::Ellipse), (7, 6));
        assert_eq!(shown(Tool::Arrow), (7, 5));
        assert_eq!(shown(Tool::Highlighter), (7, 4));
        assert_eq!(shown(Tool::Number), (7, 3));
        assert_eq!(shown(Tool::Blur), (0, 4));
        assert_eq!(shown(Tool::Text), (7, 5));
    }

    #[test]
    fn a_colour_that_is_not_among_the_offered_ones_stands_beside_them() {
        let pictures = Pictures {
            colour: vde_core::Rgb::new(1, 2, 3),
            ..Pictures::default()
        };
        let rack = Rack::of(&pictures);

        let options = options::<Done>(&rack, &Drawing::by(&pictures, Tool::Pen), 20.0).unwrap();

        assert_eq!(options.colours.len(), 8);
    }
}
