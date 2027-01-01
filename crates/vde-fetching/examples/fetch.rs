use std::{
    path::PathBuf,
    process::ExitCode,
    sync::mpsc::channel,
    time::{Duration, Instant},
};

use vde_fetching::{Checksum, Event, Fetcher, Limits, Order, Setup, Source};

struct Wanted {
    folder: PathBuf,
    at_once: u32,
    by_server: u32,
    checksum: Option<Checksum>,
    sources: Vec<Source>,
}

fn main() -> ExitCode {
    let wanted = match read_arguments(std::env::args().skip(1)) {
        Ok(wanted) => wanted,

        Err(why) => {
            eprintln!(
                "{why}\nfetch [-d folder] [-j downloads] [-x connections] [-c checksum] [-i list] link…"
            );

            return ExitCode::from(2);
        }
    };

    match fetch(wanted) {
        Ok(0) => ExitCode::SUCCESS,

        Ok(failed) => {
            eprintln!("{failed} failed");

            ExitCode::FAILURE
        }

        Err(why) => {
            eprintln!("{why}");

            ExitCode::FAILURE
        }
    }
}

fn read_arguments(mut arguments: impl Iterator<Item = String>) -> Result<Wanted, String> {
    let mut wanted = Wanted {
        folder: std::env::current_dir().map_err(|why| why.to_string())?,
        at_once: 3,
        by_server: 4,
        checksum: None,
        sources: Vec::new(),
    };

    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| format!("{argument} needs a value"))
        };

        match argument.as_str() {
            "-d" => wanted.folder = std::path::absolute(value()?).map_err(|why| why.to_string())?,
            "-j" => wanted.at_once = value()?.parse().map_err(|_| "-j needs a number")?,
            "-x" => wanted.by_server = value()?.parse().map_err(|_| "-x needs a number")?,

            "-c" => {
                wanted.checksum = Some(Checksum::read(&value()?).map_err(|why| why.to_string())?);
            }

            "-i" => {
                let list = std::fs::read_to_string(value()?).map_err(|why| why.to_string())?;

                wanted.sources.extend(Source::all_in(&list));
            }

            path if path.ends_with(".torrent") && !path.contains("://") => {
                let bytes = std::fs::read(path).map_err(|why| why.to_string())?;

                wanted
                    .sources
                    .push(Source::torrent(&bytes).map_err(|why| why.to_string())?);
            }

            path if path.ends_with(".meta4") && !path.contains("://") => {
                let bytes = std::fs::read(path).map_err(|why| why.to_string())?;

                wanted
                    .sources
                    .extend(Source::metalink(&bytes).map_err(|why| why.to_string())?);
            }

            link => wanted
                .sources
                .push(Source::read(link).map_err(|why| format!("{link}: {why}"))?),
        }
    }

    if wanted.sources.is_empty() {
        return Err("no link was given".to_owned());
    }

    Ok(wanted)
}

fn fetch(wanted: Wanted) -> Result<usize, String> {
    let state = std::env::temp_dir().join(format!("vde-fetch-{}", std::process::id()));
    let (told, heard) = channel();

    let mut setup = Setup::new(&state, move |event| {
        let _ = told.send(event);
    });

    setup.limits = Limits {
        downloads_at_once: wanted.at_once,
        connections_by_server: wanted.by_server,
        ..Limits::default()
    };

    let fetcher = Fetcher::start(setup).map_err(|why| why.to_string())?;
    let count = wanted.sources.len();
    let (mut ended, mut failed) = (0, 0);
    let mut told_at = Instant::now();

    for source in wanted.sources {
        let mut order = Order::new(source, &wanted.folder);

        order.checksum.clone_from(&wanted.checksum);
        fetcher.add(order).map_err(|why| why.to_string())?;
    }

    while ended < count {
        match heard.recv().map_err(|why| why.to_string())? {
            Event::Finished { path, .. } => {
                ended += 1;

                if count < 20 {
                    println!("{}", path.display());
                }
            }

            Event::Failed { id, reason } => {
                let name = fetcher
                    .snapshot()
                    .get(id)
                    .map(|download| download.name.clone());

                ended += 1;
                failed += 1;
                eprintln!("{}: {reason}", name.unwrap_or_default());
            }

            Event::NeedsSignIn { host, .. } => {
                ended += 1;
                failed += 1;
                eprintln!("{host} needs a sign-in");
            }

            _ => {
                if told_at.elapsed() > Duration::from_secs(1) {
                    told_at = Instant::now();

                    let snapshot = fetcher.snapshot();

                    eprintln!("{ended} of {count}, {:.1} MB/s", snapshot.down as f64 / 1e6);
                }
            }
        }
    }

    fetcher.stop();

    let _ = std::fs::remove_dir_all(state);

    Ok(failed)
}
