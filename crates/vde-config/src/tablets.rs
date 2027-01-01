use serde::{Deserialize, Serialize};
use vde_core::Size;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct DrawingTablet {
    pub screen: Option<String>,
    #[serde(rename = "keep-aspect-ratio")]
    pub keeps_its_proportions: bool,
    pub area_width: f64,
    pub area_height: f64,
    pub area_across: f64,
    pub area_down: f64,
    pub tip_pressure: f64,
    pub tip_feel: TipFeel,
    pub lower_button: PenButton,
    pub upper_button: PenButton,
    pub third_button: PenButton,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TipFeel {
    VerySoft,
    Soft,
    #[default]
    Normal,
    Firm,
    VeryFirm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PenButton {
    #[default]
    Default,
    RightClick,
    MiddleClick,
    Back,
    Forward,
    Nothing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Touchscreen {
    pub screen: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartUsed {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl DrawingTablet {
    pub const SMALLEST_AREA: f64 = 0.1;
    pub const HARDEST_TIP: f64 = 0.5;

    pub fn presses_from(&self) -> f64 {
        within(self.tip_pressure, 0.0, Self::HARDEST_TIP, 0.0)
    }

    pub fn part_used(&self, millimetres: Option<(f64, f64)>, on: Size) -> PartUsed {
        let share = |share| within(share, Self::SMALLEST_AREA, 1.0, 1.0);
        let place = |place| within(place, 0.0, 1.0, 0.5);

        let (width, height) = (share(self.area_width), share(self.area_height));

        let proportions = |(wide, tall): (f64, f64)| {
            let own = (width * wide) / (height * tall);
            let wanted = f64::from(on.width) / f64::from(on.height);

            own / wanted
        };

        let (width, height) = match millimetres
            .filter(|_| self.keeps_its_proportions)
            .map(proportions)
            .filter(|too_wide| too_wide.is_normal() && *too_wide > 0.0)
        {
            Some(too_wide) if too_wide > 1.0 => (width / too_wide, height),
            Some(too_wide) => (width, height * too_wide),
            None => (width, height),
        };

        PartUsed {
            left: (1.0 - width) * place(self.area_across),
            top: (1.0 - height) * place(self.area_down),
            width,
            height,
        }
    }
}

impl Default for DrawingTablet {
    fn default() -> Self {
        Self {
            screen: None,
            keeps_its_proportions: false,
            area_width: 1.0,
            area_height: 1.0,
            area_across: 0.5,
            area_down: 0.5,
            tip_pressure: 0.0,
            tip_feel: TipFeel::default(),
            lower_button: PenButton::default(),
            upper_button: PenButton::default(),
            third_button: PenButton::default(),
        }
    }
}

impl TipFeel {
    pub const fn bend(self) -> f64 {
        match self {
            Self::VerySoft => 0.5,
            Self::Soft => 0.7,
            Self::Normal => 1.0,
            Self::Firm => 1.4,
            Self::VeryFirm => 2.0,
        }
    }
}

impl PartUsed {
    pub fn found(&self, [across, down]: [f64; 2]) -> [f64; 2] {
        [
            ((across - self.left) / self.width).clamp(0.0, 1.0),
            ((down - self.top) / self.height).clamp(0.0, 1.0),
        ]
    }
}

fn within(value: f64, least: f64, most: f64, usual: f64) -> f64 {
    if value.is_finite() {
        value.clamp(least, most)
    } else {
        usual
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Size;

    use super::{DrawingTablet, PartUsed};

    const SQUARE: Size = Size {
        width: 1000,
        height: 1000,
    };

    #[test]
    fn a_tablet_is_used_whole_unless_a_part_of_it_was_chosen() {
        let whole = DrawingTablet::default().part_used(Some((200.0, 100.0)), SQUARE);
        let corner = DrawingTablet {
            area_width: 0.5,
            area_height: 0.25,
            area_across: 1.0,
            area_down: 0.0,
            ..DrawingTablet::default()
        }
        .part_used(None, SQUARE);

        assert_eq!(whole.found([0.25, 0.75]), [0.25, 0.75]);
        assert_eq!(
            corner,
            PartUsed {
                left: 0.5,
                top: 0.0,
                width: 0.5,
                height: 0.25
            }
        );
        assert_eq!(corner.found([0.75, 0.125]), [0.5, 0.5]);
        assert_eq!(corner.found([0.1, 0.9]), [0.0, 1.0]);
    }

    #[test]
    fn a_circle_stays_a_circle_where_the_aspect_ratio_is_kept() {
        let kept = DrawingTablet {
            keeps_its_proportions: true,
            ..DrawingTablet::default()
        };
        let wide = kept.part_used(Some((200.0, 100.0)), SQUARE);
        let tall = kept.part_used(Some((100.0, 200.0)), SQUARE);

        assert_eq!((wide.left, wide.width, wide.height), (0.25, 0.5, 1.0));
        assert_eq!((tall.top, tall.width, tall.height), (0.25, 1.0, 0.5));
        assert_eq!(kept.part_used(None, SQUARE).width, 1.0);
        assert_eq!(
            kept.part_used(Some((200.0, 0.0)), SQUARE).found([0.5, 0.5]),
            [0.5, 0.5]
        );
    }

    #[test]
    fn what_is_written_wrong_in_the_file_is_held_within_what_works() {
        let wrong = DrawingTablet {
            area_width: 0.0,
            area_height: f64::NAN,
            area_across: 7.0,
            tip_pressure: 3.0,
            ..DrawingTablet::default()
        };
        let part = wrong.part_used(None, SQUARE);

        assert_eq!((part.width, part.height), (0.1, 1.0));
        assert_eq!(part.left, 0.9);
        assert_eq!(wrong.presses_from(), 0.5);
    }
}
