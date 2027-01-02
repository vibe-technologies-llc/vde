use std::{
    os::fd::AsFd,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, poll};
use vde_color::{Described, Display, Stored};
use vde_core::{Rect, Rgba, Seen, Size};
use vde_vk::{Onto, Place};

use crate::{Depth, Image, Picture, Quad, Renderer, Scene};

fn checkered(renderer: &Renderer, size: Size) -> Picture {
    let picture = renderer.picture_in(size, Depth::Eight, false).unwrap();

    picture
        .fill(size.width.unsigned_abs() * 4, |bytes| {
            for (at, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let at = at as i32;
                let (x, y) = (at % size.width, at / size.width);

                *pixel = [
                    (x * 7) as u8,
                    (y * 5) as u8,
                    ((x / 8 + y / 8) * 40) as u8,
                    255,
                ];
            }

            Ok(())
        })
        .unwrap();
    picture
}

fn desktop_from(view: Rect, wallpaper: &Picture, size: Size, moved: i32) -> Scene {
    let mut scene = Scene::default();
    let seen_from = |x: i32, y: i32, width, height| {
        Rect::new(x - view.origin.x, y - view.origin.y, width, height)
    };
    let image = |area| Image {
        area,
        seen: Seen::WHOLE,
        picture: wallpaper.clone(),
        opacity: 1.0,
        colours: Described::SRGB,
        stored: Stored::default(),
        is_opaque: true,
    };

    scene.image(image(seen_from(0, 0, size.width, size.height)));

    for at in 0..6 {
        let (x, y) = (at * size.width / 8, at * size.height / 9);

        scene.quad(Quad {
            area: seen_from(x, y, size.width / 3, size.height / 3),
            colour: Rgba::opaque(40 + at as u8 * 30, 44, 200 - at as u8 * 20),
            corner: 0,
        });
    }

    let (wide, tall) = (size.width / 8, size.height / 8);

    scene.image(image(seen_from(
        size.width / 2 - wide / 2 + moved,
        size.height / 2 - tall / 2,
        wide,
        tall,
    )));
    scene
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_part_drawn_alone_is_what_the_whole_shows_there_but_for_the_grain_of_its_dither() {
    const WHOLE: Size = Size {
        width: 160,
        height: 120,
    };

    let renderer = Renderer::open_to_draw().unwrap();
    let wallpaper = checkered(&renderer, WHOLE);

    let pixels_of = |view: Rect| {
        let mut canvas = renderer
            .canvas_to_read(Onto::plain(view.size), &Display::SRGB)
            .unwrap();

        canvas
            .draw_to_read(&desktop_from(view, &wallpaper, WHOLE, 3))
            .unwrap();
        canvas.read().unwrap().unwrap().to_vec()
    };
    let whole = pixels_of(Rect::new(0, 0, WHOLE.width, WHOLE.height));

    for part in [
        Rect::new(0, 0, 40, 30),
        Rect::new(61, 37, 50, 44),
        Rect::new(120, 90, 40, 30),
    ] {
        let alone = pixels_of(part);

        for y in 0..part.size.height {
            let along = (part.size.width * 4) as usize;
            let in_whole = (((part.origin.y + y) * WHOLE.width + part.origin.x) * 4) as usize;
            let in_part = y as usize * along;

            let is_alike = alone[in_part..][..along]
                .iter()
                .zip(&whole[in_whole..][..along])
                .all(|(alone, whole)| alone.abs_diff(*whole) <= 1);

            assert!(is_alike, "{part:?} {y}");
        }
    }
}

#[test]
#[ignore = "measures what a region costs beside its whole screen"]
fn what_a_region_costs_beside_its_whole_screen() {
    const SCREEN: Size = Size {
        width: 2560,
        height: 1440,
    };
    const TIMES: i32 = 200;

    let renderer = Renderer::open(None).unwrap();
    let wallpaper = checkered(&renderer, SCREEN);

    for (name, part) in [
        ("the whole screen", Rect::new(0, 0, 2560, 1440)),
        ("a quarter of it", Rect::new(640, 360, 1280, 720)),
        ("a sixteenth of it", Rect::new(960, 540, 640, 360)),
    ] {
        let modifiers = renderer.modifiers(part.size).unwrap();

        let mut canvas = renderer
            .canvas(part.size, &modifiers, &Display::SRGB)
            .unwrap();

        let mut measure = |case: &str, scene_at: &dyn Fn(i32) -> Scene| {
            let scenes: Vec<Scene> = (0..TIMES).map(scene_at).collect();
            let mut spent: Vec<Duration> = scenes
                .iter()
                .enumerate()
                .map(|(at, scene)| {
                    let onto = if at % 2 == 0 {
                        Place::First
                    } else {
                        Place::Second
                    };
                    let began = Instant::now();

                    if let Some(done) = canvas.draw(scene, onto).unwrap() {
                        let mut polled = [PollFd::from_borrowed_fd(done.as_fd(), PollFlags::IN)];

                        poll(&mut polled, None).unwrap();
                    }

                    began.elapsed()
                })
                .collect();

            spent.sort();
            eprintln!(
                "{name}, {case}: median {:?}, best {:?}",
                spent[spent.len() / 2],
                spent[0]
            );
        };

        measure("all of it changes", &|time| {
            let light = (time % 200) as u8;
            let mut scene = desktop_from(part, &wallpaper, SCREEN, 0);

            scene.quad(Quad {
                area: Rect::new(0, 0, part.size.width, part.size.height),
                colour: Rgba {
                    alpha: 100,
                    ..Rgba::opaque(light, light, light)
                },
                corner: 0,
            });
            scene
        });
        measure("a window of an eighth moves", &|time| {
            desktop_from(part, &wallpaper, SCREEN, time % 40)
        });

        let still = desktop_from(part, &wallpaper, SCREEN, 0);
        let began = Instant::now();

        canvas.draw(&still, Place::First).unwrap();

        for _ in 0..TIMES {
            assert!(canvas.stays_as_it_was(&still).unwrap());
        }

        eprintln!(
            "{name}, nothing changes: {:?} each",
            began.elapsed() / TIMES.unsigned_abs()
        );
    }
}
