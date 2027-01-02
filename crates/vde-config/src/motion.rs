use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::curves::{Bend, Easing};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Movement {
    #[default]
    Depth,
    Flow,
    Hinge,
    Calm,
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Comes {
    #[default]
    Growing,
    Rising,
    Fading,
    AtOnce,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Crosses {
    #[default]
    Sliding,
    Fading,
    AtOnce,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Motion {
    #[serde(rename = "on")]
    pub is_on: bool,
    pub speed: f64,
    pub style: Movement,
    pub windows: Comes,
    pub windows_last: u32,
    pub windows_close: Option<Comes>,
    pub windows_close_last: Option<u32>,
    pub windows_curve: Easing,
    #[serde(rename = "sizes")]
    pub sizes_move: bool,
    pub sizes_last: u32,
    pub sizes_curve: Easing,
    pub desktops: Crosses,
    pub desktops_last: u32,
    pub desktops_curve: Easing,
    pub menus: Comes,
    pub menus_last: u32,
    pub menus_close: Option<Comes>,
    pub menus_close_last: Option<u32>,
    pub menus_curve: Easing,
    pub notices: Crosses,
    pub notices_last: u32,
    pub notices_close: Option<Crosses>,
    pub notices_close_last: Option<u32>,
    pub notices_curve: Easing,
    pub curve: Bend,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            is_on: true,
            speed: 1.0,
            style: Movement::Depth,
            windows: Comes::Growing,
            windows_last: 200,
            windows_close: None,
            windows_close_last: None,
            windows_curve: Easing::EaseOut,
            sizes_move: true,
            sizes_last: 220,
            sizes_curve: Easing::EaseOut,
            desktops: Crosses::Sliding,
            desktops_last: 260,
            desktops_curve: Easing::EaseOut,
            menus: Comes::Growing,
            menus_last: 130,
            menus_close: None,
            menus_close_last: None,
            menus_curve: Easing::EaseOut,
            notices: Crosses::Sliding,
            notices_last: 220,
            notices_close: None,
            notices_close_last: None,
            notices_curve: Easing::EaseOut,
            curve: Bend::default(),
        }
    }
}

impl Motion {
    pub const SLOWEST: f64 = 0.25;
    pub const FASTEST: f64 = 4.0;
    pub const LONGEST: u32 = 1000;

    pub fn closing(opening: u32, chosen: Option<u32>) -> u32 {
        chosen.unwrap_or(opening.min(Self::LONGEST) * 3 / 4)
    }

    pub const fn pace(&self) -> f64 {
        if self.speed.is_nan() {
            1.0
        } else {
            self.speed.clamp(Self::SLOWEST, Self::FASTEST)
        }
    }

    pub fn only_fades(&self) -> bool {
        self.style == Movement::Calm
    }

    pub fn is_reduced(&self) -> bool {
        !self.is_on || self.only_fades()
    }

    pub fn pace_inside(&self) -> f64 {
        self.pace()
            * match self.style {
                Movement::Flow => 1.15,
                Movement::Hinge => 1.5,
                Movement::Depth => 1.2,
                Movement::Calm | Movement::Custom => 1.0,
            }
    }

    pub const fn cards_come_from(&self) -> f32 {
        match self.style {
            Movement::Flow => 110.0,
            Movement::Hinge => 368.0,
            Movement::Depth => 28.0,
            Movement::Calm => 0.0,
            Movement::Custom => 24.0,
        }
    }

    pub const fn pages_come_from(&self) -> f32 {
        match self.style {
            Movement::Flow => 56.0,
            Movement::Hinge => 96.0,
            Movement::Depth | Movement::Custom => 24.0,
            Movement::Calm => 0.0,
        }
    }

    pub fn lasts(&self, millis: u32) -> Duration {
        if self.is_on {
            Duration::from_millis(millis.min(Self::LONGEST).into()).div_f64(self.pace())
        } else {
            Duration::ZERO
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Motion;

    #[test]
    fn everything_moves_as_fast_as_it_is_wished_and_not_at_all_once_it_is_off() {
        let lasts = |is_on, speed, millis| {
            Motion {
                is_on,
                speed,
                ..Motion::default()
            }
            .lasts(millis)
        };

        assert_eq!(lasts(true, 1.0, 200), Duration::from_millis(200));
        assert_eq!(lasts(true, 2.0, 200), Duration::from_millis(100));
        assert_eq!(lasts(true, 0.0, 200), Duration::from_millis(800));
        assert_eq!(lasts(true, f64::NAN, 200), Duration::from_millis(200));
        assert_eq!(lasts(true, f64::INFINITY, 200), Duration::from_millis(50));
        assert_eq!(lasts(true, 1.0, u32::MAX), Duration::from_secs(1));
        assert_eq!(lasts(false, 1.0, 200), Duration::ZERO);
    }

    #[test]
    fn what_closes_is_a_little_faster_than_it_opened_until_it_is_told_otherwise() {
        assert_eq!(Motion::closing(200, None), 150);
        assert_eq!(Motion::closing(200, Some(400)), 400);
        assert_eq!(Motion::closing(u32::MAX, None), 750);
    }
}
