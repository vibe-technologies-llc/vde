use std::{
    fs,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use vde_tether::{
    BrowseProvider, BrowseRoot, Event, Kept, Power, Powers, Refused,
    shake::{
        Answering, Calling, FEATURE_BROWSE_FILES, Gate, Purpose, Seat, Speaks, without_length,
    },
};

use crate::sides::{Folder, Three, link};

const PATIENCE: Duration = Duration::from_secs(10);

struct StaticProvider {
    roots: Mutex<Vec<BrowseRoot>>,
    changed: Arc<Mutex<Vec<PathBuf>>>,
}

impl StaticProvider {
    fn new(roots: Vec<BrowseRoot>) -> (Arc<Self>, Arc<Mutex<Vec<PathBuf>>>) {
        let changed = Arc::new(Mutex::new(Vec::new()));
        let provider = Arc::new(Self {
            roots: Mutex::new(roots),
            changed: Arc::clone(&changed),
        });

        (provider, changed)
    }
}

impl BrowseProvider for StaticProvider {
    fn roots(&self) -> Vec<BrowseRoot> {
        self.roots.lock().clone()
    }

    fn changed(&self, path: &Path) {
        self.changed.lock().push(path.to_path_buf());
    }
}

fn sftp_send(stream: &mut UnixStream, kind: u8, payload: &[u8]) {
    let len = (1 + payload.len()) as u32;

    stream.write_all(&len.to_be_bytes()).unwrap();
    stream.write_all(&[kind]).unwrap();
    stream.write_all(payload).unwrap();
    stream.flush().unwrap();
}

fn sftp_recv(stream: &mut UnixStream) -> std::io::Result<(u8, Vec<u8>)> {
    let mut head = [0_u8; 5];

    stream.read_exact(&mut head)?;

    let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
    let mut body = vec![0_u8; len - 1];

    stream.read_exact(&mut body)?;
    Ok((head[4], body))
}

fn sftp_init(stream: &mut UnixStream) {
    sftp_send(stream, 1, &3_u32.to_be_bytes());

    let (kind, body) = sftp_recv(stream).unwrap();

    assert_eq!(kind, 2);
    assert_eq!(u32::from_be_bytes(body[..4].try_into().unwrap()), 3);
}

#[test]
fn a_phone_serves_its_roots_over_a_sealed_browse_stream_when_allowed() {
    let three = Three::paired();
    let root = Folder::new();

    fs::write(root.path().join("note.txt"), b"from phone").unwrap();

    let (provider, changed) =
        StaticProvider::new(vec![BrowseRoot::new("Internal storage", root.path())]);

    three.phone.engine.set_browse_provider(Some(provider));

    let mut stream = three
        .computer
        .engine
        .open_files(&three.phone.engine.key(), PATIENCE)
        .unwrap();

    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    sftp_init(&mut stream);

    let mut open_body = Vec::new();
    let path = b"/Internal storage/note.txt";

    open_body.extend_from_slice(&1_u32.to_be_bytes());
    open_body.extend_from_slice(&(path.len() as u32).to_be_bytes());
    open_body.extend_from_slice(path);
    open_body.extend_from_slice(&1_u32.to_be_bytes());
    open_body.extend_from_slice(&0_u32.to_be_bytes());
    sftp_send(&mut stream, 3, &open_body);

    let (kind, body) = sftp_recv(&mut stream).unwrap();

    assert_eq!(kind, 102);

    let hlen = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
    let handle = &body[8..8 + hlen];

    let mut read_body = Vec::new();

    read_body.extend_from_slice(&2_u32.to_be_bytes());
    read_body.extend_from_slice(&(handle.len() as u32).to_be_bytes());
    read_body.extend_from_slice(handle);
    read_body.extend_from_slice(&0_u64.to_be_bytes());
    read_body.extend_from_slice(&64_u32.to_be_bytes());
    sftp_send(&mut stream, 5, &read_body);

    let (kind, body) = sftp_recv(&mut stream).unwrap();

    assert_eq!(kind, 103);

    let dlen = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;

    assert_eq!(&body[8..8 + dlen], b"from phone");
    assert!(changed.lock().is_empty());
}

#[test]
fn revoking_browse_files_or_forgetting_the_phone_cuts_an_open_stream() {
    let three = Three::paired();
    let root = Folder::new();

    fs::write(root.path().join("a.txt"), b"hello").unwrap();

    let (provider, _) = StaticProvider::new(vec![BrowseRoot::new("Internal storage", root.path())]);

    three.phone.engine.set_browse_provider(Some(provider));

    let mut stream = three
        .computer
        .engine
        .open_files(&three.phone.engine.key(), PATIENCE)
        .unwrap();

    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    sftp_init(&mut stream);

    three
        .phone
        .engine
        .allow(
            &three.computer.engine.key(),
            Powers::all().without(Power::BrowseFiles),
        )
        .unwrap();

    three.computer.waits(|event| {
        matches!(event, Event::Met { other } if !other.allows.has(Power::BrowseFiles)).then_some(())
    });

    assert!(sftp_recv(&mut stream).is_err());
    assert_eq!(
        three
            .computer
            .engine
            .open_files(&three.phone.engine.key(), PATIENCE)
            .unwrap_err(),
        Refused::NotAllowed {
            power: Power::BrowseFiles
        }
    );

    three
        .phone
        .engine
        .allow(&three.computer.engine.key(), Powers::all())
        .unwrap();
    three.computer.waits(|event| {
        matches!(event, Event::Met { other } if other.allows.has(Power::BrowseFiles)).then_some(())
    });

    let mut stream = three
        .computer
        .engine
        .open_files(&three.phone.engine.key(), PATIENCE)
        .unwrap();

    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    sftp_init(&mut stream);

    three.phone_tells(link(99));

    assert_eq!(three.computer.hears_link(), "99");

    three
        .computer
        .engine
        .forget(&three.phone.engine.key())
        .unwrap();

    assert!(sftp_recv(&mut stream).is_err());
    assert_eq!(
        three
            .computer
            .engine
            .open_files(&three.phone.engine.key(), PATIENCE)
            .unwrap_err(),
        Refused::Unknown
    );
}

#[test]
fn a_phone_without_roots_refuses_browsing_immediately() {
    let three = Three::paired();

    assert_eq!(
        three
            .computer
            .engine
            .open_files(&three.phone.engine.key(), PATIENCE)
            .unwrap_err(),
        Refused::NotAllowed {
            power: Power::BrowseFiles
        }
    );
}

#[test]
fn an_older_side_without_browse_files_still_handshakes_and_loads_kept_state() {
    let phone_id = vde_tether::Identity::by_chance().unwrap();
    let computer_id = vde_tether::Identity::by_chance().unwrap();
    let older = Speaks {
        oldest: 1,
        newest: 1,
        features: 0,
    };

    for (phone_speaks, computer_speaks) in [(older, Speaks::HERE), (Speaks::HERE, older)] {
        let (calling, knock) =
            Calling::begin(&phone_id, &computer_id.public(), None, phone_speaks).unwrap();
        let (preface, first) = knock.split_first_chunk().unwrap();

        let (answering, second) = Answering::knocked(
            &computer_id,
            *preface,
            without_length(first),
            computer_speaks,
            || Gate::Open,
        )
        .unwrap();
        let proven = calling.answered(without_length(&second)).unwrap();
        let (third, called) = proven.proceed(Purpose::Words(Seat::Main), None).unwrap();

        let caller = answering.proven(without_length(&third), None).unwrap();

        assert_eq!(called.agreed.version, 1);
        assert_eq!(called.agreed.features, 0);
        assert_eq!(caller.agreed, called.agreed);
    }

    assert_ne!(Speaks::HERE.features & FEATURE_BROWSE_FILES, 0);

    let mut older_kept = vec![1, 3, 32];

    older_kept.extend([0x55; 32]);
    older_kept.extend([5, 49, 3, 32]);
    older_kept.extend([0x22; 32]);
    older_kept.extend([5, 1, b'p', 6, 1, 9, 0]);
    older_kept.extend([11, 0, 12, 1, 14, 0, 16]);
    older_kept.push(0);

    let read = Kept::read(&older_kept).unwrap();

    assert!(!read.others[0].may.has(Power::BrowseFiles));
    assert!(!read.others[0].allows.has(Power::BrowseFiles));
}
