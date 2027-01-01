mod finger;
mod login;

use std::{env, io, process::ExitCode};

fn main() -> ExitCode {
    if let Some(read) = vde_work::reads_apart() {
        return read;
    }

    let mut arguments = env::args().skip(1);

    let asked = arguments.next().unwrap_or_default();

    vde_work::answer_in(&arguments.next().unwrap_or_default());

    let served = match asked.as_str() {
        "files" => vde_work::serve(io::stdin(), io::stdout()),
        "shares" => vde_work::serve_shares(io::stdin(), io::stdout()),
        "system" => vde_work::serve_system(io::stdin(), io::stdout()),

        "login" => {
            return vde_core::outcome("vde-helper", login::by_itself(env::args().nth(2)));
        }

        "finger" => {
            let said = env::args().nth(2);

            return vde_core::outcome("vde-helper", finger::for_polkit(said.as_deref()));
        }

        _ => {
            eprintln!(
                "vde-helper: it helps with files, shares, the system, who logs in or a finger"
            );
            return ExitCode::FAILURE;
        }
    };

    vde_core::outcome("vde-helper", served)
}
