use std::{
    env,
    ffi::OsStr,
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, symlink},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::fs::{CWD, FileType, Mode, mknodat};

use crate::sftp::{
    BrowseRoot, ProtocolError, SftpServer, Strategy, serve,
    wire::{
        Attrs, MAX_ENTRIES_PER_READDIR, MAX_OPEN_HANDLES, MAX_PACKET_LEN, MAX_READ_LEN,
        PacketFramer, PacketWriter, Parts, SSH_FX_BAD_MESSAGE, SSH_FX_EOF, SSH_FX_FAILURE,
        SSH_FX_NO_SUCH_FILE, SSH_FX_OK, SSH_FX_OP_UNSUPPORTED, SSH_FX_PERMISSION_DENIED,
        SSH_FXF_CREAT, SSH_FXF_READ, SSH_FXF_TRUNC, SSH_FXF_WRITE, SSH_FXP_CLOSE, SSH_FXP_DATA,
        SSH_FXP_EXTENDED, SSH_FXP_EXTENDED_REPLY, SSH_FXP_FSTAT, SSH_FXP_HANDLE, SSH_FXP_INIT,
        SSH_FXP_LSTAT, SSH_FXP_MKDIR, SSH_FXP_NAME, SSH_FXP_OPEN, SSH_FXP_OPENDIR, SSH_FXP_READ,
        SSH_FXP_READDIR, SSH_FXP_REALPATH, SSH_FXP_REMOVE, SSH_FXP_RENAME, SSH_FXP_RMDIR, SSH_FXP_SETSTAT, SSH_FXP_ATTRS,
        SSH_FXP_STAT, SSH_FXP_STATUS, SSH_FXP_SYMLINK, SSH_FXP_VERSION, SSH_FXP_WRITE, VERSION,
        WireError, read_packet,
    },
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("vde-tether-sftp-{name}-{}-{n}", process::id()));
        let _ = fs::remove_dir_all(&dir);

        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn strategies() -> Vec<Strategy> {
    #[cfg(target_os = "linux")]
    {
        vec![Strategy::Openat2, Strategy::WalkOpenat]
    }

    #[cfg(not(target_os = "linux"))]
    {
        vec![Strategy::WalkOpenat]
    }
}

struct Client {
    server: SftpServer,
    next_id: u32,
}

impl Client {
    fn new(server: SftpServer) -> Self {
        let mut client = Self { server, next_id: 1 };

        let (kind, body) = client.raw(SSH_FXP_INIT, &VERSION.to_be_bytes()).unwrap();

        assert_eq!(kind, SSH_FXP_VERSION);

        let mut parts = Parts::new(&body);

        assert_eq!(parts.u32().unwrap(), VERSION);
        client
    }

    fn id(&mut self) -> u32 {
        let id = self.next_id;

        self.next_id += 1;
        id
    }

    fn raw(&mut self, kind: u8, body: &[u8]) -> Result<(u8, Vec<u8>), ProtocolError> {
        let mut out = Vec::new();

        self.server.handle_packet(kind, body, &mut out)?;

        let mut slice = out.as_slice();

        Ok(read_packet(&mut slice).unwrap().unwrap())
    }

    fn send(&mut self, kind: u8, build: impl FnOnce(&mut PacketWriter<'_>)) -> (u8, u32, Vec<u8>) {
        let id = self.id();
        let mut packet = Vec::new();

        let mut writer = PacketWriter::begin(&mut packet, kind);

        writer.u32(id);
        build(&mut writer);
        writer.finish();

        let (reply_kind, reply_body) = self.raw(packet[4], &packet[5..]).unwrap();
        let mut parts = Parts::new(&reply_body);

        let reply_id = parts.u32().unwrap();

        assert_eq!(reply_id, id);
        (reply_kind, reply_id, reply_body[4..].to_vec())
    }

    fn status(&mut self, kind: u8, build: impl FnOnce(&mut PacketWriter<'_>)) -> u32 {
        let (reply_kind, _, rest) = self.send(kind, build);

        assert_eq!(reply_kind, SSH_FXP_STATUS);
        Parts::new(&rest).u32().unwrap()
    }

    fn open_handle(&mut self, path: &[u8], flags: u32) -> Result<Vec<u8>, u32> {
        let (kind, _, rest) = self.send(SSH_FXP_OPEN, |writer| {
            writer.bytes(path).u32(flags).attrs(Attrs::default());
        });
        let mut parts = Parts::new(&rest);

        match kind {
            SSH_FXP_HANDLE => Ok(parts.bytes().unwrap().to_vec()),
            SSH_FXP_STATUS => Err(parts.u32().unwrap()),
            other => panic!("unexpected reply {other}"),
        }
    }

    fn opendir_handle(&mut self, path: &[u8]) -> Result<Vec<u8>, u32> {
        let (kind, _, rest) = self.send(SSH_FXP_OPENDIR, |writer| {
            writer.bytes(path);
        });
        let mut parts = Parts::new(&rest);

        match kind {
            SSH_FXP_HANDLE => Ok(parts.bytes().unwrap().to_vec()),
            SSH_FXP_STATUS => Err(parts.u32().unwrap()),
            other => panic!("unexpected reply {other}"),
        }
    }

    fn readdir_all(&mut self, handle: &[u8]) -> Vec<Vec<u8>> {
        let mut names = Vec::new();

        loop {
            let (kind, _, rest) = self.send(SSH_FXP_READDIR, |writer| {
                writer.bytes(handle);
            });
            let mut parts = Parts::new(&rest);

            match kind {
                SSH_FXP_NAME => {
                    let count = parts.u32().unwrap() as usize;

                    assert!(count <= MAX_ENTRIES_PER_READDIR);

                    for _ in 0..count {
                        let name = parts.bytes().unwrap().to_vec();
                        let _long = parts.bytes().unwrap();
                        let _attrs = parts.attrs().unwrap();

                        names.push(name);
                    }
                }

                SSH_FXP_STATUS => {
                    assert_eq!(parts.u32().unwrap(), SSH_FX_EOF);

                    break;
                }

                other => panic!("unexpected reply {other}"),
            }
        }

        names
    }

    fn close(&mut self, handle: &[u8]) -> u32 {
        self.status(SSH_FXP_CLOSE, |writer| {
            writer.bytes(handle);
        })
    }
}

#[test]
fn dot_dot_and_absolute_paths_outside_roots_are_refused() {
    for strategy in strategies() {
        let scratch = Scratch::new("traversal");
        let root_dir = scratch.path().join("internal");
        let secret = scratch.path().join("secret.txt");

        fs::create_dir_all(root_dir.join("sub")).unwrap();
        fs::write(&secret, b"top secret").unwrap();
        fs::write(root_dir.join("ok.txt"), b"hello").unwrap();

        let roots = [BrowseRoot::new("Internal storage", &root_dir)];
        let mut client = Client::new(SftpServer::with_strategy(&roots, None, strategy));

        for bad in [
            b".." as &[u8],
            b"/..",
            b"/../secret.txt",
            b"/Internal storage/../secret.txt",
            b"/Internal storage/sub/../../secret.txt",
            b"/etc/passwd",
            b"Internal storage/ok.txt",
            b"",
            secret.as_os_str().as_bytes(),
        ] {
            assert!(
                client.open_handle(bad, SSH_FXF_READ).is_err(),
                "{strategy:?}: {bad:?}"
            );

            let stat_kind = client
                .send(SSH_FXP_LSTAT, |writer| {
                    writer.bytes(bad);
                })
                .0;

            assert_eq!(stat_kind, SSH_FXP_STATUS, "{strategy:?}: lstat {bad:?}");
        }

        assert_eq!(
            client.status(SSH_FXP_MKDIR, |writer| {
                writer.bytes(b"/evil").attrs(Attrs::default());
            }),
            SSH_FX_PERMISSION_DENIED
        );
        assert_eq!(
            client.status(SSH_FXP_RMDIR, |writer| {
                writer.bytes(b"/Internal storage");
            }),
            SSH_FX_PERMISSION_DENIED
        );
        assert_eq!(
            client.status(SSH_FXP_REMOVE, |writer| {
                writer.bytes(b"/Internal storage");
            }),
            SSH_FX_PERMISSION_DENIED
        );

        let handle = client
            .open_handle(b"/Internal storage/ok.txt", SSH_FXF_READ)
            .unwrap();

        assert_eq!(client.close(&handle), SSH_FX_OK);
    }
}

#[test]
fn symlinks_escaping_root_made_before_opening_are_refused() {
    for strategy in strategies() {
        let scratch = Scratch::new("symlinks");
        let root_dir = scratch.path().join("internal");
        let outside_dir = scratch.path().join("outside");
        let outside_file = outside_dir.join("secret.txt");

        fs::create_dir_all(root_dir.join("nested")).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(&outside_file, b"outside data").unwrap();
        fs::write(root_dir.join("inside.txt"), b"inside data").unwrap();

        symlink(&outside_file, root_dir.join("abs_link")).unwrap();
        symlink("../outside/secret.txt", root_dir.join("rel_link")).unwrap();
        symlink(&outside_dir, root_dir.join("dir_link")).unwrap();
        symlink(
            "../../outside/secret.txt",
            root_dir.join("nested/deep_link"),
        )
        .unwrap();
        symlink("inside.txt", root_dir.join("good_link")).unwrap();

        let roots = [BrowseRoot::new("Internal storage", &root_dir)];
        let mut client = Client::new(SftpServer::with_strategy(&roots, None, strategy));

        for escaped in [
            b"/Internal storage/abs_link" as &[u8],
            b"/Internal storage/rel_link",
            b"/Internal storage/dir_link/secret.txt",
            b"/Internal storage/nested/deep_link",
        ] {
            assert_eq!(
                client.open_handle(escaped, SSH_FXF_READ),
                Err(SSH_FX_PERMISSION_DENIED),
                "{strategy:?}: open {escaped:?}"
            );
            assert_eq!(
                client.status(SSH_FXP_STAT, |writer| {
                    writer.bytes(escaped);
                }),
                SSH_FX_PERMISSION_DENIED,
                "{strategy:?}: stat {escaped:?}"
            );
        }

        assert_eq!(
            client.opendir_handle(b"/Internal storage/dir_link"),
            Err(SSH_FX_PERMISSION_DENIED)
        );
        assert_eq!(
            client.status(SSH_FXP_OPEN, |writer| {
                writer
                    .bytes(b"/Internal storage/dir_link/pwned")
                    .u32(SSH_FXF_WRITE | SSH_FXF_CREAT)
                    .attrs(Attrs::default());
            }),
            SSH_FX_PERMISSION_DENIED
        );
        assert!(!outside_dir.join("pwned").exists());

        let good = client
            .open_handle(b"/Internal storage/good_link", SSH_FXF_READ)
            .unwrap();

        assert_eq!(client.close(&good), SSH_FX_OK);
    }
}

#[test]
fn a_symlink_swapped_in_while_files_are_opened_never_leaks_outside_content() {
    for strategy in strategies() {
        let scratch = Scratch::new("toctou");
        let root_dir = scratch.path().join("internal");
        let outside_dir = scratch.path().join("outside");
        let real_sub = root_dir.join("real_sub");
        let link_sub = root_dir.join("link_sub");
        let target_dir = root_dir.join("race");

        fs::create_dir_all(&real_sub).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(real_sub.join("f"), b"SAFE_INSIDE").unwrap();
        fs::write(outside_dir.join("f"), b"LEAKED_OUTSIDE").unwrap();
        symlink(&outside_dir, &link_sub).unwrap();
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("f"), b"SAFE_INSIDE").unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let root_swap = root_dir.clone();
        let outside_swap = outside_dir.clone();

        let swapper = thread::spawn(move || {
            let live = root_swap.join("race");
            let parked = root_swap.join("parked");
            let tmp_link = root_swap.join("tmp_link");

            while !stop_flag.load(Ordering::Relaxed) {
                let _ = fs::remove_file(&tmp_link);
                let _ = symlink(&outside_swap, &tmp_link);
                let _ = fs::rename(&live, &parked);
                let _ = fs::rename(&tmp_link, &live);

                thread::yield_now();

                let _ = fs::remove_file(&live);
                let _ = fs::rename(&parked, &live);
            }
        });

        let roots = [BrowseRoot::new("Internal storage", &root_dir)];
        let mut client = Client::new(SftpServer::with_strategy(&roots, None, strategy));

        for _ in 0..400 {
            if let Ok(handle) = client.open_handle(b"/Internal storage/race/f", SSH_FXF_READ) {
                let (kind, _, rest) = client.send(SSH_FXP_READ, |writer| {
                    writer.bytes(&handle).u64(0).u32(64);
                });

                if kind == SSH_FXP_DATA {
                    let data = Parts::new(&rest).bytes().unwrap();

                    assert_eq!(data, b"SAFE_INSIDE", "{strategy:?} escaped root!");
                }

                client.close(&handle);
            }
        }

        stop.store(true, Ordering::Relaxed);
        swapper.join().unwrap();
    }
}

#[test]
fn names_with_odd_bytes_unknown_handles_and_lying_sizes_are_refused() {
    let scratch = Scratch::new("hostile");
    let root_dir = scratch.path().join("internal");

    fs::create_dir_all(&root_dir).unwrap();
    fs::write(root_dir.join("data"), b"abcdef").unwrap();

    let roots = [BrowseRoot::new("Internal storage", &root_dir)];
    let mut client = Client::new(SftpServer::new(&roots, None));

    let long_name = [b"/Internal storage/".as_slice(), &[b'a'; 256]].concat();
    let long_path = [b"/Internal storage/".as_slice(), &[b'a'; 5000]].concat();

    for odd in [
        b"/Internal storage/a\0b" as &[u8],
        long_name.as_slice(),
        long_path.as_slice(),
    ] {
        assert_eq!(
            client.open_handle(odd, SSH_FXF_READ),
            Err(SSH_FX_PERMISSION_DENIED)
        );
    }

    let odd_valid = b"/Internal storage/file\x01\xffname";
    let handle = client
        .open_handle(odd_valid, SSH_FXF_WRITE | SSH_FXF_CREAT)
        .unwrap();

    assert_eq!(client.close(&handle), SSH_FX_OK);
    assert!(
        root_dir
            .join(OsStr::from_bytes(b"file\x01\xffname"))
            .exists()
    );

    for bad_handle in [b"".as_slice(), b"missing", &[9; 8], &[b'x'; 300]] {
        assert_eq!(client.close(bad_handle), SSH_FX_FAILURE);
        assert_eq!(
            client.status(SSH_FXP_READ, |writer| {
                writer.bytes(bad_handle).u64(0).u32(10);
            }),
            SSH_FX_FAILURE
        );
        assert_eq!(
            client.status(SSH_FXP_FSTAT, |writer| {
                writer.bytes(bad_handle);
            }),
            SSH_FX_FAILURE
        );
    }

    let dir_handle = client.opendir_handle(b"/Internal storage").unwrap();

    assert_eq!(
        client.status(SSH_FXP_READ, |writer| {
            writer.bytes(&dir_handle).u64(0).u32(16);
        }),
        SSH_FX_FAILURE
    );
    assert_eq!(
        client.status(SSH_FXP_WRITE, |writer| {
            writer.bytes(&dir_handle).u64(0).bytes(b"hi");
        }),
        SSH_FX_FAILURE
    );
    assert_eq!(client.close(&dir_handle), SSH_FX_OK);

    let file_handle = client
        .open_handle(b"/Internal storage/data", SSH_FXF_READ)
        .unwrap();

    assert_eq!(
        client.status(SSH_FXP_READDIR, |writer| {
            writer.bytes(&file_handle);
        }),
        SSH_FX_FAILURE
    );

    let (kind, _, rest) = client.send(SSH_FXP_READ, |writer| {
        writer.bytes(&file_handle).u64(0).u32(u32::MAX);
    });

    assert_eq!(kind, SSH_FXP_DATA);
    assert_eq!(Parts::new(&rest).bytes().unwrap(), b"abcdef");
    assert_eq!(client.close(&file_handle), SSH_FX_OK);
    assert_eq!(client.close(&file_handle), SSH_FX_FAILURE);

    let mut truncated = 1_u32.to_be_bytes().to_vec();

    truncated.extend_from_slice(&9999_u32.to_be_bytes());
    truncated.extend_from_slice(b"short");

    let (kind, body) = client.raw(SSH_FXP_LSTAT, &truncated).unwrap();

    assert_eq!(kind, SSH_FXP_STATUS);
    assert_eq!(Parts::new(&body[4..]).u32().unwrap(), SSH_FX_BAD_MESSAGE);

    let mut framer = PacketFramer::default();

    framer.push(&0_u32.to_be_bytes());

    assert_eq!(framer.next(), Err(WireError::InvalidLength { length: 0 }));

    let mut framer = PacketFramer::default();

    framer.push(&((MAX_PACKET_LEN as u32) + 1).to_be_bytes());

    assert_eq!(
        framer.next(),
        Err(WireError::InvalidLength {
            length: MAX_PACKET_LEN + 1
        })
    );

    let mut framer = PacketFramer::default();

    framer.push(&u32::MAX.to_be_bytes());

    assert_eq!(
        framer.next(),
        Err(WireError::InvalidLength {
            length: u32::MAX as usize
        })
    );

    let uninit_roots = [BrowseRoot::new("Internal storage", &root_dir)];
    let mut uninit = SftpServer::new(&uninit_roots, None);
    let mut out = Vec::new();

    assert!(matches!(
        uninit.handle_packet(SSH_FXP_LSTAT, &[0; 12], &mut out),
        Err(ProtocolError::NotInitialized)
    ));
    assert!(matches!(
        client.raw(SSH_FXP_INIT, &VERSION.to_be_bytes()),
        Err(ProtocolError::AlreadyInitialized)
    ));
    assert_eq!(
        client.status(SSH_FXP_SYMLINK, |writer| {
            writer.bytes(b"data").bytes(b"/Internal storage/made_link");
        }),
        SSH_FX_OP_UNSUPPORTED
    );
}

#[test]
fn more_open_handles_than_allowed_are_refused_and_broken_off_listings_clean_up() {
    let scratch = Scratch::new("bounds");
    let root_dir = scratch.path().join("internal");
    let photos = root_dir.join("Photos");

    fs::create_dir_all(&photos).unwrap();
    fs::write(root_dir.join("f"), b"x").unwrap();

    for index in 0..500 {
        fs::write(photos.join(format!("img_{index:04}.jpg")), b"jpeg").unwrap();
    }

    let roots = [BrowseRoot::new("Internal storage", &root_dir)];
    let mut client = Client::new(SftpServer::new(&roots, None));
    let mut handles = Vec::new();

    for _ in 0..MAX_OPEN_HANDLES {
        handles.push(
            client
                .open_handle(b"/Internal storage/f", SSH_FXF_READ)
                .unwrap(),
        );
    }

    assert_eq!(client.server.open_handle_count(), MAX_OPEN_HANDLES);
    assert_eq!(
        client.open_handle(b"/Internal storage/f", SSH_FXF_READ),
        Err(SSH_FX_FAILURE)
    );
    assert_eq!(
        client.opendir_handle(b"/Internal storage"),
        Err(SSH_FX_FAILURE)
    );

    let first = handles.pop().unwrap();

    assert_eq!(client.close(&first), SSH_FX_OK);

    let dir = client.opendir_handle(b"/Internal storage/Photos").unwrap();
    let (kind, _, rest) = client.send(SSH_FXP_READDIR, |writer| {
        writer.bytes(&dir);
    });

    assert_eq!(kind, SSH_FXP_NAME);

    let count = Parts::new(&rest).u32().unwrap() as usize;

    assert!(count > 0 && count <= MAX_ENTRIES_PER_READDIR);
    assert_eq!(client.close(&dir), SSH_FX_OK);
    assert_eq!(client.server.open_handle_count(), MAX_OPEN_HANDLES - 1);

    for handle in handles {
        assert_eq!(client.close(&handle), SSH_FX_OK);
    }

    assert_eq!(client.server.open_handle_count(), 0);

    let dir = client.opendir_handle(b"/Internal storage/Photos").unwrap();
    let listed = client.readdir_all(&dir);

    assert_eq!(listed.len(), 500);
    assert_eq!(client.close(&dir), SSH_FX_OK);
}

#[test]
fn android_data_and_obb_are_hidden_and_refused_and_changes_notify_media_store() {
    let scratch = Scratch::new("android");
    let root_dir = scratch.path().join("internal");
    let sd_dir = scratch.path().join("sd");

    fs::create_dir_all(root_dir.join("Android/data/app")).unwrap();
    fs::create_dir_all(root_dir.join("Android/obb/game")).unwrap();
    fs::create_dir_all(root_dir.join("Android/media")).unwrap();
    fs::create_dir_all(&sd_dir).unwrap();
    fs::write(root_dir.join("Android/data/app/secret"), b"no").unwrap();

    let notified: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let hook_log = Arc::clone(&notified);
    let roots = [
        BrowseRoot::new("Internal storage", &root_dir).hiding(["Android/data", "Android/obb"]),
        BrowseRoot::new("SD card", &sd_dir).hiding(["Android/data", "Android/obb"]),
    ];

    let server = SftpServer::new(
        &roots,
        Some(Arc::new(move |path| {
            hook_log.lock().push(path.to_path_buf());
        })),
    );
    let mut client = Client::new(server);

    let top = client.opendir_handle(b"/").unwrap();
    let mut top_names = client.readdir_all(&top);

    top_names.sort();

    assert_eq!(
        top_names,
        vec![b"Internal storage".to_vec(), b"SD card".to_vec()]
    );
    assert_eq!(client.close(&top), SSH_FX_OK);

    let android = client.opendir_handle(b"/Internal storage/Android").unwrap();
    let android_names = client.readdir_all(&android);

    assert_eq!(android_names, vec![b"media".to_vec()]);
    assert_eq!(client.close(&android), SSH_FX_OK);

    for hidden in [
        b"/Internal storage/Android/data" as &[u8],
        b"/Internal storage/Android/obb",
        b"/Internal storage/android/DATA/app/secret",
    ] {
        assert_eq!(client.opendir_handle(hidden), Err(SSH_FX_PERMISSION_DENIED));
        assert_eq!(
            client.open_handle(hidden, SSH_FXF_READ),
            Err(SSH_FX_PERMISSION_DENIED)
        );
    }

    let (rp_kind, _, rp_rest) = client.send(SSH_FXP_REALPATH, |writer| {
        writer.bytes(b".");
    });

    assert_eq!(rp_kind, SSH_FXP_NAME);

    let mut rp_parts = Parts::new(&rp_rest);

    assert_eq!(rp_parts.u32().unwrap(), 1);
    assert_eq!(rp_parts.bytes().unwrap(), b"/");

    let handle = client
        .open_handle(
            b"/Internal storage/photo.jpg",
            SSH_FXF_WRITE | SSH_FXF_CREAT | SSH_FXF_TRUNC,
        )
        .unwrap();

    assert_eq!(
        client.status(SSH_FXP_WRITE, |writer| {
            writer.bytes(&handle).u64(0).bytes(b"imgdata");
        }),
        SSH_FX_OK
    );
    assert_eq!(client.close(&handle), SSH_FX_OK);
    assert!(notified.lock().contains(&root_dir.join("photo.jpg")));

    notified.lock().clear();

    assert_eq!(
        client.status(SSH_FXP_EXTENDED, |writer| {
            writer
                .bytes(b"posix-rename@openssh.com")
                .bytes(b"/Internal storage/photo.jpg")
                .bytes(b"/Internal storage/moved.jpg");
        }),
        SSH_FX_OK
    );
    assert!(notified.lock().contains(&root_dir.join("photo.jpg")));
    assert!(notified.lock().contains(&root_dir.join("moved.jpg")));

    notified.lock().clear();

    assert_eq!(
        client.status(SSH_FXP_REMOVE, |writer| {
            writer.bytes(b"/Internal storage/moved.jpg");
        }),
        SSH_FX_OK
    );
    assert!(notified.lock().contains(&root_dir.join("moved.jpg")));

    let (vfs_kind, _, vfs_rest) = client.send(SSH_FXP_EXTENDED, |writer| {
        writer.bytes(b"statvfs@openssh.com").bytes(b"/");
    });

    assert_eq!(vfs_kind, SSH_FXP_EXTENDED_REPLY);
    assert_eq!(vfs_rest.len(), 11 * 8);

    let (lim_kind, _, lim_rest) = client.send(SSH_FXP_EXTENDED, |writer| {
        writer.bytes(b"limits@openssh.com");
    });

    assert_eq!(lim_kind, SSH_FXP_EXTENDED_REPLY);

    let mut lim_parts = Parts::new(&lim_rest);

    assert_eq!(lim_parts.u64().unwrap(), MAX_PACKET_LEN as u64);
    assert_eq!(lim_parts.u64().unwrap(), u64::from(MAX_READ_LEN));
    assert_eq!(
        client.status(SSH_FXP_RENAME, |writer| {
            writer.bytes(b"/Internal storage/a").bytes(b"/SD card/b");
        }),
        SSH_FX_FAILURE
    );
    assert_eq!(
        client.status(SSH_FXP_LSTAT, |writer| {
            writer.bytes(b"/NoSuchRoot/a");
        }),
        SSH_FX_NO_SUCH_FILE
    );
}

#[test]
fn serving_over_a_stream_exits_cleanly_when_the_peer_breaks_off_a_listing() {
    let scratch = Scratch::new("stream");
    let root_dir = scratch.path().join("internal");

    fs::create_dir_all(&root_dir).unwrap();

    for index in 0..300 {
        fs::write(root_dir.join(format!("f_{index}")), b"v").unwrap();
    }

    let (ours, theirs) = UnixStream::pair().unwrap();
    let roots = [BrowseRoot::new("Internal storage", &root_dir)];
    let server = SftpServer::new(&roots, None);

    let handle = thread::spawn(move || serve(theirs.try_clone().unwrap(), theirs, server));

    let mut stream = ours;

    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let mut init = Vec::new();

    let mut writer = PacketWriter::begin(&mut init, SSH_FXP_INIT);

    writer.u32(VERSION);
    writer.finish();
    std::io::Write::write_all(&mut stream, &init).unwrap();

    let (kind, _) = read_packet(&mut stream).unwrap().unwrap();

    assert_eq!(kind, SSH_FXP_VERSION);

    let mut opendir = Vec::new();

    let mut writer = PacketWriter::begin(&mut opendir, SSH_FXP_OPENDIR);

    writer.u32(1).bytes(b"/Internal storage");
    writer.finish();
    std::io::Write::write_all(&mut stream, &opendir).unwrap();

    let (kind, body) = read_packet(&mut stream).unwrap().unwrap();

    assert_eq!(kind, SSH_FXP_HANDLE);

    let mut parts = Parts::new(&body[4..]);

    let dir_handle = parts.bytes().unwrap().to_vec();

    let mut readdir = Vec::new();

    let mut writer = PacketWriter::begin(&mut readdir, SSH_FXP_READDIR);

    writer.u32(2).bytes(&dir_handle);
    writer.finish();
    std::io::Write::write_all(&mut stream, &readdir).unwrap();

    let (kind, _) = read_packet(&mut stream).unwrap().unwrap();

    assert_eq!(kind, SSH_FXP_NAME);

    drop(stream);
    handle.join().unwrap().unwrap();
}

#[test]
fn the_times_of_a_file_outside_are_not_set_through_a_link() {
    for strategy in strategies() {
        let scratch = Scratch::new("times");
        let root_dir = scratch.path().join("internal");
        let outside = scratch.path().join("secret.txt");
        let inside = root_dir.join("inside.txt");

        fs::create_dir_all(&root_dir).unwrap();
        fs::write(&outside, b"outside data").unwrap();
        fs::write(&inside, b"inside data").unwrap();
        symlink(&outside, root_dir.join("link")).unwrap();

        let roots = [BrowseRoot::new("Internal storage", &root_dir)];
        let mut client = Client::new(SftpServer::with_strategy(&roots, None, strategy));
        let long_ago = Attrs {
            times: Some((1_000, 1_000)),
            ..Attrs::default()
        };
        let seconds = |path: &Path| fs::metadata(path).unwrap().mtime();
        let before = seconds(&outside);

        let through_the_link = client.status(SSH_FXP_SETSTAT, |writer| {
            writer.bytes(b"/Internal storage/link").attrs(long_ago);
        });
        let of_a_file_inside = client.status(SSH_FXP_SETSTAT, |writer| {
            writer
                .bytes(b"/Internal storage/inside.txt")
                .attrs(long_ago);
        });

        assert_eq!(through_the_link, SSH_FX_PERMISSION_DENIED, "{strategy:?}");
        assert_eq!(seconds(&outside), before);
        assert_eq!(of_a_file_inside, SSH_FX_OK);
        assert_eq!(seconds(&inside), 1_000);
    }
}

#[test]
fn a_pipe_nobody_writes_to_does_not_hold_the_server_up() {
    for strategy in strategies() {
        let scratch = Scratch::new("pipe");
        let root_dir = scratch.path().join("internal");

        fs::create_dir_all(&root_dir).unwrap();
        mknodat(
            CWD,
            root_dir.join("pipe"),
            FileType::Fifo,
            Mode::RUSR | Mode::WUSR,
            0,
        )
        .unwrap();

        let (says, heard) = mpsc::channel();

        thread::spawn(move || {
            let roots = [BrowseRoot::new("Internal storage", &root_dir)];
            let mut client = Client::new(SftpServer::with_strategy(&roots, None, strategy));
            let (kind, ..) = client.send(SSH_FXP_STAT, |writer| {
                writer.bytes(b"/Internal storage/pipe");
            });

            let _ = client.open_handle(b"/Internal storage/pipe", SSH_FXF_READ);
            let _ = says.send(kind);
        });

        assert_eq!(
            heard.recv_timeout(Duration::from_secs(5)),
            Ok(SSH_FXP_ATTRS),
            "{strategy:?}"
        );
    }
}

#[test]
fn a_file_cut_off_while_it_is_written_is_still_told_of() {
    let scratch = Scratch::new("cut-off");
    let root_dir = scratch.path().join("internal");

    fs::create_dir_all(&root_dir).unwrap();

    let told = Arc::new(Mutex::new(Vec::new()));
    let tells = Arc::clone(&told);
    let roots = [BrowseRoot::new("Internal storage", &root_dir)];
    let mut client = Client::new(SftpServer::new(
        &roots,
        Some(Arc::new(move |path: &Path| {
            tells.lock().push(path.to_path_buf());
        })),
    ));

    client
        .open_handle(
            b"/Internal storage/half.jpg",
            SSH_FXF_WRITE | SSH_FXF_CREAT,
        )
        .unwrap();

    assert!(told.lock().is_empty());

    drop(client);

    assert_eq!(*told.lock(), [root_dir.join("half.jpg")]);
}
