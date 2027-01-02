use std::{
    any::Any,
    cell::RefCell,
    env, fs,
    path::PathBuf,
    process,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_core::{Key, KeyEvent, Modifiers, Picture, Pixels, Size, Written};
use vde_eye::{Frame, Lensed, Order, Sight};
use vde_filming::Hears;
use vde_status::Device;
use vde_stream::{Dial, Knob, Mode, Packing, Rate, knobs};
use vde_toolkit::{App, Desk, Offscreen, Wish, config::Settings, widgets::Measure};

use crate::{
    app::{Camera, Message, Stage},
    error::{Error, Result},
    filming::{Coders, Codes, Reached},
    kept::Kept,
    takes::{Folders, Sort, Take},
    world::{Sees, Told, World},
};

#[derive(Clone, Default)]
pub struct Pretended {
    pub orders: Rc<RefCell<Vec<Order>>>,
    pub newest: Rc<RefCell<Option<Frame>>>,
    pub sources: Rc<RefCell<Vec<Option<u32>>>>,
    pub writes_films: bool,
}

struct Coded(Vec<u8>);

impl Sees for Pretended {
    fn order(&self, order: Order) {
        self.orders.borrow_mut().push(order);
    }

    fn newest(&self) -> Option<Frame> {
        self.newest.borrow_mut().take()
    }
}

impl World for Pretended {
    fn eye(&self, _: Told<Sight>) -> Result<Box<dyn Sees>> {
        Ok(Box::new(self.clone()))
    }

    fn microphones(&self, _: Told<Vec<Device>>) -> Box<dyn Any> {
        Box::new(())
    }

    fn coders(&self) -> Coders {
        let writes_films = self.writes_films;

        Arc::new(move |_| {
            if !writes_films {
                return Err(Error::NothingSeen);
            }

            Ok(Box::new(Coded(Vec::new())))
        })
    }

    fn ears(&self, source: Option<u32>) -> Vec<Hears> {
        self.sources.borrow_mut().push(source);
        Vec::new()
    }
}

impl Codes for Coded {
    fn size(&self) -> Size {
        Size {
            width: 64,
            height: 48,
        }
    }

    fn head(&self) -> &[u8] {
        &[
            0, 0, 0, 1, 0x67, 100, 0, 41, 7, 7, 0, 0, 0, 1, 0x68, 1, 2, 3,
        ]
    }

    fn code(&mut self, pixels: &[u8]) -> Result<&[u8]> {
        if pixels.is_empty() {
            return Err(Error::NothingSeen);
        }

        self.0 = pixels[..4].to_vec();
        Ok(&self.0)
    }
}

struct Trial {
    window: Offscreen<Camera>,
    world: Pretended,
    folder: PathBuf,
}

impl Trial {
    fn new(name: &str) -> Self {
        Self::with(name, Kept::default())
    }

    fn with(name: &str, kept: Kept) -> Self {
        let world = Pretended {
            writes_films: true,
            ..Pretended::default()
        };

        Self::in_a_world(name, kept, world)
    }

    fn in_a_world(name: &str, kept: Kept, world: Pretended) -> Self {
        let folder = env::temp_dir().join(format!("vde-camera-app-{name}-{}", process::id()));
        let folders = Folders {
            photos: folder.join("Pictures"),
            films: folder.join("Videos"),
        };
        let camera = Camera::new(Rc::new(world.clone()), folders, kept, None);
        let window = Offscreen::of(camera, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        let mut trial = Self {
            window,
            world,
            folder,
        };

        trial.hears_until(|app| app.is_listed);
        trial
    }

    fn says(&mut self, message: Message) {
        self.window.says(message);
    }

    fn app(&self) -> &Camera {
        self.window.app()
    }

    fn strikes(&mut self, key: Key) {
        let mut event = KeyEvent::pressed(key, Modifiers::NONE);

        if let Key::Letter(letter) = key {
            event.text = letter.to_string();
        }

        self.window.types(&event);
    }

    fn sees_a_camera(&mut self) {
        self.says(Message::Sight(Sight::Cameras(vec![lensed("desk")])));
        self.sees_a_picture();
    }

    fn sees_a_picture(&mut self) {
        *self.world.newest.borrow_mut() = Some(frame_of(made_up_picture()));
        self.says(Message::Sight(Sight::Frame));
    }

    fn ordered(&self) -> Vec<String> {
        self.world
            .orders
            .borrow()
            .iter()
            .map(|order| match order {
                Order::Look(is_wanted) => format!("look {is_wanted}"),

                Order::Use(used) => format!(
                    "use {}",
                    used.as_ref().map_or("nothing", |used| used.0.as_str())
                ),

                Order::Turn(knob, value) => format!("turn {knob} {value}"),
                Order::Mirrored(is_mirrored) => format!("mirrored {is_mirrored}"),
                Order::AskAgain => "ask again".to_owned(),
                Order::Again => "again".to_owned(),
                Order::Films(films) => format!("films {}", films.is_some()),
                Order::Leave => "leave".to_owned(),
            })
            .collect()
    }

    fn hears_until(&mut self, is_there: impl Fn(&Camera) -> bool) {
        let asked = Instant::now();

        while !is_there(self.app()) {
            assert!(asked.elapsed() < Duration::from_secs(10), "it never came");

            thread::sleep(Duration::from_millis(10));
            self.window.hears_what_is_posted();
        }
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub fn frame_of(picture: Picture) -> Frame {
    Frame {
        picture,
        is_mirrored: true,
        taken_at: Instant::now(),
    }
}

pub fn lensed(name: &str) -> Lensed {
    let mode = |width, height, count| Mode {
        packing: Packing::Yuy2,
        size: Size { width, height },
        rate: Rate { count, seconds: 1 },
    };

    Lensed {
        name: name.to_owned(),
        label: format!("{name} camera"),
        modes: vec![mode(1280, 720, 30), mode(640, 480, 30), mode(640, 480, 15)],
        knobs: vec![(
            Knob {
                id: knobs::BRIGHTNESS,
                dial: Dial::Range {
                    least: 0,
                    most: 255,
                    step: 1,
                },
                usual: 128,
            },
            128,
        )],
    }
}

fn made_up_picture() -> Picture {
    let size = Size {
        width: 64,
        height: 48,
    };

    Picture::written_in(
        Pixels {
            size,
            bytes: vec![128; 64 * 48 * 4].into(),
        },
        Written::default(),
    )
}

#[test]
fn a_camera_that_appears_is_used_and_turned_as_it_was_left() {
    let mut kept = Kept::default();

    kept.of("desk").turns(knobs::BRIGHTNESS, 40);

    let mut trial = Trial::with("appears", kept);

    trial.says(Message::Sight(Sight::Cameras(vec![lensed("desk")])));

    let turned = format!("turn {} 40", knobs::BRIGHTNESS);

    assert_eq!(trial.ordered(), ["mirrored true", "use desk", &turned]);
    assert_eq!(trial.app().stage, Stage::Starting);
    assert_eq!(trial.app().lensed().unwrap().knobs[0].1, 40);

    trial.sees_a_picture();

    assert_eq!(trial.app().stage, Stage::Live);
    assert!(trial.app().frame.is_some());

    trial.says(Message::PutsBack);

    assert_eq!(trial.app().lensed().unwrap().knobs[0].1, 128);
    assert!(trial.app().kept.cameras["desk"].knobs.is_empty());
}

#[test]
fn with_no_camera_that_is_told_and_one_that_comes_back_is_used() {
    let mut trial = Trial::new("none");

    trial.says(Message::Sight(Sight::Cameras(Vec::new())));

    assert_eq!(trial.app().stage, Stage::NoCamera);

    trial.sees_a_camera();

    assert_eq!(trial.app().stage, Stage::Live);
}

#[test]
fn space_takes_a_photo_that_is_saved_and_shown_as_the_last_taken() {
    let mut trial = Trial::new("photo");

    trial.sees_a_camera();
    trial.strikes(Key::Letter(' '));
    trial.hears_until(|app| !app.takes.is_empty());

    let take = trial.app().last().unwrap().clone();

    assert_eq!(take.sort, Sort::Photo);
    assert!(take.path.starts_with(trial.folder.join("Pictures")));
    assert!(fs::read(&take.path).unwrap().starts_with(&[0xff, 0xd8]));
    assert!(trial.app().thumb.is_some());
}

#[test]
fn a_timer_counts_down_before_the_photo_and_the_shutter_stops_it() {
    let mut trial = Trial::new("timer");

    trial.sees_a_camera();
    trial.strikes(Key::Letter('t'));
    trial.strikes(Key::Enter);

    let counting = trial.app().counting.unwrap();

    assert_eq!(counting.left, 3);

    trial.strikes(Key::Enter);

    assert_eq!(trial.app().counting, None);

    trial.strikes(Key::Enter);

    let number = trial.app().counting.unwrap().number;

    for _ in 0..3 {
        trial.says(Message::Counted(number));
    }

    assert_eq!(trial.app().counting, None);

    trial.hears_until(|app| !app.takes.is_empty());
}

#[test]
fn enter_after_walking_with_tab_presses_what_the_keys_are_on_and_not_the_shutter() {
    let mut trial = Trial::new("walking");

    trial.sees_a_camera();
    trial.strikes(Key::Letter('t'));
    trial.strikes(Key::Tab);
    trial.strikes(Key::Enter);

    assert_eq!(trial.app().counting, None);
}

#[test]
fn films_are_offered_only_where_the_card_writes_them() {
    let mut trial = Trial::in_a_world("cardless", Kept::default(), Pretended::default());

    trial.sees_a_camera();
    trial.says(Message::Films(true));

    assert!(!trial.app().films());

    trial.says(Message::CanFilm);
    trial.strikes(Key::Letter('v'));

    assert!(trial.app().films());
}

#[test]
fn a_film_is_started_and_stopped_by_the_shutter_and_heard_from_the_chosen_microphone() {
    let mut trial = Trial::new("film");

    trial.sees_a_camera();
    trial.says(Message::CanFilm);
    trial.says(Message::Heard(vec![
        Device {
            index: 4,
            name: "Desk".to_owned(),
            is_chosen: true,
            ..Device::default()
        },
        Device {
            index: 7,
            name: "Headset".to_owned(),
            ..Device::default()
        },
    ]));
    trial.says(Message::Films(true));
    trial.says(Message::Listens(Some("Headset".to_owned())));
    trial.strikes(Key::Letter(' '));

    assert!(trial.app().is_filming());
    assert_eq!(*trial.world.sources.borrow(), [Some(7)]);
    assert_eq!(trial.ordered().last().unwrap(), "films true");

    let sender = trial
        .world
        .orders
        .borrow()
        .iter()
        .find_map(|order| match order {
            Order::Films(Some(frames)) => Some(frames.clone()),
            _ => None,
        })
        .unwrap();

    sender.send(frame_of(made_up_picture())).unwrap();
    drop(sender);
    trial.strikes(Key::Letter(' '));

    assert_eq!(trial.ordered().last().unwrap(), "films false");

    trial.world.orders.borrow_mut().clear();
    trial.hears_until(|app| !app.is_filming());

    assert_eq!(trial.app().last().unwrap().sort, Sort::Film);
    assert!(trial.app().last().unwrap().path.exists());
}

#[test]
fn closing_while_filming_ends_the_film_first_and_closes_when_it_is_kept() {
    let mut trial = Trial::new("closing");

    trial.sees_a_camera();
    trial.says(Message::CanFilm);
    trial.says(Message::Films(true));
    trial.says(Message::Shutter);
    trial.window.wishes();
    trial.window.is_asked_to_close();

    assert!(!trial.window.wishes().contains(&Wish::Close));
    assert!(trial.app().filmed.as_ref().unwrap().is_ending);

    let path = trial.folder.join("Videos/kept.mp4");

    trial.says(Message::Filming(Reached::Kept {
        path,
        thumb: made_up_picture(),
        is_out_of_room: false,
    }));

    assert!(trial.window.wishes().contains(&Wish::Close));
}

#[test]
fn a_camera_that_is_unplugged_while_filming_ends_the_film() {
    let mut trial = Trial::new("unplugged");

    trial.sees_a_camera();
    trial.says(Message::CanFilm);
    trial.says(Message::Films(true));
    trial.says(Message::Shutter);
    trial.says(Message::Sight(Sight::Cameras(Vec::new())));

    let filmed = trial.app().filmed.as_ref().unwrap();

    assert!(filmed.is_unplugged && filmed.is_ending);
    assert_eq!(trial.app().stage, Stage::NoCamera);
}

#[test]
fn a_hidden_window_lets_go_of_the_camera_and_one_that_films_keeps_it() {
    let mut trial = Trial::new("hidden");
    let mut desk = Desk::default();

    trial.sees_a_camera();
    trial.window.app_mut().comes_into_sight(false, &mut desk);

    assert_eq!(trial.ordered().last().unwrap(), "look false");

    trial.window.app_mut().comes_into_sight(true, &mut desk);

    assert_eq!(trial.ordered().last().unwrap(), "look true");

    trial.sees_a_picture();
    trial.says(Message::CanFilm);
    trial.says(Message::Films(true));
    trial.says(Message::Shutter);
    trial.window.app_mut().comes_into_sight(false, &mut desk);

    assert_eq!(trial.ordered().last().unwrap(), "films true");
}

#[test]
fn another_camera_can_be_taken_where_one_is_busy() {
    let mut trial = Trial::new("busy");
    let program = PathBuf::from("/usr/bin/other");

    trial.says(Message::Sight(Sight::Cameras(vec![
        lensed("desk"),
        lensed("phone"),
    ])));
    trial.says(Message::Sight(Sight::Busy(Some(program.clone()))));
    trial.says(Message::Named(program.clone(), "Other".to_owned()));

    assert_eq!(
        trial.app().stage,
        Stage::Busy {
            device: Some(program),
            program: Some("Other".to_owned()),
        }
    );

    trial.says(Message::UsesAnother);

    assert_eq!(trial.ordered().last().unwrap(), "use phone");
    assert_eq!(trial.app().kept.camera.as_deref(), Some("phone"));
}

#[test]
fn escape_leaves_the_look_and_then_closes() {
    let mut trial = Trial::new("escape");

    trial.sees_a_camera();

    let take = Take {
        path: trial.folder.join("Pictures/a.mp4"),
        sort: Sort::Film,
    };

    trial.says(Message::Taken(Ok((take, made_up_picture()))));
    trial.strikes(Key::Letter('l'));

    assert!(trial.app().looking.is_some());

    trial.strikes(Key::Escape);

    assert!(trial.app().looking.is_none());

    trial.window.wishes();
    trial.strikes(Key::Escape);

    assert!(trial.window.wishes().contains(&Wish::Close));
}

#[test]
fn a_value_that_is_slid_is_ordered_at_once_and_the_next_picture_shows_behind_its_slider() {
    let mut trial = Trial::new("slid");
    let mut camera = lensed("desk");

    camera.knobs.extend([
        (
            Knob {
                id: knobs::EXPOSURE_HOW,
                dial: Dial::Choice(vec![1, 3]),
                usual: 3,
            },
            3,
        ),
        (
            Knob {
                id: knobs::EXPOSURE,
                dial: Dial::Range {
                    least: 0,
                    most: 200,
                    step: 1,
                },
                usual: 100,
            },
            100,
        ),
    ]);
    trial.says(Message::Sight(Sight::Cameras(vec![camera])));
    trial.sees_a_picture();
    trial.window.raises_what_opens();
    trial.window.raises("exposure");

    assert!(trial.window.raised().is_some());

    trial.world.orders.borrow_mut().clear();
    trial.says(Message::Slides(knobs::EXPOSURE, 120));

    assert_eq!(
        trial.ordered(),
        [
            format!("turn {} 1", knobs::EXPOSURE_HOW),
            format!("turn {} 120", knobs::EXPOSURE),
        ]
    );

    let next = made_up_picture();

    *trial.world.newest.borrow_mut() = Some(frame_of(next.clone()));
    trial.says(Message::Sight(Sight::Frame));

    let is_shown = trial.window.shapes().iter().any(|shape| {
        matches!(shape, vde_toolkit::widgets::Shape::Picture { picture, .. }
            if std::ptr::eq(&raw const picture.bytes[0], &raw const next.bytes[0]))
    });

    assert!(is_shown);
    assert!(trial.window.raised().is_some());

    trial.says(Message::PutsBackOne(crate::dials::Sort::Exposure));

    let control = trial.app().control(crate::dials::Sort::Exposure).unwrap();

    assert_eq!(control.value, 100);
    assert!(control.is_by_itself());
}

#[test]
fn a_press_on_a_value_opens_what_it_can_be_over_the_picture() {
    use vde_toolkit::wayland::{Pointed, PointerButton};

    let mut trial = Trial::new("pressed");

    trial.sees_a_camera();
    trial.window.raises_what_opens();

    for value in ["timer", "resolution", "frame rate", "brightness"] {
        let lies = trial.window.lies_where(&format!("value: {value}")).unwrap();
        let (x, y) = trial.window.on_the_surface((lies.x + 20.0, lies.y + 20.0));

        trial.window.points(Pointed::Moved { x, y });
        trial.window.points(Pointed::Pressed {
            button: PointerButton::Left,
            at: 1,
        });
        trial.window.points(Pointed::Released {
            button: PointerButton::Left,
        });

        assert!(trial.window.raised().is_some(), "{value}");

        trial.strikes(Key::Escape);

        assert!(trial.window.raised().is_none(), "{value}");
    }
}

#[test]
fn what_is_deleted_gives_way_to_the_next_below_it_in_the_strip() {
    let mut trial = Trial::new("below");

    let take = |name: &str| Take {
        path: trial.folder.join("Pictures").join(name),
        sort: Sort::Film,
    };
    let [first, second, third] = ["a.mp4", "b.mp4", "c.mp4"].map(take);

    trial.sees_a_camera();

    for take in [&first, &second, &third] {
        trial.says(Message::Taken(Ok((take.clone(), made_up_picture()))));
    }

    trial.says(Message::Looks);

    assert_eq!(trial.app().looked_at(), Some(&third));

    trial.strikes(Key::Down);
    trial.hears_until(|app| app.looking.as_ref().is_some_and(|looking| looking.at == 1));

    assert_eq!(trial.app().looked_at(), Some(&second));

    trial.says(Message::Found(vec![first.clone(), third]));

    assert_eq!(trial.app().looked_at(), Some(&first));
}

#[test]
fn dragging_the_last_taken_gives_its_file() {
    let mut trial = Trial::new("dragged");

    let path = trial.folder.join("Pictures/a.jpg");
    let take = Take {
        path: path.clone(),
        sort: Sort::Photo,
    };

    trial.sees_a_camera();
    trial.says(Message::Taken(Ok((take, made_up_picture()))));

    let thumb = trial.window.lies_where("last").unwrap();
    let on = |x: f32, y: f32| trial.window.on_the_surface((x, y));

    let (from, to) = (
        on(thumb.x + 20.0, thumb.y + 20.0),
        on(thumb.x - 80.0, thumb.y - 40.0),
    );

    trial.window.wishes();
    drag(&mut trial.window, from, to);

    let carried = trial
        .window
        .wishes()
        .into_iter()
        .find_map(|wish| match wish {
            Wish::Carry(carried) => Some(carried.paths),
            _ => None,
        });

    assert_eq!(carried, Some(vec![path]));
    assert!(trial.app().looking.is_none());
}

#[test]
fn a_click_on_the_last_taken_looks_at_it() {
    use vde_toolkit::wayland::{Pointed, PointerButton};

    let mut trial = Trial::new("clicked");

    let take = Take {
        path: trial.folder.join("Pictures/a.mp4"),
        sort: Sort::Film,
    };

    trial.sees_a_camera();
    trial.says(Message::Taken(Ok((take, made_up_picture()))));

    let thumb = trial.window.lies_where("last").unwrap();
    let (x, y) = trial
        .window
        .on_the_surface((thumb.x + 20.0, thumb.y + 20.0));

    trial.window.points(Pointed::Moved { x, y });
    trial.window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 1,
    });
    trial.window.points(Pointed::Released {
        button: PointerButton::Left,
    });
    trial.hears_until(|app| app.looking.is_some());
}

#[test]
fn what_is_not_seen_is_not_drawn_anew() {
    let mut trial = Trial::new("unseen");

    let take = Take {
        path: trial.folder.join("Pictures/a.mp4"),
        sort: Sort::Film,
    };

    trial.sees_a_camera();
    trial.says(Message::Taken(Ok((take, made_up_picture()))));
    trial.says(Message::Looks);
    trial.sees_a_picture();

    assert!(trial.world.newest.borrow().is_some());

    trial.says(Message::Back);

    assert!(trial.world.newest.borrow().is_none());
}

fn drag(window: &mut Offscreen<Camera>, from: (f64, f64), to: (f64, f64)) {
    use vde_toolkit::wayland::{Pointed, PointerButton};

    let moved = |(x, y)| Pointed::Moved { x, y };

    window.points(moved(from));
    window.points(Pointed::Pressed {
        button: PointerButton::Left,
        at: 1,
    });
    window.points(moved(to));
}
#[test]
fn camera_states_pass_the_window_check() {
    let mut trial = Trial::in_a_world("window_check", Kept::default(), Pretended::default());

    trial.window.is_sized(900, 620);
    trial.window.check().assert_clean();

    trial.sees_a_camera();
    trial.window.check().assert_clean();
}
