use crate::{
    code,
    cursor::{Carried, Cursor, Reach},
    data,
    language::Language,
    markdown, markup, recipes, rules, shell, style,
};

const MOST_FRAMES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Comment,
    String,
    Escape,
    Number,
    Keyword,
    Type,
    Constant,
    Function,
    Attribute,
    Key,
    Operator,
    Heading,
    Emphasis,
    Link,
    Added,
    Removed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Frame {
    Comment {
        depth: u32,
    },
    Quoted {
        quote: u8,
        is_raw: bool,
        has_holes: bool,
    },
    Until {
        end: Box<str>,
        kind: Kind,
    },
    ClosedByALine {
        end: Box<str>,
        kind: Kind,
        may_be_indented: bool,
        has_holes: bool,
    },
    Hole {
        opener: u8,
        closer: u8,
        depth: u32,
    },
    Continued {
        kind: Option<Kind>,
    },
    Tag {
        holds: Option<Language>,
    },
    Inside(Language),
    Fence {
        mark: u8,
        length: usize,
    },
    Block {
        indent: usize,
    },
    Nested {
        depth: u32,
    },
    Hunk {
        old: u32,
        new: u32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub(crate) frames: Vec<Frame>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Halfway {
    pub state: State,
    carried: Carried,
}

impl From<&State> for Halfway {
    fn from(state: &State) -> Self {
        Self {
            state: state.clone(),
            carried: Carried::default(),
        }
    }
}

pub(crate) fn push(frames: &mut Vec<Frame>, frame: Frame) {
    if frames.len() < MOST_FRAMES {
        frames.push(frame);
    }
}

pub(crate) fn within(
    language: Language,
    cursor: &mut Cursor<'_>,
    frames: &mut Vec<Frame>,
    base: usize,
) {
    match language {
        Language::Plain => {}

        Language::Html | Language::Xml | Language::Php => {
            markup::scan(language, cursor, frames, base);
        }

        Language::Markdown => markdown::scan(cursor, frames, base),
        Language::Css | Language::Scss => style::scan(language, cursor, frames, base),
        Language::Yaml => data::yaml(cursor, frames, base),
        Language::Toml => data::toml(cursor, frames, base),
        Language::Ini => data::ini(cursor),
        Language::Diff => data::diff(cursor, frames, base),
        Language::Makefile => recipes::makefile(cursor, frames, base),
        Language::Dockerfile => recipes::dockerfile(cursor, frames, base),
        Language::Shell | Language::Fish => shell::scan(language, cursor, frames, base),
        _ => code::scan(rules::of(language), cursor, frames, base),
    }
}

pub fn scan(language: Language, state: &mut State, line: &str, spans: Option<&mut Vec<Span>>) {
    let mut carried = Carried::default();

    let mut cursor = Cursor::new(line, Reach::WHOLE, &mut carried, spans);

    within(language, &mut cursor, &mut state.frames, 0);
}

pub(crate) const fn is_scanned_in_parts(language: Language) -> bool {
    !matches!(
        language,
        Language::Plain
            | Language::Yaml
            | Language::Toml
            | Language::Ini
            | Language::Diff
            | Language::Makefile
            | Language::Dockerfile
            | Language::Shell
            | Language::Fish
    )
}

pub(crate) fn scan_a_part(
    language: Language,
    halfway: &mut Halfway,
    (part, reach): (&str, Reach),
    spans: Option<&mut Vec<Span>>,
) -> usize {
    let rest = halfway.carried.rest.take();
    let mut cursor = Cursor::new(part, reach, &mut halfway.carried, spans);

    if let Some(kind) = rest {
        cursor.paint_rest(kind);
    }

    within(language, &mut cursor, &mut halfway.state.frames, 0);
    cursor.at
}
