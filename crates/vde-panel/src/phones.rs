use std::{
    env,
    ffi::OsStr,
    fs,
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::fs::MetadataExt},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::inotify::{self, CreateFlags, WatchFlags},
    io::write,
    pipe::pipe,
};
use vde_connections::framed;
use vde_phones_client::{Battery, Client, Device, DeviceKey, DeviceKind, State};
use vde_toolkit::{Element, Quick, Row, RowEnd, Switch, Title, widgets::Icon};
use vde_words::numbers;
use vde_work::{Asked as WorkAsked, Choosing, Wanted};

use crate::{
    Message,
    quick::{self, Page},
    words,
};

const MOST_TRIES_AT_A_DOOR: usize = 4;
const BETWEEN_TRIES: Duration = Duration::from_millis(250);

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Option<State>),
    Ring(DeviceKey),
    SendFiles(DeviceKey),
}

#[derive(Clone, Debug, Default)]
pub struct Phones {
    devices: Vec<Device>,
}

pub struct Watcher {
    stopped: Arc<AtomicBool>,
    wake_write: OwnedFd,
}

impl Phones {
    pub fn heard(&mut self, state: Option<State>) {
        self.devices = state
            .map(|state| sorted_phones(state.devices))
            .unwrap_or_default();
    }

    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    pub fn has_any(&self) -> bool {
        !self.devices.is_empty()
    }
}

pub fn watch(client: Client, on_state: impl Fn(Option<State>) + Send + 'static) -> Option<Watcher> {
    let (wake_read, wake_write) = pipe().ok()?;
    let stopped = Arc::new(AtomicBool::new(false));
    let is_stopped = Arc::clone(&stopped);

    thread::Builder::new()
        .name("vde-panel-phones".to_owned())
        .spawn(move || {
            watch_loop(&client, &on_state, &is_stopped, &wake_read);
        })
        .ok()?;

    Some(Watcher {
        stopped,
        wake_write,
    })
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);

        let _ = write(&self.wake_write, &[1]);
    }
}

fn door_identity(path: &Path) -> Option<(u64, u64)> {
    let meta = fs::symlink_metadata(path).ok()?;

    Some((meta.dev(), meta.ino()))
}

fn watch_loop(
    client: &Client,
    on_state: &impl Fn(Option<State>),
    stopped: &AtomicBool,
    wake_read: &OwnedFd,
) {
    let path = client.path().to_path_buf();
    let mut tries = 0;

    while !stopped.load(Ordering::Relaxed) {
        let before = door_identity(&path);
        let saw_any = Arc::new(AtomicBool::new(false));
        let saw_any_cb = Arc::clone(&saw_any);

        let _ = client.watch_until_gone(
            |state| {
                saw_any_cb.store(true, Ordering::Relaxed);
                on_state(Some(state));
            },
            stopped,
        );

        if stopped.load(Ordering::Relaxed) {
            break;
        }

        if saw_any.load(Ordering::Relaxed) {
            on_state(None);
            tries = 0;
        }

        if tries < MOST_TRIES_AT_A_DOOR && door_identity(&path).is_some() {
            tries += 1;

            if is_woken_within(wake_read, BETWEEN_TRIES) {
                break;
            }

            continue;
        }

        tries = 0;

        if !wait_for_door(&path, before, stopped, wake_read) {
            break;
        }
    }
}

fn is_woken_within(wake_read: &OwnedFd, patience: Duration) -> bool {
    let Ok(patience) = Timespec::try_from(patience) else {
        return false;
    };
    let mut fds = [PollFd::new(wake_read, PollFlags::IN)];

    poll(&mut fds, Some(&patience)).is_ok_and(|ready| ready > 0)
}

fn wait_for_door(
    path: &Path,
    previous: Option<(u64, u64)>,
    stopped: &AtomicBool,
    wake_read: &OwnedFd,
) -> bool {
    let Some(folder) = path.parent() else {
        return false;
    };
    let Some(target_name) = path.file_name() else {
        return false;
    };
    let Ok(changes) = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK) else {
        return false;
    };

    if inotify::add_watch(&changes, folder, WatchFlags::CREATE | WatchFlags::MOVED_TO).is_err() {
        return false;
    }

    while !stopped.load(Ordering::Relaxed) {
        if let Some(current) = door_identity(path)
            && Some(current) != previous
        {
            return true;
        }

        let mut fds = [
            PollFd::new(&changes, PollFlags::IN),
            PollFd::new(wake_read, PollFlags::IN),
        ];

        if poll(&mut fds, None).is_err() {
            return false;
        }

        if stopped.load(Ordering::Relaxed) || fds[1].revents().contains(PollFlags::IN) {
            return false;
        }

        if fds[0].revents().contains(PollFlags::IN) && drain_inotify_matched(&changes, target_name)
        {
            return true;
        }
    }

    false
}

fn drain_inotify_matched(changes: &OwnedFd, target_name: &OsStr) -> bool {
    let mut room = [MaybeUninit::<u8>::uninit(); 4096];
    let mut matched = false;
    let mut reader = inotify::Reader::new(changes, &mut room);

    while let Ok(entry) = reader.next() {
        if entry
            .file_name()
            .and_then(|name| name.to_str().ok())
            .is_some_and(|name| OsStr::new(name) == target_name)
        {
            matched = true;
        }
    }

    matched
}

pub fn ring_in_background(device: DeviceKey) {
    let _ = thread::Builder::new()
        .name("vde-panel-phone-ring".to_owned())
        .spawn(move || {
            let _ = Client::here().ring(device);
        });
}

pub fn send_files_in_background(device: DeviceKey) {
    let _ = thread::Builder::new()
        .name("vde-panel-phone-send".to_owned())
        .spawn(move || {
            let choosing = Choosing {
                title: words::phone_choose_files().to_owned(),
                accept: Some(words::phone_send_files().to_owned()),
                wanted: Wanted::Files { several: true },
                folder: env::home_dir(),
                ..Choosing::default()
            };

            if let Ok(Some(chosen)) = choosing.put(&WorkAsked::default())
                && !chosen.paths.is_empty()
            {
                let _ = Client::here().send_files(device, chosen.paths);
            }
        });
}

pub fn sorted_phones(devices: Vec<Device>) -> Vec<Device> {
    let mut phones: Vec<Device> = devices
        .into_iter()
        .filter(|device| matches!(device.kind, DeviceKind::Phone | DeviceKind::Tablet))
        .collect();

    phones.sort_by(|left, right| {
        right
            .is_near
            .cmp(&left.is_near)
            .then_with(|| right.last_used_secs.cmp(&left.last_used_secs))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.key.cmp(&right.key))
    });
    phones
}

pub fn tile(phones: &[Device], base: Switch<Message>) -> Option<Quick<Message>> {
    let primary = phones.first()?;
    let go = Message::Quick(quick::Asked::Go(Page::Phone));

    Some(Quick::Switch(Switch {
        icon: Icon::Phone,
        name: clean_shown(&primary.name),
        about: tile_about(primary),
        is_on: primary.is_near,
        means: Some(go.clone()),
        deeper: Some(go),
        ..base
    }))
}

pub fn page(phones: &[Device], back: Message, settings: Message) -> Element<Message> {
    let title = Title {
        name: if phones.len() == 1 {
            words::phone_page().to_owned()
        } else {
            words::phones_page().to_owned()
        },
        back: Some(back),
        turned: None,
        working: None,
    };
    let mut parts = Vec::new();

    for (index, phone) in phones.iter().enumerate() {
        let name = clean_shown(&phone.name);
        let status = if phone.is_near {
            words::phone_nearby()
        } else {
            words::phone_away()
        };
        let end = phone
            .is_near
            .then_some(phone.battery)
            .flatten()
            .map(|battery| RowEnd::Told(battery_text(battery)))
            .unwrap_or(RowEnd::Nothing);

        if index > 0 {
            parts.push(Element::gap(8.0));
        }

        parts.push(
            Quick::Row(Row {
                about: status.to_owned(),
                end,
                is_chosen: phone.is_near,
                ..Row::of(Icon::Phone, name)
            })
            .into(),
        );

        let can_send = !phone.has_introduced || phone.allows.send_files;

        if can_send {
            parts.push(
                Quick::Row(Row {
                    means: Some(Message::Phones(Asked::SendFiles(phone.key))),
                    ..Row::of(Icon::Send, words::phone_send_files())
                })
                .into(),
            );
        }

        if phone.has_ring() && phone.is_near && phone.allows.ring {
            parts.push(
                Quick::Row(Row {
                    means: Some(Message::Phones(Asked::Ring(phone.key))),
                    ..Row::of(Icon::Bell, words::phone_ring())
                })
                .into(),
            );
        }
    }

    framed(title, parts, words::phone_settings(), settings)
}

fn tile_about(device: &Device) -> String {
    if !device.is_near {
        return words::phone_away().to_owned();
    }

    match device.battery {
        Some(battery) => battery_text(battery),
        None => words::phone_nearby().to_owned(),
    }
}

fn battery_text(battery: Battery) -> String {
    let percent = words::share(numbers().whole(u64::from(battery.percent)));

    if battery.is_charging {
        words::phone_battery_charging(percent)
    } else {
        percent
    }
}

fn clean_shown(text: &str) -> String {
    let cleaned: String = text.chars().filter(|ch| !ch.is_control()).collect();
    let trimmed = cleaned.trim();

    if trimmed.is_empty() {
        words::phone_page().to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::PathBuf,
        process,
        sync::{
            atomic::{AtomicU64, Ordering},
            mpsc::channel,
        },
        thread,
        time::{Duration, Instant},
    };

    use vde_phones_client::{
        Battery, Client, Device, DeviceKey, DeviceKind, Line, Powers, Reply, Request, State,
        opened_door,
    };
    use vde_toolkit::{Element, Quick, Switch, config::TileSize, widgets::Icon};

    use super::{Phones, page, tile, watch};
    use crate::Message;

    fn sample_device(
        id: u8,
        name: &str,
        kind: DeviceKind,
        is_near: bool,
        battery: Option<Battery>,
        last_used_secs: u64,
    ) -> Device {
        Device {
            key: DeviceKey([id; 32]),
            name: name.to_owned(),
            remote_name: name.to_owned(),
            kind,
            system: "Android".to_owned(),
            version: "0.1.0".to_owned(),
            is_near,
            has_introduced: true,
            battery,
            may: Powers::DEFAULT_MAY,
            can: Powers::ALL,
            allows: Powers::ALL,
            sends_clipboard: false,
            last_used_secs,
        }
    }

    fn base_switch() -> Switch<Message> {
        Switch {
            size: TileSize::Medium,
            icon: Icon::Phone,
            name: "Phone".to_owned(),
            about: String::new(),
            is_on: false,
            is_working: false,
            failed: None,
            means: None,
            deeper: None,
            menu: None,
        }
    }

    #[test]
    fn no_tile_without_a_phone_or_with_only_a_computer() {
        let mut phones = Phones::default();

        assert!(tile(phones.devices(), base_switch()).is_none());

        phones.heard(Some(State {
            devices: vec![
                sample_device(1, "Work PC", DeviceKind::Computer, true, None, 100),
                sample_device(2, "Laptop", DeviceKind::Laptop, true, None, 200),
            ],
            ..State::default()
        }));

        assert!(!phones.has_any());
        assert!(tile(phones.devices(), base_switch()).is_none());
    }

    #[test]
    fn tile_shows_near_away_charging_nearby_and_orders_two_phones() {
        let mut phones = Phones::default();

        phones.heard(Some(State {
            devices: vec![sample_device(
                1,
                "Pixel 9",
                DeviceKind::Phone,
                true,
                Some(Battery {
                    percent: 72,
                    is_charging: false,
                }),
                10,
            )],
            ..State::default()
        }));

        let Some(Quick::Switch(sw)) = tile(phones.devices(), base_switch()) else {
            panic!("expected switch");
        };

        assert_eq!(sw.name, "Pixel 9");
        assert_eq!(sw.about, "72 %");
        assert!(sw.is_on);

        phones.heard(Some(State {
            devices: vec![sample_device(
                1,
                "Pixel 9",
                DeviceKind::Phone,
                true,
                Some(Battery {
                    percent: 72,
                    is_charging: true,
                }),
                10,
            )],
            ..State::default()
        }));

        let Some(Quick::Switch(sw)) = tile(phones.devices(), base_switch()) else {
            panic!("expected switch");
        };

        assert_eq!(sw.about, "72 % ⚡");

        phones.heard(Some(State {
            devices: vec![sample_device(
                1,
                "Pixel 9",
                DeviceKind::Phone,
                true,
                None,
                10,
            )],
            ..State::default()
        }));

        let Some(Quick::Switch(sw)) = tile(phones.devices(), base_switch()) else {
            panic!("expected switch");
        };

        assert_eq!(sw.about, "Nearby");

        phones.heard(Some(State {
            devices: vec![
                sample_device(1, "Old Phone", DeviceKind::Phone, false, None, 50),
                sample_device(2, "Newer Phone", DeviceKind::Phone, false, None, 200),
            ],
            ..State::default()
        }));

        let Some(Quick::Switch(sw)) = tile(phones.devices(), base_switch()) else {
            panic!("expected switch");
        };

        assert_eq!(sw.name, "Newer Phone");
        assert_eq!(sw.about, "Away");
        assert!(!sw.is_on);

        phones.heard(Some(State {
            devices: vec![
                sample_device(1, "Old Phone", DeviceKind::Phone, true, None, 50),
                sample_device(2, "Newer Phone", DeviceKind::Phone, false, None, 200),
            ],
            ..State::default()
        }));

        let Some(Quick::Switch(sw)) = tile(phones.devices(), base_switch()) else {
            panic!("expected switch");
        };

        assert_eq!(sw.name, "Old Phone");
        assert!(sw.is_on);
    }

    fn row_names(element: &Element<Message>) -> Vec<String> {
        match element {
            Element::Several(_, items) => items.iter().flat_map(row_names).collect(),
            Element::Area(area) => row_names(&area.inner),
            Element::Around(_, inner)
            | Element::Middle(inner)
            | Element::Scrolled(_, inner)
            | Element::Gliding(_, inner) => row_names(inner),
            Element::Quick(quick) => match &**quick {
                Quick::Row(row) => vec![row.name.clone()],

                Quick::Boxed(inner) | Quick::Footed(inner) | Quick::Arriving(.., inner) => {
                    row_names(inner)
                }

                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    #[test]
    fn page_lists_every_phone_with_send_files_and_ring() {
        let mut phones = Phones::default();

        phones.heard(Some(State {
            devices: vec![
                sample_device(
                    1,
                    "Pixel 9",
                    DeviceKind::Phone,
                    true,
                    Some(Battery {
                        percent: 84,
                        is_charging: false,
                    }),
                    200,
                ),
                sample_device(2, "Tablet", DeviceKind::Tablet, false, None, 100),
            ],
            ..State::default()
        }));

        let built = page(
            phones.devices(),
            Message::OpenTheSettings(""),
            Message::OpenTheSettings("Phones and PCs"),
        );
        let names = row_names(&built);

        assert!(names.contains(&"Pixel 9".to_owned()));
        assert!(names.contains(&"Tablet".to_owned()));
        assert_eq!(
            names.iter().filter(|n| n.as_str() == "Send files…").count(),
            2
        );
        assert_eq!(names.iter().filter(|n| n.as_str() == "Ring").count(), 1);
    }

    fn scratch_door(name: &str) -> PathBuf {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-panel-phones-{name}-{}-{n}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        folder.join("vde-phones")
    }

    fn told_of_one_phone(line: &mut Line) {
        assert_eq!(line.hears::<Request>().unwrap(), Request::Watch);

        line.says(&Reply::State(Box::new(State {
            devices: vec![sample_device(
                1,
                "Pixel 9",
                DeviceKind::Phone,
                true,
                None,
                10,
            )],
            ..State::default()
        })))
        .unwrap();
    }

    #[test]
    fn watcher_tries_again_at_a_door_that_hung_up() {
        let path = scratch_door("hung-up");
        let door = opened_door(&path).unwrap();
        let (tx, rx) = channel();

        let server = thread::spawn(move || {
            drop(door.accept().unwrap());

            let (stream, _) = door.accept().unwrap();

            told_of_one_phone(&mut Line::over(stream));
        });
        let watcher = watch(Client::at(&path), move |state| {
            let _ = tx.send(state);
        })
        .unwrap();
        let heard = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();

        assert_eq!(heard.devices[0].name, "Pixel 9");

        server.join().unwrap();
        drop(watcher);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn watcher_lets_go_while_the_service_says_nothing() {
        let path = scratch_door("silent");
        let door = opened_door(&path).unwrap();
        let (tx, rx) = channel();
        let (done_tx, done_rx) = channel();

        let watcher = watch(Client::at(&path), move |state| {
            let _ = tx.send(state);
        })
        .unwrap();
        let (stream, _) = door.accept().unwrap();
        let mut line = Line::over(stream);

        told_of_one_phone(&mut line);

        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_some());

        thread::spawn(move || {
            drop(watcher);

            let _ = done_tx.send(());
        });

        assert!(done_rx.recv_timeout(Duration::from_secs(5)).is_ok());

        drop(line);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn watcher_comes_back_when_service_is_gone_and_restarted() {
        let path = scratch_door("reconnect");
        let folder = path.parent().unwrap().to_path_buf();
        let door1 = opened_door(&path).unwrap();
        let (tx, rx) = channel();

        let server1 = thread::spawn(move || {
            let (stream, _) = door1.accept().unwrap();
            let mut line = Line::over(stream);

            assert_eq!(line.hears::<Request>().unwrap(), Request::Watch);

            line.says(&Reply::State(Box::new(State {
                devices: vec![sample_device(
                    1,
                    "Pixel 9",
                    DeviceKind::Phone,
                    true,
                    None,
                    10,
                )],
                ..State::default()
            })))
            .unwrap();
        });

        let watcher = watch(Client::at(&path), move |state| {
            let _ = tx.send(state);
        })
        .unwrap();

        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();

        assert_eq!(first.devices.len(), 1);
        assert_eq!(first.devices[0].name, "Pixel 9");

        server1.join().unwrap();

        let gone = rx.recv_timeout(Duration::from_secs(5)).unwrap();

        assert!(gone.is_none());

        let door2 = opened_door(&path).unwrap();
        let server2 = thread::spawn(move || {
            let (stream, _) = door2.accept().unwrap();
            let mut line = Line::over(stream);

            assert_eq!(line.hears::<Request>().unwrap(), Request::Watch);

            line.says(&Reply::State(Box::new(State {
                devices: vec![sample_device(
                    2,
                    "Pixel 10",
                    DeviceKind::Phone,
                    true,
                    Some(Battery {
                        percent: 91,
                        is_charging: true,
                    }),
                    20,
                )],
                ..State::default()
            })))
            .unwrap();
        });

        let deadline = Instant::now() + Duration::from_secs(5);
        let back = loop {
            let left = deadline.saturating_duration_since(Instant::now());

            assert!(!left.is_zero(), "timed out waiting for reconnect");

            if let Ok(Some(state)) = rx.recv_timeout(left) {
                break state;
            }
        };

        assert_eq!(back.devices[0].name, "Pixel 10");

        server2.join().unwrap();
        drop(watcher);

        let _ = fs::remove_dir_all(folder);
    }
}
