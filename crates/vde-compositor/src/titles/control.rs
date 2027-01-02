use vde_core::{Rect, Rgb, Scale};
use vde_render::{Letters, Round, Scene, Sketched};
use vde_theme::mixed;
use vde_widgets::{Icon, Ink, Sketch};

use super::{Titles, rect_of};
use crate::{
    shell::{
        ControlLayout, ControlLook, ControlPart, Hearing, LEVELS, SeenControl, cells_of, clock_of,
        size_said,
    },
    words,
};

const SHADOW: f32 = 26.0;

impl Titles {
    pub fn draw_a_control(
        &self,
        seen: &SeenControl,
        letters: &Letters,
        (area, scale): (Rect, Scale),
        scene: &mut Scene,
    ) {
        let mut measures = self.measures.borrow_mut();

        let measure = measures
            .entry(scale)
            .or_insert_with(|| letters.measure(scale.factor() as f32));
        let mut on = Sketch::new(&self.head.wear, measure);

        draw_the_control(&mut on, seen.look, area);

        scene.round(Some(Round {
            window: rect_of(area.inset(-scale.to_physical(SHADOW as i32))),
            corner: 0.0,
            opacity: seen.opacity,
        }));
        scene.sketched(Sketched {
            shapes: on.finished(),
            from: (area.origin.x as f32, area.origin.y as f32),
            scale: scale.factor() as f32,
            stretched: (1.0, 1.0),
        });
        scene.round(None);
    }
}

fn draw_the_control(on: &mut Sketch<'_>, look: ControlLook, area: Rect) {
    const CORNER: f32 = 11.0;
    const CORNER_OF_A_BUTTON: f32 = 7.0;
    const SIDE_OF_A_SIGN: f32 = 14.0;
    const SIDE_OF_THE_SQUARE: f32 = 9.0;
    const ROOM_OF_THE_SQUARE: f32 = 13.0;
    const TINT: f32 = 0.18;
    const LEAST_TO_BE_SEEN: f32 = 0.5;

    let wear = on.wear;
    let whole = vde_widgets::Rect::new(0.0, 0.0, area.size.width as f32, area.size.height as f32);
    let ControlLayout {
        dot,
        time,
        size_of_the_film,
        line,
        pause,
        computer,
        microphone,
        wave,
        stop,
        muted,
        ..
    } = ControlLayout::of(on.measure, &look);

    let tinted = mixed(wear.ground, wear.danger, TINT);

    on.card(whole, wear.bar, on.of(CORNER));

    if look.is_paused {
        on.border(dot, wear.faint, dot.height / 2.0, on.of(2.0));
    } else {
        on.fill(dot, wear.danger, dot.height / 2.0);
    }

    let ink = if look.is_paused {
        wear.faint
    } else {
        wear.text
    };

    in_cells(
        &clock_of(look.seconds),
        time,
        Ink::of(ink, wear.bar).bold(),
        on,
    );

    if let Some(muted) = muted.filter(|_| look.unfolded < LEAST_TO_BE_SEEN) {
        let share = 1.0 - look.unfolded / LEAST_TO_BE_SEEN;

        on.icon_within(
            muted,
            SIDE_OF_A_SIGN,
            Icon::MicrophoneOff,
            mixed(wear.bar, wear.faint, share),
            wear.bar,
        );
    }

    if look.unfolded < LEAST_TO_BE_SEEN {
        return;
    }

    let share = (look.unfolded - LEAST_TO_BE_SEEN) / (1.0 - LEAST_TO_BE_SEEN);
    let seen = |colour: Rgb| mixed(wear.bar, colour, share);
    let before = on.clip_within(whole);
    let chosen = mixed(wear.ground, wear.accent, TINT);
    let heard = |is_on: Option<bool>| {
        if is_on == Some(true) {
            chosen
        } else {
            wear.bar
        }
    };
    let Hearing {
        computer: hears_the_computer,
        microphone: hears_the_microphone,
        ..
    } = look.hearing;

    let ears = [
        (
            ControlPart::Computer,
            computer,
            hears_the_computer,
            (Icon::Loud, Icon::Silent),
        ),
        (
            ControlPart::Microphone,
            microphone,
            hears_the_microphone,
            (Icon::Microphone, Icon::MicrophoneOff),
        ),
    ];

    if let (Some(at), Some(kilobytes)) = (size_of_the_film, look.kilobytes) {
        in_cells(
            &size_said(kilobytes),
            at,
            Ink::of(seen(wear.faint), wear.bar),
            on,
        );
    }

    on.fill(line, seen(wear.line), 0.0);

    for (part, rect, is_on, (loud, silent)) in ears {
        let Some(rect) = rect else {
            continue;
        };
        let ground = seen(lit(look, part, heard(is_on), wear.text));
        let (sign, ink) = if is_on == Some(true) {
            (loud, wear.accent_ink)
        } else {
            (silent, wear.faint)
        };

        on.fill(rect, ground, on.of(CORNER_OF_A_BUTTON));
        on.icon_within(rect, SIDE_OF_A_SIGN, sign, seen(ink), ground);
    }

    if let Some(wave) = wave {
        let colour = if hears_the_microphone == Some(true) && !look.is_paused {
            wear.accent
        } else {
            wear.faint
        };

        draw_what_is_heard(&look.hearing, wave, seen(colour), on);
    }

    for (part, rect, rests) in [
        (ControlPart::Pause, pause, wear.bar),
        (ControlPart::Stop, stop, tinted),
    ] {
        let ground = seen(lit(look, part, rests, wear.text));

        if ground != wear.bar {
            on.fill(rect, ground, on.of(CORNER_OF_A_BUTTON));
        }
    }

    let sign = if look.is_paused {
        Icon::Playing
    } else {
        Icon::Paused
    };
    let ground = seen(lit(look, ControlPart::Pause, wear.bar, wear.text));

    on.icon_within(pause, SIDE_OF_A_SIGN, sign, seen(wear.text), ground);

    let ground = seen(lit(look, ControlPart::Stop, tinted, wear.text));
    let side = on.of(SIDE_OF_THE_SQUARE).round();
    let room = on.of(ROOM_OF_THE_SQUARE);

    let square = vde_widgets::Rect::new(
        (stop.x + on.of(10.0) + (room - side) / 2.0).round(),
        (stop.y + (stop.height - side) / 2.0).round(),
        side,
        side,
    );
    let words_at = (stop.x + on.of(10.0 + 8.0) + room).round();

    on.fill(square, seen(wear.danger), on.of(2.0));
    on.left(
        vde_widgets::Rect::new(words_at, stop.y, stop.right() - words_at, stop.height),
        words::stop_recording(),
        Ink::of(seen(wear.danger), ground).bold(),
    );
    on.clip_to(before);
}

fn in_cells(text: &str, within: vde_widgets::Rect, ink: Ink, on: &mut Sketch<'_>) {
    for (letter, x, width) in cells_of(text, on.measure).0 {
        let cell = vde_widgets::Rect::new(within.x + x, within.y, width, within.height);

        on.middle(cell, letter.encode_utf8(&mut [0; 4]), ink);
    }
}

fn draw_what_is_heard(
    hearing: &Hearing,
    within: vde_widgets::Rect,
    colour: Rgb,
    on: &mut Sketch<'_>,
) {
    const THICK: f32 = 1.25;

    let thick = on.of(THICK);
    let middle = within.y + within.height / 2.0;
    let highest = (within.height - thick) / 2.0;
    let side_of = |at: usize| {
        if (at + usize::from(hearing.count)).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        }
    };
    let apart = within.width / (LEVELS - 1) as f32;

    on.curve(within, thick, colour, 0.0, |across| {
        let at = (across / apart).clamp(0.0, (LEVELS - 1) as f32);
        let before = (at as usize).min(LEVELS - 2);

        let share = (1.0 - ((at - before as f32) * std::f32::consts::PI).cos()) / 2.0;
        let height = |at: usize| side_of(at) * hearing.levels[at];

        Some(middle - highest * (height(before) * (1.0 - share) + height(before + 1) * share))
    });
}

fn lit(look: ControlLook, part: ControlPart, rests: Rgb, text: Rgb) -> Rgb {
    const POINTED: f32 = 0.07;
    const HELD: f32 = 0.14;

    let is_lit = look.pointed == Some(part) && look.held.is_none_or(|held| held == part);

    match (is_lit, look.held == Some(part)) {
        (true, true) => mixed(mixed(rests, text, POINTED), text, HELD),
        (true, false) => mixed(rests, text, POINTED),
        _ => rests,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use vde_color::Display;
    use vde_config::Settings;
    use vde_core::{Rect, Scale, Size};
    use vde_render::{Half, Quad, Renderer, Scene, Writing};
    use vde_theme::{Appearance, Wear};

    use crate::{
        shell::{ControlLayout, ControlLook, ControlPart, Hearing, LEVELS, Order, SeenControl},
        titles::{Letterhead, Titles},
    };

    const AT_REST: ControlLook = ControlLook {
        seconds: 754,
        kilobytes: Some(18_400),
        hearing: Hearing {
            computer: Some(true),
            microphone: Some(true),
            levels: [0.1, 0.3, 0.5, 0.8, 0.9, 0.5, 0.6, 1.0, 0.7, 0.4, 0.2, 0.3],
            count: 0,
        },
        is_paused: false,
        pointed: None,
        held: None,
        unfolded: 1.0,
    };

    const MUTED: Hearing = Hearing {
        computer: Some(true),
        microphone: Some(false),
        levels: [0.0; LEVELS],
        count: 0,
    };

    fn titles(appearance: Appearance, renderer: &Renderer) -> Titles {
        let settings = Settings {
            appearance,
            ..Settings::default()
        };
        let head = Letterhead {
            wear: Wear::of(settings.theme()),
            writing: Writing {
                font: None,
                fixed_font: None,
                share: 1.0,
                fixed_share: 1.0,
                letter_spacing: 0.0,
                line_spacing: 0.0,
            },
            order: Order::default(),
        };

        Titles::of(head, renderer.letters())
    }

    fn lies_at(look: ControlLook, (x, y): (i32, i32), scale: Scale, renderer: &Renderer) -> Rect {
        let measure = renderer.letters().measure(scale.factor() as f32);
        let (width, height) = ControlLayout::of(&measure, &look).size;

        Rect::new(x, y, width as i32, height as i32)
    }

    fn ground(size: Size, titles: &Titles) -> Scene {
        let mut scene = Scene::default();

        scene.quad(Quad {
            area: Rect {
                size,
                ..Rect::default()
            },
            colour: titles.head.wear.floor.into(),
            corner: 0,
        });
        scene
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn another_second_draws_nothing_but_the_digits_that_changed() {
        let size = Size {
            width: 800,
            height: 600,
        };
        let renderer = Renderer::open(None).unwrap();
        let titles = titles(Appearance::Dark, &renderer);

        let modifiers = renderer.modifiers(size).unwrap();
        let mut canvas = renderer.canvas(size, &modifiers, &Display::SRGB).unwrap();
        let area = lies_at(AT_REST, (300, 200), Scale::ONE, &renderer);

        for (half, seconds) in [(Half::First, 754), (Half::Second, 754), (Half::First, 755)] {
            let mut scene = ground(size, &titles);
            let seen = SeenControl {
                area,
                look: ControlLook { seconds, ..AT_REST },
                opacity: 1.0,
            };

            titles.draw_a_control(&seen, renderer.letters(), (area, Scale::ONE), &mut scene);
            canvas.draw(&scene, half).unwrap();
        }

        let changed = canvas.changed();

        assert!(!changed.is_empty());

        for part in changed {
            assert!(area.contains(part), "{part:?} past {area:?}");
            assert!(part.size.width <= 12, "{part:?}");
        }
    }

    #[test]
    #[ignore = "draws with a graphics card and is looked at by a person"]
    fn the_control_is_drawn_in_every_state() {
        const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

        fs::create_dir_all(INTO).unwrap();

        let renderer = Renderer::open(None).unwrap();
        let size = Size {
            width: 1760,
            height: 1000,
        };
        let pointed = |part| ControlLook {
            pointed: Some(part),
            ..AT_REST
        };
        let looks = [
            AT_REST,
            pointed(ControlPart::Pause),
            pointed(ControlPart::Stop),
            ControlLook {
                held: Some(ControlPart::Stop),
                ..pointed(ControlPart::Stop)
            },
            ControlLook {
                is_paused: true,
                ..AT_REST
            },
            ControlLook {
                unfolded: 0.0,
                ..AT_REST
            },
            ControlLook {
                hearing: MUTED,
                ..AT_REST
            },
            ControlLook {
                hearing: MUTED,
                unfolded: 0.0,
                ..AT_REST
            },
            ControlLook {
                kilobytes: None,
                hearing: Hearing {
                    computer: None,
                    microphone: None,
                    ..MUTED
                },
                ..AT_REST
            },
            ControlLook {
                seconds: 36_754,
                ..AT_REST
            },
        ];

        for (name, appearance) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let titles = titles(appearance, &renderer);
            let mut scene = ground(size, &titles);
            let mut x = 30;

            for factor in [1.0, 1.25, 2.0] {
                let scale = Scale::nearest(factor).unwrap();

                for (place, look) in (0..).zip(looks) {
                    let at = (x, 30 + place * scale.to_physical(46));
                    let area = lies_at(look, at, scale, &renderer);
                    let opacity = if look.unfolded > 0.0 { 1.0 } else { 0.8 };

                    let seen = SeenControl {
                        area,
                        look,
                        opacity,
                    };

                    titles.draw_a_control(&seen, renderer.letters(), (area, scale), &mut scene);
                }

                x += scale.to_physical(390) + 20;
            }

            let modifiers = renderer.modifiers(size).unwrap();
            let mut canvas = renderer.canvas(size, &modifiers, &Display::SRGB).unwrap();

            canvas.draw(&scene, Half::First).unwrap();

            let Size { width, height } = size;
            let mut written = format!("P6 {width} {height} 255\n").into_bytes();

            for [blue, green, red, _] in canvas.pixels().unwrap().unwrap().as_chunks::<4>().0 {
                written.extend([red, green, blue]);
            }

            let path = Path::new(INTO).join(format!("{name}-control-of-a-recording.ppm"));

            fs::write(path, written).unwrap();
        }
    }
}
