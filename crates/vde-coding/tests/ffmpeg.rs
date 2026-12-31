use std::{env, fs, process::Command, time::Duration};

use vde_coding::{
    Coder, Nv12, coded_side,
    stand_in::{self, Picture, Scene},
};
use vde_core::Size;

const BEAT: Duration = Duration::from_millis(33);

struct Film {
    size: Size,
    coder: Coder,
    stream: Vec<u8>,
    reconstructed: Vec<u8>,
    lengths: Vec<usize>,
}

impl Film {
    fn new(width: i32, height: i32) -> Self {
        let size = Size { width, height };
        let coder = Coder::new(size, 30, 4).unwrap();

        Self {
            size,
            stream: coder.head().to_vec(),
            coder,
            reconstructed: Vec::new(),
            lengths: Vec::new(),
        }
    }

    fn takes(&mut self, picture: &Picture) -> usize {
        let coded = self
            .coder
            .code(
                Nv12 {
                    luma: &picture.luma,
                    chroma: &picture.chroma,
                },
                BEAT,
                false,
            )
            .unwrap();
        let length = coded.len();

        self.stream.extend(coded);
        self.lengths.push(length);
        self.keeps_what_it_made();
        length
    }

    fn keeps_what_it_made(&mut self) {
        let [width, height] = [self.size.width, self.size.height].map(|side| side as usize);
        let across = coded_side(self.size.width) as usize;
        let made = self.coder.reconstructed();

        for (plane, stride, wide, high) in [
            (&made.y, across, width, height),
            (&made.u, across / 2, width / 2, height / 2),
            (&made.v, across / 2, width / 2, height / 2),
        ] {
            for row in plane.chunks_exact(stride).take(high) {
                self.reconstructed.extend(&row[..wide]);
            }
        }
    }

    fn is_read_back_as_it_was_made(&self, name: &str) {
        let path = env::temp_dir().join(format!("vde-coding-{}-{name}.h264", std::process::id()));

        fs::write(&path, &self.stream).unwrap();

        let decoded = Command::new("ffmpeg")
            .args(["-v", "error", "-xerror", "-err_detect", "explode", "-i"])
            .arg(&path)
            .args([
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "yuv420p",
                "-",
            ])
            .output()
            .unwrap();

        fs::remove_file(&path).unwrap();

        assert_eq!(String::from_utf8_lossy(&decoded.stderr), "", "{name}");
        assert!(decoded.status.success(), "{name}");
        assert_eq!(decoded.stdout.len(), self.reconstructed.len(), "{name}");

        let of_a_picture = self.reconstructed.len() / self.lengths.len();

        for (at, (read, made)) in decoded
            .stdout
            .chunks_exact(of_a_picture)
            .zip(self.reconstructed.chunks_exact(of_a_picture))
            .enumerate()
        {
            let first = read.iter().zip(made).position(|(read, made)| read != made);

            assert!(read == made, "{name}: picture {at} drifted at {first:?}");
        }
    }
}

fn noise(width: usize, height: usize, seed: u32) -> Picture {
    let mut state = seed | 1;

    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state.to_le_bytes()[1]
    };

    Picture {
        luma: (0..width * height).map(|_| random()).collect(),
        chroma: (0..width * height / 2).map(|_| random()).collect(),
    }
}

#[test]
#[ignore = "needs ffmpeg"]
fn every_made_up_desktop_is_read_back_bit_for_bit() {
    let size = Size {
        width: 640,
        height: 360,
    };

    for scene in Scene::ALL {
        let mut film = Film::new(size.width, size.height);

        for at in 0..24 {
            film.takes(&stand_in::desktop(size, scene, at));
        }

        film.is_read_back_as_it_was_made(&format!("{scene:?}"));
    }
}

#[test]
#[ignore = "needs ffmpeg"]
fn odd_sizes_are_cut_to_what_was_filmed() {
    for [width, height] in [[2, 2], [16, 16], [18, 34], [130, 66], [1366, 768]] {
        let size = Size { width, height };
        let mut film = Film::new(width, height);

        for at in 0..4 {
            film.takes(&stand_in::desktop(size, Scene::Scrolling, at));
        }

        film.is_read_back_as_it_was_made(&format!("{width}x{height}"));
    }
}

#[test]
#[ignore = "needs ffmpeg"]
fn noise_that_nothing_predicts_and_what_scrolls_by_any_distance_do_not_drift() {
    let (width, height) = (192_usize, 128_usize);

    let mut film = Film::new(width as i32, height as i32);

    for at in 0..40 {
        film.takes(&noise(width, height, at / 2 + 7));
    }

    for [across, down] in [[0, 1], [0, 4], [1, 4], [3, -5], [-40, 2], [0, 96], [17, 23]] {
        film.takes(&stand_in::page(width, height, [0, 0]));
        film.takes(&stand_in::page(width, height, [across, down]));
    }

    let mut faint = stand_in::page(width, height, [0, 0]);

    for at in 0..24 {
        for (place, pixel) in faint.luma.iter_mut().enumerate() {
            *pixel = pixel.saturating_add(u8::from((place + at) % 13 == 0) * 3);
        }

        film.takes(&faint);
    }

    film.is_read_back_as_it_was_made("noise");
}

#[test]
#[ignore = "needs ffmpeg"]
fn a_long_film_begins_anew_every_so_often() {
    const KEY_UNIT: [u8; 5] = [0, 0, 0, 1, 0x65];

    let mut film = Film::new(64, 48);

    for at in 0..610 {
        film.takes(&stand_in::page(64, 48, [0, at / 3]));
    }

    let keys = film
        .stream
        .windows(KEY_UNIT.len())
        .filter(|bytes| *bytes == KEY_UNIT)
        .count();

    assert_eq!(keys, 3);

    film.is_read_back_as_it_was_made("long");
}

#[test]
fn what_stands_still_costs_next_to_nothing_and_a_scroll_little() {
    let size = Size {
        width: 640,
        height: 360,
    };
    let mut still = Film::new(size.width, size.height);

    let first = still.takes(&stand_in::desktop(size, Scene::Still, 0));

    for at in 1..8 {
        assert!(still.takes(&stand_in::desktop(size, Scene::Still, at)) < 64);
    }

    let mut scrolled = Film::new(size.width, size.height);

    scrolled.takes(&stand_in::desktop(size, Scene::Scrolling, 0));

    for at in 1..8 {
        let length = scrolled.takes(&stand_in::desktop(size, Scene::Scrolling, at));

        assert!(length < first / 5, "{length} of {first}");
    }
}

#[test]
fn what_was_coded_stays_near_what_was_shown() {
    let size = Size {
        width: 320,
        height: 180,
    };

    for scene in Scene::ALL {
        let mut film = Film::new(size.width, size.height);

        for at in 0..8 {
            let picture = stand_in::desktop(size, scene, at);

            film.takes(&picture);

            let across = coded_side(size.width) as usize;
            let made = &film.coder.reconstructed().y;
            let squares: u64 = picture
                .luma
                .chunks_exact(across)
                .zip(made.chunks_exact(across))
                .take(size.height as usize)
                .flat_map(|(shown, made)| shown.iter().zip(made).take(size.width as usize))
                .map(|(shown, made)| u64::from(shown.abs_diff(*made)).pow(2))
                .sum();
            let mean = squares as f64 / f64::from(size.width * size.height);
            let close = 10.0 * (255.0 * 255.0 / mean.max(0.01)).log10();

            assert!(close > 36.0, "{scene:?} {at}: {close}");
        }
    }
}

#[test]
fn planes_of_another_size_and_sides_that_are_odd_are_refused() {
    let size = Size {
        width: 64,
        height: 48,
    };
    let mut coder = Coder::new(size, 30, 1).unwrap();
    let short = [0; 8];

    assert!(
        coder
            .code(
                Nv12 {
                    luma: &short,
                    chroma: &short
                },
                BEAT,
                false
            )
            .is_err()
    );

    for [width, height] in [[63, 48], [64, 0], [-2, 4], [9000, 100]] {
        assert!(Coder::new(Size { width, height }, 30, 1).is_err());
    }
}
