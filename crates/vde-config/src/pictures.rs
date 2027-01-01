use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use vde_core::{Rect, Rgb};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Afterwards {
    #[default]
    SaveAndCopy,
    Copy,
    Save,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Marking {
    Pen,
    Highlighter,
    Line,
    Arrow,
    Box,
    Ellipse,
    Text,
    Number,
    Pixelate,
    Blur,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stroked {
    Thin,
    #[default]
    Medium,
    Thick,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Filling {
    #[default]
    Outline,
    Filled,
    Tinted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backing {
    #[default]
    None,
    Outline,
    Card,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PictureFile {
    #[default]
    Png,
    Jpeg,
    Webp,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct LastPart {
    pub screen: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<Self>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Pictures {
    #[serde(rename = "adjusted")]
    pub is_adjusted: bool,
    pub afterwards: Afterwards,
    pub folder: Option<PathBuf>,
    pub name: String,
    pub delay: u32,
    #[serde(rename = "pointer")]
    pub shows_the_pointer: bool,
    #[serde(rename = "told")]
    pub is_told: bool,
    pub tools: Vec<Marking>,
    pub colour: Rgb,
    pub stroke: Stroked,
    pub filling: Filling,
    #[serde(rename = "rounded")]
    pub is_rounded: bool,
    #[serde(rename = "dashed")]
    pub is_dashed: bool,
    pub text_size: u32,
    #[serde(rename = "bold")]
    pub is_bold: bool,
    pub backing: Backing,
    pub recent: Vec<Marking>,
    pub file: PictureFile,
    pub last_part: Option<LastPart>,
}

impl LastPart {
    pub fn on(screen: &str, area: Rect) -> Self {
        Self {
            screen: screen.to_owned(),
            left: area.origin.x,
            top: area.origin.y,
            width: area.size.width,
            height: area.size.height,
            also: Vec::new(),
        }
    }

    pub const fn area(&self) -> Rect {
        Rect::new(self.left, self.top, self.width, self.height)
    }
}

impl Marking {
    pub const ALL: [Self; 10] = [
        Self::Pen,
        Self::Highlighter,
        Self::Arrow,
        Self::Line,
        Self::Box,
        Self::Ellipse,
        Self::Text,
        Self::Number,
        Self::Pixelate,
        Self::Blur,
    ];
}

impl Default for Pictures {
    fn default() -> Self {
        Self {
            is_adjusted: true,
            afterwards: Afterwards::default(),
            folder: None,
            name: Self::NAME.to_owned(),
            delay: 0,
            shows_the_pointer: false,
            is_told: true,
            tools: Marking::ALL.to_vec(),
            colour: Self::RED,
            stroke: Stroked::default(),
            filling: Filling::default(),
            is_rounded: true,
            is_dashed: false,
            text_size: Self::TEXT_SIZE,
            is_bold: true,
            backing: Backing::default(),
            recent: Vec::new(),
            file: PictureFile::default(),
            last_part: None,
        }
    }
}

impl Pictures {
    pub const LONGEST_DELAY: u32 = 60;
    pub const TEXT_SIZE: u32 = 24;
    pub const NAME: &str = "Screen %Y-%m-%d %H.%M.%S";
    pub const RED: Rgb = Rgb::new(0xe0, 0x1b, 0x24);

    pub fn turn(&mut self, tool: Marking) {
        if self.tools.contains(&tool) {
            self.tools.retain(|shown| *shown != tool);
            return;
        }

        let before = Marking::ALL.into_iter().take_while(|known| *known != tool);
        let at = before
            .filter_map(|known| self.tools.iter().position(|shown| *shown == known))
            .max()
            .map_or(0, |last| last + 1);

        self.tools.insert(at, tool);
    }

    pub fn tools(&self) -> Vec<Marking> {
        let mut tools = Vec::new();

        for tool in &self.tools {
            if !tools.contains(tool) {
                tools.push(*tool);
            }
        }

        tools
    }
}

#[cfg(test)]
mod tests {
    use super::{Marking, Pictures};

    #[test]
    fn a_tool_taken_off_comes_back_where_it_stood_and_is_never_there_twice() {
        let mut pictures = Pictures::default();

        for tool in Marking::ALL {
            pictures.turn(tool);

            assert!(!pictures.tools.contains(&tool));

            pictures.turn(tool);

            assert_eq!(pictures.tools, Marking::ALL);
        }

        pictures.tools = vec![Marking::Text, Marking::Pen, Marking::Text];

        assert_eq!(pictures.tools(), [Marking::Text, Marking::Pen]);
    }
}
