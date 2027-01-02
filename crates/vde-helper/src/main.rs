mod asked_by_pam;
mod finger;
mod login;
mod network;
mod security_key;
mod tunnel_apps;
mod without_a_password;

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
        "system-security" => vde_work::serve_hardening(io::stdin(), io::stdout()),

        "printing" => vde_work::serve_printing(io::stdin(), io::stdout()),
        "fonts" => vde_work::serve_fonts(io::stdin(), io::stdout()),
        "mice" => vde_work::serve_mice(io::stdin(), io::stdout()),

        "network" => network::told(),
        "network-access" => vde_work::serve_traffic_access(io::stdin(), io::stdout()),
        "tunnel-apps" => tunnel_apps::steered(),
        "tunnel-apps-access" => vde_work::serve_tunnel_apps_access(io::stdin(), io::stdout()),

        "login" => {
            return vde_core::outcome("vde-helper", login::by_itself(env::args().nth(2)));
        }

        "finger" => {
            let said = env::args().nth(2);

            return vde_core::outcome("vde-helper", finger::for_polkit(said.as_deref()));
        }

        "security-key" => {
            let rest: Vec<String> = env::args().skip(2).collect();

            return vde_core::outcome("vde-helper", security_key::changed(&rest));
        }

        "sign-in" => {
            let rest: Vec<String> = env::args().skip(2).collect();

            return vde_core::outcome("vde-helper", without_a_password::signs_in(&rest));
        }

        "polkit-key" => {
            let rest: Vec<String> = env::args().skip(2).collect();

            return vde_core::outcome("vde-helper", without_a_password::answers_polkit(&rest));
        }

        "answers-polkit" => {
            let rest: Vec<String> = env::args().skip(2).collect();

            return match asked_by_pam::answered(&rest) {
                Err(answer) if answer.is_usual() => ExitCode::FAILURE,
                answered => vde_core::outcome("vde-helper", answered),
            };
        }

        _ => {
            eprintln!(
                "vde-helper: it helps with files, shares, the system, system security, \
                 printers, fonts, mice, the network of apps, who logs in and how, \
                 a finger or a security key"
            );
            return ExitCode::FAILURE;
        }
    };

    vde_core::outcome("vde-helper", served)
}
