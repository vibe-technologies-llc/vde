use vde_toolkit::{
    Zoom,
    config::{self, Arranged},
};

pub const OF_ICONS: [u32; 13] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256];
pub const IN_ROWS: [u32; 7] = [16, 20, 26, 32, 40, 48, 64];

pub fn shown(by: &config::Files) -> u32 {
    match by.arranged {
        Arranged::Grid => by.icon(),
        Arranged::List => by.icon_in_a_row(),
    }
}

pub fn bounds(arranged: Arranged) -> (u32, u32) {
    match arranged {
        Arranged::Grid => (config::Files::SMALLEST, config::Files::LARGEST),
        Arranged::List => (
            config::Files::SMALLEST_IN_A_ROW,
            config::Files::LARGEST_IN_A_ROW,
        ),
    }
}

pub fn keep(by: &mut config::Files, size: u32) {
    let (smallest, largest) = bounds(by.arranged);

    let size = size.clamp(smallest, largest);

    match by.arranged {
        Arranged::Grid => by.icon_size = size,
        Arranged::List => by.row_size = size,
    }
}

pub fn zoomed(by: &config::Files, zoom: Zoom) -> u32 {
    let steps: &[u32] = match by.arranged {
        Arranged::Grid => &OF_ICONS,
        Arranged::List => &IN_ROWS,
    };

    match zoom {
        Zoom::By(notches) => stepped(steps, shown(by), notches),
        Zoom::Usual => shown(&config::Files {
            arranged: by.arranged,
            ..config::Files::default()
        }),
    }
}

fn stepped(steps: &[u32], from: u32, notches: i32) -> u32 {
    let next = |size: u32| {
        if notches > 0 {
            steps.iter().copied().find(|step| *step > size)
        } else {
            steps.iter().copied().rev().find(|step| *step < size)
        }
    };

    (0..notches.unsigned_abs()).fold(from, |size, _| next(size).unwrap_or(size))
}

#[cfg(test)]
mod tests {
    use vde_toolkit::{
        Zoom,
        config::{Arranged, Files},
    };

    use super::{IN_ROWS, OF_ICONS, keep, shown, stepped, zoomed};

    #[test]
    fn a_notch_goes_to_the_next_step_from_wherever_the_size_is() {
        assert_eq!(stepped(&OF_ICONS, 64, 1), 80);
        assert_eq!(stepped(&OF_ICONS, 70, 1), 80);
        assert_eq!(stepped(&OF_ICONS, 70, -1), 64);
        assert_eq!(stepped(&OF_ICONS, 64, 3), 112);
        assert_eq!(stepped(&OF_ICONS, 256, 1), 256);
        assert_eq!(stepped(&IN_ROWS, 16, -4), 16);
    }

    #[test]
    fn no_step_is_much_larger_than_another() {
        for steps in [&OF_ICONS[..], &IN_ROWS[..]] {
            for pair in steps.windows(2) {
                let grows = f64::from(pair[1]) / f64::from(pair[0]);

                assert!((1.1..=1.4).contains(&grows), "{pair:?}");
            }
        }
    }

    #[test]
    fn icons_and_rows_each_remember_their_own_size() {
        let mut by = Files::default();

        let larger = zoomed(&by, Zoom::By(1));

        keep(&mut by, larger);
        by.arranged = Arranged::List;

        assert_eq!(shown(&by), 20);

        let larger = zoomed(&by, Zoom::By(2));

        keep(&mut by, larger);

        assert_eq!((by.icon_size, by.row_size), (112, 32));
        assert_eq!(zoomed(&by, Zoom::Usual), 20);

        by.arranged = Arranged::Grid;
        keep(&mut by, 1000);

        assert_eq!((by.icon_size, by.row_size), (256, 32));
    }
}
