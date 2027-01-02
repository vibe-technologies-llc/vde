use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{self, Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_aloud::{Act, Aloud, Bounds, Node, Program as AloudProgram, Role, State, States};
use vde_color::{Described, Display, Stored};
use vde_config::Settings;
use vde_core::{Point, Rect, Scale, Size};
use vde_input::{Abilities, Buttons, Drives, Input, Pen, TabletId, Tool, ToolKind, Touch};
use vde_protocol::client::{
    vde_asking_v1::VdeAskingV1,
    vde_locker_v1::VdeLockerV1,
    vde_press_v1::{self, FindStatus, VdePressV1},
    vde_remote_v1::VdeRemoteV1,
    vde_shell_v1::VdeShellV1,
};
use vde_render::{Image, Onto, Picture, Renderer, Scene, Writing};
use vde_theme::{Appearance, Wear, contrast};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_seat::WlSeat};
use zbus::{
    Connection as BusConnection, OwnedObjectPath, block_on, connection::Builder, interface,
};

use super::{Desk, Heard, Pointed, Program, Typed, parts::PART, screen};
use crate::{
    shell::{Fill, Laid, Order, Piece, PressWord, Subject},
    titles::{Letterhead, Titles, badge_colours, cut_of},
};

const ESCAPE: u16 = 1;
const BACKSPACE: u16 = 14;
const KEY_U: u16 = 22;
const KEY_A: u16 = 30;
const KEY_F: u16 = 33;
const KEY_J: u16 = 36;
const LEFT_SHIFT: u16 = 42;
const RIGHT_BUTTON: u16 = 0x111;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Find {
        request: u32,
        process: i32,
        width: i32,
        height: i32,
    },
    Press {
        request: u32,
        target: u32,
        is_secondary: bool,
    },
    Cancel {
        request: u32,
    },
}

impl Dispatch<VdePressV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdePressV1,
        event: vde_press_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_press_v1::Event::Find {
                request,
                process,
                width,
                height,
            } => heard.press_asked.push(Asked::Find {
                request,
                process,
                width,
                height,
            }),

            vde_press_v1::Event::Press {
                request,
                target,
                secondary,
            } => heard.press_asked.push(Asked::Press {
                request,
                target,
                is_secondary: secondary != 0,
            }),

            vde_press_v1::Event::Cancel { request } => {
                heard.press_asked.push(Asked::Cancel { request });
            }

            _ => {}
        }
    }
}

struct PressPart {
    program: Program,
    raw: VdePressV1,
}

impl PressPart {
    fn listens(desk: &mut Desk) -> Self {
        let mut program = desk.let_in(PART);

        let raw = program
            .global::<VdeShellV1>()
            .get_press(&program.handle, ());

        desk.talk(&mut program);

        Self { program, raw }
    }
}

fn key_events(typed: &[Typed]) -> Vec<(u32, bool)> {
    typed
        .iter()
        .filter_map(|event| match event {
            Typed::Key { code, is_pressed } => Some((*code, *is_pressed)),
            _ => None,
        })
        .collect()
}

#[test]
fn keys_are_taken_none_stuck_backspace_and_shift_right_click_work() {
    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 500, 400);
    let seat = app.global::<WlSeat>();
    let _keyboard = seat.get_keyboard(&app.handle, ());
    let _pointer = seat.get_pointer(&app.handle, ());
    let mut part = PressPart::listens(&mut desk);

    desk.talk(&mut app);
    app.heard.typed.clear();

    desk.shell.hear(
        Input::Key {
            code: KEY_A,
            is_pressed: true,
        },
        Duration::from_millis(10),
    );
    desk.talk(&mut app);

    assert_eq!(key_events(&app.heard.typed), [(u32::from(KEY_A), true)]);

    app.heard.typed.clear();

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    let Some(Asked::Find {
        request, process, ..
    }) = part.program.heard.press_asked.last().copied()
    else {
        panic!("expected Find");
    };

    assert_eq!(process, process::id() as i32);

    desk.shell.hear(
        Input::Key {
            code: KEY_A,
            is_pressed: false,
        },
        Duration::from_millis(15),
    );
    desk.talk(&mut app);

    assert_eq!(key_events(&app.heard.typed), [(u32::from(KEY_A), false)]);

    app.heard.typed.clear();

    for i in 0..27u32 {
        let x = 20 + (i % 9) as i32 * 45;
        let y = 20 + (i / 9) as i32 * 45;

        part.raw.target(request, i + 1, x, y, 40, 30);
    }

    part.raw.batch(request);
    part.raw.done(request, FindStatus::Ok);
    desk.talk(&mut part.program);

    let seen = desk.shell.seen_press().unwrap();

    assert_eq!(seen.badges.len(), 27);

    desk.shell.hear(
        Input::Key {
            code: KEY_F,
            is_pressed: true,
        },
        Duration::from_millis(20),
    );
    desk.shell.hear(
        Input::Key {
            code: KEY_F,
            is_pressed: false,
        },
        Duration::from_millis(25),
    );
    desk.talk(&mut app);

    assert!(key_events(&app.heard.typed).is_empty());

    let narrowed = desk.shell.seen_press().unwrap();

    assert!(narrowed.badges.len() < 27);
    assert!(narrowed.badges.iter().all(|b| b.typed_chars == 1));

    desk.shell.hear(
        Input::Key {
            code: BACKSPACE,
            is_pressed: true,
        },
        Duration::from_millis(30),
    );
    desk.shell.hear(
        Input::Key {
            code: BACKSPACE,
            is_pressed: false,
        },
        Duration::from_millis(35),
    );

    assert_eq!(desk.shell.seen_press().unwrap().badges.len(), 27);

    desk.shell.hear(
        Input::Key {
            code: KEY_F,
            is_pressed: true,
        },
        Duration::from_millis(40),
    );
    desk.shell.hear(
        Input::Key {
            code: KEY_F,
            is_pressed: false,
        },
        Duration::from_millis(45),
    );
    desk.shell.hear(
        Input::Key {
            code: LEFT_SHIFT,
            is_pressed: true,
        },
        Duration::from_millis(50),
    );
    desk.shell.hear(
        Input::Key {
            code: KEY_J,
            is_pressed: true,
        },
        Duration::from_millis(55),
    );
    desk.shell.hear(
        Input::Key {
            code: KEY_J,
            is_pressed: false,
        },
        Duration::from_millis(60),
    );
    desk.shell.hear(
        Input::Key {
            code: LEFT_SHIFT,
            is_pressed: false,
        },
        Duration::from_millis(65),
    );
    desk.talk(&mut part.program);
    desk.talk(&mut app);

    assert!(key_events(&app.heard.typed).is_empty());
    assert!(part.program.heard.press_asked.iter().any(
        |ask| matches!(ask, Asked::Press { request: r, is_secondary: true, .. } if *r == request)
    ));

    app.heard.pointed.clear();
    part.raw.click(request, 100, 100, 40, 30, 1);
    desk.talk(&mut part.program);
    desk.talk(&mut app);

    assert!(!desk.shell.is_pressing_by_letters());
    assert!(app.heard.pointed.iter().any(|event| matches!(
        event,
        Pointed::Button {
            code,
            is_pressed: true
        } if *code == u32::from(RIGHT_BUTTON)
    )));

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());

    desk.shell.hear(
        Input::Key {
            code: ESCAPE,
            is_pressed: true,
        },
        Duration::from_millis(80),
    );
    desk.shell.hear(
        Input::Key {
            code: ESCAPE,
            is_pressed: false,
        },
        Duration::from_millis(85),
    );
    desk.talk(&mut app);

    assert!(!desk.shell.is_pressing_by_letters());
    assert!(key_events(&app.heard.typed).is_empty());
}

#[test]
fn cancels_when_another_window_focuses_or_window_moves_or_closes() {
    let mut desk = Desk::new();

    let mut first = desk.enter();
    let mut second = desk.enter();

    let win1 = first.opened(&mut desk, 400, 300);
    let _win2 = second.opened(&mut desk, 400, 300);
    let mut part = PressPart::listens(&mut desk);

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());

    let other_id = *desk
        .shell
        .toplevels
        .iter()
        .find(|(_, t)| t.surface != desk.shell.seat.typed_into.unwrap())
        .unwrap()
        .0;

    desk.shell.desktop.raise(other_id);
    desk.shell.seat.typed_into = Some(desk.shell.toplevels[&other_id].surface);
    desk.shell.check_press_state();
    desk.talk(&mut part.program);

    assert!(!desk.shell.is_pressing_by_letters());

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());

    let focused_id = desk.shell.desktop.focused().unwrap().id;

    desk.shell
        .desktop
        .window_mut(focused_id)
        .unwrap()
        .floating
        .origin
        .x += 50;
    desk.shell.check_press_state();

    assert!(!desk.shell.is_pressing_by_letters());

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());

    win1.toplevel.destroy();
    win1.shell.destroy();
    win1.surface.destroy();
    desk.talk(&mut first);
    desk.shell.check_press_state();

    assert!(!desk.shell.is_pressing_by_letters());
}

#[test]
fn blocked_by_setting_lock_question_and_remote() {
    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = PressPart::listens(&mut desk);

    desk.shell.set_press_by_letters_enabled(false);
    desk.shell.press_by_letters(KEY_U);

    assert!(!desk.shell.is_pressing_by_letters());

    desk.shell.set_press_by_letters_enabled(true);
    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());

    let mut locker_part = desk.let_in(PART);

    let _locker: VdeLockerV1 = locker_part
        .global::<VdeShellV1>()
        .get_locker(&locker_part.handle, ());

    desk.talk(&mut locker_part);
    desk.shell.ask_to_lock();
    desk.shell.check_press_state();

    assert!(!desk.shell.is_pressing_by_letters());

    desk.shell.press_by_letters(KEY_U);

    assert!(!desk.shell.is_pressing_by_letters());

    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = PressPart::listens(&mut desk);

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());

    let mut asker = desk.let_in(PART);

    let question = asker.opened(&mut desk, 300, 200);

    asker.global::<VdeAskingV1>().ask(&question.surface);
    desk.talk(&mut asker);
    desk.shell.check_press_state();

    assert!(!desk.shell.is_pressing_by_letters());

    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = PressPart::listens(&mut desk);

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    let Some(Asked::Find { request, .. }) = part.program.heard.press_asked.last().copied() else {
        panic!("expected Find");
    };

    part.raw.target(request, 1, 20, 20, 80, 30);
    part.raw.batch(request);
    part.raw.done(request, FindStatus::Ok);
    desk.talk(&mut part.program);

    let mut remote_part = desk.let_in(PART);

    let remote: VdeRemoteV1 =
        remote_part
            .global::<VdeShellV1>()
            .get_remote(3, &remote_part.handle, ());

    desk.talk(&mut remote_part);
    part.program.heard.press_asked.clear();
    remote.key(u32::from(KEY_F), 1);
    remote.key(u32::from(KEY_F), 0);
    desk.talk(&mut remote_part);
    desk.talk(&mut part.program);

    assert!(desk.shell.is_pressing_by_letters());
    assert!(part.program.heard.press_asked.is_empty());
}

#[test]
#[ignore = "needs a GPU"]
fn two_screens_of_different_scale_and_rendered_pictures() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("one", 1.0), screen("two", 2.0)]);

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 800, 560);
    let mut part = PressPart::listens(&mut desk);

    if let Some(focused) = desk.shell.desktop.focused() {
        let id = focused.id;

        desk.shell.desktop.window_mut(id).unwrap().floating.origin = Point { x: 1300, y: 100 };
    }

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    let Some(Asked::Find { request, .. }) = part.program.heard.press_asked.last().copied() else {
        panic!("expected Find");
    };

    let controls = sample_controls();

    for (index, rect) in controls.iter().enumerate() {
        part.raw.target(
            request,
            index as u32 + 1,
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
    }

    part.raw.batch(request);
    part.raw.done(request, FindStatus::Ok);
    desk.talk(&mut part.program);

    let seen = desk.shell.seen_press().unwrap();

    assert_eq!(seen.badges.len(), controls.len());
    assert!(
        desk.shell
            .laid(Subject::AllAtRest)
            .iter()
            .any(|laid| matches!(laid, Laid::Plate(p) if p.fill == Fill::Press))
    );

    let out_dir = env::var_os("VDE_PRESS_PICTURES_DIR").map(PathBuf::from);
    let renderer = Renderer::open_to_draw().unwrap();

    let cases: &[(&str, Appearance, bool, f32, f64, bool)] = &[
        ("dark", Appearance::Dark, false, 1.0, 1.0, false),
        ("light", Appearance::Light, false, 1.0, 1.0, false),
        ("high-contrast", Appearance::Dark, true, 1.0, 1.0, false),
        (
            "scale-200-large-text",
            Appearance::Dark,
            false,
            1.5,
            2.0,
            false,
        ),
        ("half-typed", Appearance::Dark, false, 1.0, 1.0, true),
    ];

    for &(name, appearance, high_contrast, text_scale, scale_factor, half_typed) in cases {
        let mut shot_desk = Desk::new();

        shot_desk.shell.show_on(vec![screen("main", scale_factor)]);

        let mut shot_app = shot_desk.enter();

        let _shot_win = shot_app.opened(&mut shot_desk, 800, 560);
        let mut shot_part = PressPart::listens(&mut shot_desk);

        shot_desk.shell.press_by_letters(KEY_U);
        shot_desk.talk(&mut shot_part.program);

        let Some(Asked::Find { request: req, .. }) =
            shot_part.program.heard.press_asked.last().copied()
        else {
            panic!("expected Find");
        };

        for (index, rect) in controls.iter().enumerate() {
            shot_part.raw.target(
                req,
                index as u32 + 1,
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
        }

        shot_part.raw.batch(req);
        shot_part.raw.done(req, FindStatus::Ok);
        shot_desk.talk(&mut shot_part.program);

        if half_typed {
            shot_desk.shell.hear(
                Input::Key {
                    code: KEY_F,
                    is_pressed: true,
                },
                Duration::from_millis(50),
            );
            shot_desk.shell.hear(
                Input::Key {
                    code: KEY_F,
                    is_pressed: false,
                },
                Duration::from_millis(55),
            );
        }

        let mut settings = Settings {
            appearance,
            ..Settings::default()
        };

        settings.ease.is_in_high_contrast = high_contrast;

        let wear = Wear::of(settings.theme());
        let head = Letterhead {
            wear,
            writing: Writing {
                font: None,
                fixed_font: None,
                share: text_scale,
                fixed_share: text_scale,
                letter_spacing: 0.0,
                line_spacing: 0.0,
            },
            order: Order::default(),
        };
        let titles = Titles::of(head, renderer.letters());
        let scale = Scale::nearest(scale_factor).unwrap();
        let room = Size {
            width: 900,
            height: 640,
        };

        let size = scale
            .area(Rect {
                size: room,
                ..Rect::default()
            })
            .size;

        let win_surface = shot_desk.shell.seat.typed_into.unwrap();
        let bg = make_window_picture(&renderer, 800, 560, wear, &controls);
        let mut scene = Scene::default();

        for laid in shot_desk.shell.laid(Subject::AllAtRest) {
            match laid {
                Laid::Plate(plate) if plate.fill == Fill::Press => {
                    titles.draw_the_press(
                        (&shot_desk.shell, renderer.letters()),
                        |area| scale.area(area),
                        scale,
                        &mut scene,
                    );
                }

                Laid::Plate(plate) => {
                    titles.draw_a_plate(
                        &plate,
                        (&shot_desk.shell, renderer.letters()),
                        (scale.area(plate.area), scale),
                        &mut scene,
                    );
                }

                Laid::Picture(placed) => {
                    let area = scale.area(placed.area);
                    let cut = placed
                        .round
                        .map(|round| cut_of(round, scale.area(round.area), scale, placed.opacity));

                    scene.round(cut);

                    if placed.piece != Piece::Picture {
                        if let Some(round) = placed.round {
                            titles.draw(
                                &placed,
                                (&shot_desk.shell, renderer.letters()),
                                (area, scale.area(round.area), scale),
                                &mut scene,
                            );
                        }
                    } else if placed.surface == win_surface {
                        scene.image(Image {
                            area,
                            seen: placed.seen,
                            picture: bg.clone(),
                            opacity: placed.opacity,
                            colours: Described::SRGB,
                            stored: Stored::default(),
                            is_opaque: true,
                        });
                    }

                    scene.round(None);
                }
            }
        }

        let mut canvas = renderer
            .canvas_to_read(Onto::plain(size), &Display::SRGB)
            .unwrap();

        canvas.draw_to_read(&scene).unwrap();

        let pixels = canvas.read().unwrap().unwrap();

        assert!(!pixels.is_empty());

        if let Some(dir) = &out_dir {
            fs::create_dir_all(dir).unwrap();

            let ppm_path = dir.join(format!("{name}.ppm"));
            let mut written = format!("P6 {} {} 255\n", size.width, size.height).into_bytes();

            for pixel in pixels.as_chunks::<4>().0 {
                written.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }

            fs::write(ppm_path, written).unwrap();
        }
    }
}

fn sample_controls() -> Vec<Rect> {
    let mut controls = Vec::new();

    for i in 0..6 {
        controls.push(Rect::new(20 + i * 95, 16, 84, 30));
    }

    for i in 0..5 {
        controls.push(Rect::new(20, 74 + i * 44, 150, 34));
    }

    for row in 0..5 {
        for col in 0..4 {
            controls.push(Rect::new(210 + col * 140, 74 + row * 72, 124, 34));
        }
    }

    controls.push(Rect::new(210, 460, 260, 34));
    controls.push(Rect::new(500, 460, 120, 34));
    controls.push(Rect::new(630, 460, 120, 34));
    controls
}

fn make_window_picture(
    renderer: &Renderer,
    width: i32,
    height: i32,
    wear: Wear,
    controls: &[Rect],
) -> Picture {
    let mut bgra = vec![0u8; (width * height * 4) as usize];

    let fill = |buf: &mut [u8], rect: Rect, rgb: vde_core::Rgb| {
        let x0 = rect.origin.x.max(0).min(width);
        let y0 = rect.origin.y.max(0).min(height);
        let x1 = rect.right().max(0).min(width);
        let y1 = rect.bottom().max(0).min(height);

        for y in y0..y1 {
            for x in x0..x1 {
                let offset = ((y * width + x) * 4) as usize;

                buf[offset] = rgb.blue;
                buf[offset + 1] = rgb.green;
                buf[offset + 2] = rgb.red;
                buf[offset + 3] = 255;
            }
        }
    };

    fill(&mut bgra, Rect::new(0, 0, width, height), wear.ground);
    fill(&mut bgra, Rect::new(0, 0, 190, height), wear.bar);
    fill(&mut bgra, Rect::new(0, 0, width, 58), wear.bar);

    for &rect in controls {
        fill(&mut bgra, rect, wear.lifted);
    }

    let picture = renderer.picture(Size { width, height }, true).unwrap();

    picture
        .fill(width.unsigned_abs() * 4, |into| {
            into.copy_from_slice(&bgra);
            Ok(())
        })
        .unwrap();
    picture
}

struct BusDaemon {
    folder: PathBuf,
    address: String,
    child: Child,
}

impl BusDaemon {
    fn started(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-press-e2e-{name}-{}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();

        let socket = folder.join("bus").display().to_string();
        let rules = folder.join("bus.conf");

        fs::write(
            &rules,
            format!(
                "<busconfig><type>session</type><listen>unix:path={socket}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\"><allow own=\"*\"/>\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                 </policy></busconfig>"
            ),
        )
        .unwrap();

        let mut child = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", rules.display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        Self {
            folder,
            address: address.trim().to_owned(),
            child,
        }
    }

    fn joined(&self) -> BusConnection {
        block_on(Builder::address(self.address.as_str()).build()).unwrap()
    }
}

impl Drop for BusDaemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

struct E2eA11yStatus(Arc<AtomicBool>);

#[interface(name = "org.a11y.Status")]
impl E2eA11yStatus {
    #[zbus(property)]
    fn is_enabled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    #[zbus(property)]
    fn screen_reader_enabled(&self) -> bool {
        false
    }
}

struct E2eA11yBus(String);

#[interface(name = "org.a11y.Bus")]
impl E2eA11yBus {
    fn get_address(&self) -> String {
        self.0.clone()
    }
}

struct E2eSocket(Arc<Mutex<Vec<(String, OwnedObjectPath)>>>);

#[interface(name = "org.a11y.atspi.Socket")]
impl E2eSocket {
    fn embed(&self, plug: (String, OwnedObjectPath)) -> (String, OwnedObjectPath) {
        let mut apps = self.0.lock();

        if !apps.contains(&plug) {
            apps.push(plug);
        }

        (
            "org.a11y.atspi.Registry".to_owned(),
            OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root".to_owned()).unwrap(),
        )
    }
}

#[test]
fn end_to_end_with_real_vde_aloud_window_on_unseen_session() {
    let session_bus = BusDaemon::started("session");
    let a11y_bus = BusDaemon::started("a11y");
    let apps = Arc::new(Mutex::new(Vec::new()));
    let enabled = Arc::new(AtomicBool::new(true));

    let status_conn = session_bus.joined();
    let registry_conn = a11y_bus.joined();

    block_on(async {
        status_conn
            .object_server()
            .at("/org/a11y/bus", E2eA11yStatus(Arc::clone(&enabled)))
            .await
            .unwrap();
        status_conn
            .object_server()
            .at("/org/a11y/bus", E2eA11yBus(a11y_bus.address.clone()))
            .await
            .unwrap();
        status_conn.request_name("org.a11y.Bus").await.unwrap();

        registry_conn
            .object_server()
            .at(
                "/org/a11y/atspi/accessible/root",
                E2eSocket(Arc::clone(&apps)),
            )
            .await
            .unwrap();
        registry_conn
            .request_name("org.a11y.atspi.Registry")
            .await
            .unwrap();
    });

    let aloud = Aloud::on_the_bus_at(
        session_bus.address.clone(),
        AloudProgram {
            name: "Calculator".to_owned(),
            toolkit: "vde-toolkit".to_owned(),
            version: "0.1.0".to_owned(),
            locale: "en_US".to_owned(),
        },
    )
    .unwrap();
    let voice = aloud.window(|| {});

    let deadline = Instant::now() + Duration::from_secs(5);

    while (!aloud.is_heard() || apps.lock().is_empty()) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }

    assert!(aloud.is_heard());
    assert!(!apps.lock().is_empty());

    let showing = States::default()
        .with(State::Showing)
        .with(State::Visible)
        .with(State::Enabled)
        .with(State::Sensitive);
    let mut children = Vec::new();

    for i in 0..20u64 {
        let mut button = Node::of(i + 2, Role::Button);

        button.name = format!("Key {i}");
        button.states = showing;
        button.bounds = Bounds {
            x: 16 + (i as i32 % 4) * 76,
            y: 80 + (i as i32 / 4) * 52,
            width: 68,
            height: 44,
        };
        button.acts.press = true;
        children.push(button);
    }

    let mut root = Node::of(0, Role::Window);

    root.name = "Calculator".to_owned();
    root.states = showing.with(State::Active);
    root.bounds = Bounds {
        x: 0,
        y: 0,
        width: 340,
        height: 420,
    };
    root.children = children;

    voice.shows(root);
    thread::sleep(Duration::from_millis(20));

    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 340, 420);
    let mut part = PressPart::listens(&mut desk);

    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    let Some(Asked::Find {
        request, process, ..
    }) = part.program.heard.press_asked.last().copied()
    else {
        panic!("expected Find");
    };

    assert_eq!(process, process::id() as i32);

    let query_conn = a11y_bus.joined();
    let (app_bus, app_path) = apps.lock()[0].clone();
    let scan_started = Instant::now();

    let found_buttons: Vec<(String, (i32, i32, i32, i32))> = block_on(async {
        let mut stack = vec![app_path.as_str().to_owned()];
        let mut buttons = Vec::new();

        while let Some(path) = stack.pop() {
            let role: u32 = query_conn
                .call_method(
                    Some(app_bus.as_str()),
                    path.as_str(),
                    Some("org.a11y.atspi.Accessible"),
                    "GetRole",
                    &(),
                )
                .await
                .ok()
                .and_then(|r| r.body().deserialize().ok())
                .unwrap_or(0);

            if role == 43
                && let Ok(reply) = query_conn
                    .call_method(
                        Some(app_bus.as_str()),
                        path.as_str(),
                        Some("org.a11y.atspi.Component"),
                        "GetExtents",
                        &1u32,
                    )
                    .await
                && let Ok(ext) = reply.body().deserialize::<(i32, i32, i32, i32)>()
                && ext.2 >= 2
                && ext.3 >= 2
            {
                buttons.push((path.clone(), ext));
            }

            if let Ok(reply) = query_conn
                .call_method(
                    Some(app_bus.as_str()),
                    path.as_str(),
                    Some("org.a11y.atspi.Accessible"),
                    "GetChildren",
                    &(),
                )
                .await
                && let Ok(children) = reply.body().deserialize::<Vec<(String, OwnedObjectPath)>>()
            {
                for (_, child_path) in children {
                    stack.push(child_path.as_str().to_owned());
                }
            }
        }

        buttons
    });

    let scan_elapsed = scan_started.elapsed();

    eprintln!(
        "vde-aloud 20-button unseen session scan: {} buttons in {:.1} ms",
        found_buttons.len(),
        scan_elapsed.as_secs_f64() * 1000.0
    );

    assert_eq!(found_buttons.len(), 20);
    assert!(
        scan_elapsed < Duration::from_millis(150),
        "scan took {scan_elapsed:?}"
    );

    for (idx, (_, (x, y, w, h))) in found_buttons.iter().enumerate() {
        part.raw.target(request, idx as u32 + 1, *x, *y, *w, *h);
    }

    part.raw.batch(request);
    part.raw.done(request, FindStatus::Ok);
    desk.talk(&mut part.program);

    let seen = desk.shell.seen_press().unwrap();

    assert_eq!(seen.badges.len(), 20);

    let first_badge = seen.badges[0].clone();

    part.program.heard.press_asked.clear();

    for ch in first_badge.label.chars() {
        let code = desk
            .shell
            .seat
            .keys()
            .code_of(vde_core::Key::Letter(ch))
            .unwrap();

        desk.shell.hear(
            Input::Key {
                code,
                is_pressed: true,
            },
            Duration::from_millis(100),
        );
        desk.shell.hear(
            Input::Key {
                code,
                is_pressed: false,
            },
            Duration::from_millis(105),
        );
    }

    desk.talk(&mut part.program);

    let pressed_target = part
        .program
        .heard
        .press_asked
        .iter()
        .find_map(|ask| match ask {
            Asked::Press {
                request: r, target, ..
            } if *r == request => Some(*target),
            _ => None,
        })
        .expect("expected Press for typed badge");

    assert_eq!(pressed_target, first_badge.target);

    let (btn_path, _) = &found_buttons[(pressed_target - 1) as usize];
    let acted: bool = block_on(async {
        query_conn
            .call_method(
                Some(app_bus.as_str()),
                btn_path.as_str(),
                Some("org.a11y.atspi.Action"),
                "DoAction",
                &0i32,
            )
            .await
            .unwrap()
            .body()
            .deserialize()
            .unwrap()
    });

    assert!(acted);

    let asked: Vec<_> = voice.asked().collect();

    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].act, Act::Press);

    part.raw.pressed(request);
    desk.talk(&mut part.program);

    assert!(!desk.shell.is_pressing_by_letters());
}

#[test]
fn notice_schedules_wakeup_and_clears_when_time_arrives_without_input() {
    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = PressPart::listens(&mut desk);

    desk.shell.time_is(Duration::from_secs(10));
    desk.shell.press_by_letters(KEY_U);
    desk.talk(&mut part.program);

    let Some(Asked::Find { request, .. }) = part.program.heard.press_asked.last().copied() else {
        panic!("expected Find");
    };

    part.raw.done(request, FindStatus::NoAccessibility);
    desk.talk(&mut part.program);

    assert_eq!(
        desk.shell.seen_press().and_then(|seen| seen.notice),
        Some(PressWord::NoAccessibility)
    );

    let due = desk.shell.has_to_look_at().expect("expected notice wakeup");

    assert_eq!(due, Duration::from_millis(12_200));

    desk.shell.time_is(Duration::from_millis(12_199));

    assert!(desk.shell.seen_press().is_some());

    desk.shell.time_is(due);

    assert!(desk.shell.seen_press().is_none());
    assert_eq!(desk.shell.has_to_look_at(), None);
}

#[test]
fn badge_colours_meet_contrast_in_dark_light_and_high_contrast() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        for high_contrast in [false, true] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.ease.is_in_high_contrast = high_contrast;

            let wear = Wear::of(settings.theme());
            let (ground, _, letter, typed) = badge_colours(wear);

            let letter_ratio = contrast(ground, letter);
            let typed_ratio = contrast(ground, typed);
            let floor_ratio = contrast(ground, wear.floor);
            let control_ratio = contrast(ground, wear.lifted);

            assert!(
                letter_ratio >= 7.0,
                "{appearance:?} hc={high_contrast}: letter contrast {letter_ratio:.2} < 7.0"
            );
            assert!(
                floor_ratio >= 4.5,
                "{appearance:?} hc={high_contrast}: floor contrast {floor_ratio:.2} < 4.5"
            );
            assert!(
                control_ratio >= 4.5,
                "{appearance:?} hc={high_contrast}: control contrast {control_ratio:.2} < 4.5"
            );
            assert!(
                typed_ratio < letter_ratio,
                "{appearance:?} hc={high_contrast}: typed {typed_ratio:.2} not weaker than {letter_ratio:.2}"
            );
        }
    }
}

#[test]
fn scrolling_gliding_touching_and_pen_end_press_by_letters() {
    let mut desk = Desk::new();

    let mut app = desk.enter();

    let _window = app.opened(&mut desk, 400, 300);
    let mut part = PressPart::listens(&mut desk);

    let start = |desk: &mut Desk, part: &mut PressPart| {
        desk.shell.press_by_letters(KEY_U);
        desk.talk(&mut part.program);

        assert!(desk.shell.is_pressing_by_letters());
    };

    start(&mut desk, &mut part);
    desk.shell.hear(
        Input::Scrolled {
            right: 0,
            down: 120,
            is_inverted: false,
        },
        Duration::from_millis(10),
    );

    assert!(!desk.shell.is_pressing_by_letters());

    start(&mut desk, &mut part);
    desk.shell.hear(
        Input::Glided {
            right: 0.0,
            down: 12.0,
            by: Drives::Fingers,
            is_inverted: false,
        },
        Duration::from_millis(20),
    );

    assert!(!desk.shell.is_pressing_by_letters());

    start(&mut desk, &mut part);
    desk.shell.hear(
        Input::Touch(Touch::Lands {
            finger: 0,
            across: 0.5,
            down: 0.5,
        }),
        Duration::from_millis(30),
    );

    assert!(!desk.shell.is_pressing_by_letters());

    start(&mut desk, &mut part);
    desk.shell.hear(
        Input::Pen(Pen {
            tablet: TabletId(1),
            tool: Tool {
                kind: ToolKind::Pen,
                serial: 1,
                hardware_id: 1,
                can: Abilities::default(),
            },
            at: Duration::from_millis(40),
            is_near: true,
            is_down: false,
            across: 0.5,
            down: 0.5,
            pressure: 0,
            distance: 0,
            tilt: (0.0, 0.0),
            rotation: None,
            slider: 0,
            turned: 0,
            buttons: Buttons::default(),
        }),
        Duration::from_millis(40),
    );

    assert!(!desk.shell.is_pressing_by_letters());
}
