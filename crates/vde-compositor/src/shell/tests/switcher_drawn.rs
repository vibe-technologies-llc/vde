use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use vde_color::{Described, Display, Stored};
use vde_config::{Glass, Settings, Switcher};
use vde_core::{Picture as Pixels, Rect, Scale, Size};
use vde_protocol::client::{vde_shell_surface_v1::VdeShellSurfaceV1, vde_shell_v1::VdeShellV1};
use vde_render::{Image, Onto, Picture, Renderer, Scene, Writing};
use vde_theme::{Appearance, Wear};
use vde_widgets::Thickness;
use vde_wm::WindowId;
use wayland_client::{
    QueueHandle,
    protocol::{wl_output::WlOutput, wl_surface::WlSurface},
};

use super::{
    Desk, Heard, LEFT, Pane, Program,
    parts::{PART, Part, taskbar, wallpaper},
    screen,
};
use crate::{
    shell::{
        Bars, Fill, Laid, Order, Piece, Shown, Subject, SurfaceId,
        icons::{IconPicture, WindowIcon},
    },
    titles::{Letterhead, Manner, Titles, cut_of},
};

const INTO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/h/pictures/switcher"
);
const DRAWN_FROM: &str = "VDE_WINDOWS_DRAWN_FROM";
const ROOM: Size = Size {
    width: 1600,
    height: 1000,
};

type Named = (&'static str, &'static str, &'static str, (i32, i32));

const WINDOWS: [Named; 30] = [
    (
        "heron",
        "heron",
        "Tide tables – Northport Harbour",
        (940, 640),
    ),
    ("files", "files", "Harbour festival", (1100, 720)),
    ("terminal", "terminal", "build – ~/skerry", (700, 440)),
    ("tidepool", "tidepool", "Tidepool", (760, 500)),
    ("editor", "editor", "ferry.rs", (680, 560)),
    ("mail", "mail", "Inbox", (860, 560)),
    ("parley", "parley", "Festival crew", (560, 600)),
    ("chapter", "writer", "Programme draft 4.odt", (780, 600)),
    ("pear", "heron", "How to prune an old pear tree", (820, 600)),
    ("server", "terminal", "logs – lighthouse", (700, 440)),
    ("todo", "editor", "To do.txt", (520, 420)),
    ("ledger", "ledger", "Budget 2027.ods", (820, 540)),
    ("photos", "files", "Skagen in October", (1100, 720)),
    ("settings", "settings", "Settings", (1060, 800)),
    ("tasks", "tasks", "Task Manager", (1000, 700)),
    ("downloads", "fetch", "Downloads", (1000, 660)),
    ("photo", "view", "Evening.jpg", (900, 620)),
    ("copying", "files", "Copying to Skagerrak", (1100, 720)),
    ("disks", "disks", "Disks", (1000, 700)),
    (
        "heron",
        "heron",
        "Ferry times for spring 2027 – Ferry office",
        (940, 640),
    ),
    (
        "files",
        "files",
        "Norðurljós: Landkort og veðurathuganir",
        (1100, 720),
    ),
    (
        "chapter",
        "writer",
        "Papers for the big festival meeting.odt",
        (780, 600),
    ),
    ("terminal", "terminal", "music – ~/mixes", (700, 440)),
    ("editor", "editor", "tide.rs", (680, 560)),
    ("parley", "parley", "Ola", (560, 600)),
    ("ledger", "ledger", "Invoices 2026.ods", (820, 540)),
    ("mail", "mail", "Заметки о путешествиях", (860, 560)),
    ("photo", "view", "港の写真.jpg", (900, 620)),
    ("pear", "heron", "Orchard forum", (820, 600)),
    ("server", "terminal", "top – lighthouse", (700, 440)),
];
const ABOVE: [(usize, (i32, i32)); 7] = [
    (0, (20, 20)),
    (1, (200, 30)),
    (2, (700, 40)),
    (3, (10, 300)),
    (4, (250, 320)),
    (6, (480, 330)),
    (5, (700, 360)),
];

type Asks = fn(&VdeShellV1, &WlSurface, &WlOutput, &QueueHandle<Heard>) -> VdeShellSurfaceV1;

#[derive(Clone, Copy, Debug)]
struct Look {
    name: &'static str,
    appearance: Appearance,
    text: f32,
    scale: f64,
    glass: bool,
}

struct Drawn<'a> {
    desk: Desk,
    _programs: Vec<(Program, Pane)>,
    renderer: &'a Renderer,
    titles: Titles,
    look: Look,
    pictures: HashMap<SurfaceId, Picture>,
    _parts: Vec<(Program, Part)>,
}

fn dark() -> Look {
    Look {
        name: "dark",
        appearance: Appearance::Dark,
        text: 1.0,
        scale: 1.0,
        glass: false,
    }
}

fn read_from_the_folder(named: &str) -> Option<(Size, Vec<u8>)> {
    let folder = PathBuf::from(env::var_os(DRAWN_FROM)?);
    let begins = format!("{named}@");

    fs::read_dir(folder).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let (width, height) = name.strip_prefix(&begins)?.split_once('x')?;

        let size = Size {
            width: width.parse().ok()?,
            height: height.parse().ok()?,
        };

        Some((size, fs::read(entry.path()).ok()?))
    })
}

fn plain(size: Size, pixel: [u8; 4]) -> (Size, Vec<u8>) {
    (
        size,
        pixel.repeat((size.width * size.height).unsigned_abs() as usize),
    )
}

fn taken_up(renderer: &Renderer, (size, bytes): &(Size, Vec<u8>)) -> Picture {
    let picture = renderer.picture(*size, true).unwrap();

    picture
        .fill(size.width.unsigned_abs() * 4, |into| {
            into.copy_from_slice(bytes);
            Ok(())
        })
        .unwrap();
    picture
}

fn icon_of(app: &str) -> WindowIcon {
    let pictures = [16, 20, 24, 32, 40, 48, 60]
        .into_iter()
        .map(|side: u32| {
            let length = side as i32;
            let (size, bytes) =
                read_from_the_folder(&format!("icon-{app}-{side}")).unwrap_or_else(|| {
                    plain(
                        Size {
                            width: length,
                            height: length,
                        },
                        [0xb0, 0x80, 0x60, 0xff],
                    )
                });

            IconPicture {
                picture: Pixels::from(vde_core::Pixels { size, bytes }),
                side,
                scale: 1,
            }
        })
        .collect();

    WindowIcon {
        name: None,
        pictures,
        is_a_last_resort: false,
    }
}

impl<'a> Drawn<'a> {
    fn with(renderer: &'a Renderer, look: Look, windows: &[Named]) -> Self {
        let settings = Settings {
            appearance: look.appearance,
            ..Settings::default()
        };
        let head = Letterhead {
            wear: Wear::of(settings.theme()),
            writing: Writing {
                font: None,
                fixed_font: None,
                share: look.text,
                fixed_share: look.text,
                letter_spacing: 0.0,
                line_spacing: 0.0,
            },
            order: Order::default(),
        };
        let titles = Titles::of(head, renderer.letters());
        let mut desk = Desk::new();

        desk.shell.show_on(vec![Shown {
            size: Scale::nearest(look.scale)
                .unwrap()
                .area(Rect {
                    size: ROOM,
                    ..Rect::default()
                })
                .size,
            ..screen("DP-1", look.scale)
        }]);
        desk.shell.has_bars(Bars {
            measure: renderer.letters().measure(1.0),
            thickness: Thickness::Usual,
            shows_icons: true,
            order: Order::default(),
        });
        desk.shell.has_desks(3, false);
        desk.shell
            .names_the_desks(&["Festival", "Office", "Skerry"].map(str::to_owned));

        let tone = if look.appearance == Appearance::Dark {
            ("dark", [0x40, 0x28, 0x20, 0xff], [0x11, 0x0f, 0x0f, 0xff])
        } else {
            ("light", [0xd8, 0xc0, 0x90, 0xff], [0xfb, 0xfa, 0xfa, 0xff])
        };
        let mut pictures = HashMap::new();

        let parts = [
            ("wall", wallpaper as Asks, ROOM, tone.1),
            ("bar", taskbar as Asks, Size { height: 48, ..ROOM }, tone.2),
        ]
        .map(|(art, asks, size, pixel)| {
            let mut program = desk.let_in(PART);

            let part = program.shown_part(&mut desk, asks);
            let surface = desk.shell.parts.last().unwrap().surface;
            let art = read_from_the_folder(&format!("{art}-{}", tone.0));

            pictures.insert(
                surface,
                taken_up(renderer, &art.unwrap_or_else(|| plain(size, pixel))),
            );
            (program, part)
        })
        .into();
        let mut programs = Vec::new();

        for (art, app, title, (width, height)) in windows.iter().rev() {
            let mut program = desk.enter();

            let pane = program.named(&mut desk, title);

            pane.toplevel.set_app_id((*app).to_owned());
            program.show(&pane, *width, *height);
            desk.talk(&mut program);

            let window = desk.shell.desktop.focused().unwrap().id;
            let toplevel = desk.shell.toplevels.get_mut(&window).unwrap();

            toplevel.icon = Some(icon_of(app));
            pictures.insert(
                toplevel.surface,
                taken_up(
                    renderer,
                    &read_from_the_folder(&format!("{art}-{}", tone.0)).unwrap_or_else(|| {
                        plain(
                            Size {
                                width: *width,
                                height: *height,
                            },
                            tone.2,
                        )
                    }),
                ),
            );
            programs.push((program, pane));
        }

        Self {
            desk,
            _programs: programs,
            renderer,
            titles,
            look,
            pictures,
            _parts: parts,
        }
    }

    fn titled(&self, title: &str) -> WindowId {
        *self
            .desk
            .shell
            .toplevels
            .iter()
            .find(|(_, toplevel)| toplevel.title == title)
            .unwrap()
            .0
    }

    fn puts_away(&mut self, title: &str) {
        let window = self.titled(title);

        self.desk
            .shell
            .desktop
            .window_mut(window)
            .unwrap()
            .is_minimized = true;
    }

    fn scene(&self) -> Scene {
        let scale = Scale::nearest(self.look.scale).unwrap();
        let shell = &self.desk.shell;
        let image = |picture: &Picture, area, seen, opacity| Image {
            area,
            seen,
            picture: picture.clone(),
            opacity,
            colours: Described::SRGB,
            stored: Stored::default(),
            is_opaque: opacity >= 1.0,
        };
        let mut scene = Scene::default();

        for laid in shell.laid(Subject::AllAsItMoves) {
            match laid {
                Laid::Plate(plate) if plate.fill == Fill::Switcher => {
                    self.titles.draw_the_switcher(
                        (shell, self.renderer.letters()),
                        |area| scale.area(area),
                        &Manner {
                            scale,
                            glass: self.look.glass.then(Glass::default),
                            is_for_others: false,
                        },
                        &mut scene,
                    );
                }

                Laid::Plate(plate) => self.titles.draw_a_plate(
                    &plate,
                    (shell, self.renderer.letters()),
                    (scale.area(plate.area), scale),
                    &mut scene,
                ),

                Laid::Picture(placed) => {
                    let area = scale.area(placed.area);
                    let cut = placed
                        .round
                        .map(|round| cut_of(round, scale.area(round.area), scale, placed.opacity));

                    scene.round(cut);

                    if placed.piece != Piece::Picture {
                        if let Some(round) = placed.round {
                            self.titles.draw(
                                &placed,
                                (shell, self.renderer.letters()),
                                (area, scale.area(round.area), scale),
                                &mut scene,
                            );
                        }
                    } else if let Some(picture) = self.pictures.get(&placed.surface) {
                        scene.image(image(picture, area, placed.seen, placed.opacity));
                    }

                    scene.round(None);
                }
            }
        }

        scene
    }

    fn takes(&self, name: &str) {
        let Size { width, height } = Scale::nearest(self.look.scale)
            .unwrap()
            .area(Rect {
                size: ROOM,
                ..Rect::default()
            })
            .size;

        let mut canvas = self
            .renderer
            .canvas_to_read(Onto::plain(Size { width, height }), &Display::SRGB)
            .unwrap();

        canvas.draw_to_read(&self.scene()).unwrap();

        let mut written = format!("P6 {width} {height} 255\n").into_bytes();

        for [blue, green, red, _] in canvas.read().unwrap().unwrap().as_chunks::<4>().0 {
            written.extend([red, green, blue]);
        }

        fs::create_dir_all(INTO).unwrap();
        fs::write(
            Path::new(INTO).join(format!("{name}-{}.ppm", self.look.name)),
            written,
        )
        .unwrap();
    }

    fn points_at_the_tile(&mut self, at: usize, is_at_the_cross: bool) {
        let seen = self.desk.shell.switcher().unwrap();
        let tile = *seen.board.seen().find(|tile| tile.at == at).unwrap();
        let area = if is_at_the_cross {
            tile.shows.unwrap().close
        } else {
            tile.area
        };

        self.points_at(area);
    }

    fn points_at(&mut self, area: Rect) {
        self.desk.point_at(
            area.origin.x + area.size.width / 2,
            area.origin.y + area.size.height / 2,
        );
    }
}

fn switched(renderer: &Renderer, look: Look, count: usize, steps: usize) -> Drawn<'_> {
    let mut drawn = Drawn::with(renderer, look, &WINDOWS[..count]);

    if count > 5 {
        drawn.puts_away("Inbox");
    }

    for _ in 0..steps {
        drawn.desk.shell.switch_windows(false);
    }

    drawn
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn the_switcher_is_drawn_in_every_state() {
    let renderer = Renderer::open_to_draw().unwrap();
    let light = Look {
        name: "light",
        appearance: Appearance::Light,
        ..dark()
    };
    let looks = [
        dark(),
        light,
        Look {
            name: "glass",
            glass: true,
            ..dark()
        },
        Look {
            name: "glass-light",
            glass: true,
            ..light
        },
        Look {
            name: "large-text",
            text: 1.5,
            ..dark()
        },
        Look {
            name: "at-1.25",
            scale: 1.25,
            ..dark()
        },
        Look {
            name: "at-1.5",
            scale: 1.5,
            ..light
        },
    ];

    for look in looks {
        switched(&renderer, look, 8, 1).takes("pictures");

        let mut many = switched(&renderer, look, 30, 9);

        many.takes("many");
        many.desk.shell.switches_by(Switcher::Icons);
        many.takes("icons-many");

        let mut three = switched(&renderer, look, 3, 1);

        three.desk.point_at(5, 5);
        three.points_at_the_tile(1, false);
        three.takes("pointed");
        three.points_at_the_tile(1, true);
        three.takes("pointed-at-the-cross");

        let mut icons = switched(&renderer, look, 8, 1);

        icons.desk.shell.switches_by(Switcher::Icons);
        icons.takes("icons");
        switched(&renderer, look, 1, 1).takes("one");
    }
}

#[test]
#[ignore = "draws with a graphics card and is looked at by a person"]
fn all_windows_are_drawn_in_every_state() {
    const LATER: Duration = Duration::from_secs(2);

    let renderer = Renderer::open_to_draw().unwrap();

    for look in [
        dark(),
        Look {
            name: "light",
            appearance: Appearance::Light,
            ..dark()
        },
        Look {
            name: "large-text",
            text: 1.5,
            ..dark()
        },
        Look {
            name: "at-1.25",
            scale: 1.25,
            ..dark()
        },
    ] {
        let windows: Vec<Named> = ABOVE.iter().map(|(at, _)| WINDOWS[*at]).collect();
        let mut drawn = Drawn::with(&renderer, look, &windows);

        for (at, (x, y)) in ABOVE {
            let window = drawn.titled(WINDOWS[at].2);
            let known = drawn.desk.shell.desktop.window_mut(window).unwrap();

            known.floating.origin = vde_core::Point { x, y };
        }

        drawn.desk.shell.show_all_windows_or_not();
        drawn.desk.shell.time_is(LATER);

        let (windows, _) = drawn.desk.shell.windows_from_above().unwrap();
        let area_of = |drawn: &Drawn<'_>, title: &str| {
            let window = drawn.titled(title);

            windows
                .iter()
                .find(|(known, ..)| *known == window)
                .unwrap()
                .1
        };
        let (files, editor) = (
            area_of(&drawn, "Harbour festival"),
            area_of(&drawn, "ferry.rs"),
        );

        drawn.points_at(files);
        drawn.takes("all-windows");
        drawn.points_at(editor);
        drawn.desk.press(LEFT);
        drawn.desk.point_at(742, 100);
        drawn.desk.point_at(740, 90);
        drawn.desk.shell.time_is(LATER);
        drawn.takes("all-dragging");

        let mut empty = Drawn::with(&renderer, look, &[]);

        empty.desk.shell.show_all_windows_or_not();
        empty.desk.shell.time_is(LATER);
        empty.takes("all-empty");
    }
}

#[test]
#[ignore = "measures how long the first picture of the switcher takes"]
fn what_the_first_picture_of_the_switcher_costs() {
    let renderer = Renderer::open_to_draw().unwrap();

    for count in [1, 8, 30, 60] {
        let windows: Vec<Named> = WINDOWS.into_iter().cycle().take(count).collect();
        let mut drawn = Drawn::with(&renderer, dark(), &windows);
        let mut canvas = renderer
            .canvas_to_read(Onto::plain(ROOM), &Display::SRGB)
            .unwrap();

        canvas.draw_to_read(&drawn.scene()).unwrap();
        canvas.read().unwrap();

        for time in ["first", "again", "next"] {
            let begun = Instant::now();

            drawn.desk.shell.switch_windows(false);

            let heard = begun.elapsed();
            let scene = drawn.scene();
            let staged = begun.elapsed();

            canvas.draw_to_read(&scene).unwrap();

            let given = begun.elapsed();

            canvas.read().unwrap();
            println!(
                "{count:2} windows, {time}: key {heard:?}, scene {:?}, handed over {:?}, drawn {:?}",
                staged - heard,
                given - staged,
                begun.elapsed() - given
            );

            if time != "again" {
                drawn.desk.shell.stop_switching(false);
            }
        }
    }
}
