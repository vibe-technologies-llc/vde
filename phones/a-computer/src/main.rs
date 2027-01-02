mod asked;
mod computer;
mod told;
mod wishes;

use std::{
    env,
    error::Error as _,
    io::{self, BufRead as _},
    process::ExitCode,
};

use crate::{
    asked::Asked,
    computer::{Failed, Stand},
    told::{Told, say},
    wishes::Wishes,
};

const USAGE: &str = include_str!("usage.txt");

fn main() -> ExitCode {
    let words: Vec<String> = env::args().skip(1).collect();

    if words.iter().any(|word| word == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    match stands(&words) {
        Ok(()) => ExitCode::SUCCESS,

        Err(failed) => {
            eprintln!("a-computer: {failed}");

            let mut cause = failed.source();

            while let Some(below) = cause {
                eprintln!("  because {below}");
                cause = below.source();
            }

            ExitCode::FAILURE
        }
    }
}

fn stands(words: &[String]) -> Result<(), Failed> {
    let mut stand = Stand::begin(Wishes::read(words)?)?;

    for line in io::stdin().lock().lines() {
        let line = line.map_err(Failed::Stdin)?;

        if line.trim().is_empty() {
            continue;
        }

        match Asked::read(&line) {
            Ok(Asked::Quit) => break,

            Ok(asked) => {
                if let Err(failed) = stand.does(asked) {
                    say(&Told::Failed { why: &failed });
                }
            }

            Err(failed) => say(&Told::Failed { why: &failed }),
        }
    }

    stand.goes_away();
    Ok(())
}
