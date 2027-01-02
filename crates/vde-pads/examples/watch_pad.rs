use std::{env, io, process::ExitCode, thread, time::Duration};

use vde_config::Settings;
use vde_pads::{LiveOptions, LivePad, PadState, discover};

fn main() -> ExitCode {
    let pads = discover();

    if pads.is_empty() {
        println!("no gamepads found");
        return ExitCode::SUCCESS;
    }

    for (index, pad) in pads.iter().enumerate() {
        let battery = pad
            .battery
            .map(|bat| format!("{}% ({:?})", bat.percent, bat.status))
            .unwrap_or_else(|| "none".to_owned());

        println!(
            "[{index}] {} ({:?}, {:?}) id={} node={} access={:?} battery={} companions={}",
            pad.name,
            pad.kind,
            pad.bus,
            pad.id,
            pad.node.display(),
            pad.access,
            battery,
            pad.companions.len(),
        );
    }

    let chosen_index = env::args()
        .nth(1)
        .and_then(|arg| arg.parse::<usize>().ok())
        .unwrap_or(0);
    let Some(pad) = pads.get(chosen_index) else {
        eprintln!("gamepad index {chosen_index} is out of range");
        return ExitCode::FAILURE;
    };

    if !pad.access.is_openable() {
        eprintln!("cannot open {} ({:?})", pad.node.display(), pad.access);
        return ExitCode::FAILURE;
    }

    let settings = Settings::load()
        .ok()
        .and_then(|all| all.gamepads.get(pad.id.as_str()).cloned())
        .unwrap_or_default();

    let live = match LivePad::open(pad, settings, LiveOptions::default(), print_state) {
        Ok(live) => live,

        Err(error) => {
            eprintln!("failed to open {}: {error}", pad.node.display());
            return ExitCode::FAILURE;
        }
    };

    print_state(live.state());

    let mut line = String::new();

    if io::stdin().read_line(&mut line).is_err() {
        loop {
            if live.state().disconnected {
                break;
            }

            thread::sleep(Duration::from_millis(100));
        }
    }

    ExitCode::SUCCESS
}

fn print_state(state: PadState) {
    let buttons: Vec<&'static str> = state.buttons.iter().map(|button| button.key()).collect();

    println!(
        "buttons=[{}] L=({:+.2},{:+.2} raw {:+.2},{:+.2}) R=({:+.2},{:+.2} raw {:+.2},{:+.2}) LT={:.2}(raw {:.2}) RT={:.2}(raw {:.2}) hat=({},{}) disconnected={}",
        buttons.join(","),
        state.left_stick.calibrated.x,
        state.left_stick.calibrated.y,
        state.left_stick.raw.x,
        state.left_stick.raw.y,
        state.right_stick.calibrated.x,
        state.right_stick.calibrated.y,
        state.right_stick.raw.x,
        state.right_stick.raw.y,
        state.left_trigger.calibrated,
        state.left_trigger.raw,
        state.right_trigger.calibrated,
        state.right_trigger.raw,
        state.hat.0,
        state.hat.1,
        state.disconnected,
    );
}
