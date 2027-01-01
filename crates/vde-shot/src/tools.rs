use std::thread;

use vde_core::{Rect, Rgb};
use vde_toolkit::{
    config::{Backing, Filling, Marking, Pictures, Settings, Stroked},
    theme::{Accent, Appearance},
    widgets::Icon,
};

use crate::{
    marks::{Brush, Tool},
    screens::Screens,
    words,
};

const GROUPS: [&[Tool]; 8] = [
    &[Tool::Select],
    &[Tool::Crop],
    &[Tool::Pen, Tool::Highlighter],
    &[Tool::Arrow, Tool::Line],
    &[Tool::Box, Tool::Ellipse],
    &[Tool::Text],
    &[Tool::Number],
    &[Tool::Pixelate, Tool::Blur],
];

pub type Keeps = fn(Brush, Vec<Marking>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Colour(Rgb),
    Stroke(Stroked),
    Filling(Filling),
    Corners { is_rounded: bool },
    Line { is_dashed: bool },
    Letters(u32),
    Weight { is_bold: bool },
    Backing(Backing),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub shown: Tool,
    pub members: Vec<Tool>,
}

#[derive(Clone, Debug)]
pub struct Rack {
    offered: Vec<Tool>,
    recent: Vec<Tool>,
}

impl Turn {
    pub fn make(self, brush: &mut Brush) {
        match self {
            Self::Colour(colour) => brush.colour = colour,
            Self::Stroke(stroke) => brush.thickness = stroke,
            Self::Filling(filling) => brush.filling = filling,
            Self::Corners { is_rounded } => brush.is_rounded = is_rounded,
            Self::Line { is_dashed } => brush.is_dashed = is_dashed,
            Self::Letters(letters) => brush.letters = letters,
            Self::Weight { is_bold } => brush.is_bold = is_bold,
            Self::Backing(backing) => brush.backing = backing,
        }
    }
}

impl Rack {
    pub fn of(pictures: &Pictures) -> Self {
        Self {
            offered: [Tool::Select]
                .into_iter()
                .chain(pictures.tools().into_iter().map(Tool::from))
                .collect(),
            recent: pictures.recent.iter().copied().map(Tool::from).collect(),
        }
    }

    #[must_use]
    pub fn with_the_crop(mut self) -> Self {
        self.offered.push(Tool::Crop);
        self
    }

    pub fn offers(&self, tool: Tool) -> bool {
        self.offered.contains(&tool)
    }

    pub fn groups(&self, in_hand: Tool) -> Vec<Group> {
        let mut groups: Vec<Group> = GROUPS
            .iter()
            .filter_map(|group| {
                let mut members: Vec<Tool> = group
                    .iter()
                    .copied()
                    .filter(|tool| self.offers(*tool))
                    .collect();

                members.sort_by_key(|tool| self.place_of(*tool));

                let shown = members
                    .iter()
                    .copied()
                    .find(|tool| *tool == in_hand)
                    .or_else(|| {
                        self.recent
                            .iter()
                            .copied()
                            .find(|tool| members.contains(tool))
                    })
                    .or_else(|| members.first().copied())?;

                Some(Group { shown, members })
            })
            .collect();

        groups.sort_by_key(|group| {
            group
                .members
                .first()
                .map_or(0, |first| self.place_of(*first))
        });
        groups
    }

    fn place_of(&self, tool: Tool) -> usize {
        match tool {
            Tool::Select => 0,
            Tool::Crop => 1,
            _ => self
                .offered
                .iter()
                .position(|offered| *offered == tool)
                .map_or(usize::MAX, |place| place + 2),
        }
    }

    pub fn used(&mut self, tool: Tool) -> bool {
        let Some(group) = GROUPS
            .iter()
            .find(|group| group.len() > 1 && group.contains(&tool))
        else {
            return false;
        };

        if self.recent.contains(&tool) {
            return false;
        }

        self.recent.retain(|known| !group.contains(known));
        self.recent.push(tool);
        true
    }

    pub fn recent(&self) -> Vec<Marking> {
        self.recent.iter().copied().filter_map(marking_of).collect()
    }
}

impl From<Marking> for Tool {
    fn from(marking: Marking) -> Self {
        match marking {
            Marking::Pen => Self::Pen,
            Marking::Highlighter => Self::Highlighter,
            Marking::Line => Self::Line,
            Marking::Arrow => Self::Arrow,
            Marking::Box => Self::Box,
            Marking::Ellipse => Self::Ellipse,
            Marking::Text => Self::Text,
            Marking::Number => Self::Number,
            Marking::Pixelate => Self::Pixelate,
            Marking::Blur => Self::Blur,
        }
    }
}

const fn marking_of(tool: Tool) -> Option<Marking> {
    match tool {
        Tool::Pen => Some(Marking::Pen),
        Tool::Highlighter => Some(Marking::Highlighter),
        Tool::Line => Some(Marking::Line),
        Tool::Arrow => Some(Marking::Arrow),
        Tool::Box => Some(Marking::Box),
        Tool::Ellipse => Some(Marking::Ellipse),
        Tool::Text => Some(Marking::Text),
        Tool::Number => Some(Marking::Number),
        Tool::Pixelate => Some(Marking::Pixelate),
        Tool::Blur => Some(Marking::Blur),
        Tool::Select | Tool::Crop => None,
    }
}

pub fn told(tool: Tool) -> (Icon, &'static str, char) {
    match tool {
        Tool::Select => (Icon::Pointer, words::tool_select(), 'v'),
        Tool::Crop => (Icon::Crop, words::tool_crop(), 'c'),
        Tool::Pen => (Icon::Pencil, words::tool_pen(), 'p'),
        Tool::Highlighter => (Icon::Marker, words::tool_highlighter(), 'h'),
        Tool::Line => (Icon::Segment, words::tool_line(), 'l'),
        Tool::Arrow => (Icon::Aimed, words::tool_arrow(), 'a'),
        Tool::Box => (Icon::Maximize, words::tool_box(), 'b'),
        Tool::Ellipse => (Icon::Ellipse, words::tool_ellipse(), 'e'),
        Tool::Text => (Icon::Letters, words::tool_text(), 't'),
        Tool::Number => (Icon::Numbered, words::tool_number(), 'n'),
        Tool::Pixelate => (Icon::Checkers, words::tool_pixelate(), 'x'),
        Tool::Blur => (Icon::Drop, words::tool_blur(), 'u'),
    }
}

pub fn stepped(letters: u32, by: isize) -> Option<u32> {
    const SIZES: [u32; 12] = [12, 14, 16, 20, 24, 28, 32, 40, 48, 64, 80, 96];

    if by < 0 {
        SIZES.iter().rev().copied().find(|size| *size < letters)
    } else {
        SIZES.iter().copied().find(|size| *size > letters)
    }
}

pub fn colours() -> [Rgb; 9] {
    let accent = |accent: Accent| accent.seen_in(Appearance::Light, None);

    [
        Pictures::RED,
        accent(Accent::Orange),
        Rgb::new(0xff, 0xd6, 0x0a),
        accent(Accent::Green),
        accent(Accent::Blue),
        accent(Accent::Purple),
        accent(Accent::Pink),
        Rgb::new(0xff, 0xff, 0xff),
        Rgb::new(0, 0, 0),
    ]
}

pub fn keeps_nothing(_: Brush, _: Vec<Marking>) {}

pub fn remember(brush: Brush, recent: Vec<Marking>) {
    thread::spawn(move || {
        let _ = Settings::change(|settings| {
            settings.pictures.colour = brush.colour;
            settings.pictures.stroke = brush.thickness;
            settings.pictures.filling = brush.filling;
            settings.pictures.is_rounded = brush.is_rounded;
            settings.pictures.is_dashed = brush.is_dashed;
            settings.pictures.text_size = brush.letters;
            settings.pictures.is_bold = brush.is_bold;
            settings.pictures.backing = brush.backing;
            settings.pictures.recent = recent;
        });
    });
}

pub fn remember_the_pointer(is_shown: bool) {
    if let Err(error) = Settings::change(|settings| settings.pictures.shows_the_pointer = is_shown)
    {
        eprintln!("vde-shot: whether the pointer is shown is not remembered: {error}");
    }
}

pub fn remember_the_part(screens: &Screens, area: Rect) {
    let is_whole = area == screens.everything()
        || (0..screens.count()).any(|screen| area == screens.area(screen));
    let Some(last) = screens.remembered(area).filter(|_| !is_whole) else {
        return;
    };

    if let Err(error) = Settings::change(|settings| settings.pictures.last_part = Some(last)) {
        eprintln!("vde-shot: the part is not offered again: {error}");
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config::{Marking, Pictures};

    use super::{Rack, stepped};
    use crate::marks::Tool;

    fn shown(rack: &Rack, in_hand: Tool) -> Vec<Tool> {
        rack.groups(in_hand)
            .iter()
            .map(|group| group.shown)
            .collect()
    }

    #[test]
    fn tools_that_are_related_share_a_button_that_shows_the_one_used_last() {
        let mut rack = Rack::of(&Pictures::default());

        assert_eq!(
            shown(&rack, Tool::Select),
            [
                Tool::Select,
                Tool::Pen,
                Tool::Arrow,
                Tool::Box,
                Tool::Text,
                Tool::Number,
                Tool::Pixelate,
            ]
        );
        assert_eq!(shown(&rack, Tool::Ellipse)[3], Tool::Ellipse);
        assert!(rack.used(Tool::Ellipse));
        assert!(rack.used(Tool::Line));
        assert!(!rack.used(Tool::Line));
        assert!(!rack.used(Tool::Text));
        assert_eq!(
            shown(&rack, Tool::Select)[2..4],
            [Tool::Line, Tool::Ellipse]
        );
        assert_eq!(rack.recent(), [Marking::Ellipse, Marking::Line]);
    }

    #[test]
    fn only_the_tools_that_the_settings_name_are_shown() {
        let rack = Rack::of(&Pictures {
            tools: vec![Marking::Blur, Marking::Ellipse, Marking::Text],
            ..Pictures::default()
        })
        .with_the_crop();
        let groups = rack.groups(Tool::Select);

        assert_eq!(
            shown(&rack, Tool::Select),
            [
                Tool::Select,
                Tool::Crop,
                Tool::Blur,
                Tool::Ellipse,
                Tool::Text
            ]
        );
        assert!(groups.iter().all(|group| group.members.len() == 1));
        assert!(!rack.offers(Tool::Pen));
    }

    #[test]
    fn text_grows_and_shrinks_by_the_usual_sizes() {
        assert_eq!(stepped(24, 1), Some(28));
        assert_eq!(stepped(24, -1), Some(20));
        assert_eq!(stepped(25, -1), Some(24));
        assert_eq!(stepped(96, 1), None);
        assert_eq!(stepped(12, -1), None);
    }
}
