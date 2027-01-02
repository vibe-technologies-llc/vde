use vde_core::DmaBuf;
use vde_stream::{Colours, Corners, Curve, Look, Nits, Offer, Pixel};
use vde_wayland::{Depth, Gamut, Light, Writing};

const MOST_NITS: u32 = 10_000;

pub fn depth_of(pixel: Pixel) -> Depth {
    match pixel {
        Pixel::Bgrx | Pixel::Nv12 => Depth::Eight,
        Pixel::Bgra => Depth::EightSeeThrough,
        Pixel::Xrgb210 | Pixel::P010 => Depth::Ten,
        Pixel::RgbaF16 => Depth::Half,
    }
}

pub const fn lent_in(depth: Depth) -> vde_render::Depth {
    match depth {
        Depth::Eight | Depth::EightSeeThrough => vde_render::Depth::Eight,
        Depth::Ten => vde_render::Depth::Ten,
        Depth::Half => vde_render::Depth::Half,
    }
}

pub const fn film_of(pixel: Pixel) -> Option<u32> {
    match pixel {
        Pixel::Nv12 => Some(DmaBuf::NV12),
        Pixel::P010 => Some(DmaBuf::P010),
        Pixel::Bgrx | Pixel::Bgra | Pixel::Xrgb210 | Pixel::RgbaF16 => None,
    }
}

pub fn wanted(
    light: Option<&Light>,
    is_a_window: bool,
    held: Option<(Pixel, Colours)>,
) -> Vec<(Pixel, Colours)> {
    let is_hdr = light.is_some_and(|light| light.is_hdr);
    let is_wide = light.is_some_and(reaches_past_srgb);

    [
        (is_hdr, (Pixel::Xrgb210, Colours::PQ)),
        (is_hdr || is_wide, (Pixel::RgbaF16, Colours::LINEAR)),
        (is_wide, (Pixel::Xrgb210, Colours::P3)),
        (is_hdr, (Pixel::P010, Colours::FILM_IN_PQ)),
        (!is_hdr, (Pixel::Nv12, Colours::FILM)),
        (is_a_window, (Pixel::Bgra, Colours::SRGB)),
        (true, (Pixel::Bgrx, Colours::SRGB)),
    ]
    .into_iter()
    .filter_map(|(is_wanted, look)| (is_wanted || held == Some(look)).then_some(look))
    .collect()
}

pub fn offered(
    wanted: &[(Pixel, Colours)],
    written_by: impl Fn(Pixel) -> (Vec<u64>, bool),
) -> Vec<Look> {
    wanted
        .iter()
        .filter_map(|&(pixel, colours)| {
            let (modifiers, is_in_memory) = written_by(pixel);

            (is_in_memory || !modifiers.is_empty()).then_some(Look {
                pixel,
                colours,
                modifiers,
                is_in_memory,
            })
        })
        .collect()
}

pub fn without_films(offer: &Offer) -> Offer {
    let mut offer = offer.clone();

    offer.looks.retain(|look| !look.pixel.is_in_yuv());
    offer
}

pub fn without_the_gpu(offer: &Offer) -> Offer {
    let mut offer = offer.clone();

    for look in &mut offer.looks {
        look.modifiers.clear();
    }

    offer.looks.retain(|look| look.is_in_memory);
    offer
}

pub fn writing(colours: Colours, light: &Light) -> Writing {
    let gamut = match colours.corners {
        Corners::Bt709 => Gamut::Bt709,
        Corners::DisplayP3 => Gamut::DisplayP3,
        Corners::Bt2020 => Gamut::Bt2020,
    };

    match colours.curve {
        Curve::Srgb | Curve::Bt709 => Writing::Srgb(gamut),
        Curve::Linear => Writing::Linear(gamut),

        Curve::Pq => {
            let Nits { white, brightest } = nits_of(light);

            Writing::Pq {
                white_nits: white,
                brightest_nits: brightest,
            }
        }
    }
}

pub fn nits_of(light: &Light) -> Nits {
    let white = light.white_nits.clamp(1, MOST_NITS);
    let brightest = light.brightest_nits.clamp(white, MOST_NITS);

    Nits { white, brightest }
}

fn reaches_past_srgb(light: &Light) -> bool {
    const MARGIN_OF_A_MEASUREMENT: f64 = 20_000.0;
    const SRGB: [(i32, i32); 3] = [(640_000, 330_000), (300_000, 600_000), (150_000, 60_000)];

    let point = |(x, y): (i32, i32)| (f64::from(x), f64::from(y));
    let [red, green, blue] = SRGB.map(point);

    [light.red, light.green, light.blue]
        .map(point)
        .into_iter()
        .any(|corner| {
            [(red, green), (green, blue), (blue, red)]
                .into_iter()
                .any(|(from, to)| {
                    let (along_x, along_y) = (to.0 - from.0, to.1 - from.1);
                    let (x, y) = (corner.0 - from.0, corner.1 - from.1);

                    let outward = (along_y * x - along_x * y) / along_x.hypot(along_y);

                    outward > MARGIN_OF_A_MEASUREMENT
                })
        })
}

#[cfg(test)]
mod tests;
