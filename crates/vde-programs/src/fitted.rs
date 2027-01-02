use vde_core::{Drawing, Picture};
use vde_picture::decoded;

pub const ACCENT: &str = "#c4a7e7";
pub const FITTED: [i32; 5] = [16, 20, 24, 32, 64];

pub fn drawing(size: u32, fitted: [String; FITTED.len()]) -> Option<Picture> {
    Picture::of_a_drawing(
        size.cast_signed(),
        Drawing {
            fitted: &FITTED,
            draw: Box::new(move |side| {
                decoded(fitted[place_for(side)].as_bytes(), side.unsigned_abs()).ok()
            }),
        },
    )
}

fn place_for(side: i32) -> usize {
    const WHOLE_FROM: i32 = 44;

    if side >= WHOLE_FROM {
        return FITTED.len() - 1;
    }

    FITTED
        .iter()
        .rposition(|fitted| *fitted <= side)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{FITTED, place_for};

    #[test]
    fn small_ones_are_drawn_from_what_was_fitted_to_their_size() {
        for (side, fitted) in [(12, 16), (18, 16), (24, 24), (40, 32), (48, 64), (256, 64)] {
            assert_eq!(FITTED[place_for(side)], fitted, "{side}");
        }
    }
}
