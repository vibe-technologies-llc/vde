use std::{
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError},
    },
    thread,
};

use parking_lot::Mutex;
use vde_core::{Picture, Size};
use vde_programs::{Dress, Entry, Shelf};
use vde_toolkit::{
    App, Cell, Desk, Drawn, Element, Heeded, Input, Place, Ready, Tone,
    config::Switcher as SwitchedBy,
    wayland::{Shows, Step, Switching, ToSwitchTo},
    widgets::{Icon, Ink, Measure, Rect, Sketch, mixed},
};

use crate::{error::Result, programs::Programs, words};

const SIDE: u32 = 48;
const WIDE: i32 = 112;
const IN_A_ROW: usize = 8;
const AROUND: i32 = 34;
const BETWEEN: i32 = 10;
const NAME: i32 = 36;
const WITHIN: i32 = 10;

#[derive(Default)]
struct KnownPictures {
    of_programs: HashMap<String, Option<Picture>>,
    named: HashMap<String, Option<Picture>>,
}

#[derive(Clone, Default)]
pub struct Pictures {
    known: Arc<Mutex<KnownPictures>>,
}

pub struct Faces {
    pub pictures: Pictures,
    pub programs: Programs,
    pub shelf: Arc<Mutex<Shelf>>,
    pub dress: Dress,
}

struct Switcher {
    windows: Vec<(ToSwitchTo, Option<Picture>)>,
    at: usize,
    steps: Option<Receiver<Step>>,
    room: Size,
    shows: Option<Shows>,
    looks: Looks,
    faces: Faces,
}

enum Looks {
    Icons,
    Pictures(Grid),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grid {
    in_a_row: i32,
    wide: i32,
    tall: i32,
}

#[derive(Clone, Debug)]
enum Message {
    Stepped(Step),
    Pictured,
    Over,
}

impl Pictures {
    fn of(&self, window: &ToSwitchTo) -> Option<Picture> {
        let known = self.known.lock();
        let of_the_program = known.of_programs.get(&window.app_id).cloned().flatten();

        window.icon.chosen(
            |name| known.named.get(name).cloned().flatten(),
            of_the_program,
        )
    }
}

impl Faces {
    fn draw(&self, windows: &[ToSwitchTo], told: impl FnOnce() + Send + 'static) {
        let pictures = self.pictures.clone();
        let (shelf, dress) = (Arc::clone(&self.shelf), self.dress.clone());
        let app_ids: Vec<String> = windows.iter().map(|window| window.app_id.clone()).collect();
        let names: Vec<String> = windows
            .iter()
            .filter_map(|window| window.icon.name.clone())
            .collect();

        let draw = move |programs: Arc<Vec<Entry>>| {
            thread::spawn(move || {
                let mut shelf = shelf.lock();

                let icons = shelf.icons(&dress);

                for app_id in app_ids {
                    let picture = vde_programs::of_a_window(&programs, &app_id)
                        .and_then(|program| icons.drawn(program.icon.as_deref()?, SIDE));

                    pictures.known.lock().of_programs.insert(app_id, picture);
                }

                for name in names {
                    let picture = icons.drawn(&name, SIDE);

                    pictures.known.lock().named.insert(name, picture);
                }

                told();
            });
        };
        let known = self.programs.known();

        if known.is_empty() {
            self.programs.read_anew(draw);
        } else {
            draw(known);
        }
    }
}

impl Grid {
    fn of(count: usize, room: Size) -> Self {
        const WIDTHS: [i32; 6] = [252, 216, 184, 156, 132, 112];
        const OUT_OF_A_HUNDRED: i32 = 92;

        let most = |length: i32| length * OUT_OF_A_HUNDRED / 100 - AROUND + BETWEEN;
        let count = count.max(1) as i32;

        let grid = |wide: i32| Self {
            in_a_row: (most(room.width) / (wide + BETWEEN)).clamp(1, count),
            wide,
            tall: NAME + (wide - 2 * WITHIN) * 10 / 16 + WITHIN,
        };
        let fits = |grid: &Self| {
            let rows = (count + grid.in_a_row - 1) / grid.in_a_row;

            rows * (grid.tall + BETWEEN) <= most(room.height)
        };

        WIDTHS
            .into_iter()
            .map(grid)
            .find(fits)
            .unwrap_or_else(|| grid(WIDTHS[WIDTHS.len() - 1]))
    }

    const fn width(self) -> i32 {
        self.in_a_row * (self.wide + BETWEEN) - BETWEEN + AROUND
    }
}

impl Switcher {
    fn draw_the_icons(&self, desk: &Desk<Message>) {
        let pictured = desk.post();
        let windows: Vec<ToSwitchTo> = self
            .windows
            .iter()
            .map(|(window, _)| window.clone())
            .collect();

        self.faces.draw(&windows, move || {
            pictured.send(Message::Pictured);
        });
    }

    fn cells(&self) -> (usize, Vec<Element<Message>>) {
        let cell = |(place, (window, picture)): (usize, &(ToSwitchTo, Option<Picture>))| {
            let name = name_of(window).to_owned();
            let is_chosen = place == self.at;

            match &self.looks {
                Looks::Icons => Element::at_most(
                    WIDE as f32,
                    Element::Cell(Cell {
                        name,
                        icon: Icon::Window,
                        picture: picture.clone(),
                        side: SIDE as f32,
                        tone: Tone::Plain,
                        is_chosen,
                        means: None,
                        menu: None,
                    }),
                ),

                Looks::Pictures(grid) => {
                    let (shows, picture) = (self.shows.clone(), picture.clone());

                    Element::Drawn(Drawn {
                        wide: Some(grid.wide as f32),
                        tall: grid.tall as f32,
                        draw: Rc::new(move |rect, on| {
                            let shown = draw_a_window(rect, on, &name, picture.as_ref(), is_chosen);

                            if let Some(shows) = &shows {
                                shows.show(place, shown);
                            }
                        }),
                    })
                }
            }
        };

        (
            self.in_a_row(),
            self.windows.iter().enumerate().map(cell).collect(),
        )
    }

    fn in_a_row(&self) -> usize {
        match &self.looks {
            Looks::Icons => IN_A_ROW,
            Looks::Pictures(grid) => grid.in_a_row as usize,
        }
    }

    fn at_the(&self, (x, y): (f32, f32), whole: Rect, measure: &Measure) -> Option<usize> {
        let count = self.windows.len();
        let in_a_row = self.in_a_row();
        let wide = match &self.looks {
            Looks::Icons => WIDE,
            Looks::Pictures(grid) => grid.wide,
        };
        let step = measure.of((wide + BETWEEN) as f32);

        let rows = count.div_ceil(in_a_row);
        let row = ((y - whole.y) / whole.height * rows as f32).floor();

        let row = (row.max(0.0) as usize).min(rows.checked_sub(1)?);

        let first = row * in_a_row;
        let in_this_row = (count - first).min(in_a_row);

        let middle = whole.x + whole.width / 2.0;
        let column = ((x - middle) / step + in_this_row as f32 / 2.0).floor();

        (0.0..in_this_row as f32)
            .contains(&column)
            .then(|| first + column as usize)
    }
}

fn draw_a_window(
    rect: Rect,
    on: &mut Sketch<'_>,
    name: &str,
    picture: Option<&Picture>,
    is_chosen: bool,
) -> [i32; 4] {
    const SIGN: f32 = 18.0;
    const BESIDE: f32 = 9.0;
    const RADIUS: f32 = 9.0;

    let wear = *on.wear;
    let ground = mixed(wear.ground, wear.raised, 0.6);

    let behind = if is_chosen {
        mixed(ground, wear.accent, 0.2)
    } else {
        ground
    };
    let (radius, within) = (on.of(RADIUS), on.of(WITHIN as f32));

    if is_chosen {
        let thick = on.of(2.0);

        on.fill(rect, behind, radius);
        on.border(rect, wear.accent, radius, thick);
    }

    let row = Rect {
        x: rect.x + within + on.of(2.0),
        width: rect.width - 2.0 * within,
        height: on.of(NAME as f32),
        ..rect
    };
    let side = on.of(SIGN);

    let sign = Rect { width: side, ..row };

    match picture {
        Some(picture) => on.picture_amid(sign, side, picture),
        None => on.icon_within(sign, SIGN, Icon::Window, wear.faint, behind),
    }

    let left = sign.right() + on.of(BESIDE);
    let title = Rect {
        x: left,
        width: row.right() - left,
        ..row
    };
    let shown = Rect::new(
        (rect.x + within).round(),
        row.bottom().round(),
        (rect.width - 2.0 * within).round(),
        (rect.bottom() - within - row.bottom()).round(),
    );
    let thin = on.thin();

    on.left(title, name, Ink::of(wear.text, behind));
    on.fill(shown.inset(-thin), wear.line, on.of(3.0));
    on.fill(shown, wear.floor, on.of(2.0));
    [shown.x, shown.y, shown.width, shown.height].map(|length| length as i32)
}

impl App for Switcher {
    type Message = Message;

    fn title(&self) -> String {
        words::windows().to_owned()
    }

    fn place(&self) -> Place {
        Place::List
    }

    fn size(&self) -> Size {
        const AROUND_ICONS: i32 = 64;

        match &self.looks {
            Looks::Icons => Size {
                width: self.windows.len().clamp(3, IN_A_ROW) as i32 * WIDE + AROUND_ICONS,
                height: WIDE,
            },
            Looks::Pictures(grid) => Size {
                width: grid.width(),
                height: grid.tall,
            },
        }
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        self.draw_the_icons(desk);

        if let Some(steps) = self.steps.take() {
            thread::spawn(move || {
                for step in steps {
                    if !post.send(Message::Stepped(step)) {
                        return;
                    }
                }

                post.send(Message::Over);
            });
        }
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        whole: Rect,
        measure: &Measure,
        _desk: &mut Desk<Message>,
    ) -> Heeded {
        if let (Input::Pointed(Some(at)), Some(shows)) = (input, &self.shows)
            && let Some(place) = self.at_the(at, whole, measure)
            && place != self.at
        {
            shows.choose(place);
        }

        Heeded::Not
    }

    fn view(&self) -> Element<Message> {
        let (in_a_row, cells) = self.cells();

        let rows = cells.chunks(in_a_row).map(|row| {
            Element::row(
                [Element::Spread]
                    .into_iter()
                    .chain(row.iter().cloned())
                    .chain([Element::Spread])
                    .collect(),
            )
        });

        Element::card(Element::column(rows.collect()))
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Stepped(Step::Chosen(at)) => self.at = at,

            Message::Stepped(Step::Changed(windows)) => {
                self.windows = windows
                    .into_iter()
                    .map(|window| {
                        let picture = self.faces.pictures.of(&window);

                        (window, picture)
                    })
                    .collect();
                self.at = self.at.min(self.windows.len().saturating_sub(1));

                if let Looks::Pictures(grid) = &mut self.looks {
                    *grid = Grid::of(self.windows.len(), self.room);
                }

                if let Some(shows) = &self.shows {
                    shows.forgets_the_places();
                }

                self.draw_the_icons(desk);
            }

            Message::Pictured => {
                for (window, picture) in &mut self.windows {
                    *picture = self.faces.pictures.of(window);
                }
            }

            Message::Over => desk.close(),
        }
    }
}

fn name_of(window: &ToSwitchTo) -> &str {
    if window.title.trim().is_empty() {
        &window.app_id
    } else {
        &window.title
    }
}

pub fn show(
    Switching {
        mut windows,
        room,
        shows,
        steps,
    }: Switching,
    by: SwitchedBy,
    faces: Faces,
    ready: &Ready,
) -> Result<()> {
    let Some(at) = chosen_by_now(&steps, &mut windows) else {
        return Ok(());
    };
    let looks = match by {
        SwitchedBy::Icons => Looks::Icons,
        SwitchedBy::Pictures => Looks::Pictures(Grid::of(windows.len(), room)),
    };

    let windows = windows
        .into_iter()
        .map(|window| {
            let picture = faces.pictures.of(&window);

            (window, picture)
        })
        .collect();

    Ok(ready.run(Switcher {
        windows,
        at,
        steps: Some(steps),
        room,
        shows: Some(shows),
        looks,
        faces,
    })?)
}

fn chosen_by_now(steps: &Receiver<Step>, windows: &mut Vec<ToSwitchTo>) -> Option<usize> {
    let mut next = Some(steps.recv().ok()?);
    let mut chosen = 0;

    while let Some(step) = next {
        match step {
            Step::Chosen(at) => chosen = at,
            Step::Changed(others) => *windows = others,
        }

        next = match steps.try_recv() {
            Ok(step) => Some(step),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => return None,
        };
    }

    Some(chosen)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, File},
        path::Path,
        sync::{Arc, mpsc::channel},
        thread,
        time::Duration,
    };

    use parking_lot::Mutex;
    use vde_core::{Picture, Pixels, Size};
    use vde_picture::write_a_png;
    use vde_programs::{Dress, Entry, Shelf};
    use vde_toolkit::{
        App, Desk, Offscreen,
        config::Settings,
        render::Renderer,
        wayland::{Step, ToSwitchTo, WindowIcon},
        widgets::{Measure, Rect},
    };

    use super::{Faces, Grid, Looks, Message, Pictures, Programs, Switcher, chosen_by_now};

    #[test]
    fn windows_are_switched_while_the_icons_are_still_being_read() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let shelf = Arc::<Mutex<Shelf>>::default();
        let faces = Faces {
            pictures: Pictures::default(),
            programs: Programs::read_by(|| {
                vec![Entry::of_a_command("Mail".to_owned(), "mail".to_owned())]
            }),
            shelf: Arc::clone(&shelf),
            dress: Dress::default(),
        };
        let held = shelf.lock();
        let (shown, is_shown) = channel();

        thread::spawn(move || {
            let window = ToSwitchTo {
                title: "Mail".to_owned(),
                app_id: "Mail".to_owned(),
                icon: WindowIcon::default(),
            };
            let mut switcher = Switcher {
                windows: vec![(window, None)],
                at: 0,
                steps: None,
                room: Size::default(),
                shows: None,
                looks: Looks::Icons,
                faces,
            };
            let mut desk = Desk::default();

            switcher.begin(&mut desk);
            shown.send(None).unwrap();
            shown.send(desk.next_posted(PATIENCE)).unwrap();
        });

        assert!(matches!(is_shown.recv_timeout(PATIENCE), Ok(None)));

        drop(held);

        assert!(matches!(
            is_shown.recv_timeout(PATIENCE),
            Ok(Some(Message::Pictured))
        ));
    }

    #[test]
    fn the_list_is_shown_with_the_first_choice_and_not_once_the_switch_is_over() {
        let (says, steps) = channel();
        let mut windows = Vec::new();

        says.send(Step::Chosen(1)).unwrap();
        says.send(Step::Chosen(2)).unwrap();

        assert_eq!(chosen_by_now(&steps, &mut windows), Some(2));

        let another = ToSwitchTo {
            title: "Mail".to_owned(),
            app_id: "mail".to_owned(),
            icon: WindowIcon::default(),
        };

        says.send(Step::Changed(vec![another.clone()])).unwrap();
        says.send(Step::Chosen(0)).unwrap();

        assert_eq!(chosen_by_now(&steps, &mut windows), Some(0));
        assert_eq!(windows, [another]);

        says.send(Step::Chosen(3)).unwrap();
        drop(says);

        assert_eq!(chosen_by_now(&steps, &mut windows), None);
    }

    #[test]
    fn pictures_get_smaller_before_they_leave_the_screen() {
        let room = Size {
            width: 1280,
            height: 752,
        };
        let height = |count: usize, grid: Grid| {
            count.div_ceil(grid.in_a_row as usize) as i32 * (grid.tall + 10)
        };

        assert_eq!(Grid::of(2, room).in_a_row, 2);

        for count in [1, 4, 9, 20] {
            let grid = Grid::of(count, room);

            assert!(grid.width() <= room.width, "{count}");
            assert!(height(count, grid) <= room.height, "{count}");
        }

        assert!(Grid::of(20, room).wide < Grid::of(2, room).wide);
    }

    #[test]
    fn the_window_below_the_pointer_is_found_in_rows_that_lie_in_the_middle() {
        let window = |name: &str| {
            let window = ToSwitchTo {
                title: name.to_owned(),
                app_id: name.to_owned(),
                icon: WindowIcon::default(),
            };

            (window, None)
        };
        let switcher = Switcher {
            windows: ["a", "b", "c", "d", "e"].map(window).into(),
            at: 0,
            steps: None,
            room: Size::default(),
            shows: None,
            looks: Looks::Pictures(Grid {
                in_a_row: 3,
                wide: 90,
                tall: 90,
            }),
            faces: Faces {
                pictures: Pictures::default(),
                programs: Programs::read_by(Vec::new),
                shelf: Arc::default(),
                dress: Dress::default(),
            },
        };
        let whole = Rect::new(0.0, 0.0, 330.0, 230.0);
        let measure = Measure::like(1.0, 8.0, 17.0);

        let below = |x, y| switcher.at_the((x, y), whole, &measure);

        assert_eq!(below(60.0, 50.0), Some(0));
        assert_eq!(below(165.0, 50.0), Some(1));
        assert_eq!(below(120.0, 180.0), Some(3));
        assert_eq!(below(210.0, 180.0), Some(4));
        assert_eq!(below(20.0, 180.0), None);
        assert_eq!(below(325.0, 50.0), None);
    }

    fn square(pixel: [u8; 4]) -> Picture {
        Pixels {
            size: Size {
                width: 4,
                height: 4,
            },
            bytes: pixel.repeat(16),
        }
        .into()
    }

    #[test]
    fn each_window_shows_its_own_icon_or_its_programs_by_the_same_rule() {
        let program_pic = square([10, 20, 30, 255]);
        let named_pic = square([40, 50, 60, 255]);
        let own_pic = square([70, 80, 90, 255]);
        let x11_pic = square([100, 110, 120, 255]);
        let pictures = Pictures::default();

        {
            let mut known = pictures.known.lock();

            known
                .of_programs
                .insert("known-app".to_owned(), Some(program_pic.clone()));
            known.of_programs.insert("unknown-app".to_owned(), None);
            known
                .named
                .insert("doc-edit".to_owned(), Some(named_pic.clone()));
            known.named.insert("missing-icon".to_owned(), None);
        }

        let window = |app_id: &str, icon: WindowIcon| ToSwitchTo {
            title: app_id.to_owned(),
            app_id: app_id.to_owned(),
            icon,
        };

        assert_eq!(
            pictures.of(&window(
                "known-app",
                WindowIcon {
                    name: None,
                    picture: Some(own_pic.clone()),
                    is_a_last_resort: false,
                }
            )),
            Some(own_pic.clone())
        );
        assert_eq!(
            pictures.of(&window(
                "known-app",
                WindowIcon {
                    name: Some("doc-edit".to_owned()),
                    picture: Some(own_pic.clone()),
                    is_a_last_resort: false,
                }
            )),
            Some(named_pic)
        );
        assert_eq!(
            pictures.of(&window(
                "known-app",
                WindowIcon {
                    name: Some("missing-icon".to_owned()),
                    picture: Some(own_pic.clone()),
                    is_a_last_resort: false,
                }
            )),
            Some(own_pic)
        );
        assert_eq!(
            pictures.of(&window(
                "known-app",
                WindowIcon {
                    name: Some("missing-icon".to_owned()),
                    picture: None,
                    is_a_last_resort: false,
                }
            )),
            Some(program_pic.clone())
        );
        assert_eq!(
            pictures.of(&window(
                "known-app",
                WindowIcon {
                    name: None,
                    picture: Some(x11_pic.clone()),
                    is_a_last_resort: true,
                }
            )),
            Some(program_pic.clone())
        );
        assert_eq!(
            pictures.of(&window(
                "unknown-app",
                WindowIcon {
                    name: None,
                    picture: Some(x11_pic.clone()),
                    is_a_last_resort: true,
                }
            )),
            Some(x11_pic)
        );
        assert_eq!(
            pictures.of(&window("known-app", WindowIcon::default())),
            Some(program_pic)
        );
        assert_eq!(
            pictures.of(&window("unknown-app", WindowIcon::default())),
            None
        );
    }

    #[test]
    fn two_windows_of_one_program_each_show_their_own_icon() {
        let first_pic = square([200, 10, 10, 255]);
        let second_pic = square([10, 200, 10, 255]);
        let pictures = Pictures::default();
        let first = ToSwitchTo {
            title: "First".to_owned(),
            app_id: "browser".to_owned(),
            icon: WindowIcon {
                name: None,
                picture: Some(first_pic.clone()),
                is_a_last_resort: false,
            },
        };
        let second = ToSwitchTo {
            title: "Second".to_owned(),
            app_id: "browser".to_owned(),
            icon: WindowIcon {
                name: None,
                picture: Some(second_pic.clone()),
                is_a_last_resort: false,
            },
        };

        assert_eq!(pictures.of(&first), Some(first_pic));
        assert_eq!(pictures.of(&second), Some(second_pic));
    }

    #[test]
    #[ignore = "draws with a graphics card and is looked at by a person"]
    fn a_picture_of_the_list_with_an_own_icon() {
        let into = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/look"));

        fs::create_dir_all(into).unwrap();

        let badge: Picture = Pixels {
            size: Size {
                width: 48,
                height: 48,
            },
            bytes: (0..48_i32 * 48)
                .flat_map(|at| {
                    let (x, y) = (at % 48 - 24, at / 48 - 24);

                    let dist = x * x + y * y;

                    if dist <= 18 * 18 {
                        if (x - y).abs() <= 4 || (x + y).abs() <= 4 {
                            [0x40, 0xd8, 0xf5, 0xff]
                        } else {
                            [0x8c, 0x52, 0x20, 0xff]
                        }
                    } else {
                        [0, 0, 0, 0]
                    }
                })
                .collect(),
        }
        .into();
        let windows = vec![
            (
                ToSwitchTo {
                    title: "Own icon".to_owned(),
                    app_id: "no-such-program".to_owned(),
                    icon: WindowIcon {
                        name: None,
                        picture: Some(badge.clone()),
                        is_a_last_resort: false,
                    },
                },
                Some(badge),
            ),
            (
                ToSwitchTo {
                    title: "Plain".to_owned(),
                    app_id: "no-such-program".to_owned(),
                    icon: WindowIcon::default(),
                },
                None,
            ),
        ];
        let switcher = Switcher {
            windows,
            at: 0,
            steps: None,
            room: Size {
                width: 1280,
                height: 800,
            },
            shows: None,
            looks: Looks::Icons,
            faces: Faces {
                pictures: Pictures::default(),
                programs: Programs::read_by(Vec::new),
                shelf: Arc::default(),
                dress: Dress::default(),
            },
        };
        let settings = Settings::default();
        let renderer = Renderer::open_to_draw().unwrap();

        let measure = Offscreen::<Switcher>::measure_of(&renderer, &settings);

        let mut window = Offscreen::of(switcher, &settings, measure);

        window.is_sized(400, 180);
        window.waits(Duration::from_secs(1));

        let pixels = window.pictured(&renderer).unwrap();
        let file = File::create(into.join("switcher-own-icon.png")).unwrap();

        write_a_png(&pixels, file).unwrap();
    }
}
