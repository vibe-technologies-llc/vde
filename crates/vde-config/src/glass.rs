use serde::Deserialize;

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

    pub fn seen_through(&self) -> f32 {
        within(
            self.see_through,
            Self::LEAST_SEEN_THROUGH,
            Self::MOST_SEEN_THROUGH,
        ) as f32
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
