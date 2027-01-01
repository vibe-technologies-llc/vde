mod compositor;

use std::{
    env, fs,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

use vde_core::{Rgba, Size};
use vde_render::Renderer;

use crate::compositor::{
    Card, Compositor, Handed, IN_MEMORY, ON_THE_CARD, SCREENS, SIDE, SIZE, colour_at, columns,
};

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CodedBy {
    WhatItFinds,
    TheProcessorOnRadv,
}

struct Film {
    child: Child,
    compositor: Compositor,
    folder: PathBuf,
}

struct Told {
    pictures: Vec<Vec<u8>>,
    at: Vec<f64>,
    size: Size,
    said: Vec<String>,
}

impl Film {
    fn begun(cards: [Card; 2], of: &[&str], coded_by: CodedBy) -> Option<Self> {
        static NUMBERED: AtomicU32 = AtomicU32::new(0);

        if Renderer::open(None).is_err() {
            eprintln!("there is no card that shares pictures");
            return None;
        }

        let number = NUMBERED.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-film-{}-{number}", std::process::id()));

        fs::create_dir_all(&folder).unwrap();

        let compositor = Compositor::started(&folder, cards);
        let [kind, what, rest @ ..] = of else {
            panic!("nothing is filmed");
        };

        let mut command = Command::new(env!("CARGO_BIN_EXE_vde-film"));

        if coded_by == CodedBy::TheProcessorOnRadv {
            command.env("RADV_DEBUG", "novideo");
        }

        let child = command
            .args([kind, what])
            .arg(folder.join("film.mp4"))
            .args(rest)
            .env("WAYLAND_DISPLAY", "wayland-0")
            .env("XDG_RUNTIME_DIR", &folder)
            .env_remove("WAYLAND_SOCKET")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        Some(Self {
            child,
            compositor,
            folder,
        })
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&Compositor) -> bool) {
        let began = Instant::now();

        while !is_so(&self.compositor) {
            assert!(began.elapsed() < PATIENCE, "waited in vain for {what}");
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "the film ended before {what}"
            );

            thread::sleep(Duration::from_millis(2));
        }
    }

    fn goes_on(&mut self, screen: usize, way: Handed) {
        const PICTURES: usize = 12;

        let before = count(&self.compositor, screen, way);

        self.until(&format!("more pictures {way:?}"), |compositor| {
            count(compositor, screen, way) >= before + PICTURES
        });
    }

    fn moves_to(&mut self, screen: usize, card: Card, way: Handed) {
        self.compositor.moves_to(screen, card);
        self.goes_on(screen, way);
    }

    fn worked_for(&self) -> Duration {
        const TICK: Duration = Duration::from_millis(10);
        const OF_ITS_OWN: usize = 11;

        let told = fs::read_to_string(format!("/proc/{}/stat", self.child.id())).unwrap();
        let (_, after_its_name) = told.rsplit_once(") ").unwrap();
        let ticks: u32 = after_its_name
            .split(' ')
            .skip(OF_ITS_OWN)
            .take(2)
            .map(|ticks| ticks.parse::<u32>().unwrap())
            .sum();

        TICK * ticks
    }

    fn ends(mut self) -> Told {
        let path = self.folder.join("film.mp4");

        UnixStream::connect(self.folder.join("vde-film-wayland-0")).unwrap();

        let ended = self.child.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&ended.stderr).into_owned();

        assert!(ended.status.success(), "{said}");

        let said = said
            .lines()
            .filter(|line| line.starts_with("vde-film: "))
            .map(str::to_owned)
            .collect();

        let asked = |entries: &str| {
            let told = Command::new("ffprobe")
                .args(["-v", "error", "-select_streams", "v", "-show_entries"])
                .args([entries, "-of", "csv=p=0"])
                .arg(&path)
                .output()
                .unwrap();

            String::from_utf8(told.stdout).unwrap()
        };
        let numbers: Vec<i32> = asked("stream=width,height")
            .trim()
            .split(',')
            .map(|side| side.parse().unwrap())
            .collect();
        let size = Size {
            width: numbers[0],
            height: numbers[1],
        };
        let at = asked("frame=pts_time")
            .split_whitespace()
            .map(|at| at.trim_end_matches(',').parse().unwrap())
            .collect();

        let read = Command::new("ffmpeg")
            .args(["-v", "fatal", "-xerror", "-i"])
            .arg(&path)
            .args([
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-",
            ])
            .output()
            .unwrap();

        assert!(read.status.success());

        let pictures = read
            .stdout
            .chunks_exact((size.width * size.height * 3) as usize)
            .map(<[u8]>::to_vec)
            .collect();

        drop(self.compositor);
        fs::remove_dir_all(&self.folder).unwrap();
        self.folder = PathBuf::new();

        Told {
            pictures,
            at,
            size,
            said,
        }
    }
}

impl Told {
    fn has_no_gap(&self) {
        const LONGEST: f64 = 0.4;

        assert_eq!(self.at.len(), self.pictures.len());

        for two in self.at.windows(2) {
            assert!(two[1] - two[0] < LONGEST, "{two:?} of {:?}", self.at);
        }
    }

    fn is_at(&self, picture: usize, x: i32, y: i32, wanted: Rgba) -> bool {
        const CODED_WITHIN: u8 = 9;

        let at = ((y * self.size.width + x) * 3) as usize;
        let found = &self.pictures[picture][at..at + 3];

        found
            .iter()
            .zip([wanted.red, wanted.green, wanted.blue])
            .all(|(found, wanted)| found.abs_diff(wanted) <= CODED_WITHIN)
    }

    fn way_of(&self, picture: usize, from: i32) -> Handed {
        let middle = SIDE / 2;
        let marked = |colour| self.is_at(picture, from + middle, middle, colour);

        match (marked(ON_THE_CARD), marked(IN_MEMORY)) {
            (true, false) => Handed::OnTheCard,
            (false, true) => Handed::InMemory,
            _ => panic!("picture {picture} shows neither"),
        }
    }

    fn shows_the_screen(&self, picture: usize, from: i32, across: i32, down: i32) {
        for at in 1..across * down {
            let [column, row] = [at % across, at / across];

            let [x, y] = [column, row].map(|along| along * SIDE + SIDE / 2);
            let wanted = colour_at(row * columns() + column);

            assert!(
                self.is_at(picture, from + x, y, wanted),
                "patch {at} of picture {picture}"
            );
        }
    }

    fn ways(&self, from: i32) -> Vec<Handed> {
        let mut ways: Vec<Handed> = (0..self.pictures.len())
            .map(|picture| self.way_of(picture, from))
            .collect();

        ways.dedup();
        ways
    }
}

fn count(compositor: &Compositor, screen: usize, way: Handed) -> usize {
    compositor
        .handed(screen)
        .into_iter()
        .filter(|handed| *handed == way)
        .count()
}

#[test]
#[ignore = "needs a GPU and ffmpeg"]
fn a_film_goes_through_shared_memory_and_back_as_what_is_filmed_goes_from_card_to_card() {
    for coded_by in [CodedBy::WhatItFinds, CodedBy::TheProcessorOnRadv] {
        let Some(mut film) = Film::begun([Card::TheSame; 2], &["screen", SCREENS[0]], coded_by)
        else {
            return;
        };

        film.goes_on(0, Handed::OnTheCard);
        film.moves_to(0, Card::SharesNoLayout, Handed::InMemory);
        film.moves_to(0, Card::TheSame, Handed::OnTheCard);
        film.moves_to(0, Card::NamesNoLayout, Handed::InMemory);
        film.moves_to(0, Card::TheSame, Handed::OnTheCard);

        let told = film.ends();

        told.has_no_gap();

        assert_eq!(told.size, SIZE.even());
        assert!(told.said.is_empty(), "{:?}", told.said);
        assert_eq!(
            told.ways(0),
            [
                Handed::OnTheCard,
                Handed::InMemory,
                Handed::OnTheCard,
                Handed::InMemory,
                Handed::OnTheCard
            ]
        );

        for picture in 0..told.pictures.len() {
            told.shows_the_screen(
                picture,
                0,
                SIZE.width.div_euclid(SIDE),
                SIZE.height.div_euclid(SIDE),
            );
        }
    }
}

#[test]
#[ignore = "needs a GPU and ffmpeg"]
fn a_part_across_screens_is_filmed_with_one_of_them_in_shared_memory_and_either_may_change() {
    let asked = "screens 300x180 --piece DP-1 0 0 150 180 0 0 150 180 \
                 --piece DP-2 0 0 150 180 150 0 150 180";
    let asked: Vec<&str> = asked.split_whitespace().collect();

    let Some(mut film) = Film::begun(
        [Card::TheSame, Card::NamesNoLayout],
        &asked,
        CodedBy::WhatItFinds,
    ) else {
        return;
    };

    film.goes_on(0, Handed::OnTheCard);
    film.goes_on(1, Handed::InMemory);
    film.moves_to(1, Card::TheSame, Handed::OnTheCard);
    film.moves_to(0, Card::SharesNoLayout, Handed::InMemory);

    let told = film.ends();

    told.has_no_gap();

    assert_eq!(told.ways(0), [Handed::OnTheCard, Handed::InMemory]);
    assert_eq!(told.ways(150), [Handed::InMemory, Handed::OnTheCard]);

    for picture in 0..told.pictures.len() {
        for from in [0, 150] {
            told.shows_the_screen(picture, from, 4, 5);
        }
    }
}

#[test]
#[ignore = "needs a GPU and ffmpeg"]
fn a_card_that_names_a_layout_and_refuses_the_memory_gets_shared_memory_and_is_told_of_once() {
    let Some(mut film) = Film::begun(
        [Card::TheSame; 2],
        &["screen", SCREENS[0]],
        CodedBy::WhatItFinds,
    ) else {
        return;
    };

    film.goes_on(0, Handed::OnTheCard);
    film.moves_to(0, Card::TakesNoMemory, Handed::InMemory);

    let refused = count(&film.compositor, 0, Handed::Refused);

    film.moves_to(0, Card::TheSame, Handed::OnTheCard);
    film.moves_to(0, Card::TakesNoMemory, Handed::InMemory);

    let refused_again = count(&film.compositor, 0, Handed::Refused) - refused;
    let told = film.ends();

    told.has_no_gap();

    assert!((2..=3).contains(&refused), "{refused}");
    assert!(refused_again <= 1, "{refused_again}");
    assert!(
        matches!(&told.said[..], [said] if said.contains("refuses the memory")),
        "{:?}",
        told.said
    );
}

#[test]
#[ignore = "needs a GPU and ffmpeg"]
fn a_card_that_gives_no_picture_at_all_is_asked_now_and_then_until_it_does() {
    const FOR: Duration = Duration::from_millis(900);

    let Some(mut film) = Film::begun(
        [Card::TheSame; 2],
        &["screen", SCREENS[0]],
        CodedBy::WhatItFinds,
    ) else {
        return;
    };

    film.goes_on(0, Handed::OnTheCard);
    film.compositor.moves_to(0, Card::TakesNothing);

    let worked_before = film.worked_for();

    thread::sleep(FOR);

    let worked = film.worked_for() - worked_before;
    let refused = count(&film.compositor, 0, Handed::Refused);

    film.moves_to(0, Card::TheSame, Handed::OnTheCard);

    let told = film.ends();

    assert!((2..=8).contains(&refused), "{refused}");
    assert!(worked < FOR / 2, "{worked:?}");
    assert!(told.at.last() > Some(&FOR.as_secs_f64()));
}
