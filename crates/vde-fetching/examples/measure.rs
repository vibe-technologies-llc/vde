use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

const PATTERN: usize = 1024 * 1024;
const ROUNDS: usize = 3;

static BYTES: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;

    (0..PATTERN * 2 / 8)
        .flat_map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()
        })
        .collect::<Vec<u8>>()[..PATTERN]
        .repeat(2)
});

#[derive(Clone, Copy)]
struct Line {
    round_trip: Duration,
    by_second: Option<u64>,
}

struct Scene {
    name: &'static str,
    links: Vec<Vec<String>>,
    size: u64,
    at_once: u32,
    by_server: u32,
}

struct Cost {
    wall: f64,
    processor: f64,
    memory: u64,
}

fn main() {
    let scratch = std::env::temp_dir().join(format!("measured-{}", std::process::id()));
    let own = std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.join("fetch")))
        .expect("the example beside this one");
    let only = std::env::args().nth(1);

    println!("| what | program | time | processor | memory |\n|---|---|---|---|---|");

    for scene in scenes() {
        if only
            .as_ref()
            .is_some_and(|only| !scene.name.contains(only.as_str()))
        {
            continue;
        }

        let mut costs: [Vec<Cost>; 2] = [Vec::new(), Vec::new()];

        for _ in 0..ROUNDS {
            for (place, costs) in costs.iter_mut().enumerate() {
                let folder = scratch.join("got");
                let _ = std::fs::remove_dir_all(&scratch);

                std::fs::create_dir_all(&folder).expect("a folder");

                let command = if place == 0 {
                    ours(&own, &scene, &scratch)
                } else {
                    theirs(&scene, &scratch)
                };

                costs.push(cost_of(command));

                assert_eq!(loaded(&folder), scene.size, "{} by {place}", scene.name);
            }
        }

        for (name, costs) in ["vde-fetch", "aria2c"].iter().zip(&mut costs) {
            costs.sort_by(|one, other| one.wall.total_cmp(&other.wall));

            let middle = &costs[costs.len() / 2];

            println!(
                "| {} | {name} | {:.2} s | {:.2} s | {} MB |",
                scene.name,
                middle.wall,
                middle.processor,
                middle.memory / 1024
            );
        }
    }

    let _ = std::fs::remove_dir_all(scratch);
}

fn scenes() -> Vec<Scene> {
    let near = Line {
        round_trip: Duration::ZERO,
        by_second: None,
    };
    let far = Line {
        round_trip: Duration::from_millis(20),
        ..near
    };
    let farther = Line {
        round_trip: Duration::from_millis(150),
        by_second: Some(20_000_000),
    };
    let slow = Line {
        by_second: Some(250_000),
        ..near
    };
    let quick = Line {
        by_second: Some(20_000_000),
        ..near
    };
    let small = |line: Line, count: u64| {
        let server = serve(line);
        let links = (0..count)
            .map(|number| {
                vec![format!(
                    "http://{server}/{}/{number}.bin",
                    2000 + number * 13
                )]
            })
            .collect();
        let size = (0..count).map(|number| 2000 + number * 13).sum();

        (links, size)
    };

    let (near_small, near_size) = small(near, 3000);
    let (far_small, far_size) = small(far, 600);
    let one = |line: Line, size: u64| vec![vec![format!("http://{}/{size}/one.bin", serve(line))]];

    vec![
        Scene {
            name: "3000 small files, 8 at once",
            links: near_small,
            size: near_size,
            at_once: 8,
            by_server: 4,
        },
        Scene {
            name: "600 small files at 20 ms, 8 at once",
            links: far_small,
            size: far_size,
            at_once: 8,
            by_server: 4,
        },
        Scene {
            name: "one file of 1 GB, 4 connections",
            links: one(near, 1_000_000_000),
            size: 1_000_000_000,
            at_once: 1,
            by_server: 4,
        },
        Scene {
            name: "one file of 200 MB at 150 ms and 20 MB/s by connection, 4 connections",
            links: one(farther, 200_000_000),
            size: 200_000_000,
            at_once: 1,
            by_server: 4,
        },
        Scene {
            name: "one file of 100 MB from a mirror of 20 MB/s and one of 0.25 MB/s by connection",
            links: vec![vec![
                format!("http://{}/100000000/one.bin", serve(slow)),
                format!("http://{}/100000000/one.bin", serve(quick)),
            ]],
            size: 100_000_000,
            at_once: 1,
            by_server: 4,
        },
    ]
}

fn ours(own: &Path, scene: &Scene, scratch: &Path) -> Command {
    let mut command = Command::new(own);

    command
        .arg("-d")
        .arg(scratch.join("got"))
        .args(["-j", &scene.at_once.to_string()])
        .args(["-x", &scene.by_server.to_string()]);

    match &scene.links[..] {
        [mirrors] => {
            let urls: String = mirrors
                .iter()
                .map(|link| format!("<url>{link}</url>"))
                .collect();
            let path = scratch.join("one.meta4");

            std::fs::write(
                &path,
                format!("<metalink><file name=\"one.bin\">{urls}</file></metalink>"),
            )
            .expect("a metalink");
            command.arg(path);
        }

        links => {
            command.arg("-i").arg(list(links, scratch));
        }
    }

    command
}

fn theirs(scene: &Scene, scratch: &Path) -> Command {
    let mut command = Command::new("aria2c");
    let by_server = scene.by_server.to_string();
    let split = scene.by_server as usize * scene.links[0].len();

    command
        .args(["--no-conf", "-q", "--file-allocation=none", "-k", "1M"])
        .arg("-d")
        .arg(scratch.join("got"))
        .args(["-j", &scene.at_once.to_string()])
        .args(["-x", &by_server, "-s", &split.to_string()])
        .arg("-i")
        .arg(list(&scene.links, scratch));
    command
}

fn list(links: &[Vec<String>], scratch: &Path) -> PathBuf {
    let path = scratch.join("links");
    let text: String = links
        .iter()
        .map(|mirrors| format!("{}\n", mirrors.join("\t")))
        .collect();

    std::fs::write(&path, text).expect("a list");
    path
}

fn cost_of(mut command: Command) -> Cost {
    let began = Instant::now();
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the program");

    let about = PathBuf::from(format!("/proc/{}", child.id()));
    let mut memory = 0;

    let (wall, processor) = loop {
        let stat = std::fs::read_to_string(about.join("stat")).unwrap_or_default();
        let fields: Vec<&str> = stat
            .rsplit_once(") ")
            .map(|(_, rest)| rest.split(' ').collect())
            .unwrap_or_default();

        if fields.first() == Some(&"Z") {
            let wall = began.elapsed().as_secs_f64();
            let ticks = |place: usize| fields[place].parse::<f64>().unwrap_or_default();
            let processor = (ticks(11) + ticks(12)) / 100.0;

            break (wall, processor);
        }

        let status = std::fs::read_to_string(about.join("status")).unwrap_or_default();

        memory = status
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:"))
            .and_then(|text| text.trim().trim_end_matches(" kB").parse::<u64>().ok())
            .unwrap_or(0)
            .max(memory);
        std::thread::sleep(Duration::from_millis(3));
    };

    assert!(child.wait().expect("an end").success());

    Cost {
        wall,
        processor,
        memory,
    }
}

fn loaded(folder: &Path) -> u64 {
    std::fs::read_dir(folder)
        .expect("the folder")
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .map(|metadata| metadata.len())
        .sum()
}

fn serve(line: Line) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");

    LazyLock::force(&BYTES);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = converse(stream, line);
            });
        }
    });

    address
}

fn converse(mut stream: TcpStream, line: Line) -> std::io::Result<()> {
    let mut room = Vec::new();
    let mut read = [0; 4096];
    let mut wait = line.round_trip * 2;
    let tag = Arc::new("\"measured\"");

    stream.set_nodelay(true)?;

    loop {
        while !room.ends_with(b"\r\n\r\n") {
            let length = stream.read(&mut read)?;

            if length == 0 {
                return Ok(());
            }

            room.extend_from_slice(&read[..length]);
        }

        let text = String::from_utf8_lossy(&room).to_ascii_lowercase();
        let size: u64 = text
            .split('/')
            .nth(1)
            .and_then(|size| size.parse().ok())
            .unwrap_or(0);

        let range = text
            .lines()
            .find_map(|line| line.strip_prefix("range: bytes="))
            .and_then(|range| range.split_once('-'))
            .map(|(start, last)| {
                (
                    start.parse().unwrap_or(0),
                    last.trim().parse::<u64>().map_or(size, |last| last + 1),
                )
            });
        let (start, end) = range.unwrap_or((0, size));

        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: {tag}\r\n",
            if range.is_some() {
                "206 Partial Content"
            } else {
                "200 OK"
            },
            end - start
        );

        if range.is_some() {
            head.push_str(&format!(
                "Content-Range: bytes {start}-{}/{size}\r\n",
                end - 1
            ));
        }

        head.push_str("\r\n");
        room.clear();
        std::thread::sleep(wait);
        wait = line.round_trip;
        send(&mut stream, head, start, end, line.by_second)?;
    }
}

fn send(
    stream: &mut TcpStream,
    head: String,
    start: u64,
    end: u64,
    by_second: Option<u64>,
) -> std::io::Result<()> {
    let most = by_second.map_or(PATTERN as u64, |rate| (rate / 50).min(PATTERN as u64));
    let began = Instant::now();
    let mut at = start;
    let mut head = Some(head.into_bytes());

    while at < end || head.is_some() {
        let from = (at % PATTERN as u64) as usize;
        let length = (end - at).min(most) as usize;

        let bytes = &BYTES[from..from + length];

        match head.take() {
            Some(mut head) if length < 64 * 1024 => {
                head.extend_from_slice(bytes);
                stream.write_all(&head)?;
            }

            Some(head) => {
                stream.write_all(&head)?;
                stream.write_all(bytes)?;
            }

            None => stream.write_all(bytes)?,
        }

        at += length as u64;

        if let Some(rate) = by_second {
            let due = Duration::from_secs_f64((at - start) as f64 / rate as f64);

            std::thread::sleep(due.saturating_sub(began.elapsed()));
        }
    }

    Ok(())
}
