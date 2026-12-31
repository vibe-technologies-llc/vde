use std::{
    env, fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use rustix::time::{ClockId, clock_gettime};
use vde_coding::{
    Coder, Nv12, Result, coded_side,
    stand_in::{self, Picture, Scene},
};
use vde_core::Size;

const PICTURES: u32 = 120;
const A_SECOND: u32 = 60;

fn main() -> Result<()> {
    let mut words = env::args().skip(1);

    let threads = words
        .next()
        .and_then(|word| word.parse().ok())
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, Into::into));
    let kept = words.next().map(PathBuf::from);

    println!("{threads} threads, {A_SECOND} pictures a second");

    for [width, height] in [[1920, 1080], [1366, 768]] {
        for scene in Scene::ALL {
            let size = Size { width, height };
            let pictures: Vec<Picture> = (0..PICTURES)
                .map(|at| stand_in::desktop(size, scene, at))
                .collect();

            measured(size, scene, threads, &pictures, kept.as_deref())?;
        }
    }

    Ok(())
}

fn measured(
    size: Size,
    scene: Scene,
    threads: usize,
    pictures: &[Picture],
    kept: Option<&Path>,
) -> Result<()> {
    let mut coder = Coder::new(size, A_SECOND, threads)?;

    let mut stream = coder.head().to_vec();
    let mut took = Vec::new();
    let mut squares = 0;
    let mut spent = Duration::ZERO;
    let mut first = 0;

    for (at, picture) in pictures.iter().enumerate() {
        let (began, processor) = (Instant::now(), processor_time());
        let coded = coder.code(
            Nv12 {
                luma: &picture.luma,
                chroma: &picture.chroma,
            },
            Duration::from_secs(1) / A_SECOND,
            false,
        )?;

        if at == 0 {
            first = coded.len();
        } else {
            took.push(began.elapsed());
            spent += processor_time().saturating_sub(processor);
        }

        stream.extend(coded);

        let across = coded_side(size.width) as usize;

        squares += picture
            .luma
            .chunks_exact(across)
            .zip(coder.reconstructed().y.chunks_exact(across))
            .take(size.height as usize)
            .flat_map(|(shown, made)| shown.iter().zip(made).take(size.width as usize))
            .map(|(shown, made)| u64::from(shown.abs_diff(*made)).pow(2))
            .sum::<u64>();
    }

    took.sort_unstable();

    let count = took.len() as u32;
    let mean = took.iter().sum::<Duration>() / count;
    let cores = spent.as_secs_f64() / f64::from(count) * f64::from(A_SECOND);
    let mega_bits =
        (stream.len() - first) as f64 * 8.0 * f64::from(A_SECOND) / f64::from(count) / 1_000_000.0;
    let pixels = f64::from(size.width * size.height) * f64::from(PICTURES);
    let close = 10.0 * (255.0 * 255.0 * pixels / squares.max(1) as f64).log10();

    println!(
        "{}x{} {scene:?}: {:.1} ms a picture, {:.1} ms at the 95th of a hundred, {cores:.2} cores, \
         {mega_bits:.2} Mbit/s, {} kB first, {close:.1} dB",
        size.width,
        size.height,
        mean.as_secs_f64() * 1000.0,
        took[took.len() * 95 / 100].as_secs_f64() * 1000.0,
        first / 1000,
    );

    if let Some(folder) = kept {
        let path = folder.join(format!("{}x{}-{scene:?}.h264", size.width, size.height));

        if let Err(error) = fs::write(&path, &stream) {
            eprintln!("{} is not kept: {error}", path.display());
        }
    }

    Ok(())
}

fn processor_time() -> Duration {
    let spent = clock_gettime(ClockId::ProcessCPUTime);

    Duration::new(spent.tv_sec.unsigned_abs(), spent.tv_nsec as u32)
}
