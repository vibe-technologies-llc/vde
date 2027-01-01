use std::{
    env,
    io::{self, BufRead, BufReader},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};

use vde_status::{Device, Said};
use vde_toolkit::{
    Crew,
    config::Settings,
    wayland::{
        Knob, Knobs, OpenWindow, Pass, SeenWindow, Sight, Struck, ToCast, what_is_seen,
        windows_seen,
    },
};
use vde_words::common;

use crate::Message;

const STAYS: &str = "--stays";
const WAITS: Duration = Duration::from_millis(400);
const BETWEEN: Duration = Duration::from_millis(60);

#[derive(Debug, Default)]
pub struct Turning {
    last: Option<(Knob, Instant)>,
}

impl Turning {
    pub fn turned(&mut self, knob: Knob) {
        self.last = Some((knob, Instant::now()));
    }

    pub fn told_of(&mut self, output: Option<&Device>, input: Option<&Device>) -> Option<Said> {
        const PATIENCE: Duration = Duration::from_millis(800);

        let (knob, _) = self.last.filter(|(_, at)| at.elapsed() < PATIENCE)?;

        match knob {
            Knob::Louder | Knob::Quieter | Knob::Silent => output.map(said_of_the_sound),
            Knob::Microphone => input.map(said_of_the_microphone),
            _ => None,
        }
    }
}

pub fn watch(crew: Crew<Message>) {
    let (says, heard) = channel();
    let of_the_rest = crew.clone();

    thread::spawn(move || {
        let Ok(mut knobs) = Knobs::watched() else {
            return;
        };

        while let Ok(turned) = knobs.wait() {
            for turned in turned {
                match turned {
                    Struck::Knob { knob, is_pressed } => {
                        if says.send((knob, is_pressed)).is_err() {
                            return;
                        }
                    }

                    Struck::Begin { command } => {
                        of_the_rest.tell_the_first(Message::Run(command));
                    }

                    Struck::Button { place, screen } => {
                        of_the_rest.tell_the_one_on(&screen, Message::Strike(place));
                    }
                }
            }
        }
    });
    thread::spawn(move || repeat(&heard, |knob| crew.tell_the_first(Message::Knob(knob))));
}

pub fn take_a_picture(what: &'static str) {
    thread::spawn(move || {
        let waits = Settings::load().unwrap_or_default().pictures.delay > 0;
        let is_stopped = waits && !shoot(["wait".to_owned()], None);

        if !is_stopped {
            shoot_what_is_seen(what);
        }
    });
}

pub fn take_a_picture_of(window: &OpenWindow) {
    let identifier = window.identifier.clone();

    thread::spawn(move || {
        let pass = Pass::for_these(&[ToCast::Window(identifier.clone())])
            .inspect_err(|error| eprintln!("vde-panel: nothing is let in to a window: {error}"))
            .ok();

        shoot(
            ["of".to_owned(), identifier, STAYS.to_owned()],
            pass.as_ref(),
        )
    });
}

pub fn film_or_stop() {
    thread::spawn(|| shoot_what_is_seen("film"));
}

fn shoot_what_is_seen(what: &str) {
    let Sight {
        windows,
        screen_in_use,
    } = what_is_seen().unwrap_or_default();
    let on = screen_in_use.map(|screen| ["--on".to_owned(), screen]);
    let seen = windows
        .iter()
        .flat_map(|window| ["--sees".to_owned(), window.to_string()]);

    let arguments = [what, SeenWindow::CAN_BE_ASKED_FOR, STAYS]
        .map(str::to_owned)
        .into_iter()
        .chain(on.into_iter().flatten())
        .chain(seen);

    let pass = Pass::for_everything()
        .inspect_err(|error| eprintln!("vde-panel: nothing is let in to the screens: {error}"))
        .ok();
    let begun = shot(arguments, pass.as_ref())
        .and_then(|mut shot| shot.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn());
    let Ok(mut child) = begun else {
        return;
    };

    if let Some((told, asks)) = child.stdin.take().zip(child.stdout.take()) {
        thread::spawn(move || tell_the_windows_when_asked(asks, told));
    }

    let _ = child.wait();
}

fn tell_the_windows_when_asked(asks: ChildStdout, mut told: ChildStdin) {
    let asked = BufReader::new(asks)
        .lines()
        .map_while(io::Result::ok)
        .filter(|line| line == SeenWindow::ARE_ASKED_FOR);

    for _ in asked {
        if SeenWindow::told(&windows_seen().unwrap_or_default(), &mut told).is_err() {
            return;
        }
    }
}

fn shoot(arguments: impl IntoIterator<Item = String>, pass: Option<&Pass>) -> bool {
    shot(arguments, pass)
        .and_then(|mut shot| shot.spawn()?.wait())
        .is_ok_and(|ended| ended.success())
}

fn shot(arguments: impl IntoIterator<Item = String>, pass: Option<&Pass>) -> io::Result<Command> {
    const SHOT: &str = "vde-shot";

    let mut shot = Command::new(env::current_exe()?.with_file_name(SHOT));

    shot.args(arguments).envs(pass.map(Pass::handed_over));
    Ok(shot)
}

pub fn said_of_the_light(share: f32) -> Said {
    Said {
        icon: "display-brightness",
        text: common::brightness().to_owned(),
        share,
    }
}

fn repeat(heard: &Receiver<(Knob, bool)>, turn: impl Fn(Knob)) {
    let mut held: Option<(Knob, Duration)> = None;

    loop {
        let said = match held {
            Some((_, waits)) => heard.recv_timeout(waits),
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match said {
            Ok((knob, true)) => {
                held = repeats(knob).then_some((knob, WAITS));
                turn(knob);
            }

            Ok((knob, false)) => {
                held.take_if(|(known, _)| *known == knob);
            }

            Err(RecvTimeoutError::Timeout) => {
                if let Some((knob, waits)) = &mut held {
                    *waits = BETWEEN;
                    turn(*knob);
                }
            }

            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

const fn repeats(knob: Knob) -> bool {
    matches!(
        knob,
        Knob::Louder | Knob::Quieter | Knob::Brighter | Knob::Darker
    )
}

fn said_of_the_sound(output: &Device) -> Said {
    let share = if output.is_muted { 0.0 } else { output.share };

    Said {
        icon: match share {
            ..=0.0 => "audio-volume-muted",
            ..0.5 => "audio-volume-low",
            _ => "audio-volume-high",
        },
        text: output.name.clone(),
        share,
    }
}

fn said_of_the_microphone(input: &Device) -> Said {
    Said {
        icon: if input.is_muted {
            "microphone-sensitivity-muted"
        } else {
            "microphone-sensitivity-high"
        },
        text: input.name.clone(),
        share: if input.is_muted { 0.0 } else { input.share },
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc::{RecvTimeoutError, channel},
        thread,
        time::Duration,
    };

    use vde_toolkit::wayland::Knob;

    use super::repeat;

    #[test]
    fn a_knob_that_is_held_goes_on_turning_and_one_that_mutes_does_not() {
        const LONG: Duration = Duration::from_secs(5);
        const A_WHILE: Duration = Duration::from_millis(500);

        let (says, heard) = channel();
        let (turns, turned) = channel();

        thread::spawn(move || {
            repeat(&heard, |knob| {
                let _ = turns.send(knob);
            });
        });

        says.send((Knob::Louder, true)).unwrap();

        for _ in 0..3 {
            assert_eq!(turned.recv_timeout(LONG), Ok(Knob::Louder));
        }

        says.send((Knob::Louder, false)).unwrap();
        says.send((Knob::Silent, true)).unwrap();

        while turned.recv_timeout(LONG) != Ok(Knob::Silent) {}

        assert_eq!(turned.recv_timeout(A_WHILE), Err(RecvTimeoutError::Timeout));
    }
}
