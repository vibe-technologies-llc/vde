use hayro::{
    RenderCache, RenderSettings,
    hayro_interpret::{InterpreterSettings, TransformExt},
    hayro_syntax::page::Page,
    kurbo::Affine,
    render_into,
    vello_cpu::{
        Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit,
        color::palette::css::WHITE,
    },
};

use crate::said::{Cut, Spot, Tint};

pub(crate) fn drawn<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    cut: &Cut,
    pictures: &[Spot],
) -> Vec<u8> {
    let (width, height) = page.render_dimensions();

    let (across, down) = (
        f64::from(cut.whole.0) / f64::from(width),
        f64::from(cut.whole.1) / f64::from(height),
    );

    let transform = Affine::translate((-f64::from(cut.from.0), -f64::from(cut.from.1)))
        * Affine::scale_non_uniform(across, down)
        * page.initial_transform(true).to_kurbo();

    let size = (cut.size.0 as u16, cut.size.1 as u16);
    let mut context = RenderContext::new(size.0, size.1);

    render_into(
        page,
        cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &mut context,
        transform,
    );
    context.flush();

    let mut pixmap = Pixmap::new(size.0, size.1);

    context.render_with(
        &mut pixmap,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(WHITE),
            ..RasterizerSettings::default()
        },
    );

    let mut bytes = pixmap.data_as_u8_slice().to_vec();

    match cut.tint {
        Tint::AsWritten => {
            for [red, _, blue, _] in bytes.as_chunks_mut::<4>().0 {
                std::mem::swap(red, blue);
            }
        }

        Tint::Dark { paper, ink } => {
            let kept: Vec<Spot> = pictures
                .iter()
                .filter(|picture| !fills_the_page(picture, (width, height)))
                .map(|picture| seen_in(picture, cut, (across as f32, down as f32)))
                .collect();

            darkens(&mut bytes, cut.size.0 as usize, (paper, ink), &kept);
        }
    }

    bytes
}

fn fills_the_page(picture: &Spot, (width, height): (f32, f32)) -> bool {
    const MOST_OF_IT: f32 = 0.7;

    picture.width() * picture.height() > MOST_OF_IT * width * height
}

fn seen_in(picture: &Spot, cut: &Cut, (across, down): (f32, f32)) -> Spot {
    let (left, top) = (cut.from.0 as f32, cut.from.1 as f32);

    Spot {
        left: picture.left * across - left,
        top: picture.top * down - top,
        right: picture.right * across - left,
        bottom: picture.bottom * down - top,
    }
}

fn darkens(bytes: &mut [u8], width: usize, (paper, ink): ([u8; 3], [u8; 3]), kept: &[Spot]) {
    let tone = |place: usize| {
        let (from, to) = (i32::from(paper[place]), i32::from(ink[place]));

        std::array::from_fn::<u8, 256, _>(|light| {
            (from + (to - from) * light as i32 / 255).clamp(0, 255) as u8
        })
    };
    let [reds, greens, blues] = [tone(0), tone(1), tone(2)];

    for (row, pixels) in bytes.chunks_exact_mut(width * 4).enumerate() {
        let down = row as f32 + 0.5;
        let on_this_row: Vec<&Spot> = kept
            .iter()
            .filter(|spot| down >= spot.top && down < spot.bottom)
            .collect();

        for (column, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [red, green, blue, alpha] = *pixel;
            let across = column as f32 + 0.5;
            let is_of_a_picture = on_this_row
                .iter()
                .any(|spot| across >= spot.left && across < spot.right);

            if is_of_a_picture {
                *pixel = [blue, green, red, alpha];
                continue;
            }

            let turned =
                255 - i16::from(red.max(green).max(blue)) - i16::from(red.min(green).min(blue));
            let turned = |part: u8| usize::from((i16::from(part) + turned).clamp(0, 255) as u8);

            *pixel = [
                blues[turned(blue)],
                greens[turned(green)],
                reds[turned(red)],
                alpha,
            ];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::darkens;
    use crate::said::Spot;

    const PAPER: [u8; 3] = [20, 20, 24];
    const INK: [u8; 3] = [220, 220, 224];

    fn darkened(pixel: [u8; 4], kept: &[Spot]) -> [u8; 4] {
        let mut bytes = pixel;

        darkens(&mut bytes, 1, (PAPER, INK), kept);
        bytes
    }

    #[test]
    fn white_becomes_the_dark_paper_black_the_ink_and_a_colour_keeps_its_hue() {
        let [blue, green, red, alpha] = darkened([120, 0, 0, 255], &[]);

        assert_eq!(darkened([255, 255, 255, 255], &[]), [24, 20, 20, 255]);
        assert_eq!(darkened([0, 0, 0, 255], &[]), [224, 220, 220, 255]);
        assert!(red > green && red > blue, "{red} {green} {blue}");
        assert_eq!(alpha, 255);
    }

    #[test]
    fn a_picture_on_a_dark_page_keeps_its_colours() {
        let whole = Spot {
            right: 1.0,
            bottom: 1.0,
            ..Spot::default()
        };

        assert_eq!(darkened([10, 20, 200, 255], &[whole]), [200, 20, 10, 255]);
    }
}
