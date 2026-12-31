use vde_color::{Chromaticity, Display};
use vde_config::WishedMode;
use vde_core::{Scale, Size};
use vde_edid::{Cable, Edid, HdrLight};
use vde_kms::{Connector, Mode};
use vde_pace::Refresh;

pub struct Screen {
    pub model: Option<String>,
    pub mode: Mode,
    pub refresh: Refresh,
    pub colours: Colours,
    pub hdr: Option<HdrLight>,
    pub bits_of_a_colour: u8,
    pub scale: Scale,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Colours {
    Told(Display),
    Assumed(Assumption),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assumption {
    NoEdid,
    BrokenEdid,
    ImplausibleColours,
}

impl Colours {
    pub fn display(&self) -> Display {
        match self {
            Self::Told(display) => display.clone(),
            Self::Assumed(_) => Display::SRGB,
        }
    }

    fn of(edid: Option<&vde_edid::Result<Edid>>) -> Self {
        let edid = match edid {
            Some(Ok(edid)) => edid,
            Some(Err(_)) => return Self::Assumed(Assumption::BrokenEdid),
            None => return Self::Assumed(Assumption::NoEdid),
        };
        let corners = edid
            .red_green_blue_white
            .map(|(x, y)| Chromaticity { x, y });

        Display::told(corners, edid.gamma)
            .map_or(Self::Assumed(Assumption::ImplausibleColours), Self::Told)
    }
}

pub fn best_mode(modes: &[Mode], wished: Option<WishedMode>, refused: &[Mode]) -> Option<usize> {
    let hertz = |mode: &Mode| 1.0 / mode.period.as_secs_f64().max(f64::MIN_POSITIVE);
    let usable = || {
        modes
            .iter()
            .enumerate()
            .filter(|(_, mode)| !mode.period.is_zero() && !refused.contains(mode))
    };
    let usual = modes.first()?;

    let (size, aim) = wished
        .filter(|wished| usable().any(|(_, mode)| wished.is_asked_of((mode.width, mode.height))))
        .map_or(((usual.width, usual.height), None), |wished| {
            ((wished.width, wished.height), wished.hertz)
        });
    let away = |mode: &Mode| match aim {
        Some(aim) => (hertz(mode) - aim).abs(),
        None => -hertz(mode),
    };

    usable()
        .filter(|(_, mode)| (mode.width, mode.height) == size)
        .min_by(|(_, first), (_, second)| {
            first
                .is_interlaced
                .cmp(&second.is_interlaced)
                .then(away(first).total_cmp(&away(second)))
        })
        .or_else(|| usable().next())
        .map(|(at, _)| at)
}

fn cable_of(connector: &str) -> Cable {
    if connector.starts_with("HDMI") {
        Cable::Hdmi
    } else if connector.starts_with("DVI") {
        Cable::Dvi
    } else {
        Cable::DisplayPort
    }
}

impl Screen {
    pub fn on(connector: &Connector, mode: Mode) -> Option<Self> {
        let edid = connector.edid.as_deref().map(Edid::parsed);
        let colours = Colours::of(edid.as_ref());
        let edid = edid.and_then(Result::ok);

        let variable = edid
            .as_ref()
            .and_then(|edid| edid.refreshes)
            .filter(|_| connector.has_variable_refresh)
            .and_then(|range| {
                let most = range
                    .most
                    .map_or(mode.hertz, |most| u32::from(most).min(mode.hertz));

                Refresh::variable(range.least.into(), most)
            });

        const USUAL_BITS: u8 = 8;

        let bits_of_a_colour = edid
            .as_ref()
            .map_or(USUAL_BITS, |edid| edid.bits.over(cable_of(&connector.name)));

        Some(Self {
            mode,
            bits_of_a_colour,
            refresh: variable.or_else(|| Refresh::fixed(mode.period))?,
            colours,
            hdr: edid.as_ref().and_then(|edid| edid.hdr),
            model: edid.and_then(|edid| edid.name),
            scale: Scale::fitting(
                Size {
                    width: mode.width.into(),
                    height: mode.height.into(),
                },
                connector.millimetres,
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_color::Display;
    use vde_core::{Scale, Size};
    use vde_kms::{Connector, Mode};
    use vde_pace::Refresh;

    use super::{Assumption, Colours, Screen, best_mode};

    const PERIOD: Duration = Duration::from_nanos(16_683_350);

    fn connector(edid: Option<Vec<u8>>) -> Connector {
        Connector {
            name: "DP-1".to_owned(),
            is_connected: true,
            modes: vec![Mode {
                width: 1920,
                height: 1080,
                is_interlaced: false,
                hertz: 60,
                period: PERIOD,
                blank: Duration::ZERO,
            }],
            edid,
            millimetres: Size {
                width: 160,
                height: 90,
            },
            has_variable_refresh: true,
        }
    }

    #[test]
    fn a_screen_that_says_nothing_sound_is_taken_for_srgb_at_a_fixed_refresh() {
        let ways = [
            (None, Assumption::NoEdid),
            (Some(vec![0; 128]), Assumption::BrokenEdid),
        ];

        for (edid, assumption) in ways {
            let connector = connector(edid);
            let screen = Screen::on(&connector, connector.modes[0]).unwrap();

            assert_eq!(screen.colours, Colours::Assumed(assumption));
            assert_eq!(screen.colours.display(), Display::SRGB);
            assert_eq!(screen.scale, Scale::ONE);
            assert_eq!(Some(screen.refresh), Refresh::fixed(PERIOD));
        }
    }

    #[test]
    fn a_screen_with_variable_refresh_in_an_extension_block_varies_up_to_the_mode() {
        let summed = |mut block: [u8; 128]| {
            let sum = block[..127].iter().copied().fold(0, u8::wrapping_add);

            block[127] = sum.wrapping_neg();
            block
        };
        let mut base = [0; 128];

        base[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        base[126] = 1;

        let mut cta = [0; 128];

        cta[..3].copy_from_slice(&[0x02, 3, 15]);
        cta[4..15].copy_from_slice(&[(3 << 5) | 10, 0xd8, 0x5d, 0xc4, 1, 120, 0x80, 0, 0, 48, 0]);

        let edid = [summed(base), summed(cta)].concat();
        let mode = Mode {
            width: 1920,
            height: 1080,
            is_interlaced: false,
            hertz: 144,
            period: Duration::from_secs(1) / 144,
            blank: Duration::ZERO,
        };
        let connector = connector(Some(edid));

        let screen = Screen::on(&connector, mode).unwrap();

        assert_eq!(Some(screen.refresh), Refresh::variable(48, 144));
    }

    #[test]
    fn a_screen_takes_the_bits_a_colour_its_edid_says_over_the_cable_it_hangs_on() {
        let mut base = [0; 128];

        base[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        base[18..21].copy_from_slice(&[1, 4, 0x80 | 3 << 4]);
        base[127] = base
            .iter()
            .copied()
            .fold(0, u8::wrapping_add)
            .wrapping_neg();

        let bits_on = |name: &str, edid| {
            let connector = Connector {
                name: name.to_owned(),
                ..connector(edid)
            };

            Screen::on(&connector, connector.modes[0])
                .unwrap()
                .bits_of_a_colour
        };
        let deep = Some(base.to_vec());

        assert_eq!(bits_on("DP-1", deep.clone()), 10);
        assert_eq!(bits_on("eDP-1", deep.clone()), 10);
        assert_eq!(bits_on("HDMI-A-1", deep.clone()), 8);
        assert_eq!(bits_on("DVI-D-1", deep), 8);
        assert_eq!(bits_on("DP-1", None), 8);
        assert_eq!(bits_on("DP-1", Some(vec![0; 128])), 8);
    }

    #[test]
    fn a_mode_without_a_clock_is_never_taken_even_when_it_is_wished_for() {
        let mode = |width, period| Mode {
            width,
            height: 1080,
            is_interlaced: false,
            hertz: 0,
            period,
            blank: Duration::ZERO,
        };
        let modes = [
            mode(1920, Duration::ZERO),
            mode(1920, PERIOD),
            mode(1280, Duration::ZERO),
        ];
        let best = |wished: Option<&str>| {
            best_mode(&modes, wished.map(|wished| wished.parse().unwrap()), &[])
        };

        assert_eq!(best(None), Some(1));
        assert_eq!(best(Some("1280x1080")), Some(1));
        assert_eq!(best_mode(&modes[2..], None, &[]), None);
    }

    #[test]
    fn the_fastest_refresh_of_the_own_size_is_taken_unless_another_is_wished_for() {
        let mode = |width, hertz: u32, is_interlaced| Mode {
            width,
            height: 1080,
            is_interlaced,
            hertz,
            period: Duration::from_secs(1) / hertz,
            blank: Duration::ZERO,
        };
        let modes = [
            mode(1920, 60, false),
            mode(1920, 144, false),
            mode(1920, 240, true),
            mode(1280, 300, false),
        ];
        let best = |wished: Option<&str>, refused: &[usize]| {
            let refused: Vec<Mode> = refused.iter().map(|at| modes[*at]).collect();

            best_mode(
                &modes,
                wished.map(|wished| wished.parse().unwrap()),
                &refused,
            )
        };

        assert_eq!(best(None, &[]), Some(1));
        assert_eq!(best(None, &[1]), Some(0));
        assert_eq!(best(None, &[0, 1, 2]), Some(3));
        assert_eq!(best(None, &[0, 1, 2, 3]), None);
        assert_eq!(best(Some("1920x1080@59.94"), &[]), Some(0));
        assert_eq!(best(Some("1280x1080"), &[]), Some(3));
        assert_eq!(best(Some("7680x4320@60"), &[]), Some(1));
        assert_eq!(best_mode(&[], None, &[]), None);
    }
}
