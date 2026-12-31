use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    let asked = env::args().nth(1).unwrap_or_default();
    let served = match asked.as_str() {
        "files" => vde_work::serve(io::stdin(), io::stdout()),
        "shares" => vde_work::serve_shares(io::stdin(), io::stdout()),
        "system" => vde_work::serve_system(io::stdin(), io::stdout()),

        _ => {
            eprintln!("vde-helper: it helps with files, shares or the system");
            return ExitCode::FAILURE;
        }
    };

    vde_core::outcome("vde-helper", served)
}
