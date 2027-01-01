use vde_core::{Rgb, Size};
use vde_widgets::{Rect, Sketch};

pub fn draw_a_frame_over(
    picture: Rect,
    frame: vde_core::Rect,
    whole: Size,
    on: &mut Sketch<'_>,
) -> Rect {
    let across =
        |at: i32| (picture.x + at as f32 / whole.width.max(1) as f32 * picture.width).round();
    let down =
        |at: i32| (picture.y + at as f32 / whole.height.max(1) as f32 * picture.height).round();

    let (left, top) = (across(frame.origin.x), down(frame.origin.y));

    let framed = Rect::new(
        left,
        top,
        across(frame.right()) - left,
        down(frame.bottom()) - top,
    );

    draw_the_frame(picture, framed, on);
    framed
}

fn draw_the_frame(picture: Rect, frame: Rect, on: &mut Sketch<'_>) {
    const DARK: f32 = 0.6;
    const FAINT: f32 = 0.35;
    const LONG: f32 = 18.0;
    const THICK: f32 = 3.0;
    const BLACK: Rgb = Rgb::new(0, 0, 0);
    const WHITE: Rgb = Rgb::new(255, 255, 255);

    let rect = Rect::new;
    let around = [
        rect(picture.x, picture.y, picture.width, frame.y - picture.y),
        rect(
            picture.x,
            frame.bottom(),
            picture.width,
            picture.bottom() - frame.bottom(),
        ),
        rect(picture.x, frame.y, frame.x - picture.x, frame.height),
        rect(
            frame.right(),
            frame.y,
            picture.right() - frame.right(),
            frame.height,
        ),
    ];

    for part in around {
        if part.width > 0.0 && part.height > 0.0 {
            on.faded(part, BLACK, DARK, 0.0);
        }
    }

    let thin = on.thin();

    for third in [1.0, 2.0] {
        let x = (frame.x + frame.width * third / 3.0).round();
        let y = (frame.y + frame.height * third / 3.0).round();

        on.faded(rect(x, frame.y, thin, frame.height), WHITE, FAINT, 0.0);
        on.faded(rect(frame.x, y, frame.width, thin), WHITE, FAINT, 0.0);
    }

    on.border(frame, WHITE, 0.0, thin);

    let thick = on.of(THICK).round().min(frame.width).min(frame.height);
    let (wide, tall) = (
        on.of(LONG).min(frame.width / 3.0).max(thick),
        on.of(LONG).min(frame.height / 3.0).max(thick),
    );
    let (last_x, last_y) = (frame.right() - thick, frame.bottom() - thick);
    let middle_x = frame.x + (frame.width - wide) / 2.0;
    let middle_y = frame.y + (frame.height - tall) / 2.0;

    for y in [frame.y, last_y] {
        for x in [frame.x, middle_x, frame.right() - wide] {
            on.fill(rect(x, y, wide, thick), WHITE, 0.0);
        }
    }

    for x in [frame.x, last_x] {
        for y in [frame.y, middle_y, frame.bottom() - tall] {
            on.fill(rect(x, y, thick, tall), WHITE, 0.0);
        }
    }
}
