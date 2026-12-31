use vde_render::Depth;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fineness {
    #[default]
    Eight,
    TenOverTheCable,
    Ten,
}

#[derive(Clone, Copy, Debug)]
pub struct Offered {
    pub bits_of_the_screen: u8,
    pub is_sent_by_the_card: bool,
    pub is_drawn: bool,
    pub is_dithered_by_the_card: bool,
}

impl Fineness {
    pub const fn of(offered: Offered) -> Self {
        const TEN: u8 = 10;

        let is_taken =
            offered.bits_of_the_screen >= TEN && offered.is_sent_by_the_card && offered.is_drawn;

        match (is_taken, offered.is_dithered_by_the_card) {
            (false, _) => Self::Eight,
            (true, false) => Self::TenOverTheCable,
            (true, true) => Self::Ten,
        }
    }

    pub const fn depth(self, is_hdr: bool) -> Depth {
        match self {
            Self::Ten => Depth::Ten,
            Self::Eight | Self::TenOverTheCable if is_hdr => Depth::Ten,
            Self::Eight | Self::TenOverTheCable => Depth::Eight,
        }
    }

    pub const fn is_deep_over_the_cable(self) -> bool {
        !matches!(self, Self::Eight)
    }
}

#[cfg(test)]
mod tests {
    use vde_render::Depth;

    use super::{Fineness, Offered};

    #[test]
    fn ten_bits_are_taken_only_where_the_screen_the_card_and_the_renderer_all_have_them() {
        const EITHER: [bool; 2] = [false, true];

        for bits_of_the_screen in [6, 8, 10, 12, 16] {
            for is_sent_by_the_card in EITHER {
                for is_drawn in EITHER {
                    for is_dithered_by_the_card in EITHER {
                        let offered = Offered {
                            bits_of_the_screen,
                            is_sent_by_the_card,
                            is_drawn,
                            is_dithered_by_the_card,
                        };
                        let all_have_them =
                            bits_of_the_screen >= 10 && is_sent_by_the_card && is_drawn;

                        let fineness = Fineness::of(offered);

                        assert_eq!(
                            fineness.is_deep_over_the_cable(),
                            all_have_them,
                            "{offered:?}"
                        );
                        assert_eq!(
                            fineness.depth(false) == Depth::Ten,
                            all_have_them && is_dithered_by_the_card,
                            "{offered:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hdr_is_drawn_in_ten_bits_whatever_the_screen_has_without_it() {
        for fineness in [Fineness::Eight, Fineness::TenOverTheCable, Fineness::Ten] {
            assert_eq!(fineness.depth(true), Depth::Ten);
        }
    }
}
