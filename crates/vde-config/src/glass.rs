use serde::Deserialize;

pub const BEHIND_A_PANE: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Taskbar,
    Card,
    Menu,
    Notice,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Glass {
    #[serde(rename = "on")]
    pub is_on: bool,
    pub blur: f64,
    pub see_through: f64,
    pub grain: f64,
    pub taskbar: bool,
    pub cards: bool,
    pub menus: bool,
    pub notifications: bool,
    pub search: bool,
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            is_on: true,
            blur: 0.5,
            see_through: 0.3,
            grain: 0.15,
            taskbar: true,
            cards: true,
            menus: true,
            notifications: true,
            search: true,
        }
    }
}

impl Glass {
    pub const LEAST_SEEN_THROUGH: f64 = 0.05;
    pub const MOST_SEEN_THROUGH: f64 = 0.8;

    pub const fn is_behind(&self, pane: Pane) -> bool {
        self.is_on
            && match pane {
                Pane::Taskbar => self.taskbar,
                Pane::Card => self.cards,
                Pane::Menu => self.menus,
                Pane::Notice => self.notifications,
                Pane::Search => self.search,
            }
    }

    pub fn spreads(&self) -> f64 {
        const LEAST: f64 = 4.0;
        const MOST: f64 = 54.0;

        LEAST + (MOST - LEAST) * within(self.blur, 0.0, 1.0)
    }

    pub fn grain(&self) -> f32 {
        within(self.grain, 0.0, 1.0) as f32
    }

    pub fn hides(&self) -> f32 {
        const OF_A_DARK_CARD: f32 = 0.06;

        hidden_by_a_pane(OF_A_DARK_CARD, self.seen_through())
    }

    pub fn seen_through(&self) -> f32 {
        within(
            self.see_through,
            Self::LEAST_SEEN_THROUGH,
            Self::MOST_SEEN_THROUGH,
        ) as f32
    }
}

pub fn hidden_by_a_pane(brightness: f32, seen_through: f32) -> f32 {
    let behind = light_of(BEHIND_A_PANE);
    let ground = light_of(brightness);
    let wanted = light_of(brightness + (BEHIND_A_PANE - brightness) * seen_through);

    if (behind - ground).abs() < f32::EPSILON {
        1.0 - seen_through
    } else {
        1.0 - (wanted - ground) / (behind - ground)
    }
}

pub fn light_of(shown: f32) -> f32 {
    if shown <= 0.040_45 {
        shown / 12.92
    } else {
        ((shown + 0.055) / 1.055).powf(2.4)
    }
}

const fn within(share: f64, least: f64, most: f64) -> f64 {
    if share.is_nan() {
        least
    } else {
        share.clamp(least, most)
    }
}

#[cfg(test)]
mod tests {
    use super::{Glass, Pane};

    #[test]
    fn a_part_is_of_glass_only_while_all_of_it_is_on() {
        let mut glass = Glass {
            menus: false,
            ..Glass::default()
        };

        assert!(glass.is_behind(Pane::Taskbar) && !glass.is_behind(Pane::Menu));

        glass.is_on = false;

        assert!(!glass.is_behind(Pane::Taskbar));
    }

    #[test]
    fn the_more_is_seen_through_a_pane_the_less_it_hides() {
        let hides = |see_through| {
            Glass {
                see_through,
                ..Glass::default()
            }
            .hides()
        };

        assert!(hides(0.15) > 0.9 && hides(0.15) < 1.0);
        assert!(hides(0.3) < hides(0.15));
        assert!(hides(0.8) < hides(0.3) && hides(0.8) > 0.0);
    }

    #[test]
    fn numbers_written_by_hand_stay_where_words_can_be_read() {
        let glass = Glass {
            blur: 9.0,
            see_through: f64::INFINITY,
            grain: f64::NAN,
            ..Glass::default()
        };

        assert_eq!(glass.spreads(), 54.0);
        assert_eq!(glass.seen_through(), 0.8);
        assert_eq!(glass.grain(), 0.0);
    }
}
