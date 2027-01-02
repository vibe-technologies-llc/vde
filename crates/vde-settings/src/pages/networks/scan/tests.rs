use std::{
    any::Any,
    cell::RefCell,
    env,
    fs::{self, File},
    io,
    ops::DerefMut,
    os::unix::net::UnixStream,
    path::PathBuf,
    process,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::channel,
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_config::Settings;
use vde_connections::network;
use vde_core::{Maps, Picture, Pixels, Secret, Size, Written};
use vde_eye::{Eye, Frame, Gate, Lensed, Order, Sight, Surroundings};
use vde_picture::write_a_png;
use vde_status::{Around, Tunnel};
use vde_stream::{
    Mode, Packing, Rate,
    stand_ins::{
        Daemon,
        lens::{Lens, Matchmaker, Shape},
    },
};
use vde_toolkit::{App, Desk, Offscreen, render::Renderer, theme::Appearance, widgets::Measure};
use vde_words::Language;

use super::{CameraWorld, Reader, Sees, Stage};
use crate::{
    Message, SettingsApp,
    pages::{
        Page,
        networks::{
            Asked,
            qr::{self, Decoded},
            vpn,
        },
    },
};

const LONG: Duration = Duration::from_secs(20);
const TUNNEL: &str = "[Interface]\n\
    PrivateKey = dwdtCnMYpX08FsFyUbJmRd9ML4frwJkqsXf7pR25LCo=\n\
    Address = 10.8.0.2/32, fd08::2/128\nDNS = 10.8.0.1\n\n\
    [Peer]\nPublicKey = 3p7bfXt9wbTTW2HC7OQ1Nz+DQ8hbeGdNrfx+FG+IK08=\n\
    PresharedKey = XasIfmJKikt54X+Lg4AO5m87sSkmGLb9HC+LJ/+I4Os=\n\
    AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\n";

struct Unmapped;

impl Maps for Unmapped {
    fn lent(&self, _file: &File, _length: usize) -> io::Result<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn filled(&self, _file: File, _length: usize) -> io::Result<Box<dyn DerefMut<Target = [u8]>>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

struct Through(Arc<Daemon>);

impl Gate for Through {
    fn opened(&mut self) -> vde_eye::Result<()> {
        Ok(())
    }

    fn remote(&mut self) -> vde_eye::Result<UnixStream> {
        Ok(self.0.socket())
    }

    fn forget_the_refusal(&mut self) -> vde_eye::Result<()> {
        Ok(())
    }
}

struct StandInCameras {
    daemon: Arc<Daemon>,
    folder: PathBuf,
    live: Arc<AtomicUsize>,
}

struct CountedEye {
    inner: Eye,
    live: Arc<AtomicUsize>,
}

impl Sees for CountedEye {
    fn order(&self, order: Order) {
        self.inner.order(order);
    }

    fn newest(&self) -> Option<Frame> {
        self.inner.newest()
    }
}

impl Drop for CountedEye {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

impl CameraWorld for StandInCameras {
    fn watch_presence(&self, told: Box<dyn Fn(bool) + Send>) -> Box<dyn Any> {
        told(true);
        Box::new(())
    }

    fn open_eye(&self, told: Box<dyn Fn(Sight) + Send>) -> vde_eye::Result<Box<dyn Sees>> {
        let around = Surroundings {
            program: "vde-settings",
            maps: &Unmapped,
            processes: self.folder.join("proc"),
            devices: self.folder.join("dev"),
            patience: Duration::from_secs(5),
        };
        let inner = Eye::opened(Box::new(Through(Arc::clone(&self.daemon))), around, told)?;

        self.live.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(CountedEye {
            inner,
            live: Arc::clone(&self.live),
        }))
    }
}

impl Drop for StandInCameras {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

struct TrackedSees {
    live: Arc<AtomicUsize>,
    orders: Rc<RefCell<Vec<Order>>>,
}

impl Sees for TrackedSees {
    fn order(&self, order: Order) {
        self.orders.borrow_mut().push(order);
    }

    fn newest(&self) -> Option<Frame> {
        None
    }
}

impl Drop for TrackedSees {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct TrackedCameras {
    live: Arc<AtomicUsize>,
    orders: Rc<RefCell<Vec<Order>>>,
}

impl CameraWorld for TrackedCameras {
    fn watch_presence(&self, _told: Box<dyn Fn(bool) + Send>) -> Box<dyn Any> {
        Box::new(())
    }

    fn open_eye(&self, _told: Box<dyn Fn(Sight) + Send>) -> vde_eye::Result<Box<dyn Sees>> {
        self.live.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(TrackedSees {
            live: Arc::clone(&self.live),
            orders: Rc::clone(&self.orders),
        }))
    }
}

fn mode() -> Mode {
    Mode {
        packing: Packing::Yuy2,
        size: Size {
            width: 640,
            height: 480,
        },
        rate: Rate {
            count: 30,
            seconds: 1,
        },
    }
}

fn camera_yuy2_of(
    text: &str,
    size: Size,
    scale: f32,
    degrees: f32,
    blur: bool,
    mirrored: bool,
) -> Vec<u8> {
    let picture = qr::drawn(&Secret::of(text)).unwrap();
    let qr_side = 320_i32;

    let qr_pixels = picture.drawn_at(qr_side).unwrap();
    let (wide, tall) = (size.width as usize, size.height as usize);

    let mut gray = vec![200_u8; wide * tall];
    let (cx, cy) = (wide as f32 / 2.0, tall as f32 / 2.0);
    let target_side = (wide.min(tall) as f32) * scale;
    let half = target_side / 2.0;
    let radians = degrees.to_radians();
    let (cos, sin) = (radians.cos(), radians.sin());

    for y in 0..tall {
        for x in 0..wide {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;

            let rx = dx * cos + dy * sin;
            let ry = -dx * sin + dy * cos;
            let sx = ((rx + half) / target_side) * qr_side as f32;
            let sy = ((ry + half) / target_side) * qr_side as f32;

            if sx >= 0.0 && sy >= 0.0 && sx < qr_side as f32 && sy < qr_side as f32 {
                let ix = sx as usize;
                let iy = sy as usize;

                let at = (iy * qr_side as usize + ix) * Pixels::BYTES_OF_ONE;

                gray[y * wide + x] = qr_pixels.bytes[at];
            }
        }
    }

    if blur {
        let mut blurred = gray.clone();

        for y in 1..tall - 1 {
            for x in 1..wide - 1 {
                let mut sum = 0_u32;

                for dy in -1_isize..=1 {
                    for dx in -1_isize..=1 {
                        let ny = (y as isize + dy) as usize;
                        let nx = (x as isize + dx) as usize;

                        sum += u32::from(gray[ny * wide + nx]);
                    }
                }

                blurred[y * wide + x] = (sum / 9) as u8;
            }
        }

        gray = blurred;
    }

    if mirrored {
        for row in gray.chunks_exact_mut(wide) {
            row.reverse();
        }
    }

    let mut yuy2 = Vec::with_capacity(wide * tall * 2);

    for pair in gray.as_chunks::<2>().0 {
        let y0 = 16 + ((u32::from(pair[0]) * 219) / 255) as u8;
        let y1 = 16 + ((u32::from(pair[1]) * 219) / 255) as u8;

        yuy2.extend_from_slice(&[y0, 128, y1, 128]);
    }

    yuy2
}

fn blank_yuy2(size: Size) -> Vec<u8> {
    let pixels = size.width as usize * size.height as usize;

    [120, 128, 120, 128].repeat(pixels / 2)
}

fn lens_of(name: &'static str, frame: Arc<Mutex<Vec<u8>>>) -> Shape {
    Shape {
        name,
        modes: vec![mode()],
        knobs: Vec::new(),
        values: Vec::new(),
        brings_memory: true,
        pictures: Box::new(move |_, _| frame.lock().clone()),
    }
}

fn window_on_vpn(cameras: Rc<dyn CameraWorld>) -> Offscreen<SettingsApp> {
    let mut app = SettingsApp::default();

    app.networks.set_cameras(cameras);

    let mut window = Offscreen::of(app, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

    window.says(Message::Turn(Page::Vpn));
    window.hears_what_is_posted();
    window
}

fn pump_until(window: &mut Offscreen<SettingsApp>, done: impl Fn(&SettingsApp) -> bool) {
    let started = Instant::now();

    loop {
        window.hears_what_is_posted();

        if done(window.app()) {
            return;
        }

        assert!(started.elapsed() < LONG, "timed out waiting for scanner");

        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn a_turned_smaller_unsharp_and_mirrored_code_goes_through_the_camera_and_becomes_a_tunnel() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let yuy2 = camera_yuy2_of(TUNNEL, mode().size, 0.58, 12.0, true, true);

    let _lens = Lens::running(&daemon, lens_of("front-camera", Arc::new(Mutex::new(yuy2))));
    let live = Arc::new(AtomicUsize::new(0));
    let folder = env::temp_dir().join(format!("vde-settings-scan-tunnel-{}", process::id()));

    let cameras = Rc::new(StandInCameras {
        daemon: Arc::clone(&daemon),
        folder,
        live: Arc::clone(&live),
    });

    let mut window = window_on_vpn(cameras);

    assert!(window.app().networks.has_a_camera());

    window.says(Message::Networks(Asked::ScanWithCamera));

    pump_until(&mut window, |app| app.networks.dialog().is_some());

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn a_code_of_something_else_says_so_and_keeps_reading_until_a_tunnel_comes() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let other = camera_yuy2_of("https://example.com", mode().size, 0.6, 0.0, false, false);
    let shown = Arc::new(Mutex::new(other));

    let _lens = Lens::running(&daemon, lens_of("front-camera", Arc::clone(&shown)));
    let live = Arc::new(AtomicUsize::new(0));
    let folder = env::temp_dir().join(format!("vde-settings-scan-other-{}", process::id()));

    let cameras = Rc::new(StandInCameras {
        daemon: Arc::clone(&daemon),
        folder,
        live: Arc::clone(&live),
    });

    let mut window = window_on_vpn(cameras);

    window.says(Message::Networks(Asked::ScanWithCamera));

    pump_until(&mut window, |app| {
        app.networks
            .scanner()
            .is_some_and(|scanner| scanner.is_wrong_code)
    });

    assert!(window.app().networks.dialog().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 1);

    *shown.lock() = camera_yuy2_of(TUNNEL, mode().size, 0.6, 0.0, false, false);

    pump_until(&mut window, |app| app.networks.dialog().is_some());

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn frames_without_a_code_keep_showing_and_reading_without_error() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let shown = Arc::new(Mutex::new(blank_yuy2(mode().size)));

    let _lens = Lens::running(&daemon, lens_of("front-camera", shown));
    let live = Arc::new(AtomicUsize::new(0));
    let folder = env::temp_dir().join(format!("vde-settings-scan-blank-{}", process::id()));

    let cameras = Rc::new(StandInCameras {
        daemon: Arc::clone(&daemon),
        folder,
        live: Arc::clone(&live),
    });

    let mut window = window_on_vpn(cameras);

    window.says(Message::Networks(Asked::ScanWithCamera));

    pump_until(&mut window, |app| {
        app.networks
            .scanner()
            .is_some_and(|scanner| scanner.stage == Stage::Live && scanner.frame.is_some())
    });

    thread::sleep(Duration::from_millis(250));
    window.hears_what_is_posted();

    let scanner = window.app().networks.scanner().unwrap();

    assert_eq!(scanner.stage, Stage::Live);
    assert!(!scanner.is_wrong_code);
    assert!(window.app().networks.dialog().is_none());

    window.says(Message::Networks(Asked::CancelScan));
}

#[test]
fn a_camera_that_goes_away_is_told_in_its_place() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let shown = Arc::new(Mutex::new(blank_yuy2(mode().size)));

    let lens = Lens::running(&daemon, lens_of("front-camera", shown));
    let live = Arc::new(AtomicUsize::new(0));
    let folder = env::temp_dir().join(format!("vde-settings-scan-gone-{}", process::id()));

    let cameras = Rc::new(StandInCameras {
        daemon: Arc::clone(&daemon),
        folder,
        live: Arc::clone(&live),
    });

    let mut window = window_on_vpn(cameras);

    window.says(Message::Networks(Asked::ScanWithCamera));

    pump_until(&mut window, |app| {
        app.networks
            .scanner()
            .is_some_and(|scanner| scanner.stage == Stage::Live)
    });

    drop(lens);

    pump_until(&mut window, |app| {
        app.networks
            .scanner()
            .is_some_and(|scanner| scanner.stage == Stage::Unplugged && scanner.frame.is_none())
    });
}

#[test]
fn several_cameras_offer_a_choice_and_switch_when_chosen() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let first = Arc::new(Mutex::new(blank_yuy2(mode().size)));
    let second = Arc::new(Mutex::new(camera_yuy2_of(
        TUNNEL,
        mode().size,
        0.6,
        0.0,
        false,
        false,
    )));

    let _lens_one = Lens::running(&daemon, lens_of("camera-one", first));
    let _lens_two = Lens::running(&daemon, lens_of("camera-two", second));
    let live = Arc::new(AtomicUsize::new(0));
    let folder = env::temp_dir().join(format!("vde-settings-scan-two-{}", process::id()));

    let cameras = Rc::new(StandInCameras {
        daemon: Arc::clone(&daemon),
        folder,
        live: Arc::clone(&live),
    });

    let mut window = window_on_vpn(cameras);

    window.says(Message::Networks(Asked::ScanWithCamera));

    pump_until(&mut window, |app| {
        app.networks
            .scanner()
            .is_some_and(|scanner| scanner.cameras.len() == 2 && scanner.stage == Stage::Live)
    });

    let chosen = window.app().networks.scanner().unwrap().chosen.clone();
    let other = if chosen.as_deref() == Some("camera-one") {
        "camera-two"
    } else {
        "camera-one"
    };

    if chosen.as_deref() == Some("camera-one") {
        window.says(Message::Networks(Asked::ChooseCamera(other.to_owned())));
        pump_until(&mut window, |app| app.networks.dialog().is_some());
    } else {
        window.says(Message::Networks(Asked::ChooseCamera(
            "camera-one".to_owned(),
        )));
        pump_until(&mut window, |app| {
            app.networks
                .scanner()
                .is_some_and(|scanner| scanner.chosen.as_deref() == Some("camera-one"))
        });
        window.says(Message::Networks(Asked::ChooseCamera(
            "camera-two".to_owned(),
        )));
        pump_until(&mut window, |app| app.networks.dialog().is_some());
    }

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn the_camera_is_let_go_of_in_every_case_that_hides_or_leaves_it() {
    let tracked = Rc::new(TrackedCameras::default());
    let live = Arc::clone(&tracked.live);
    let mut window = window_on_vpn(tracked);

    let start = |window: &mut Offscreen<SettingsApp>| {
        window.says(Message::Turn(Page::Vpn));
        window.says(Message::Networks(Asked::ScanWithCamera));

        assert!(window.app().networks.scanner().is_some());
        assert_eq!(live.load(Ordering::SeqCst), 1);
    };

    start(&mut window);
    window.says(Message::Networks(Asked::CancelScan));

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    start(&mut window);

    let back = window
        .app()
        .networks
        .goes_back(window.app().connections.air())
        .unwrap();

    window.says(back);

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    start(&mut window);
    window.says(Message::Turn(Page::Network));

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    start(&mut window);
    window.says(Message::Networks(Asked::OpenTunnel(Box::new(
        Tunnel::unknown("Work"),
    ))));

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    window.says(Message::Networks(Asked::Back));

    start(&mut window);
    window.says(Message::Seek("mouse".to_owned()));

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    window.says(Message::Seek(String::new()));

    start(&mut window);

    let mut desk = Desk::default();

    window.app_mut().comes_into_sight(false, &mut desk);

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    window.app_mut().comes_into_sight(true, &mut desk);

    start(&mut window);
    window.says(Message::Locked);

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);

    start(&mut window);
    window.is_asked_to_close();

    assert!(window.app().networks.scanner().is_none());
    assert_eq!(live.load(Ordering::SeqCst), 0);
}

#[test]
fn scan_choice_appears_only_while_a_camera_is_present_live() {
    let around = Around::default();

    let without = vpn::ways_to_add(&around, false);
    let with = vpn::ways_to_add(&around, true);

    assert!(
        !without
            .iter()
            .any(|entry| entry.text == "Scan with the camera")
    );
    assert!(
        with.iter()
            .any(|entry| entry.text == "Scan with the camera")
    );
}

#[test]
fn a_panicking_or_slow_try_stops_neither_the_reader_nor_later_frames() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&attempts);
    let (sent, heard) = channel();

    let reader = Reader::started(
        move |frame| {
            let count = seen.fetch_add(1, Ordering::SeqCst);

            if count == 0 {
                panic!("simulated decoder panic");
            }

            if count == 1 {
                thread::sleep(Duration::from_millis(140));
            }

            let tag = frame.picture.bytes[0];

            if tag == 99 {
                Decoded::SomethingElse
            } else {
                Decoded::Nothing
            }
        },
        move |decoded| {
            let _ = sent.send(decoded);
        },
    );

    let frame_of = |tag: u8| Frame {
        picture: Picture::written_in(
            Pixels {
                size: Size {
                    width: 2,
                    height: 2,
                },
                bytes: vec![tag; 16].into(),
            },
            Written::default(),
        ),
        is_mirrored: true,
        taken_at: Instant::now(),
    };

    reader.offer(frame_of(1));
    thread::sleep(Duration::from_millis(120));
    reader.offer(frame_of(2));
    thread::sleep(Duration::from_millis(30));

    for tag in 3..25 {
        reader.offer(frame_of(tag));
    }

    reader.offer(frame_of(99));

    let started = Instant::now();

    loop {
        let decoded = heard
            .recv_timeout(LONG.saturating_sub(started.elapsed()))
            .expect("reader never recovered");

        if matches!(decoded, Decoded::SomethingElse) {
            break;
        }
    }

    assert!(attempts.load(Ordering::SeqCst) <= 5);
}

#[test]
fn portal_refusal_busy_and_silent_states_offer_try_again() {
    let tracked = Rc::new(TrackedCameras::default());
    let orders = Rc::clone(&tracked.orders);
    let mut window = window_on_vpn(tracked);

    window.says(Message::Networks(Asked::ScanWithCamera));

    let turn = window.app().networks.scanner().unwrap().turn;

    window.says(Message::Networks(Asked::CameraSight(turn, Sight::Refused)));

    assert_eq!(
        window.app().networks.scanner().unwrap().stage,
        Stage::Refused
    );

    window.says(Message::Networks(Asked::TryScanAgain));

    assert!(matches!(orders.borrow().last(), Some(Order::AskAgain)));

    window.says(Message::Networks(Asked::CameraSight(
        turn,
        Sight::Busy(Some("/usr/bin/obs".into())),
    )));

    assert_eq!(
        window.app().networks.scanner().unwrap().stage,
        Stage::Busy(Some("obs".to_owned()))
    );

    window.says(Message::Networks(Asked::TryScanAgain));

    assert!(matches!(orders.borrow().last(), Some(Order::Again)));

    window.says(Message::Networks(Asked::CameraSight(turn, Sight::Silent)));

    assert_eq!(
        window.app().networks.scanner().unwrap().stage,
        Stage::Silent
    );

    window.says(Message::Networks(Asked::TryScanAgain));

    assert!(matches!(orders.borrow().last(), Some(Order::Again)));
}

struct PosedEye(Frame);

impl Sees for PosedEye {
    fn order(&self, _order: Order) {}

    fn newest(&self) -> Option<Frame> {
        Some(self.0.clone())
    }
}

struct PosedCameras(Frame);

impl CameraWorld for PosedCameras {
    fn watch_presence(&self, told: Box<dyn Fn(bool) + Send>) -> Box<dyn Any> {
        told(true);
        Box::new(())
    }

    fn open_eye(&self, _told: Box<dyn Fn(Sight) + Send>) -> vde_eye::Result<Box<dyn Sees>> {
        Ok(Box::new(PosedEye(self.0.clone())))
    }
}

fn posed(text: &str) -> Frame {
    let form = vde_stream::Form {
        mode: mode(),
        tint: vde_stream::Tint::default(),
    };
    let yuy2 = camera_yuy2_of(text, mode().size, 0.55, 9.0, true, true);

    let pixels = vde_eye::developed(form, mode().size.width as u32 * 2, &yuy2, true).unwrap();

    Frame {
        picture: Picture::written_in(
            Pixels {
                size: pixels.size,
                bytes: pixels.bytes.into(),
            },
            Written::default(),
        ),
        is_mirrored: true,
        taken_at: Instant::now(),
    }
}

fn cameras_called(names: &[&str]) -> Sight {
    Sight::Cameras(
        names
            .iter()
            .map(|name| Lensed {
                name: (*name).to_owned(),
                label: (*name).to_owned(),
                modes: vec![mode()],
                knobs: Vec::new(),
            })
            .collect(),
    )
}

fn stages() -> [(&'static str, Vec<Sight>, bool); 5] {
    [
        ("asking", vec![Sight::Asking], false),
        (
            "live",
            vec![cameras_called(&["Built-in camera"]), Sight::Frame],
            false,
        ),
        (
            "wrong-code",
            vec![
                cameras_called(&["Built-in camera", "Camera on the screen"]),
                Sight::Frame,
            ],
            true,
        ),
        ("refused", vec![Sight::Refused], false),
        (
            "busy",
            vec![Sight::Busy(Some("/usr/bin/obs".into()))],
            false,
        ),
    ]
}

fn scanning(
    settings: &Settings,
    measure: Measure,
    (sights, is_wrong): (Vec<Sight>, bool),
) -> Offscreen<SettingsApp> {
    let mut app = SettingsApp {
        settings: settings.clone(),
        ..SettingsApp::default()
    };

    app.networks
        .set_cameras(Rc::new(PosedCameras(posed("https://example.com"))));

    let mut window = Offscreen::of(app, settings, measure);

    window.is_sized(1060, 760);
    window.says(Message::Turn(Page::Vpn));
    window.says(Message::Network(network::Asked::Heard(Some(Around {
        tunnels: vec![Tunnel::unknown("Work")],
        ..Around::default()
    }))));
    window.says(Message::Networks(Asked::ScanWithCamera));

    let turn = window.app().networks.scanner().unwrap().turn;

    for sight in sights {
        window.says(Message::Networks(Asked::CameraSight(turn, sight)));
    }

    if is_wrong {
        window.says(Message::Networks(Asked::Scanned(
            turn,
            Box::new(Decoded::SomethingElse),
        )));
    }

    window
}

#[test]
fn every_stage_of_the_scan_passes_the_window_check() {
    let settings = Settings::default();

    for (stage, sights, is_wrong) in stages() {
        let window = &mut scanning(&settings, Measure::like(1.0, 8.0, 17.0), (sights, is_wrong));
        let checked = window.check();

        assert!(window.lies_where("scan a vpn").is_some(), "{stage}");
        assert!(checked.is_clean(), "{stage}:\n{checked}");
    }
}

#[test]
#[ignore = "needs a Vulkan device and writes pictures"]
fn the_scan_is_drawn_in_every_stage() {
    const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/pictures");

    fs::create_dir_all(INTO).unwrap();

    let renderer = Renderer::open_to_draw().unwrap();

    for (look, appearance, grown) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        let mut settings = Settings {
            appearance,
            language: Some(Language::English),
            ..Settings::default()
        };

        settings.text.size = grown;

        for (stage, sights, is_wrong) in stages() {
            let measure = Offscreen::<SettingsApp>::measure_of(&renderer, &settings);
            let mut window = scanning(&settings, measure, (sights, is_wrong));

            window.waits(Duration::from_millis(400));

            let pixels = window.pictured(&renderer).unwrap();
            let path = PathBuf::from(INTO).join(format!("{look}-scan-{stage}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }
}

#[test]
#[ignore = "measures release QR reading speed"]
fn measure_qr_reading_speed_at_720p_and_1080p() {
    const ROUNDS: usize = 20;

    let make_picture = |size: Size, with_code: bool| {
        let (wide, tall) = (size.width as usize, size.height as usize);

        let bytes = if with_code {
            let yuy2 = camera_yuy2_of(TUNNEL, size, 0.5, 8.0, true, false);
            let form = vde_stream::Form {
                mode: Mode {
                    packing: Packing::Yuy2,
                    size,
                    rate: Rate {
                        count: 30,
                        seconds: 1,
                    },
                },
                tint: vde_stream::Tint::default(),
            };

            vde_eye::developed(form, (wide * 2) as u32, &yuy2, true)
                .unwrap()
                .bytes
        } else {
            let mut bgra = Vec::with_capacity(wide * tall * 4);

            for y in 0..tall {
                for x in 0..wide {
                    let shade = ((x * 3 + y * 5) % 256) as u8;

                    bgra.extend_from_slice(&[shade, shade, shade, 255]);
                }
            }

            bgra
        };

        Picture::written_in(
            Pixels {
                size,
                bytes: bytes.into(),
            },
            Written::default(),
        )
    };

    for size in [
        Size {
            width: 1280,
            height: 720,
        },
        Size {
            width: 1920,
            height: 1080,
        },
    ] {
        for (label, with_code) in [("with code", true), ("no code", false)] {
            let picture = make_picture(size, with_code);
            let mut times = Vec::with_capacity(ROUNDS);

            for _ in 0..ROUNDS {
                let started = Instant::now();
                let decoded = qr::read_frame(&picture, true);
                let took = started.elapsed();

                if with_code {
                    assert!(matches!(decoded, Decoded::Tunnel(_)));
                } else {
                    assert!(matches!(decoded, Decoded::Nothing));
                }

                times.push(took);
            }

            times.sort();

            let median = times[ROUNDS / 2];
            let p95 = times[(ROUNDS - 1) * 95 / 100];
            let core_pct = median.as_secs_f64() * 10.0 * 100.0;

            eprintln!(
                "{}x{} ({label}): median {:.2} ms, p95 {:.2} ms, at 10 tries/s = {:.1}% of a core",
                size.width,
                size.height,
                median.as_secs_f64() * 1000.0,
                p95.as_secs_f64() * 1000.0,
                core_pct,
            );
        }
    }
}
