use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, SocketAddr},
    os::{fd::AsFd, unix::net::UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_phones_client::{
    Client as PhonesClient, DeviceKey, Line as DoorLine, Refusal, Reply, Request, opened_door,
};
use vde_tether::{
    BrowseProvider, BrowseRoot, Code, Computer as TetherComputer, Event, Kept,
    Phone as TetherPhone, Power, Powers, Refused, Settings, Store, words::Kind,
};
use zeroize::Zeroizing;

use crate::{
    link::Link,
    mount::{is_fuse_here, mounted},
    phone::PhoneDialer,
    stand_in::{Folder, Server, tree_of},
    tree::Tree,
};

const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Default)]
struct MemoryStore(Mutex<Option<Zeroizing<Vec<u8>>>>);

impl Store for MemoryStore {
    fn load(&self) -> std::io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().clone())
    }

    fn save(&self, bytes: &[u8]) -> std::io::Result<()> {
        *self.0.lock() = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}

struct StaticRoots {
    roots: Vec<BrowseRoot>,
    changed: Arc<Mutex<Vec<PathBuf>>>,
}

impl BrowseProvider for StaticRoots {
    fn roots(&self) -> Vec<BrowseRoot> {
        self.roots.clone()
    }

    fn changed(&self, path: &Path) {
        self.changed.lock().push(path.to_path_buf());
    }
}

struct MiniDoor {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MiniDoor {
    fn start(name: &str, computer: Arc<TetherComputer>) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("vde-afar-door-{name}-{}-{n}", std::process::id()));
        let listener = opened_door(&path).unwrap();

        listener.set_nonblocking(true).unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let computer = Arc::clone(&computer);

                        thread::spawn(move || {
                            let mut line = DoorLine::over(stream);

                            if let Ok(Request::OpenFiles { device }) = line.hears::<Request>() {
                                match computer.open_files(
                                    &vde_tether::PublicKey::new(device.0),
                                    Duration::from_secs(5),
                                ) {
                                    Ok(fd_stream) => {
                                        let _ = line
                                            .says_with_fd(&Reply::FilesOpened, fd_stream.as_fd());
                                    }

                                    Err(refused) => {
                                        let refusal = match refused {
                                            Refused::Unknown => Refusal::UnknownDevice,
                                            Refused::NotAllowed { .. } => Refusal::NotAllowed,
                                            Refused::Away => Refusal::Away,
                                            _ => Refusal::NotListening,
                                        };
                                        let _ = line.says(&Reply::Refused { refusal });
                                    }
                                }
                            }
                        });
                    }

                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }

                    Err(_) => break,
                }
            }
        });

        Self {
            path,
            stop,
            handle: Some(handle),
        }
    }

    fn client(&self) -> PhonesClient {
        PhonesClient::at(&self.path)
    }
}

impl Drop for MiniDoor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);

        let _ = UnixStream::connect(&self.path);

        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }

        let _ = fs::remove_file(&self.path);
    }
}

struct TetherRig {
    computer: Arc<TetherComputer>,
    computer_events: mpsc::Receiver<Event>,
    door: MiniDoor,
}

impl TetherRig {
    fn start(name: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        let settings = Settings {
            port: 0,
            is_on_the_network: false,
            places: None,
            grace: Duration::from_millis(500),
            ..Settings::new("Desk", Kind::Computer)
        };

        let computer = Arc::new(
            TetherComputer::start(
                settings,
                Arc::<MemoryStore>::default(),
                Arc::new(move |event| {
                    let _ = tx.send(event);
                }),
            )
            .unwrap(),
        );
        let door = MiniDoor::start(name, Arc::clone(&computer));

        Self {
            computer,
            computer_events: rx,
            door,
        }
    }

    fn pair_phone(
        &self,
        name: &str,
        roots: Vec<BrowseRoot>,
    ) -> (TetherPhone, Arc<Mutex<Vec<PathBuf>>>) {
        let (tx, rx) = mpsc::channel();
        let settings = Settings {
            port: 0,
            is_on_the_network: false,
            places: Some(Vec::new()),
            grace: Duration::from_millis(500),
            ..Settings::new(name, Kind::Phone)
        };

        let phone = TetherPhone::start(
            settings,
            Arc::<MemoryStore>::default(),
            Arc::new(move |event| {
                let _ = tx.send(event);
            }),
        )
        .unwrap();
        let changed = Arc::new(Mutex::new(Vec::new()));

        phone.set_browse_provider(Some(Arc::new(StaticRoots {
            roots,
            changed: Arc::clone(&changed),
        })));

        let mut code = Code::read(&self.computer.invite().unwrap().text).unwrap();

        code.addresses = vde_tether::Few::new([std::net::IpAddr::V4(Ipv4Addr::LOCALHOST)]).unwrap();
        code.port = self.computer.port();

        let _ = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), code.port);

        phone.pair(code);

        let deadline = Instant::now() + PATIENCE;
        let mut phone_near = false;

        while !phone_near {
            let left = deadline.saturating_duration_since(Instant::now());

            if matches!(rx.recv_timeout(left).unwrap(), Event::Near { .. }) {
                phone_near = true;
            }
        }

        let phone_key = phone.key();
        let mut computer_near = false;

        while !computer_near {
            let left = deadline.saturating_duration_since(Instant::now());

            if matches!(
                self.computer_events.recv_timeout(left).unwrap(),
                Event::Near { other, .. } if other == phone_key
            ) {
                computer_near = true;
            }
        }

        (phone, changed)
    }

    fn wait_computer(&self, mut wanted: impl FnMut(&Event) -> bool) {
        let deadline = Instant::now() + PATIENCE;

        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let event = self.computer_events.recv_timeout(left).unwrap();

            if wanted(&event) {
                return;
            }
        }
    }

    fn mount_phone(
        &self,
        phone: &TetherPhone,
        mount_dir: &Path,
        on_forgotten: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> (Arc<Tree>, fuser::BackgroundSession) {
        let key = DeviceKey(*phone.key().bytes());
        let source = vde_shares::PhoneAddress(key.0).to_string();

        let dialer = PhoneDialer::new(self.door.client(), key, source.clone(), on_forgotten);
        let sftp = dialer.open().unwrap();

        let tree = Arc::new(Tree::new(
            Link::new(sftp, dialer),
            PathBuf::from("/"),
            mount_dir.to_path_buf(),
        ));
        let session = mounted(&tree, &source, mount_dir)
            .and_then(|session| session.spawn())
            .unwrap();

        (tree, session)
    }
}

#[test]
fn end_to_end_phone_mount_lists_reads_writes_renames_deletes_and_handles_two_phones() {
    if !is_fuse_here() {
        eprintln!("nothing can be mounted here");
        return;
    }

    let rig = TetherRig::start("e2e-two");
    let phone1_internal = Folder::new("p1-int");
    let phone1_sd = Folder::new("p1-sd");
    let phone2_internal = Folder::new("p2-int");
    let mount1 = Folder::new("m1");
    let mount2 = Folder::new("m2");

    fs::create_dir_all(phone1_internal.path().join("Android/data/app")).unwrap();
    fs::create_dir_all(phone1_internal.path().join("Android/obb/game")).unwrap();
    fs::create_dir_all(phone1_internal.path().join("DCIM")).unwrap();
    fs::write(phone1_internal.path().join("DCIM/photo.jpg"), b"jpeg-one").unwrap();
    fs::write(phone1_sd.path().join("song.flac"), b"audio-bytes").unwrap();
    fs::write(phone2_internal.path().join("second.txt"), b"from phone two").unwrap();

    let (phone1, changed1) = rig.pair_phone(
        "Phone One",
        vec![
            BrowseRoot::new("Internal storage", phone1_internal.path())
                .hiding(["Android/data", "Android/obb"]),
            BrowseRoot::new("SD card", phone1_sd.path()).hiding(["Android/data", "Android/obb"]),
        ],
    );
    let (phone2, _) = rig.pair_phone(
        "Phone Two",
        vec![BrowseRoot::new("Internal storage", phone2_internal.path())],
    );

    let (_tree1, _session1) = rig.mount_phone(&phone1, mount1.path(), None);
    let (_tree2, _session2) = rig.mount_phone(&phone2, mount2.path(), None);

    let mut top1: Vec<String> = fs::read_dir(mount1.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    top1.sort();

    assert_eq!(top1, ["Internal storage", "SD card"]);

    let android_entries: Vec<String> = fs::read_dir(mount1.path().join("Internal storage/Android"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    assert!(android_entries.is_empty(), "{android_entries:?}");
    assert!(fs::metadata(mount1.path().join("Internal storage/Android/data")).is_err());

    assert_eq!(
        fs::read(mount1.path().join("Internal storage/DCIM/photo.jpg")).unwrap(),
        b"jpeg-one"
    );
    assert_eq!(
        fs::read(mount1.path().join("SD card/song.flac")).unwrap(),
        b"audio-bytes"
    );
    assert_eq!(
        fs::read(mount2.path().join("Internal storage/second.txt")).unwrap(),
        b"from phone two"
    );

    let vfs = rustix::fs::statvfs(mount1.path().join("Internal storage")).unwrap();

    assert!(vfs.f_blocks > 0);
    assert!(vfs.f_frsize > 0);

    let new_dir = mount1.path().join("Internal storage/Trips");
    let created = new_dir.join("notes.txt");
    let renamed = new_dir.join("journal.txt");

    fs::create_dir(&new_dir).unwrap();
    fs::write(&created, b"written from computer").unwrap();

    assert_eq!(
        fs::read(phone1_internal.path().join("Trips/notes.txt")).unwrap(),
        b"written from computer"
    );

    fs::rename(&created, &renamed).unwrap();

    assert!(!phone1_internal.path().join("Trips/notes.txt").exists());
    assert_eq!(
        fs::read(phone1_internal.path().join("Trips/journal.txt")).unwrap(),
        b"written from computer"
    );

    fs::remove_file(&renamed).unwrap();
    fs::remove_dir(&new_dir).unwrap();

    assert!(!phone1_internal.path().join("Trips").exists());

    let notified = changed1.lock();

    assert!(notified.contains(&phone1_internal.path().join("Trips/notes.txt")));
    assert!(notified.contains(&phone1_internal.path().join("Trips/journal.txt")));

    drop(notified);

    phone1.stop();
    phone2.stop();
}

#[test]
fn end_to_end_phone_mount_recovers_after_line_break_and_stops_on_revoked_power_or_forget() {
    if !is_fuse_here() {
        eprintln!("nothing can be mounted here");
        return;
    }

    let rig = TetherRig::start("e2e-break");
    let phone_root = Folder::new("break-root");
    let mount_dir = Folder::new("break-mount");

    fs::write(phone_root.path().join("book.bin"), vec![0x5a_u8; 4 << 20]).unwrap();

    let (phone, _) = rig.pair_phone(
        "Pocket",
        vec![BrowseRoot::new("Internal storage", phone_root.path())],
    );
    let forgotten_seen = Arc::new(AtomicBool::new(false));
    let forgotten_flag = Arc::clone(&forgotten_seen);

    let (tree, _session) = rig.mount_phone(
        &phone,
        mount_dir.path(),
        Some(Arc::new(move || {
            forgotten_flag.store(true, Ordering::SeqCst);
        })),
    );

    let mounted_file = mount_dir.path().join("Internal storage/book.bin");
    let mut open_file = File::open(&mounted_file).unwrap();
    let mut first_part = [0_u8; 4096];

    open_file.read_exact(&mut first_part).unwrap();

    assert_eq!(first_part, [0x5a; 4096]);

    tree.hangs_up();

    let mut second_part = [0_u8; 4096];

    open_file.seek(SeekFrom::Start(3 << 20)).unwrap();

    assert!(open_file.read(&mut second_part).is_err());

    drop(open_file);

    assert_eq!(fs::read(&mounted_file).unwrap().len(), 4 << 20);

    let mut open_before_revoke = File::open(&mounted_file).unwrap();

    open_before_revoke.read_exact(&mut first_part).unwrap();

    phone
        .allow(
            &rig.computer.key(),
            Powers::all().without(Power::BrowseFiles),
        )
        .unwrap();
    rig.wait_computer(
        |event| matches!(event, Event::Met { other } if !other.allows.has(Power::BrowseFiles)),
    );

    let mut after_revoke = [0_u8; 4096];

    open_before_revoke.seek(SeekFrom::Start(2 << 20)).unwrap();

    assert!(open_before_revoke.read(&mut after_revoke).is_err());

    drop(open_before_revoke);

    assert!(File::open(&mounted_file).is_err());

    phone.allow(&rig.computer.key(), Powers::all()).unwrap();
    rig.wait_computer(
        |event| matches!(event, Event::Met { other } if other.allows.has(Power::BrowseFiles)),
    );

    thread::sleep(Duration::from_millis(1100));

    assert_eq!(fs::read(&mounted_file).unwrap().len(), 4 << 20);

    let mut open_before_forget = File::open(&mounted_file).unwrap();

    open_before_forget.read_exact(&mut first_part).unwrap();

    rig.computer.forget(&phone.key()).unwrap();

    let mut after_forget = [0_u8; 4096];

    open_before_forget.seek(SeekFrom::Start(3 << 20)).unwrap();

    assert!(open_before_forget.read(&mut after_forget).is_err());

    drop(open_before_forget);

    assert!(File::open(&mounted_file).is_err());
    assert!(forgotten_seen.load(Ordering::SeqCst));

    phone.stop();
}

#[test]
fn end_to_end_one_gib_file_intact_by_blake3_over_phone_fuse_mount() {
    const TOTAL: usize = 1 << 30;
    const CHUNK: usize = 1 << 20;

    if !is_fuse_here() {
        eprintln!("nothing can be mounted here");
        return;
    }

    let rig = TetherRig::start("e2e-1gib");
    let phone_root = Folder::new("1gib-root");
    let mount_dir = Folder::new("1gib-mount");

    let (phone, _) = rig.pair_phone(
        "Pocket",
        vec![BrowseRoot::new("Internal storage", phone_root.path())],
    );
    let (_tree, _session) = rig.mount_phone(&phone, mount_dir.path(), None);

    let mounted_path = mount_dir.path().join("Internal storage/large.bin");
    let mut expected_hasher = blake3::Hasher::new();

    {
        let mut writer = File::create(&mounted_path).unwrap();
        let mut block = vec![0_u8; CHUNK];

        for part in 0..(TOTAL / CHUNK) {
            let fill = ((part * 31 + 7) & 0xff) as u8;

            block.fill(fill);
            block[0..8].copy_from_slice(&(part as u64).to_le_bytes());
            expected_hasher.update(&block);
            writer.write_all(&block).unwrap();
        }

        writer.flush().unwrap();
    }

    let expected = expected_hasher.finalize();
    let mut read_hasher = blake3::Hasher::new();
    let mut reader = File::open(&mounted_path).unwrap();
    let mut buf = vec![0_u8; CHUNK];
    let mut read_total = 0_usize;

    loop {
        let n = reader.read(&mut buf).unwrap();

        if n == 0 {
            break;
        }

        read_hasher.update(&buf[..n]);
        read_total += n;
    }

    assert_eq!(read_total, TOTAL);
    assert_eq!(read_hasher.finalize(), expected);

    phone.stop();
}

#[test]
#[ignore = "measures throughput and 5000-file listing beside transfer and sftp-server"]
fn measures_phone_browse_throughput_and_5000_file_listing() {
    const BYTES: usize = 512 << 20;
    const CHUNK: usize = 1 << 20;
    const PHOTOS: usize = 5000;

    if !is_fuse_here() {
        eprintln!("nothing can be mounted here");
        return;
    }

    let rig = TetherRig::start("bench");
    let phone_root = Folder::new("bench-root");
    let mount_dir = Folder::new("bench-mount");
    let photos_dir = phone_root.path().join("DCIM");

    fs::create_dir_all(&photos_dir).unwrap();

    for i in 0..PHOTOS {
        fs::write(photos_dir.join(format!("IMG_{i:05}.jpg")), b"jpg").unwrap();
    }

    let (phone, _) = rig.pair_phone(
        "Pocket",
        vec![BrowseRoot::new("Internal storage", phone_root.path())],
    );
    let (_tree, _session) = rig.mount_phone(&phone, mount_dir.path(), None);

    let list_start = Instant::now();
    let count = fs::read_dir(mount_dir.path().join("Internal storage/DCIM"))
        .unwrap()
        .count();
    let phone_list_time = list_start.elapsed();

    assert_eq!(count, PHOTOS);

    let mounted_file = mount_dir.path().join("Internal storage/bench.bin");
    let block = vec![0x42_u8; CHUNK];

    let write_start = Instant::now();

    {
        let mut writer = File::create(&mounted_file).unwrap();

        for _ in 0..(BYTES / CHUNK) {
            writer.write_all(&block).unwrap();
        }

        writer.flush().unwrap();
    }

    let phone_write_secs = write_start.elapsed().as_secs_f64();

    let read_start = Instant::now();

    {
        let mut reader = File::open(&mounted_file).unwrap();
        let mut buf = vec![0_u8; CHUNK];
        let mut total = 0;

        while let Ok(n @ 1..) = reader.read(&mut buf) {
            total += n;
        }

        assert_eq!(total, BYTES);
    }

    let phone_read_secs = read_start.elapsed().as_secs_f64();

    let transfer_dest = Folder::new("bench-xfer-dest");
    let transfer_id = vde_tether::TransferId::by_chance().unwrap();
    let source_path = phone_root.path().join("bench.bin");
    let (items, source) = vde_tether::gathered(&[source_path]).unwrap();
    let transfer_start = Instant::now();

    phone
        .send(
            &rig.computer.key(),
            vde_tether::Sending {
                transfer: transfer_id,
                offered_as: vde_tether::words::FileOffer::Files,
                items,
                source: Box::new(source),
            },
        )
        .unwrap();
    rig.wait_computer(
        |event| matches!(event, Event::Offered { offer, .. } if offer.transfer == transfer_id),
    );
    rig.computer
        .accept_into(transfer_id, transfer_dest.path())
        .unwrap();
    rig.wait_computer(|event| {
        matches!(
            event,
            Event::CarryEnded {
                transfer,
                how: vde_tether::CarryEnded::Arrived { .. },
                ..
            } if *transfer == transfer_id
        )
    });

    let transfer_secs = transfer_start.elapsed().as_secs_f64();

    let ssh_mount = Folder::new("bench-ssh-mount");
    let (_sftp_server, sftp) = Server::started();
    let ssh_tree = Arc::new(tree_of(sftp, phone_root.path()));

    let _ssh_session = mounted(&ssh_tree, "sftp://localhost", ssh_mount.path())
        .and_then(|session| session.spawn())
        .unwrap();

    let ssh_list_start = Instant::now();
    let ssh_count = fs::read_dir(ssh_mount.path().join("DCIM")).unwrap().count();
    let ssh_list_time = ssh_list_start.elapsed();

    assert_eq!(ssh_count, PHOTOS);

    let ssh_file = ssh_mount.path().join("ssh_bench.bin");
    let ssh_write_start = Instant::now();

    {
        let mut writer = File::create(&ssh_file).unwrap();

        for _ in 0..(BYTES / CHUNK) {
            writer.write_all(&block).unwrap();
        }

        writer.flush().unwrap();
    }

    let ssh_write_secs = ssh_write_start.elapsed().as_secs_f64();

    let ssh_read_start = Instant::now();

    {
        let mut reader = File::open(&ssh_file).unwrap();
        let mut buf = vec![0_u8; CHUNK];
        let mut total = 0;

        while let Ok(n @ 1..) = reader.read(&mut buf) {
            total += n;
        }

        assert_eq!(total, BYTES);
    }

    let ssh_read_secs = ssh_read_start.elapsed().as_secs_f64();

    let mib = BYTES as f64 / (1024.0 * 1024.0);
    let phone_read_mbs = mib / phone_read_secs;
    let phone_write_mbs = mib / phone_write_secs;
    let transfer_mbs = mib / transfer_secs;
    let ssh_read_mbs = mib / ssh_read_secs;
    let ssh_write_mbs = mib / ssh_write_secs;

    println!(
        "phone browse: read {phone_read_mbs:.1} MiB/s, write {phone_write_mbs:.1} MiB/s, list {PHOTOS} files in {:.1} ms",
        phone_list_time.as_secs_f64() * 1000.0
    );
    println!("tether transfer: {transfer_mbs:.1} MiB/s");
    println!(
        "sftp-server FUSE: read {ssh_read_mbs:.1} MiB/s, write {ssh_write_mbs:.1} MiB/s, list {PHOTOS} files in {:.1} ms",
        ssh_list_time.as_secs_f64() * 1000.0
    );

    let _ = Kept::by_chance();

    phone.stop();
}
