use std::{
    collections::BTreeMap,
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use vde_fetching::{Event, Leftover, Limits, NotASource, Priority, Reason, Source, State};

use crate::{
    sharing::{assert_whole, give, limited, person, port_free_for_both, push_bytes, sharing},
    world::{Reply, Site, World, assert_same, noise},
};

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;
const BLOCK: usize = 16 * KIB;
const AT_ONCE: usize = 512;

type Sum = [u8; 32];
type Files<'a> = &'a [(&'a str, &'a [u8])];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Halves {
    Second,
    Both,
}

#[derive(Clone)]
struct Made {
    torrent: Vec<u8>,
    without_layers: Vec<u8>,
    first: [u8; 20],
    second: Sum,
    pieces: Arc<Vec<Vec<u8>>>,
    trees: Arc<BTreeMap<Sum, Vec<Vec<Sum>>>>,
}

fn both(one: &Sum, other: &Sum) -> Sum {
    Sha256::digest([one.as_slice(), other.as_slice()].concat()).into()
}

fn tree_over(content: &[u8]) -> Vec<Vec<Sum>> {
    let mut row: Vec<Sum> = content
        .chunks(BLOCK)
        .map(|block| Sha256::digest(block).into())
        .collect();

    row.resize(row.len().next_power_of_two(), [0; 32]);

    let mut rows = vec![row];

    while rows[rows.len() - 1].len() > 1 {
        let above = rows[rows.len() - 1]
            .chunks(2)
            .map(|pair| both(&pair[0], &pair[1]))
            .collect();

        rows.push(above);
    }

    rows
}

fn push_number(onto: &mut Vec<u8>, key: &str, number: usize) {
    push_bytes(onto, key.as_bytes());
    onto.extend_from_slice(format!("i{number}e").as_bytes());
}

fn made(files: Files<'_>, piece: usize, halves: Halves, around: &[u8], seeds: &[String]) -> Made {
    let level = (piece / BLOCK).ilog2() as usize;
    let mut info = b"d9:file treed".to_vec();
    let mut trees = BTreeMap::new();
    let mut layers = BTreeMap::new();
    let pieces: Vec<Vec<u8>> = files
        .iter()
        .flat_map(|(_, content)| content.chunks(piece).map(<[u8]>::to_vec))
        .collect();

    for (name, content) in files {
        push_bytes(&mut info, name.as_bytes());
        info.extend_from_slice(b"d0:d");
        push_number(&mut info, "length", content.len());

        if !content.is_empty() {
            let rows = tree_over(content);
            let root = rows[rows.len() - 1][0];

            push_bytes(&mut info, b"pieces root");
            push_bytes(&mut info, &root);

            if content.len() > piece {
                layers.insert(root, rows[level][..content.len().div_ceil(piece)].concat());
            }

            trees.insert(root, rows);
        }

        info.extend_from_slice(b"ee");
    }

    info.push(b'e');

    if halves == Halves::Both {
        push_bytes(&mut info, b"files");
        info.push(b'l');

        for (name, content) in files {
            let padding = content.len().next_multiple_of(piece) - content.len();

            info.push(b'd');
            push_number(&mut info, "length", content.len());
            info.extend_from_slice(b"4:pathl");
            push_bytes(&mut info, name.as_bytes());
            info.extend_from_slice(b"ee");

            if padding > 0 {
                info.extend_from_slice(b"d4:attr1:p");
                push_number(&mut info, "length", padding);
                info.extend_from_slice(b"4:pathl4:.pad");
                push_bytes(&mut info, padding.to_string().as_bytes());
                info.extend_from_slice(b"ee");
            }
        }

        info.push(b'e');
    }

    push_number(&mut info, "meta version", 2);
    info.extend_from_slice(b"4:name5:Atlas");
    push_number(&mut info, "piece length", piece);

    if halves == Halves::Both {
        let sums: Vec<u8> = pieces
            .iter()
            .flat_map(|bytes| {
                let mut whole = bytes.clone();

                whole.resize(piece, 0);
                <[u8; 20]>::from(Sha1::digest(&whole))
            })
            .collect();

        push_bytes(&mut info, b"pieces");
        push_bytes(&mut info, &sums);
    }

    info.push(b'e');

    let written = |with_layers: bool| {
        let mut torrent = b"d".to_vec();

        torrent.extend_from_slice(around);
        torrent.extend_from_slice(b"4:info");
        torrent.extend_from_slice(&info);

        if with_layers {
            torrent.extend_from_slice(b"12:piece layersd");

            for (root, layer) in &layers {
                push_bytes(&mut torrent, root);
                push_bytes(&mut torrent, layer);
            }

            torrent.push(b'e');
        }

        if !seeds.is_empty() {
            torrent.extend_from_slice(b"8:url-listl");

            for seed in seeds {
                push_bytes(&mut torrent, seed.as_bytes());
            }

            torrent.push(b'e');
        }

        torrent.push(b'e');
        torrent
    };

    Made {
        torrent: written(true),
        without_layers: written(false),
        first: Sha1::digest(&info).into(),
        second: Sha256::digest(&info).into(),
        pieces: Arc::new(pieces),
        trees: Arc::new(trees),
    }
}

struct Meeting {
    site: Site,
    people: Arc<Mutex<Vec<u16>>>,
}

impl Meeting {
    fn new() -> Self {
        let people = Arc::new(Mutex::new(Vec::<u16>::new()));
        let known = people.clone();
        let site = Site::start(move |request| {
            let port: u16 = request
                .path
                .split(['?', '&'])
                .find_map(|pair| pair.strip_prefix("port="))
                .and_then(|port| port.parse().ok())
                .expect("a port");
            let mut people = known.lock();

            if !people.contains(&port) {
                people.push(port);
            }

            let packed: Vec<u8> = people
                .iter()
                .flat_map(|port| [127, 0, 0, 1].into_iter().chain(port.to_be_bytes()))
                .collect();
            let mut body = b"d8:intervali60e5:peers".to_vec();

            push_bytes(&mut body, &packed);
            body.push(b'e');
            Reply::whole(Arc::new(body))
        });

        Self { site, people }
    }

    fn announce(&self) -> Vec<u8> {
        let mut announce = b"8:announce".to_vec();

        push_bytes(
            &mut announce,
            format!("http://{}/announce", self.site.address).as_bytes(),
        );
        announce
    }

    fn names_told(&self) -> Vec<String> {
        self.site
            .asked
            .lock()
            .iter()
            .map(|request| request.path.to_uppercase())
            .collect()
    }
}

fn escaped(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("%{byte:02X}")).collect()
}

#[derive(Clone, Default)]
struct Ways {
    first: bool,
    second: bool,
    goes_over: bool,
    lies_about_sums: bool,
    refuses_sums: bool,
    spoils: Option<u32>,
}

#[derive(Default)]
struct Noted {
    greeted: Vec<[u8; 20]>,
    agreed: Vec<[u8; 20]>,
    requests: Vec<(u32, u32, u32)>,
    asks: Vec<[u32; 4]>,
}

struct Scripted {
    port: u16,
    noted: Arc<Mutex<Noted>>,
    ways: Arc<Mutex<Ways>>,
}

impl Scripted {
    fn start(made: &Made, ways: Ways) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let noted = Arc::new(Mutex::new(Noted::default()));
        let ways = Arc::new(Mutex::new(ways));

        let (made, shared, told) = (made.clone(), ways.clone(), noted.clone());

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (made, ways, noted) = (made.clone(), shared.lock().clone(), told.clone());

                std::thread::spawn(move || {
                    let _ = converse(stream, &made, &ways, &noted);
                });
            }
        });

        Self { port, noted, ways }
    }

    fn at(meeting: &Meeting, made: &Made, ways: Ways) -> Self {
        let scripted = Self::start(made, ways);

        meeting.people.lock().push(scripted.port);
        scripted
    }

    fn until(&self, holds: impl Fn(&Noted) -> bool) {
        let until = Instant::now() + Duration::from_secs(5);

        while !holds(&self.noted.lock()) {
            assert!(Instant::now() < until, "it never came to that");

            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn hello(name: &[u8; 20], versions: u8) -> Vec<u8> {
    let mut hello = b"\x13BitTorrent protocol".to_vec();

    hello.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, versions]);
    hello.extend_from_slice(name);
    hello.extend_from_slice(b"-XX0001-scripted0000");
    hello
}

fn say(stream: &mut TcpStream, kind: u8, body: &[u8]) -> std::io::Result<()> {
    let mut message = (body.len() as u32 + 1).to_be_bytes().to_vec();

    message.push(kind);
    message.extend_from_slice(body);
    stream.write_all(&message)
}

fn hear(stream: &mut TcpStream) -> std::io::Result<(u8, Vec<u8>)> {
    loop {
        let mut length = [0; 4];

        stream.read_exact(&mut length)?;

        let mut message = vec![0; u32::from_be_bytes(length) as usize];

        stream.read_exact(&mut message)?;

        if !message.is_empty() {
            return Ok((message[0], message[1..].to_vec()));
        }
    }
}

fn numbers<const COUNT: usize>(bytes: &[u8]) -> [u32; COUNT] {
    std::array::from_fn(|place| {
        u32::from_be_bytes(std::array::from_fn(|byte| bytes[place * 4 + byte]))
    })
}

fn sums_for(made: &Made, root: &[u8], ask: [u32; 4]) -> Option<Vec<Sum>> {
    let rows = made.trees.get(root)?;
    let [base, index, count, proofs] = ask.map(|number| number as usize);

    let known = rows.get(base)?;
    let from_uncles = count.ilog2() as usize;
    let mut sums = known.get(index..index + count)?.to_vec();

    for above in from_uncles..=proofs {
        sums.push(*rows.get(base + above)?.get((index >> above) ^ 1)?);
    }

    Some(sums)
}

fn converse(
    mut stream: TcpStream,
    made: &Made,
    ways: &Ways,
    noted: &Mutex<Noted>,
) -> std::io::Result<()> {
    let mut greeting = [0; 68];

    stream.read_exact(&mut greeting[..20])?;

    if !greeting.starts_with(b"\x13BitTorrent protocol") {
        return Ok(());
    }

    stream.read_exact(&mut greeting[20..])?;

    let asked: [u8; 20] = std::array::from_fn(|place| greeting[28 + place]);
    let short: [u8; 20] = std::array::from_fn(|place| made.second[place]);

    noted.lock().greeted.push(asked);

    let agreed = if ways.goes_over && asked == made.first && greeting[27] & 0x10 != 0 {
        short
    } else {
        asked
    };
    let is_known = ways.first && agreed == made.first || ways.second && agreed == short;

    if !is_known {
        return Ok(());
    }

    noted.lock().agreed.push(agreed);
    stream.write_all(&hello(&agreed, 0))?;

    let count = made.pieces.len();
    let mut bits = vec![0_u8; count.div_ceil(8)];

    for piece in 0..count {
        bits[piece / 8] |= 0x80 >> (piece % 8);
    }

    say(&mut stream, 5, &bits)?;
    say(&mut stream, 1, &[])?;

    loop {
        let (kind, body) = hear(&mut stream)?;

        match kind {
            6 => {
                let [piece, begin, length] = numbers::<3>(&body);

                noted.lock().requests.push((piece, begin, length));

                let bytes = &made.pieces[piece as usize];
                let mut block = bytes[begin as usize..(begin + length) as usize].to_vec();

                if ways.spoils == Some(piece) {
                    block[0] ^= 1;
                }

                let mut answer = body[..8].to_vec();

                answer.extend_from_slice(&block);
                say(&mut stream, 7, &answer)?;
            }

            21 => {
                assert_eq!(agreed, short, "sums were asked for by the older name");

                let ask = numbers::<4>(&body[32..]);

                noted.lock().asks.push(ask);

                match sums_for(made, &body[..32], ask).filter(|_| !ways.refuses_sums) {
                    Some(mut sums) => {
                        if ways.lies_about_sums {
                            sums[1][7] ^= 1;
                        }

                        say(&mut stream, 22, &[&body[..], sums.as_flattened()].concat())?;
                    }

                    None => say(&mut stream, 23, &body)?,
                }
            }

            _ => {}
        }
    }
}

fn read(torrent: &[u8]) -> Source {
    Source::torrent(torrent).expect("a torrent")
}

fn of_libtorrent(name: &str) -> Vec<u8> {
    let mut torrent = std::fs::read(format!(
        "{}/tests/torrents/{name}.torrent",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the torrent");

    if torrent.ends_with(b"\n") {
        torrent.pop();
    }

    torrent
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn torrents_of_others_have_the_names_everybody_knows_them_by() {
    for (name, first, second, size) in [
        (
            "v2_hybrid-missing-tailpad",
            Some("631a31dd0a46257d5078c0dee4e66e26f73e42ac"),
            "d8dd32ac93357c368556af3ac1d95c9d76bd0dff6fa9833ecdac3d53134efabb",
            895_544_883,
        ),
        (
            "v2",
            Some("c14199bbec64d0e9e439aa3b6b7639e666b86eca"),
            "597b180c1a170a585dfc5e85d834d69013ceda174b8f357d5bb1a0ca509faf0a",
            65_536,
        ),
        (
            "v2_multipiece_file",
            Some("6c68c1bcc24c65b6fef4724d8234b67e0e9ac6a4"),
            "108ac2c3718ce722e6896edc56c4afa98f1d711ecaace7aad74fca418ebd03de",
            1_048_576,
        ),
        (
            "v2_only",
            None,
            "95e04d0c4bad94ab206efa884666fd89777dbe4f7bd9945af1829037a85c6192",
            1_048_576,
        ),
        (
            "v2_no_piece_layers",
            None,
            "95e04d0c4bad94ab206efa884666fd89777dbe4f7bd9945af1829037a85c6192",
            1_048_576,
        ),
    ] {
        let source = read(&of_libtorrent(name));
        let names = first.map_or_else(
            || format!("magnet:?xt=urn:btmh:1220{second}"),
            |first| format!("magnet:?xt=urn:btih:{first}&xt=urn:btmh:1220{second}"),
        );

        assert!(source.to_string().starts_with(&names), "{name}: {source}");
        assert_eq!(source.size(), Some(size), "{name}");
    }

    for (name, files) in [
        ("v2_empty_file", vec!["file1", "file2", "file3"]),
        ("v2_identical_files", vec!["a", "b", "c"]),
        ("v2_invalid_filename", vec!["\u{fffd}est_MB"]),
        ("v2_invalid_filename2", vec!["__", "_", "stress_test2"]),
    ] {
        let Source::Torrent(torrent) = read(&of_libtorrent(name)) else {
            panic!("a torrent");
        };
        let shown: Vec<String> = torrent
            .files()
            .iter()
            .filter(|file| !file.is_padding)
            .map(|file| file.path.display().to_string())
            .collect();

        assert_eq!(shown, files, "{name}");
    }

    assert!(Source::torrent(&of_libtorrent("v2_symlinks")).is_ok());
}

#[test]
fn broken_torrents_of_others_are_refused() {
    for (name, why) in [
        ("v2_mismatching_metadata", NotASource::TorrentHalvesDiffer),
        ("v2_same_root_single_piece", NotASource::TorrentSumsDiffer),
        ("v2_same_root_multi_piece", NotASource::TorrentSumsDiffer),
        ("v2_non_multiple_piece_layer", NotASource::TorrentSumsDiffer),
        (
            "v2_piece_layer_invalid_file_hash",
            NotASource::TorrentSumsDiffer,
        ),
        ("v2_invalid_piece_layer", NotASource::TorrentSumsDiffer),
        ("v2_invalid_piece_layer_root", NotASource::TorrentSumsDiffer),
        ("v2_invalid_piece_layer_size", NotASource::TorrentSumsDiffer),
        ("v2_invalid_root_hash", NotASource::TorrentSumsDiffer),
        (
            "v2_unknown_piece_layer_entry",
            NotASource::TorrentSumsDiffer,
        ),
        ("v2_no_power2_piece", NotASource::Torrent),
        ("v2_piece_size", NotASource::Torrent),
        ("v2_invalid_file", NotASource::Torrent),
        ("v2_empty_filename", NotASource::Torrent),
        ("v2_deep_recursion", NotASource::Torrent),
        ("v2_unordered_files", NotASource::Torrent),
        ("v2_overlong_integer", NotASource::Torrent),
        ("v2_large_file", NotASource::TorrentSumsDiffer),
        ("v2_large_offset", NotASource::Torrent),
        ("v2_invalid_pad_file", NotASource::Torrent),
        ("v2_zero_root", NotASource::Torrent),
        ("v2_zero_root_small", NotASource::Torrent),
    ] {
        assert_eq!(Source::torrent(&of_libtorrent(name)), Err(why), "{name}");
    }
}

#[test]
fn a_torrent_of_version_two_goes_from_one_to_another_and_on_to_a_third() {
    let (maps, note) = (noise(9 * MIB + 77, 200), noise(900, 201));

    let files: Files<'_> = &[("empty", b""), ("maps", &maps), ("note", &note)];
    let meeting = Meeting::new();

    let made = made(files, BLOCK, Halves::Second, &meeting.announce(), &[]);
    let first = sharing();
    let second = sharing();
    let mut third = person(Limits::default());

    give(&first, &made.torrent, files);

    let id = second.add(read(&made.torrent));

    second.until(id, |download| download.state == State::Sharing);
    assert_whole(&second, files);
    drop(first);

    let id = third.add(read(&made.torrent));

    third.finished(id);
    assert_whole(&third, files);

    let row = third.until(id, |_| true);
    let details = third.fetcher().details(id).expect("details");
    let size = (maps.len() + note.len()) as u64;

    assert_eq!(row.size, Some(size));
    assert_eq!(details.finished_parts, std::slice::from_ref(&(0..size)));
    assert!(
        meeting
            .names_told()
            .iter()
            .all(|path| path.contains(&escaped(&made.second[..20])))
    );
}

#[test]
fn a_magnet_of_version_two_brings_the_list_then_the_sums_then_the_files() {
    let maps = noise(9 * MIB + 77, 202);
    let files: Files<'_> = &[("maps", &maps), ("note", b"read me")];
    let meeting = Meeting::new();

    let made = made(files, BLOCK, Halves::Second, &meeting.announce(), &[]);
    let first = sharing();
    let second = sharing();
    let mut third = person(Limits::default());

    give(&first, &made.torrent, files);

    let link = read(&made.torrent).to_string();

    assert!(link.starts_with(&format!("magnet:?xt=urn:btmh:1220{}&", hex(&made.second))));

    let magnet = Source::read(&link).expect("a magnet");
    let id = second.add(magnet.clone());

    second.until(id, |download| download.state == State::Sharing);
    assert_whole(&second, files);
    drop(first);

    let id = third.add(magnet);

    third.finished(id);
    assert_whole(&third, files);
}

#[test]
fn a_torrent_of_both_versions_loads_from_somebody_who_knows_the_first_alone() {
    let maps = noise(MIB + 77, 203);
    let files: Files<'_> = &[("maps", &maps), ("note", b"read me")];

    for with_layers in [true, false] {
        let ways = Ways {
            first: true,
            ..Ways::default()
        };
        let meeting = Meeting::new();
        let made = made(files, 64 * KIB, Halves::Both, &meeting.announce(), &[]);

        let other = Scripted::at(&meeting, &made, ways);
        let mut world = person(Limits::default());

        let id = world.add(read(if with_layers {
            &made.torrent
        } else {
            &made.without_layers
        }));

        world.finished(id);
        assert_whole(&world, files);

        let noted = other.noted.lock();
        let asked = meeting.names_told();

        assert!(noted.agreed.iter().all(|name| *name == made.first));
        assert!(noted.asks.is_empty());
        assert!(noted.requests.contains(&(17, 0, 7)));
        assert!(
            !noted
                .requests
                .iter()
                .any(|(piece, begin, _)| *piece == 16 && *begin > 0)
        );

        for name in [&made.first[..], &made.second[..20]] {
            assert!(asked.iter().any(|path| path.contains(&escaped(name))));
        }
    }
}

#[test]
fn a_torrent_of_both_versions_loads_from_somebody_who_knows_the_second() {
    let maps = noise(MIB + 77, 204);
    let files: Files<'_> = &[("maps", &maps), ("note", b"read me")];
    let goes_over = Ways {
        first: true,
        second: true,
        goes_over: true,
        ..Ways::default()
    };
    let knows_no_other = Ways {
        second: true,
        ..Ways::default()
    };

    for ways in [goes_over, knows_no_other] {
        let meeting = Meeting::new();
        let made = made(files, 64 * KIB, Halves::Both, &meeting.announce(), &[]);

        let other = Scripted::at(&meeting, &made, ways);
        let mut world = person(Limits::default());

        let id = world.add(read(&made.without_layers));

        world.finished(id);
        assert_whole(&world, files);

        let noted = other.noted.lock();

        assert!(noted.greeted.contains(&made.first));
        assert_eq!(noted.agreed, [&made.second[..20]]);
        assert_eq!(noted.asks, [[2, 0, 32, 4]]);
    }
}

#[test]
fn a_magnet_naming_both_versions_or_either_finds_the_same_torrent() {
    let film = noise(700 * KIB, 205);
    let files: Files<'_> = &[("film", &film)];
    let meeting = Meeting::new();

    let made = made(files, 32 * KIB, Halves::Both, &meeting.announce(), &[]);
    let first = sharing();

    give(&first, &made.torrent, files);

    let announce = format!("&tr=http%3A%2F%2F{}%2Fannounce", meeting.site.address);
    let (one, other) = (
        format!("xt=urn:btih:{}", hex(&made.first)),
        format!("xt=urn:btmh:1220{}", hex(&made.second)),
    );

    for names in [format!("{one}&{other}"), one, other] {
        let magnet = Source::read(&format!("magnet:?{names}{announce}")).expect("a magnet");
        let mut world = person(Limits::default());

        let id = world.add(magnet);

        world.finished(id);
        assert_whole(&world, files);

        let source = world.fetcher().details(id).expect("details").source;

        assert!(source.to_string().contains(&hex(&made.first)));
        assert!(source.to_string().contains(&hex(&made.second)));
    }
}

#[test]
fn who_lies_about_sums_is_left_and_gives_nothing() {
    let film = noise((AT_ONCE + 90) * BLOCK, 206);
    let files: Files<'_> = &[("film", &film), ("none", b"")];
    let ways = Ways {
        second: true,
        lies_about_sums: true,
        ..Ways::default()
    };
    let meeting = Meeting::new();

    let made = made(files, BLOCK, Halves::Second, &meeting.announce(), &[]);
    let liar = Scripted::at(&meeting, &made, ways);
    let mut world = person(Limits::default());

    let id = world.add(read(&made.without_layers));

    liar.until(|noted| !noted.asks.is_empty());
    std::thread::sleep(Duration::from_millis(700));

    assert_eq!(world.until(id, |_| true).done, 0);
    assert!(liar.noted.lock().requests.is_empty());
    assert_eq!(liar.noted.lock().agreed.len(), 1);

    let honest = sharing();

    give(&honest, &made.torrent, files);
    world.stop();
    world.start_again();
    world.finished(id);
    assert_whole(&world, files);
}

#[test]
fn who_refuses_sums_is_not_asked_again_at_once_and_another_tells_them() {
    let film = noise(600 * KIB, 207);
    let files: Files<'_> = &[("film", &film), ("none", b"")];
    let ways = Ways {
        second: true,
        refuses_sums: true,
        ..Ways::default()
    };
    let meeting = Meeting::new();

    let made = made(files, 32 * KIB, Halves::Second, &meeting.announce(), &[]);
    let other = Scripted::at(&meeting, &made, ways);
    let honest = sharing();
    let mut world = person(Limits::default());

    give(&honest, &made.torrent, files);

    let id = world.add(read(&made.without_layers));

    world.finished(id);
    assert_whole(&world, files);

    assert!(other.noted.lock().asks.len() <= 1);
}

#[test]
fn who_gives_a_wrong_block_of_a_tree_is_found_out() {
    let film = noise(MIB, 208);
    let files: Files<'_> = &[("film", &film), ("none", b"")];

    for halves in [Halves::Second, Halves::Both] {
        let ways = Ways {
            first: true,
            second: true,
            goes_over: true,
            spoils: Some(3),
            ..Ways::default()
        };
        let meeting = Meeting::new();
        let made = made(files, 64 * KIB, halves, &meeting.announce(), &[]);

        let spoiler = Scripted::at(&meeting, &made, ways);
        let mut world = person(Limits::default());

        let id = world.add(read(&made.torrent));

        spoiler.until(|noted| noted.requests.iter().any(|(piece, ..)| *piece == 3));
        std::thread::sleep(Duration::from_millis(300));

        let row = world.until(id, |_| true);

        assert_eq!(row.state, State::Downloading);
        assert!(row.done < film.len() as u64);
        assert_eq!(spoiler.noted.lock().agreed.len(), 1);

        spoiler.ways.lock().spoils = None;
        world.start_again();
        world.finished(id);
        assert_whole(&world, files);
    }
}

fn is_stopped_and_goes_on(keeps_the_journal: bool) {
    let film = noise(2 * MIB + 5, 209);
    let files: Files<'_> = &[("film", &film), ("note", b"read me")];
    let meeting = Meeting::new();

    let made = made(files, 64 * KIB, Halves::Second, &meeting.announce(), &[]);
    let first = sharing();
    let mut second = limited(2 * MIB as u64);

    give(&first, &made.torrent, files);

    let id = second.add(Source::read(&read(&made.torrent).to_string()).expect("a magnet"));

    second.until(id, |download| download.done > MIB as u64);
    second.stop();

    let journal = second.got().join(".Atlas.part-journal");

    assert!(journal.exists());

    if !keeps_the_journal {
        std::fs::remove_file(journal).expect("removed");
    }

    second.start_again();

    let row = second.until(id, |download| {
        download.state == State::Downloading && download.done > 0
    });

    assert!(row.done > MIB as u64 - 128 * KIB as u64);

    second.finished(id);
    assert_whole(&second, files);
}

#[test]
fn a_magnet_of_version_two_that_was_stopped_goes_on() {
    is_stopped_and_goes_on(true);
}

#[test]
fn a_magnet_of_version_two_goes_on_without_its_journal() {
    is_stopped_and_goes_on(false);
}

#[test]
fn only_the_chosen_files_of_a_tree_are_kept() {
    let (one, two) = (noise(300 * KIB, 210), noise(400 * KIB + 1, 211));

    let files: Files<'_> = &[("one", &one), ("two", &two)];
    let meeting = Meeting::new();

    let made = made(files, 64 * KIB, Halves::Second, &meeting.announce(), &[]);
    let first = sharing();
    let mut second = person(Limits::default());

    give(&first, &made.torrent, files);

    let source = read(&made.torrent);
    let Source::Torrent(torrent) = &source else {
        panic!("a torrent");
    };
    let chosen = torrent
        .files()
        .iter()
        .map(|file| {
            if file.path.ends_with("two") {
                Priority::Usual
            } else {
                Priority::Skip
            }
        })
        .collect();
    let mut order = second.order(source.clone());

    order.files = chosen;

    let id = second.fetcher().add(order).expect("an order");
    let path = second.finished(id);

    assert_same(&path.join("two"), &two);

    assert!(!path.join("one").exists());
    assert_eq!(second.until(id, |_| true).size, Some(two.len() as u64));
}

#[test]
fn torrents_with_trees_load_from_a_web_seed_and_a_lying_one_is_left() {
    let film = noise(900 * KIB + 3, 212);
    let files: Files<'_> = &[("film", &film), ("none", b""), ("note", b"read me")];
    let honest = Site::start({
        let film = film.clone();

        move |request| match request.path.as_str() {
            "/Atlas/film" => Reply::of(request, &film, "\"f\""),
            "/Atlas/note" => Reply::of(request, &Arc::new(b"read me".to_vec()), "\"n\""),
            _ => Reply::status(404),
        }
    });
    let lying = Site::start({
        let wrong = noise(film.len(), 213);

        move |request| Reply::of(request, &wrong, "\"f\"")
    });

    let seeds = [
        format!("http://{}/", lying.address),
        format!("http://{}/", honest.address),
    ];

    for halves in [Halves::Second, Halves::Both] {
        let made = made(files, 64 * KIB, halves, b"", &seeds);
        let mut world = World::new();

        let id = world.add(read(&made.torrent));

        world.finished(id);
        assert_whole(&world, files);
    }

    assert!(
        honest
            .asked
            .lock()
            .iter()
            .all(|request| !request.path.contains(".pad"))
    );
}

#[test]
fn a_first_half_that_lies_about_the_content_ends_with_that_reason() {
    let (film, other_film) = (noise(500 * KIB, 214), noise(500 * KIB, 215));
    let truth = made(&[("film", &film)], 64 * KIB, Halves::Both, b"", &[]);
    let meeting = Meeting::new();
    let around = meeting.announce();

    let mut lie = made(
        &[("film", &other_film)],
        64 * KIB,
        Halves::Both,
        &around,
        &[],
    );
    let root_of = |made: &Made| *made.trees.keys().next().expect("a root");

    let (real, false_root) = (root_of(&truth), root_of(&lie));
    let at = lie
        .without_layers
        .windows(32)
        .position(|window| window == false_root)
        .expect("the root");

    lie.without_layers[at..at + 32].copy_from_slice(&real);

    let begin = b"d".len() + around.len() + b"4:info".len();
    let info = &lie.without_layers[begin..lie.without_layers.len() - 1];

    lie.first = Sha1::digest(info).into();
    lie.second = Sha256::digest(info).into();

    let _other = Scripted::at(
        &meeting,
        &lie,
        Ways {
            first: true,
            ..Ways::default()
        },
    );
    let mut world = person(Limits::default());

    let id = world.add(read(&lie.without_layers));

    assert_eq!(world.failed(id), Reason::TorrentHalvesDiffer);
    assert!(!world.got().join("Atlas").exists());

    world.fetcher().remove(&[id], Leftover::Delete);
}

#[test]
fn strangers_are_told_sums_with_their_proof_but_never_beyond_measure() {
    let film = noise(1_100 * BLOCK, 216);
    let files: Files<'_> = &[("film", &film), ("none", b"")];
    let made = made(files, 32 * KIB, Halves::Second, b"", &[]);
    let port = port_free_for_both();
    let world = World::with(
        Limits {
            share_until_ratio: Some(100.0),
            ..Limits::default()
        },
        |setup| {
            setup.share_with_strangers = true;
            setup.meeting_points.clear();
            setup.port = Some(port);
        },
    );

    give(&world, &made.torrent, files);

    let root = *made.trees.keys().next().expect("a root");
    let name: [u8; 20] = std::array::from_fn(|place| made.second[place]);
    let greeted = || {
        let mut stream =
            TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).expect("a connection");

        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a timeout");
        stream.write_all(&hello(&name, 0)).expect("sent");

        let mut answer = [0; 68];

        stream.read_exact(&mut answer).expect("an answer");

        assert_eq!(answer[28..48], name);

        stream
    };
    let asked = |ask: [u32; 4]| {
        let mut body = root.to_vec();

        for number in ask {
            body.extend_from_slice(&number.to_be_bytes());
        }

        body
    };
    let heard = |stream: &mut TcpStream| loop {
        let (kind, body) = hear(stream).expect("a message");

        if (21..=23).contains(&kind) {
            break (kind, body);
        }
    };
    let mut stream = greeted();

    for ask in [[1, 0, 512, 9], [1, 512, 64, 9], [1, 548, 2, 9]] {
        say(&mut stream, 21, &asked(ask)).expect("sent");

        let (kind, body) = heard(&mut stream);
        let expected = sums_for(&made, &root, ask).expect("sums");

        assert_eq!(kind, 22);
        assert_eq!(body[..48], asked(ask));
        assert_eq!(body[48..], *expected.as_flattened());
    }

    for ask in [
        [1, 0, 1 << 30, 9],
        [1, u32::MAX - 1, 2, 9],
        [1, 0, 512, u32::MAX],
        [0, 0, 2, 10],
        [u32::MAX, 0, 2, 0],
        [1, 1, 2, 9],
        [1, 0, 0, 0],
    ] {
        say(&mut stream, 21, &asked(ask)).expect("sent");

        assert_eq!(heard(&mut stream), (23, asked(ask)), "{ask:?}");
    }

    say(&mut stream, 2, &[]).expect("sent");

    while hear(&mut stream).expect("a message").0 != 1 {}

    say(&mut stream, 21, &asked([0, 4, 2, 10])).expect("sent");

    let (kind, body) = heard(&mut stream);

    assert_eq!(kind, 22);
    assert_eq!(
        body[48..],
        *sums_for(&made, &root, [0, 4, 2, 10])
            .expect("sums")
            .as_flattened()
    );

    let mut flood = greeted();
    let many: Vec<u8> = std::iter::repeat_n(
        [&49_u32.to_be_bytes()[..], &[21], &asked([1, 0, 512, 9])].concat(),
        20_000,
    )
    .flatten()
    .collect();

    let was_sent = flood.write_all(&many).is_ok();
    let mut room = vec![0; MIB];

    let ending = loop {
        match flood.read(&mut room) {
            Ok(0) => break None,
            Ok(_) => {}
            Err(trouble) => break Some(trouble.kind()),
        }
    };

    assert!(!was_sent || ending.is_none_or(|kind| kind == ErrorKind::ConnectionReset));
}

#[test]
fn a_list_of_files_whose_halves_differ_is_refused_when_a_magnet_brings_it() {
    let film = noise(100 * KIB, 217);
    let made = made(&[("film", &film)], 64 * KIB, Halves::Both, b"", &[]);
    let info_at = b"d4:info".len();
    let place = made
        .without_layers
        .windows(11)
        .position(|window| window == b"4:pathl4:fi")
        .expect("the name");
    let mut torrent = made.without_layers.clone();

    torrent[place + 9] = b'F';

    let info: Arc<Vec<u8>> = Arc::new(torrent[info_at..torrent.len() - 1].to_vec());
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let name: [u8; 20] = Sha1::digest(info.as_slice()).into();

    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut greeting = [0; 68];

            if stream.read_exact(&mut greeting[..20]).is_err() || greeting[0] != 19 {
                continue;
            }

            let mut answer = hello(&name, 0);

            answer[25] = 0x10;

            let _ = stream.read_exact(&mut greeting[20..]);
            let _ = stream.write_all(&answer);
            let ways = format!("\0d1:md11:ut_metadatai1ee13:metadata_sizei{}ee", info.len());
            let part = format!("\x01d8:msg_typei1e5:piecei0e10:total_sizei{}ee", info.len());
            let _ = say(&mut stream, 20, ways.as_bytes());
            let _ = say(
                &mut stream,
                20,
                &[part.as_bytes(), info.as_slice()].concat(),
            );

            while hear(&mut stream).is_ok() {}
        }
    });

    let mut world = person(Limits::default());
    let magnet = format!("magnet:?xt=urn:btih:{}&x.pe=127.0.0.1:{port}", hex(&name));

    let id = world.add(Source::read(&magnet).expect("a magnet"));

    assert_eq!(
        world.event(|event| match event {
            Event::Failed { id: found, reason } if *found == id => Some(reason.clone()),
            _ => None,
        }),
        Reason::TorrentHalvesDiffer
    );
}

#[test]
fn one_wrong_block_of_a_v2_piece_loads_only_that_block_again_and_blames_only_its_giver() {
    let film = noise(64 * KIB, 313);
    let meeting = Meeting::new();

    let built = made(
        &[("film", &film)],
        64 * KIB,
        Halves::Second,
        &meeting.announce(),
        &[],
    );
    let root = *built.trees.keys().next().expect("a root");
    let name: [u8; 20] = std::array::from_fn(|place| built.second[place]);
    let piece: Arc<Vec<u8>> = Arc::new(built.pieces[0].clone());

    let blocks_hashes: Arc<Vec<Sum>> = Arc::new(built.trees[&root][0].clone());

    let honest_requests: Arc<Mutex<Vec<u32>>> = Arc::default();
    let honest_listener = TcpListener::bind("127.0.0.1:0").expect("honest port");
    let honest_port = honest_listener.local_addr().expect("honest addr").port();

    {
        let piece = piece.clone();
        let blocks_hashes = blocks_hashes.clone();
        let honest_requests = honest_requests.clone();

        std::thread::spawn(move || {
            let mut rejected_once = false;

            for mut stream in honest_listener.incoming().flatten() {
                let mut greeting = [0; 68];

                if stream.read_exact(&mut greeting[..20]).is_err() || greeting[0] != 19 {
                    continue;
                }

                let _ = stream.read_exact(&mut greeting[20..]);
                let _ = stream.write_all(&hello(&name, 0));
                let _ = say(&mut stream, 5, &[0x80]);
                let _ = say(&mut stream, 1, &[]);

                while let Ok((kind, body)) = hear(&mut stream) {
                    match kind {
                        6 if body.len() == 12 => {
                            let idx = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                            let begin = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                            let len = u32::from_be_bytes([body[8], body[9], body[10], body[11]]);

                            if begin == 2 * BLOCK as u32 && !rejected_once {
                                rejected_once = true;

                                let _ = say(&mut stream, 16, &body);

                                continue;
                            }

                            honest_requests.lock().push(begin);

                            let mut reply = Vec::with_capacity(8 + len as usize);

                            reply.extend_from_slice(&idx.to_be_bytes());
                            reply.extend_from_slice(&begin.to_be_bytes());
                            reply.extend_from_slice(
                                &piece[begin as usize..begin as usize + len as usize],
                            );

                            let _ = say(&mut stream, 7, &reply);
                        }

                        21 if body.len() == 48 => {
                            let mut reply = body.clone();

                            reply.extend_from_slice(blocks_hashes.as_flattened());

                            let _ = say(&mut stream, 22, &reply);
                        }

                        _ => {}
                    }
                }
            }
        });
    }

    let lying_listener = TcpListener::bind("127.0.0.1:0").expect("lying port");
    let lying_port = lying_listener.local_addr().expect("lying addr").port();
    let lying_connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    {
        let piece = piece.clone();
        let lying_connections = lying_connections.clone();

        std::thread::spawn(move || {
            for mut stream in lying_listener.incoming().flatten() {
                let mut greeting = [0; 68];

                if stream.read_exact(&mut greeting[..20]).is_err() || greeting[0] != 19 {
                    continue;
                }

                lying_connections.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

                let _ = stream.read_exact(&mut greeting[20..]);

                let mut answer = hello(&name, 0);

                answer[48] = 0x55;

                let _ = stream.write_all(&answer);
                let _ = say(&mut stream, 5, &[0x80]);
                let _ = say(&mut stream, 1, &[]);

                while let Ok((kind, body)) = hear(&mut stream) {
                    if kind == 21 {
                        let _ = say(&mut stream, 23, &body);
                    }

                    if kind == 6 && body.len() == 12 {
                        let idx = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                        let begin = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                        let len = u32::from_be_bytes([body[8], body[9], body[10], body[11]]);

                        if begin != 2 * BLOCK as u32 {
                            let _ = say(&mut stream, 16, &body);

                            continue;
                        }

                        let mut bad = piece[begin as usize..begin as usize + len as usize].to_vec();

                        bad[0] ^= 0xff;

                        let mut reply = Vec::with_capacity(8 + len as usize);

                        reply.extend_from_slice(&idx.to_be_bytes());
                        reply.extend_from_slice(&begin.to_be_bytes());
                        reply.extend_from_slice(&bad);

                        let _ = say(&mut stream, 7, &reply);
                    }
                }
            }
        });
    }

    *meeting.people.lock() = vec![honest_port, lying_port];

    let mut receiver = person(Limits::default());

    let id = receiver.add(Source::torrent(&built.torrent).expect("torrent"));
    let path = receiver.finished(id);

    assert_same(&path, &film);

    let asked = honest_requests.lock().clone();
    let count = |offset: u32| asked.iter().filter(|&&begin| begin == offset).count();

    assert_eq!(count(0), 1);
    assert_eq!(count(BLOCK as u32), 1);
    assert!((1..=2).contains(&count(2 * BLOCK as u32)));
    assert_eq!(count(3 * BLOCK as u32), 1);
    assert_eq!(
        lying_connections.load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

#[test]
fn a_magnet_with_select_only_downloads_only_chosen_files_and_later_choice_wins() {
    let first = noise(32 * KIB, 11);
    let second = noise(32 * KIB, 22);
    let third = noise(32 * KIB, 33);

    let files: Files<'_> = &[("a.bin", &first), ("b.bin", &second), ("c.bin", &third)];
    let meeting = Meeting::new();

    let built = made(files, 16 * KIB, Halves::Second, &meeting.announce(), &[]);
    let port = port_free_for_both();

    let _seeder = {
        let world = World::with(
            Limits {
                share_until_ratio: Some(100.0),
                ..Limits::default()
            },
            |setup| {
                setup.share_with_strangers = true;
                setup.meeting_points.clear();
                setup.port = Some(port);
            },
        );

        give(&world, &built.torrent, files);
        world
    };

    let magnet = format!(
        "magnet:?xt=urn:btmh:1220{}&tr=http://{}/announce&x.pe=127.0.0.1:{port}&so=0,2,99",
        hex(&built.second),
        meeting.site.address
    );
    let mut receiver = person(Limits::default());

    let id = receiver.add(Source::read(&magnet).expect("magnet"));
    let path = receiver.finished(id);

    assert_same(&path.join("a.bin"), &first);

    assert!(!path.join("b.bin").exists());

    assert_same(&path.join("c.bin"), &third);

    let details = receiver.fetcher().details(id).expect("details");

    assert_eq!(details.files.len(), 3);
    assert_eq!(details.files[0].priority, Priority::Usual);
    assert_eq!(details.files[1].priority, Priority::Skip);
    assert_eq!(details.files[2].priority, Priority::Usual);

    let all_wanted: Vec<Priority> = match details.source {
        Source::Torrent(torrent) => vec![Priority::Usual; torrent.files().len()],
        _ => panic!("expected torrent"),
    };

    receiver.fetcher().choose_files(id, all_wanted);

    let path = receiver.finished(id);

    assert_same(&path.join("b.bin"), &second);
}
