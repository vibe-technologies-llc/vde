use std::{
    collections::HashSet,
    hint::black_box,
    time::{Duration, Instant},
};

use vde_core::{Point, Rect, Size};
use vde_input::Input;
use vde_wm::Window;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1;

use super::{Desk, Pane, Program, screen};
use crate::shell::{Laid, Shell, Shown, Subject};

const WINDOWS: i32 = 30;
const SUPER: u16 = 125;
const LEFT: u16 = 0x110;

struct Full {
    desk: Desk,
    programs: Vec<(Program, Pane)>,
    now: Duration,
}

#[derive(Default)]
struct Spent(Vec<Duration>);

impl Spent {
    fn on<T>(&mut self, work: impl FnOnce() -> T) -> T {
        let began = Instant::now();
        let done = work();

        self.0.push(began.elapsed());
        done
    }

    fn told(mut self) -> String {
        self.0.sort_unstable();

        let micros = |share: usize| self.0[self.0.len() * share / 100].as_secs_f64() * 1e6;

        format!("{:7.2} µs, 99 of 100 {:7.2} µs", micros(50), micros(99))
    }
}

impl Full {
    fn new(has_glass: bool) -> Self {
        let mut desk = Desk::new();

        desk.shell.show_on(vec![Shown {
            size: Size {
                width: 2560,
                height: 1440,
            },
            ..screen("DP-1", 1.0)
        }]);

        let programs = (0..WINDOWS)
            .map(|place| {
                let mut program = desk.enter();

                let pane = program.opened(&mut desk, 500 + place * 7, 300 + place * 5);
                let _pointer = program.seat();

                if has_glass {
                    let region = program
                        .global::<WlCompositor>()
                        .create_region(&program.handle, ());

                    region.add(0, 0, 400, 300);
                    program
                        .global::<ExtBackgroundEffectManagerV1>()
                        .get_background_effect(&pane.surface, &program.handle, ())
                        .set_blur_region(Some(&region));
                    pane.surface.commit();
                }

                desk.talk(&mut program);
                (program, pane)
            })
            .collect();
        let mut full = Self {
            desk,
            programs,
            now: Duration::from_secs(10),
        };

        full.spreads_the_windows();
        full.takes_its_turn();
        full
    }

    fn spreads_the_windows(&mut self) {
        const IN_A_ROW: i32 = 6;

        let shell = &mut self.desk.shell;
        let windows: Vec<Window> = shell.desktop.lowest_first().copied().collect();

        for (place, window) in (0..).zip(windows) {
            let origin = Point {
                x: place % IN_A_ROW * 400,
                y: place / IN_A_ROW * 260,
            };

            shell.desktop.lies_at(
                window.id,
                Rect {
                    origin,
                    ..window.floating
                },
            );
        }

        shell.is_stale = true;
    }

    fn hears(&mut self, input: Input) {
        self.desk.shell.the_person_acts();
        self.desk.shell.hear(input, self.now);
    }

    fn moves(&mut self, step: i32) {
        const AROUND_THE_MIDDLE: [f64; 2] = [1200.0, 650.0];
        const PACE: [f64; 2] = [0.004, 0.0027];

        let [right, down] = [0, 1]
            .map(|way| AROUND_THE_MIDDLE[way] * PACE[way] * (f64::from(step) * PACE[way]).cos());

        self.hears(Input::Moved {
            right,
            down,
            bare: (right, down),
        });
    }

    fn takes_its_turn(&mut self) {
        let Self { desk, now, .. } = self;
        let shell = &mut desk.shell;

        shell.time_is(*now);
        shell.let_through_what_is_drawn();
        black_box(shell.forgotten());
        black_box(shell.unread());
        black_box(shell.discarded());
        black_box(shell.was_stale(*now));
        black_box(shell.has_the_pointer_moved());
        black_box(shell.what_fills("DP-1"));
        desk.display.flush_clients().unwrap();
    }

    fn reads(&mut self) {
        for (program, _) in &mut self.programs {
            if let Some(guard) = program.queue.prepare_read() {
                let _ = guard.read();
            }

            program.queue.dispatch_pending(&mut program.heard).unwrap();
        }
    }
}

fn a_frame_of(shell: &Shell) -> usize {
    shell
        .laid(Subject::AllAsItMoves)
        .iter()
        .filter(|laid| {
            matches!(laid, Laid::Picture(placed)
                if shell.hides_what_is_below(placed.surface)
                    && shell.blurred_behind(placed.surface).is_none())
        })
        .count()
}

fn measured(name: &str, mut full: Full) {
    const MOVEMENTS: i32 = 20_000;
    const MOVEMENTS_OF_A_FRAME: i32 = 7;

    let [mut movements, mut turns, mut frames] = [(); 3].map(|()| Spent::default());

    for step in 0..MOVEMENTS {
        full.now += Duration::from_millis(1);
        movements.on(|| full.moves(step));
        turns.on(|| full.takes_its_turn());

        if step % MOVEMENTS_OF_A_FRAME == 0 {
            frames.on(|| black_box(a_frame_of(&full.desk.shell)));
            full.reads();
        }
    }

    println!("{name}: a movement {}", movements.told());
    println!("{name}: its turn   {}", turns.told());
    println!("{name}: a frame    {}", frames.told());
}

#[test]
fn what_is_below_a_point_is_the_highest_of_all_that_is_drawn_there() {
    let mut full = Full::new(true);

    let (program, pane) = &mut full.programs[3];

    let _menu = program.opened_menu(&mut full.desk, &pane.shell, false);

    let shell = &full.desk.shell;
    let placed = shell.placed();
    let mut found = HashSet::new();

    for (x, y) in (0..1440)
        .step_by(17)
        .flat_map(|y| (0..2560).step_by(17).map(move |x| (x, y)))
    {
        let point = Point { x, y };
        let place = (f64::from(x), f64::from(y));

        let highest = placed
            .iter()
            .rev()
            .find(|placed| shell.is_hit(placed, point));
        let below = shell.below(place);

        assert_eq!(below.as_ref(), highest, "{point:?}");

        let Some(below) = below else {
            continue;
        };
        let origin = placed
            .iter()
            .find(|placed| placed.surface == below.surface)
            .unwrap()
            .area
            .origin;

        assert_eq!(
            shell.place_on(Some(below.surface), place),
            (f64::from(x - origin.x), f64::from(y - origin.y))
        );

        found.insert(below.surface);
    }

    assert!(found.len() > WINDOWS as usize, "{}", found.len());
}

#[test]
#[ignore = "measures how long a full desk takes"]
fn what_a_movement_and_a_frame_cost_over_thirty_windows() {
    measured("30 windows", Full::new(false));
    measured("with glass", Full::new(true));

    let mut dragged = Full::new(true);

    dragged.moves(0);
    dragged.hears(Input::Key {
        code: SUPER,
        is_pressed: true,
    });
    dragged.hears(Input::Button {
        code: LEFT,
        is_pressed: true,
    });

    let before = dragged.desk.areas();

    dragged.moves(0);

    assert_ne!(dragged.desk.areas(), before);

    measured("one dragged", dragged);
}
