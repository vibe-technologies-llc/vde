use std::{
    collections::HashMap,
    env, fs,
    io::{self, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    os::unix::net::UnixStream,
    path::PathBuf,
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_phones_client::{
    Client, CodeEnd, DeviceKey, DeviceKind, Gate, LONGEST_MESSAGE, Line, Power, Powers, Refusal,
    Reply, TransferId, VERSION,
};
use vde_tether::{
    CarryEnded, Code, Event as TetherEvent, IntoFolder, Item, ItemKind, OneTimeSecret, Phone,
    Power as TetherPower, Powers as TetherPowers, PublicKey, Reading, Sending,
    Settings as TetherSettings, Source, Store, Text, TransferId as TetherTransferId, gathered,
    words::{
        Battery as TetherBattery, Clip, FileOffer, Kind, LONGEST_CLIP, Link,
        Refusal as TetherRefusal, Ring, Word,
    },
};
use zeroize::Zeroizing;

use crate::{
    clipboard::{ClipboardPort, SECRET_MIME},
    door::{DoorServer, MOST_CLIENTS},
    files::RoomCheck,
    media::MediaConfig,
    notices::{NoticeEvent, NoticeHandle, NoticeSink, NoticeSpec},
    phone_notices::FRESH_RECONCILE_GRACE,
    service::{Config, OpenedAction, RunningService},
    steer::{
        FOR_NOW_DISCRETE_MAX_AGE, FOR_NOW_MOTION_MAX_AGE, STEER_HANDOFF, STEER_SILENCE,
        default_remote_opener,
    },
};

const PATIENCE: Duration = Duration::from_secs(10);

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-phones-test-{name}-{}-{n}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    fn downloads(&self) -> PathBuf {
        let path = self.0.join("downloads");

        fs::create_dir_all(&path).unwrap();
        path
    }

    fn door(&self) -> PathBuf {
        self.0.join("door.sock")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct MemoryStore(Mutex<Option<Zeroizing<Vec<u8>>>>);

impl Store for MemoryStore {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().clone())
    }

    fn save(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.lock() = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}

#[derive(Default)]
struct RecordedNotices {
    posted: Mutex<Vec<(NoticeHandle, NoticeSpec)>>,
    closed: Mutex<Vec<NoticeHandle>>,
}

impl RecordedNotices {
    fn all(&self) -> Vec<(NoticeHandle, NoticeSpec)> {
        self.posted.lock().clone()
    }
}

impl NoticeSink for RecordedNotices {
    fn post(&self, handle: NoticeHandle, spec: NoticeSpec) {
        self.posted.lock().push((handle, spec));
    }

    fn close(&self, handle: NoticeHandle) {
        self.closed.lock().push(handle);
    }
}

#[derive(Default)]
struct TestClipboard {
    received: Mutex<Vec<String>>,
    active: AtomicBool,
}

impl ClipboardPort for TestClipboard {
    fn set_text(&self, text: String) {
        self.received.lock().push(text);
    }

    fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::Relaxed);
    }
}

struct Harness {
    service: RunningService,
    door: DoorServer,
    notices: Arc<RecordedNotices>,
    opened: Arc<Mutex<Vec<OpenedAction>>>,
    clipboard: Arc<TestClipboard>,
    locked: Arc<AtomicBool>,
}

impl Harness {
    fn start(scratch: &Scratch, code_lives: Duration, room: RoomCheck, disk_reserve: u64) -> Self {
        let notices = Arc::new(RecordedNotices::default());
        let opened: Arc<Mutex<Vec<OpenedAction>>> = Arc::default();
        let opened_sink = Arc::clone(&opened);
        let clipboard = Arc::new(TestClipboard::default());
        let locked = Arc::new(AtomicBool::new(false));
        let is_locked = Arc::clone(&locked);

        let config = Config {
            state_folder: scratch.state(),
            downloads_folder: scratch.downloads(),
            computer_name: "Desk".to_owned(),
            port: 0,
            places: Some(vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)]),
            is_on_the_network: false,
            code_lives,
            grace: Duration::from_millis(80),
            fresh_reconcile_grace: FRESH_RECONCILE_GRACE,
            disk_reserve,
            room,
            notices: Arc::clone(&notices) as _,
            opener: Arc::new(move |action| opened_sink.lock().push(action)),
            clipboard: Arc::clone(&clipboard) as _,
            is_locked: Arc::new(move || is_locked.load(Ordering::Relaxed)),
            remote_opener: default_remote_opener(),
            steer_silence: STEER_SILENCE,
            steer_handoff: STEER_HANDOFF,
            for_now_motion_max_age: FOR_NOW_MOTION_MAX_AGE,
            for_now_discrete_max_age: FOR_NOW_DISCRETE_MAX_AGE,
            media: MediaConfig::quiet(scratch.0.join("art")),
        };
        let service = RunningService::start(config).unwrap();
        let door = DoorServer::start(scratch.door(), Gate::SameUser, service.handle()).unwrap();

        Self {
            service,
            door,
            notices,
            opened,
            clipboard,
            locked,
        }
    }

    fn start_default(scratch: &Scratch) -> Self {
        Self::start(
            scratch,
            Duration::from_secs(60),
            Arc::new(|_| Ok(10 * 1024 * 1024 * 1024)),
            1024 * 1024,
        )
    }

    fn client(&self) -> Client {
        Client::at(self.door.path())
    }
}

struct TestPhone {
    phone: Phone,
    events: Receiver<TetherEvent>,
    _store: Arc<MemoryStore>,
}

impl TestPhone {
    fn start(name: &str, kind: Kind, can: TetherPowers, may: TetherPowers) -> Self {
        let store = Arc::new(MemoryStore::default());

        Self::start_with_store(name, kind, can, may, store)
    }

    fn start_with_store(
        name: &str,
        kind: Kind,
        can: TetherPowers,
        may: TetherPowers,
        store: Arc<MemoryStore>,
    ) -> Self {
        let (tx, rx): (Sender<TetherEvent>, Receiver<TetherEvent>) = channel();
        let settings = TetherSettings {
            can,
            may,
            system: Text::cut("TestOS"),
            version: Text::cut("1.0"),
            grace: Duration::from_millis(80),
            is_on_the_network: false,
            ..TetherSettings::new(name, kind)
        };

        let phone = Phone::start(
            settings,
            Arc::clone(&store) as _,
            Arc::new(move |event| {
                let _ = tx.send(event);
            }),
        )
        .unwrap();

        Self {
            phone,
            events: rx,
            _store: store,
        }
    }

    fn wait_event(&self, matches: impl Fn(&TetherEvent) -> bool) -> TetherEvent {
        let deadline = Instant::now() + PATIENCE;

        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());

            if let Ok(event) = self
                .events
                .recv_timeout(left.min(Duration::from_millis(100)))
                && matches(&event)
            {
                return event;
            }
        }

        panic!("timed out waiting for expected phone event");
    }

    fn key(&self) -> DeviceKey {
        DeviceKey(*self.phone.key().bytes())
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline {
        if condition() {
            return;
        }

        thread::sleep(Duration::from_millis(20));
    }

    panic!("timed out waiting for: {what}");
}

fn pair_device(harness: &Harness, phone: &TestPhone) -> PublicKey {
    let code_shown = harness.client().show_code().unwrap();
    let mut parsed = Code::read(&code_shown.text).unwrap();
    let port = harness.service.handle().listening_port().unwrap();

    parsed.port = port;
    phone.phone.pair(parsed);

    let paired = phone.wait_event(|event| matches!(event, TetherEvent::Paired { .. }));
    let TetherEvent::Paired { other } = paired else {
        unreachable!();
    };

    wait_until("device near and introduced", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .any(|device| device.key == phone.key() && device.is_near && device.has_introduced)
    });

    wait_until("phone knows computer powers", || {
        phone
            .phone
            .known()
            .iter()
            .any(|known| known.key == other.key && known.allows != TetherPowers::NONE)
    });

    other.key
}

#[test]
fn with_no_device_known_nothing_listens_and_no_port_is_open() {
    let scratch = Scratch::new("idle");
    let harness = Harness::start_default(&scratch);

    assert_eq!(harness.service.handle().listening_port(), None);
    assert!(harness.client().state().unwrap().devices.is_empty());

    let shown = harness.client().show_code().unwrap();

    assert!(shown.text.starts_with("VDE-PHONE:"));
    assert!(harness.service.handle().listening_port().is_some());

    harness.client().end_code().unwrap();

    assert_eq!(harness.service.handle().listening_port(), None);
    assert_eq!(
        harness.client().state().unwrap().last_code_ended,
        Some(CodeEnd::TakenBack)
    );
}

#[test]
fn pairing_a_phone_and_a_laptop_and_rejecting_wrong_or_expired_codes() {
    let scratch = Scratch::new("pairing");
    let harness = Harness::start(
        &scratch,
        Duration::from_millis(250),
        Arc::new(|_| Ok(10 * 1024 * 1024 * 1024)),
        1024,
    );

    let _ = harness.client().show_code().unwrap();

    wait_until("code expires", || {
        harness.client().state().unwrap().last_code_ended == Some(CodeEnd::TooOld)
    });

    assert_eq!(harness.service.handle().listening_port(), None);

    drop(harness);

    let harness = Harness::start_default(&scratch);
    let shown = harness.client().show_code().unwrap();
    let mut wrong_code = Code::read(&shown.text).unwrap();
    let port = harness.service.handle().listening_port().unwrap();

    wrong_code.port = port;
    wrong_code.secret = OneTimeSecret::by_chance().unwrap();

    let intruder = TestPhone::start(
        "Intruder",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    intruder.phone.pair(wrong_code);
    wait_until("wrong try ends code", || {
        harness.client().state().unwrap().last_code_ended == Some(CodeEnd::WrongTry)
    });

    assert_eq!(harness.service.handle().listening_port(), None);

    intruder.phone.stop();

    let phone = TestPhone::start(
        "Pocket Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );
    let _ = pair_device(&harness, &phone);

    let laptop_can = TetherPowers::NONE
        | TetherPower::SendFiles
        | TetherPower::OpenLinks
        | TetherPower::SetClipboard
        | TetherPower::ShowBattery;
    let laptop = TestPhone::start("Work Laptop", Kind::Laptop, laptop_can, laptop_can);
    let _ = pair_device(&harness, &laptop);

    let state = harness.client().state().unwrap();
    let found_phone = state
        .devices
        .iter()
        .find(|device| device.key == phone.key())
        .unwrap();
    let found_laptop = state
        .devices
        .iter()
        .find(|device| device.key == laptop.key())
        .unwrap();

    assert_eq!(found_phone.kind, DeviceKind::Phone);
    assert!(found_phone.has_battery());
    assert!(found_phone.has_ring());
    assert_eq!(found_laptop.kind, DeviceKind::Laptop);
    assert!(found_laptop.has_battery());
    assert!(!found_laptop.has_ring());

    phone.phone.stop();
    laptop.phone.stop();
}

#[test]
fn every_power_given_and_taken_away_is_heeded_at_once() {
    let scratch = Scratch::new("powers");
    let harness = Harness::start_default(&scratch);
    let phone = TestPhone::start(
        "My Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    let computer_key = pair_device(&harness, &phone);

    let device = harness.client().state().unwrap().devices[0].clone();

    assert_eq!(device.may, Powers::DEFAULT_MAY);
    assert!(!device.may.set_clipboard);
    assert!(!device.sends_clipboard);

    let phone_knows = phone.phone.known();

    assert!(!phone_knows[0].allows.has(TetherPower::Steer));
    assert!(phone_knows[0].allows.has(TetherPower::ShowNotices));
    assert!(phone_knows[0].allows.has(TetherPower::ActOnNotices));
    assert!(phone_knows[0].allows.has(TetherPower::ShowPlaying));
    assert!(phone_knows[0].allows.has(TetherPower::ControlPlaying));
    assert!(phone_knows[0].allows.has(TetherPower::PauseForCalls));

    phone
        .phone
        .tell(
            &computer_key,
            TetherBattery {
                percent: 73,
                is_charging: true,
            },
        )
        .unwrap();
    wait_until("battery received", || {
        harness.client().state().unwrap().devices[0]
            .battery
            .is_some_and(|battery| battery.percent == 73 && battery.is_charging)
    });

    harness
        .client()
        .set_powers(
            phone.key(),
            Powers::DEFAULT_MAY.with(Power::ShowBattery, false),
            false,
        )
        .unwrap();

    assert_eq!(harness.client().state().unwrap().devices[0].battery, None);

    phone.wait_event(|event| {
        matches!(event, TetherEvent::Met { other } if !other.allows.has(TetherPower::ShowBattery))
    });

    harness
        .client()
        .set_powers(
            phone.key(),
            Powers::DEFAULT_MAY.with(Power::OpenLinks, false),
            false,
        )
        .unwrap();
    phone.wait_event(|event| {
        matches!(event, TetherEvent::Met { other } if !other.allows.has(TetherPower::OpenLinks))
    });

    assert!(matches!(
        phone.phone.tell(
            &computer_key,
            Link {
                address: Text::new("https://blocked.example").unwrap()
            }
        ),
        Err(vde_tether::Refused::NotAllowed {
            power: TetherPower::OpenLinks
        })
    ));

    harness.client().ring(phone.key()).unwrap();
    phone.wait_event(|event| {
        matches!(
            event,
            TetherEvent::Told {
                word: Word::Ring(Ring { rings: true }),
                ..
            }
        )
    });

    harness
        .client()
        .rename(phone.key(), "Renamed\u{202e} Phone".to_owned())
        .unwrap();

    assert_eq!(
        harness.client().state().unwrap().devices[0].name,
        "Renamed Phone"
    );

    phone.phone.stop();
}

struct CustomSource {
    data: HashMap<u32, Vec<u8>>,
}

struct BytesReader(Vec<u8>);

impl Reading for BytesReader {
    fn read_at(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        let start = usize::try_from(at)
            .unwrap_or(self.0.len())
            .min(self.0.len());
        let slice = &self.0[start..];
        let count = slice.len().min(into.len());

        into[..count].copy_from_slice(&slice[..count]);
        Ok(count)
    }
}

impl Source for CustomSource {
    fn open(&mut self, index: u32, _: &Item) -> io::Result<Box<dyn Reading>> {
        let bytes = self.data.get(&index).cloned().unwrap_or_default();

        Ok(Box::new(BytesReader(bytes)))
    }
}

#[test]
fn files_and_folders_move_both_ways_without_overwriting_or_escaping_and_first_file_asks() {
    let scratch = Scratch::new("files");
    let harness = Harness::start_default(&scratch);
    let phone = TestPhone::start(
        "Field Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    let computer_key = pair_device(&harness, &phone);

    fs::write(scratch.downloads().join("report.txt"), b"existing").unwrap();

    let first_id = TetherTransferId::by_chance().unwrap();
    let payload = b"fresh content from phone".to_vec();

    phone
        .phone
        .send(
            &computer_key,
            Sending {
                transfer: first_id,
                offered_as: FileOffer::Files,
                items: vec![Item {
                    path: vec!["report.txt".to_owned()],
                    kind: ItemKind::File {
                        size: payload.len() as u64,
                    },
                    modified: None,
                }],
                source: Box::new(CustomSource {
                    data: HashMap::from([(0, payload.clone())]),
                }),
            },
        )
        .unwrap();

    wait_until("first transfer asks via notice", || {
        harness.notices.all().iter().any(|(_, spec)| {
            spec.actions.iter().any(|(key, _)| key == "accept")
                && spec.actions.iter().any(|(key, _)| key == "refuse")
        })
    });

    let ask_id = harness
        .notices
        .all()
        .into_iter()
        .find(|(_, spec)| spec.actions.iter().any(|(key, _)| key == "accept"))
        .unwrap()
        .0;

    harness.service.handle().notice_event(NoticeEvent::Action {
        handle: ask_id,
        action: "accept".to_owned(),
        token: None,
    });

    phone.wait_event(|event| {
        matches!(
            event,
            TetherEvent::CarryEnded {
                how: CarryEnded::Sent,
                ..
            }
        )
    });

    wait_until("second copy arrives without overwriting", || {
        scratch.downloads().join("report (2).txt").exists()
    });

    assert_eq!(
        fs::read(scratch.downloads().join("report.txt")).unwrap(),
        b"existing"
    );
    assert_eq!(
        fs::read(scratch.downloads().join("report (2).txt")).unwrap(),
        payload
    );

    wait_until("arrived notice with show and open", || {
        harness.notices.all().iter().any(|(_, spec)| {
            spec.actions.iter().any(|(key, _)| key == "show")
                && spec.actions.iter().any(|(key, _)| key == "open")
        })
    });

    let script_bytes = b"#!/bin/sh\necho bad\n".to_vec();

    phone
        .phone
        .send(
            &computer_key,
            Sending {
                transfer: TetherTransferId::by_chance().unwrap(),
                offered_as: FileOffer::Files,
                items: vec![Item {
                    path: vec!["../../escape.sh".to_owned()],
                    kind: ItemKind::File {
                        size: script_bytes.len() as u64,
                    },
                    modified: None,
                }],
                source: Box::new(CustomSource {
                    data: HashMap::from([(0, script_bytes.clone())]),
                }),
            },
        )
        .unwrap();

    phone.wait_event(|event| {
        matches!(
            event,
            TetherEvent::CarryEnded {
                how: CarryEnded::Sent,
                ..
            }
        )
    });

    wait_until(
        "script arrives inside downloads without Open action",
        || {
            harness.notices.all().iter().any(|(_, spec)| {
                spec.summary.contains("Received from")
                    && spec.body.contains("escape.sh")
                    && spec.actions.iter().any(|(key, _)| key == "show")
                    && !spec.actions.iter().any(|(key, _)| key == "open")
            })
        },
    );

    assert!(!scratch.0.join("escape.sh").exists());

    let entries: Vec<String> = fs::read_dir(scratch.downloads())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    assert!(entries.iter().any(|name| name.contains("escape.sh")));

    let folder_to_send = scratch.0.join("album");

    fs::create_dir_all(folder_to_send.join("sub")).unwrap();
    fs::write(folder_to_send.join("sub/photo.jpg"), b"jpeg-bytes").unwrap();

    let out_id = harness
        .client()
        .send_files(phone.key(), vec![folder_to_send])
        .unwrap();

    let offer_event = phone.wait_event(|event| matches!(event, TetherEvent::Offered { .. }));
    let TetherEvent::Offered { offer, .. } = offer_event else {
        unreachable!();
    };

    assert_eq!(TransferId(*offer.transfer.bytes()), out_id);

    let phone_dest = scratch.0.join("phone-received");

    fs::create_dir_all(&phone_dest).unwrap();
    phone
        .phone
        .accept(
            offer.transfer,
            Box::new(IntoFolder::new(&phone_dest, offer.transfer)),
        )
        .unwrap();

    phone.wait_event(|event| {
        matches!(
            event,
            TetherEvent::CarryEnded {
                how: CarryEnded::Arrived { .. },
                ..
            }
        )
    });

    assert_eq!(
        fs::read(phone_dest.join("album/sub/photo.jpg")).unwrap(),
        b"jpeg-bytes"
    );

    phone.phone.stop();
}

#[test]
fn a_broken_line_and_restart_resumes_outgoing_transfer_under_the_same_transfer_id() {
    let scratch = Scratch::new("resume");
    let phone_store = Arc::new(MemoryStore::default());
    let harness = Harness::start_default(&scratch);
    let phone = TestPhone::start_with_store(
        "Travel Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
        Arc::clone(&phone_store),
    );

    let _computer_key = pair_device(&harness, &phone);

    phone.phone.stop();
    wait_until("device goes away", || {
        !harness.client().state().unwrap().devices[0].is_near
    });

    let big_file = scratch.0.join("notes.bin");

    fs::write(&big_file, vec![0x5a; 32 * 1024]).unwrap();

    let transfer_id = harness
        .client()
        .send_files(phone.key(), vec![big_file.clone()])
        .unwrap();

    harness
        .client()
        .send_link(phone.key(), "https://persisted.example/doc".to_owned())
        .unwrap();

    drop(harness);

    let restarted = Harness::start_default(&scratch);
    let port = restarted.service.handle().listening_port().unwrap();
    let phone_again = TestPhone::start_with_store(
        "Travel Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
        phone_store,
    );
    let computer_key = phone_again.phone.known()[0].key;

    phone_again
        .phone
        .add_place(&computer_key, &format!("127.0.0.1:{port}"))
        .unwrap();
    phone_again.phone.look_up();

    let mut saw_offer = None;
    let mut saw_link = false;
    let deadline = Instant::now() + PATIENCE;

    while Instant::now() < deadline && (saw_offer.is_none() || !saw_link) {
        if let Ok(event) = phone_again.events.recv_timeout(Duration::from_millis(100)) {
            match event {
                TetherEvent::Offered { offer, .. } => {
                    saw_offer = Some(offer);
                }

                TetherEvent::Told {
                    word: Word::Link(link),
                    ..
                } if link.address.as_str() == "https://persisted.example/doc" => {
                    saw_link = true;
                }

                _ => {}
            }
        }
    }

    let offer = saw_offer.expect("transfer re-offered after restart");

    assert_eq!(TransferId(*offer.transfer.bytes()), transfer_id);
    assert!(saw_link, "pending link delivered after restart");

    let dest = scratch.0.join("phone-resumed");

    fs::create_dir_all(&dest).unwrap();
    phone_again
        .phone
        .accept(
            offer.transfer,
            Box::new(IntoFolder::new(&dest, offer.transfer)),
        )
        .unwrap();
    phone_again.wait_event(|event| {
        matches!(
            event,
            TetherEvent::CarryEnded {
                how: CarryEnded::Arrived { .. },
                ..
            }
        )
    });

    assert_eq!(fs::read(dest.join("notes.bin")).unwrap().len(), 32 * 1024);

    phone_again.phone.stop();
}

#[test]
fn a_full_disk_refuses_incoming_files_and_tells_in_words() {
    let scratch = Scratch::new("full-disk");
    let harness = Harness::start(
        &scratch,
        Duration::from_secs(60),
        Arc::new(|_| Ok(500)),
        400,
    );
    let phone = TestPhone::start(
        "Big Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    let computer_key = pair_device(&harness, &phone);

    let file_path = scratch.0.join("too-big.bin");

    fs::write(&file_path, vec![1_u8; 256]).unwrap();

    let (items, source) = gathered(&[file_path.as_path()]).unwrap();

    phone
        .phone
        .send(
            &computer_key,
            Sending {
                transfer: TetherTransferId::by_chance().unwrap(),
                offered_as: FileOffer::Files,
                items,
                source: Box::new(source),
            },
        )
        .unwrap();

    phone.wait_event(|event| {
        matches!(
            event,
            TetherEvent::CarryEnded {
                how: CarryEnded::RefusedByThem {
                    why: TetherRefusal::NoRoom
                },
                ..
            }
        )
    });

    wait_until("no-room notice posted", || {
        harness
            .notices
            .all()
            .iter()
            .any(|(_, spec)| spec.summary.contains("Not enough free space"))
    });

    phone.phone.stop();
}

#[test]
fn links_show_a_notice_with_the_full_address_and_only_open_when_pressed() {
    let scratch = Scratch::new("links");
    let harness = Harness::start_default(&scratch);
    let phone = TestPhone::start(
        "Reader Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    let computer_key = pair_device(&harness, &phone);

    phone
        .phone
        .tell(
            &computer_key,
            Link {
                address: Text::new("file:///etc/passwd").unwrap(),
            },
        )
        .unwrap();
    phone
        .phone
        .tell(
            &computer_key,
            Link {
                address: Text::new("https://example.org/article?page=2").unwrap(),
            },
        )
        .unwrap();

    wait_until("https link notice posted", || {
        harness
            .notices
            .all()
            .iter()
            .any(|(_, spec)| spec.body == "https://example.org/article?page=2")
    });

    assert!(
        harness
            .notices
            .all()
            .iter()
            .all(|(_, spec)| !spec.body.contains("file://"))
    );
    assert!(harness.opened.lock().is_empty());

    let (notice_id, spec) = harness
        .notices
        .all()
        .into_iter()
        .find(|(_, spec)| spec.body == "https://example.org/article?page=2")
        .unwrap();

    assert_eq!(spec.actions, vec![("open".to_owned(), "Open".to_owned())]);

    harness.service.handle().notice_event(NoticeEvent::Action {
        handle: notice_id,
        action: "open".to_owned(),
        token: Some("tok-1".to_owned()),
    });

    wait_until("link opened on press", || {
        harness.opened.lock().as_slice()
            == [OpenedAction::OpenLink {
                address: "https://example.org/article?page=2".to_owned(),
                token: Some("tok-1".to_owned()),
            }]
    });

    phone.phone.stop();
}

#[test]
fn forgetting_a_device_ends_its_line_and_stops_listening_when_none_remain() {
    let scratch = Scratch::new("forget");
    let harness = Harness::start_default(&scratch);
    let phone = TestPhone::start(
        "Old Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    let _computer_key = pair_device(&harness, &phone);

    harness.client().forget(phone.key()).unwrap();
    phone.wait_event(|event| matches!(event, TetherEvent::ForgottenBy { .. }));

    assert!(harness.client().state().unwrap().devices.is_empty());

    wait_until("nothing listens any more", || {
        harness.service.handle().listening_port().is_none()
    });

    phone.phone.stop();
}

#[test]
fn control_line_rejects_malformed_oversized_unknown_version_and_handles_disconnecting_callers() {
    let scratch = Scratch::new("control-line");
    let harness = Harness::start_default(&scratch);

    let mut bad_version = UnixStream::connect(harness.door.path()).unwrap();
    let body = br#"{"kind":"state"}"#;

    bad_version
        .write_all(&((1 + body.len()) as u32).to_le_bytes())
        .unwrap();
    bad_version.write_all(&[VERSION + 3]).unwrap();
    bad_version.write_all(body).unwrap();

    let reply = Line::over(bad_version).hears::<Reply>().unwrap();

    assert_eq!(
        reply,
        Reply::UnsupportedVersion {
            got: VERSION + 3,
            supported: VERSION,
        }
    );

    let mut malformed = UnixStream::connect(harness.door.path()).unwrap();
    let junk = b"{not valid";

    malformed
        .write_all(&((1 + junk.len()) as u32).to_le_bytes())
        .unwrap();
    malformed.write_all(&[VERSION]).unwrap();
    malformed.write_all(junk).unwrap();

    assert_eq!(
        Line::over(malformed).hears::<Reply>().unwrap(),
        Reply::Malformed
    );

    let mut oversized = UnixStream::connect(harness.door.path()).unwrap();

    oversized
        .write_all(&((LONGEST_MESSAGE as u32) + 50).to_le_bytes())
        .unwrap();
    drop(oversized);

    let mut half = UnixStream::connect(harness.door.path()).unwrap();

    half.write_all(&40_u32.to_le_bytes()).unwrap();
    half.write_all(&[VERSION, b'{']).unwrap();
    drop(half);

    for _ in 0..MOST_CLIENTS + 4 {
        let (heard, hears) = channel();
        let watcher = harness
            .client()
            .watch(move |_| {
                let _ = heard.send(());
            })
            .unwrap();

        hears
            .recv_timeout(PATIENCE)
            .expect("windows that were closed keep no place");
        drop(watcher);
    }

    let state = harness.client().state().unwrap();

    assert!(state.devices.is_empty());
    assert!(matches!(
        harness.client().forget(DeviceKey([9; 32])),
        Err(vde_phones_client::Error::Refused(Refusal::UnknownDevice))
    ));
}

#[test]
fn clipboard_goes_both_ways_only_when_allowed_and_skips_passwords_locked_too_large_and_echo() {
    let scratch = Scratch::new("clipboard");
    let harness = Harness::start_default(&scratch);
    let phone = TestPhone::start(
        "Clip Phone",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    let computer_key = pair_device(&harness, &phone);

    assert!(!harness.clipboard.active.load(Ordering::Relaxed));

    assert!(matches!(
        phone.phone.tell(
            &computer_key,
            Clip {
                text: Text::new("blocked while off").unwrap(),
            }
        ),
        Err(vde_tether::Refused::NotAllowed {
            power: TetherPower::SetClipboard
        })
    ));

    harness.service.handle().local_clipboard(
        vec!["text/plain;charset=utf-8".to_owned()],
        "not sent while off".to_owned(),
    );

    harness
        .client()
        .set_powers(
            phone.key(),
            Powers::DEFAULT_MAY.with(Power::SetClipboard, true),
            true,
        )
        .unwrap();

    assert!(harness.clipboard.active.load(Ordering::Relaxed));

    phone.wait_event(|event| {
        matches!(event, TetherEvent::Met { other } if other.allows.has(TetherPower::SetClipboard))
    });

    phone
        .phone
        .tell(
            &computer_key,
            Clip {
                text: Text::new("from phone").unwrap(),
            },
        )
        .unwrap();

    wait_until("clipboard arrived from phone", || {
        harness.clipboard.received.lock().as_slice() == ["from phone"]
    });

    harness.service.handle().local_clipboard(
        vec!["text/plain;charset=utf-8".to_owned()],
        "from phone".to_owned(),
    );

    harness.service.handle().local_clipboard(
        vec![
            "text/plain;charset=utf-8".to_owned(),
            SECRET_MIME.to_owned(),
        ],
        "super-secret-password".to_owned(),
    );

    harness.locked.store(true, Ordering::Relaxed);
    harness.service.handle().local_clipboard(
        vec!["text/plain;charset=utf-8".to_owned()],
        "copied while locked".to_owned(),
    );

    let _ = harness.client().state().unwrap();

    harness.locked.store(false, Ordering::Relaxed);

    harness.service.handle().local_clipboard(
        vec!["text/plain;charset=utf-8".to_owned()],
        "a".repeat(LONGEST_CLIP + 1),
    );

    harness.service.handle().local_clipboard(
        vec!["text/plain;charset=utf-8".to_owned()],
        "from computer".to_owned(),
    );

    let event = phone.wait_event(|event| {
        matches!(
            event,
            TetherEvent::Told {
                word: Word::Clip(_),
                ..
            }
        )
    });
    let TetherEvent::Told {
        word: Word::Clip(clip),
        ..
    } = event
    else {
        unreachable!();
    };

    assert_eq!(clip.text.as_str(), "from computer");

    phone.phone.stop();
}

#[test]
fn open_files_over_the_door_hands_a_working_sftp_stream_and_enforces_power() {
    use std::io::{Read as _, Write as _};

    use vde_tether::{BrowseProvider, BrowseRoot};

    struct StaticRoots(Vec<BrowseRoot>);

    impl BrowseProvider for StaticRoots {
        fn roots(&self) -> Vec<BrowseRoot> {
            self.0.clone()
        }
    }

    let scratch = Scratch::new("open-files");
    let harness = Harness::start_default(&scratch);
    let phone_root = scratch.0.join("phone-storage");

    fs::create_dir_all(&phone_root).unwrap();
    fs::write(phone_root.join("hello.txt"), b"from phone over door").unwrap();

    let phone = TestPhone::start(
        "Pixel",
        Kind::Phone,
        TetherPowers::all(),
        TetherPowers::all(),
    );

    phone
        .phone
        .set_browse_provider(Some(Arc::new(StaticRoots(vec![BrowseRoot::new(
            "Internal storage",
            &phone_root,
        )]))));

    let computer_key = pair_device(&harness, &phone);

    phone
        .phone
        .allow(
            &computer_key,
            TetherPowers::all().without(TetherPower::BrowseFiles),
        )
        .unwrap();
    wait_until("browse power off", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .any(|device| device.key == phone.key() && !device.allows.browse_files)
    });

    assert!(matches!(
        harness.client().open_files(phone.key()),
        Err(vde_phones_client::Error::Refused(Refusal::NotAllowed))
    ));
    assert!(matches!(
        harness.client().open_files(DeviceKey([0x99; 32])),
        Err(vde_phones_client::Error::Refused(Refusal::UnknownDevice))
    ));

    phone
        .phone
        .allow(&computer_key, TetherPowers::all())
        .unwrap();
    wait_until("browse power on", || {
        harness
            .client()
            .state()
            .unwrap()
            .devices
            .iter()
            .any(|device| device.key == phone.key() && device.allows.browse_files)
    });

    let mut stream = harness.client().open_files(phone.key()).unwrap();

    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let init = [0_u8, 0, 0, 5, 1, 0, 0, 0, 3];

    stream.write_all(&init).unwrap();

    let mut head = [0_u8; 5];

    stream.read_exact(&mut head).unwrap();

    assert_eq!(head[4], 2);

    phone.phone.stop();
}
