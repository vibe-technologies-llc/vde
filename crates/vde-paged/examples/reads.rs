use std::{
    fs::{self, File},
    io,
    path::PathBuf,
    process::ExitCode,
    sync::mpsc::{Receiver, channel},
    time::Instant,
};

use vde_apart::held;
use vde_paged::{Cut, Document, Job, Numbered, PAGES, Tint, stand_ins::handbook};

const HANDS: u8 = 4;
const WIDE: u32 = 1200;
const TALLEST: f32 = 4000.0;

fn main() -> ExitCode {
    if let Some(done) = vde_apart::pours(&[&PAGES]) {
        return done;
    }

    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    if paths.is_empty() {
        let book = held(&handbook(1000).written());

        return vde_core::outcome("reads", book.and_then(|file| tried("a book", file)));
    }

    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy();

        if let Err(error) = File::open(&path).and_then(|file| tried(&name, file)) {
            println!("{name}: {error}");
        }
    }

    ExitCode::SUCCESS
}

fn tried(name: &str, file: File) -> io::Result<()> {
    const PAGES_DRAWN: usize = 40;

    let (tells, told) = channel();
    let begun = Instant::now();
    let passed = || begun.elapsed().as_secs_f64() * 1000.0;
    let document = Document::opened(file, HANDS, move |said| {
        let _ = tells.send(said);
    });
    let Some(sizes) = sizes_of(name, &told) else {
        return Ok(());
    };
    let opened = passed();

    let step = (sizes.len() / PAGES_DRAWN).max(1);
    let jobs: Vec<Job> = sizes
        .iter()
        .enumerate()
        .step_by(step)
        .take(PAGES_DRAWN)
        .map(|(page, (width, height))| {
            let tall = (height / width * WIDE as f32).clamp(1.0, TALLEST) as u32;

            Job::Draw(Cut {
                page: page as u32,
                whole: (WIDE, tall),
                from: (0, 0),
                size: (WIDE, tall),
                tint: Tint::AsWritten,
            })
        })
        .collect();
    let count = jobs.len();

    document.wants(0, jobs);

    let mut first = None;
    let mut broken = 0;

    for _ in 0..count {
        loop {
            match told.recv().map_err(io::Error::other)? {
                Numbered::Drawn(..) => break,

                Numbered::Broken(_) => {
                    broken += 1;
                    break;
                }

                _ => {}
            }
        }

        first.get_or_insert_with(passed);
    }

    println!(
        "{name}: {} pages opened in {opened:.1} ms, the first drawn after {:.1} ms, {:.1} ms a page, {broken} broken, {}",
        sizes.len(),
        first.unwrap_or_default(),
        (passed() - opened) / count as f64,
        memory_of_the_reader()?,
    );
    Ok(())
}

fn sizes_of(name: &str, told: &Receiver<Numbered>) -> Option<Vec<(f32, f32)>> {
    loop {
        match told.recv().ok()? {
            Numbered::Opened(opened) => return Some(opened.sizes.clone()),

            Numbered::Locked => {
                println!("{name}: asks for a password");
                return None;
            }

            Numbered::Unreadable(why) => {
                println!("{name}: {why}");
                return None;
            }

            _ => {}
        }
    }
}

fn memory_of_the_reader() -> io::Result<String> {
    let mut told = Vec::new();

    for task in fs::read_dir("/proc/self/task")? {
        let children = fs::read_to_string(task?.path().join("children")).unwrap_or_default();

        for child in children.split_whitespace() {
            let status = fs::read_to_string(format!("/proc/{child}/status")).unwrap_or_default();

            told.extend(
                status
                    .lines()
                    .filter(|line| line.starts_with("VmHWM") || line.starts_with("Seccomp:"))
                    .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")),
            );
        }
    }

    Ok(told.join(", "))
}
