use vde_core::{Chord, Key, Modifiers, Rect, Size};
use vde_toolkit::{Command, widgets::Icon};

use crate::{marks::Tool, tools, words};

pub fn arrows<M>(
    moved: fn(i32, i32) -> M,
    sized: fn(i32, i32) -> M,
) -> impl Iterator<Item = Command<M>> {
    type Word = fn() -> &'static str;
    type Way = (Key, Icon, [Word; 4], (i32, i32));

    const WAYS: [Way; 4] = [
        (
            Key::Left,
            Icon::Left,
            [
                words::move_left,
                words::move_far_left,
                words::move_corner_left,
                words::move_corner_far_left,
            ],
            (-1, 0),
        ),
        (
            Key::Right,
            Icon::Right,
            [
                words::move_right,
                words::move_far_right,
                words::move_corner_right,
                words::move_corner_far_right,
            ],
            (1, 0),
        ),
        (
            Key::Up,
            Icon::Up,
            [
                words::move_up,
                words::move_far_up,
                words::move_corner_up,
                words::move_corner_far_up,
            ],
            (0, -1),
        ),
        (
            Key::Down,
            Icon::Down,
            [
                words::move_down,
                words::move_far_down,
                words::move_corner_down,
                words::move_corner_far_down,
            ],
            (0, 1),
        ),
    ];
    const FAR: i32 = 10;

    WAYS.into_iter().flat_map(
        move |(key, icon, [near, far, corner, corner_far], (across, down))| {
            [
                Command::new(icon, near(), moved(across, down))
                    .on(Chord::new(Modifiers::NONE, key)),
                Command::new(icon, far(), moved(across * FAR, down * FAR))
                    .on(Chord::new(Modifiers::CONTROL, key)),
                Command::new(icon, corner(), sized(across, down))
                    .on(Chord::new(Modifiers::SHIFT, key)),
                Command::new(icon, corner_far(), sized(across * FAR, down * FAR))
                    .on(Chord::new(Modifiers::CONTROL | Modifiers::SHIFT, key)),
            ]
        },
    )
}

pub fn steps<M: 'static>(moved: fn(i32, i32) -> M) -> impl Iterator<Item = Command<M>> {
    arrows(moved, moved).filter(|command| {
        command
            .chord
            .is_some_and(|chord| !chord.held.has(Modifiers::SHIFT))
    })
}

pub fn choosing<M>(chooses: fn(bool) -> M) -> [Command<M>; 2] {
    [
        (Icon::Down, words::choose_the_next(), true, Key::PageDown),
        (Icon::Up, words::choose_the_one_before(), false, Key::PageUp),
    ]
    .map(|(icon, name, is_forward, key)| {
        Command::new(icon, name, chooses(is_forward)).on(Chord::new(Modifiers::NONE, key))
    })
}

pub fn putting_down<M>(means: M) -> Command<M> {
    Command::new(Icon::Pencil, words::mark_with_the_keys(), means)
        .on(Chord::new(Modifiers::NONE, Key::Letter('m')))
}

pub fn told_of_a_mark(tool: Tool, area: Rect) -> String {
    let (_, name, _) = tools::told(tool);

    words::mark_at(area.origin.x, area.origin.y, name, told_size(area.size))
}

pub fn told_size(Size { width, height }: Size) -> String {
    format!("{width} × {height}")
}
