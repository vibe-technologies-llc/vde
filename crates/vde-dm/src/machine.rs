use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::Sender,
    thread,
    time::{Duration, Instant},
};

use vde_greet::Ending;
use vde_password::Person;

use crate::{
    REMEMBERS_AT,
    handing::{Handing, Held},
    looks,
    memory::Memory,
    run::{self, Run, SCREEN},
    seating::{Elsewhere, Event, Machine},
    threshold::{Chosen, Proof, Threshold},
};

const DRAWS_THE_SCREEN: &str = "vde-greeter";
const FRONT_IS_TOLD_AT: &str = "/sys/class/tty/tty0/active";

#[derive(Debug)]
pub struct Computer {
    begins: PathBuf,
    screen: u32,
    threshold: Threshold,
    events: Sender<Event>,
    handed: HashMap<u32, Handing>,
}

impl Computer {
    pub fn new(begins: PathBuf, screen: u32, threshold: Threshold, events: Sender<Event>) -> Self {
        Self {
            begins,
            screen,
            threshold,
            events,
            handed: HashMap::new(),
        }
    }

    pub fn awaits_the_end(&self, console: u32, name: String) {
        let events = self.events.clone();

        thread::spawn(move || {
            if let Err(error) = run::wait_for_the_open(&run::unit_of(console)) {
                tracing::error!(
                    console,
                    error = &error as &dyn std::error::Error,
                    "a session that was open cannot be waited for"
                );
                return;
            }

            let _ = events.send(Event::SessionEnded {
                console,
                ending: Ending {
                    user: name,
                    desktop: String::new(),
                    ended_at_once: false,
                },
            });
        });
    }

    fn hands_the_key(&mut self, console: u32, person: &Person, held: Held) {
        self.handed.remove(&person.number);
        self.handed.insert(
            person.number,
            Handing::begun(person, held, run::unit_of(console)),
        );
    }
}

impl Machine for Computer {
    fn front_console(&self) -> Option<u32> {
        run::front_console(Path::new(FRONT_IS_TOLD_AT))
    }

    fn shows(&mut self, console: u32) -> bool {
        const COMES_WITHIN: Duration = Duration::from_secs(2);
        const LOOKS_EVERY: Duration = Duration::from_millis(20);

        if !run::show_the_console(console) {
            return false;
        }

        let until = Instant::now() + COMES_WITHIN;

        while self.front_console() != Some(console) {
            if Instant::now() >= until {
                tracing::warn!(console, "the console did not come to the front");
                return false;
            }

            thread::sleep(LOOKS_EVERY);
        }

        true
    }

    fn blanks(&mut self, console: u32) {
        run::blank_the_console(console);
    }

    fn elsewhere(&self) -> Vec<Elsewhere> {
        let told = |arguments: &[&str]| {
            Command::new("loginctl")
                .args(arguments)
                .stdin(Stdio::null())
                .output()
                .ok()
                .filter(|told| told.status.success())
                .map(|told| String::from_utf8_lossy(&told.stdout).into_owned())
        };
        let Some(sessions) = told(&["show-seat", "seat0", "--property=Sessions", "--value"]) else {
            return Vec::new();
        };
        let asked: Vec<&str> = [
            "show-session",
            "--property=User",
            "--property=VTNr",
            "--property=Type",
            "--property=Class",
            "--property=State",
            "--",
        ]
        .into_iter()
        .chain(sessions.split_whitespace())
        .collect();

        if sessions.trim().is_empty() {
            return Vec::new();
        }

        told(&asked).map_or_else(Vec::new, |told| seen_in(&told))
    }

    fn begins_the_screen(&mut self, console: u32) {
        let (begins, screen) = (self.begins.clone(), self.screen);
        let (threshold, events) = (self.threshold.clone(), self.events.clone());

        thread::spawn(move || {
            run::end_all_of(screen);
            threshold.awaits_one();

            let memory = Memory::kept_at(PathBuf::from(REMEMBERS_AT));
            let last = memory.names().next();

            looks::have_a_place_each();

            match Run::screen(DRAWS_THE_SCREEN, &begins, last, console).and_then(Run::ended) {
                Ok(status) => tracing::info!(%status, "the login screen ended"),
                Err(error) => tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "the login screen did not begin"
                ),
            }

            let _ = events.send(Event::ScreenEnded {
                chosen: threshold.who_crossed(),
            });
        });
    }

    fn ends_the_screen(&mut self) {
        run::stop(SCREEN);
    }

    fn begins_a_session(&mut self, console: u32, chosen: Chosen) {
        let Chosen {
            person,
            found,
            proof,
        } = chosen;
        let events = self.events.clone();

        let held = match proof {
            Proof::Password { typed, former } => Some(Held {
                password: typed,
                former,
            }),
            Proof::WithoutAPassword | Proof::NotAskedFor => None,
        };
        let is_checked = held.is_some();
        let password = held.as_ref().map(|held| held.password.clone());

        if let Some(held) = held.filter(|_| found.has_our_keyring()) {
            self.hands_the_key(console, &person, held);
        }

        tracing::info!(desktop = found.desktop.id, console, "a session begins");

        thread::spawn(move || {
            const AT_ONCE: Duration = Duration::from_secs(5);

            if let Some(password) = &password {
                run::unlock_the_home(&person, password);
            }

            drop(password);

            let began = Instant::now();

            let ended = Run::session(&person, &found, is_checked, console).and_then(Run::ended);
            let ended_at_once = match ended {
                Ok(status) => {
                    tracing::info!(%status, console, "the session ended");
                    !status.success() && began.elapsed() < AT_ONCE
                }

                Err(error) => {
                    tracing::error!(
                        error = &error as &dyn std::error::Error,
                        "the session did not begin"
                    );
                    true
                }
            };

            let _ = events.send(Event::SessionEnded {
                console,
                ending: Ending {
                    user: person.name.clone(),
                    desktop: found.desktop.name.clone(),
                    ended_at_once,
                },
            });
        });
    }

    fn hands_over(&mut self, console: u32, person: &Person, held: Held) {
        run::unlock_the_home(person, &held.password);
        self.hands_the_key(console, person, held);
    }

    fn forgets_the_key(&mut self, number: u32) {
        self.handed.remove(&number);
    }

    fn waits_before_another_try(&mut self) {
        const BETWEEN: Duration = Duration::from_millis(300);

        thread::sleep(BETWEEN);
    }
}

fn seen_in(told: &str) -> Vec<Elsewhere> {
    told.split("\n\n")
        .filter_map(|session| {
            let said = |name: &str| {
                session.lines().find_map(|line| {
                    line.strip_prefix(name)
                        .and_then(|rest| rest.strip_prefix('='))
                })
            };
            let is_of_a_person = said("Class")?.starts_with("user") && said("State")? != "closing";

            is_of_a_person.then_some(())?;

            Some(Elsewhere {
                number: said("User")?.parse().ok()?,
                console: said("VTNr")?.parse().ok().filter(|console| *console != 0)?,
                is_graphical: matches!(said("Type")?, "wayland" | "x11"),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::seen_in;
    use crate::seating::Elsewhere;

    #[test]
    fn who_sits_on_a_console_is_read_from_logind_and_the_login_screen_does_not_count() {
        let told = "User=1000\nVTNr=8\nType=wayland\nClass=user\nState=active\n\n\
                    User=899\nVTNr=7\nType=wayland\nClass=greeter\nState=online\n\n\
                    User=1001\nVTNr=2\nType=tty\nClass=user\nState=online\n\n\
                    User=1002\nVTNr=9\nType=x11\nClass=user\nState=closing\n\n\
                    User=1003\nVTNr=0\nType=tty\nClass=user\nState=online\n\n\
                    User=1004\nVTNr=10\nType=x11\nClass=user\nState=online\n";

        assert_eq!(
            seen_in(told),
            [
                Elsewhere {
                    number: 1000,
                    console: 8,
                    is_graphical: true
                },
                Elsewhere {
                    number: 1001,
                    console: 2,
                    is_graphical: false
                },
                Elsewhere {
                    number: 1004,
                    console: 10,
                    is_graphical: true
                },
            ]
        );
        assert!(seen_in("").is_empty());
        assert!(seen_in("nothing of the kind").is_empty());
    }
}
