use std::fs;

pub(super) fn is_stopped(process: i32) -> bool {
    const STOPPED: [char; 2] = ['T', 't'];

    let stands = fs::read_to_string(format!("/proc/{process}/stat")).unwrap_or_default();

    state_in(&stands).is_some_and(|state| STOPPED.contains(&state)) || is_frozen(process)
}

fn state_in(stands: &str) -> Option<char> {
    stands.rsplit_once(')')?.1.trim_start().chars().next()
}

fn is_frozen(process: i32) -> bool {
    let groups = fs::read_to_string(format!("/proc/{process}/cgroup")).unwrap_or_default();

    groups
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
        .and_then(|group| fs::read_to_string(format!("/sys/fs/cgroup/{group}/cgroup.events")).ok())
        .is_some_and(|events| events.lines().any(|line| line == "frozen 1"))
}

pub fn is_the_computer_busy() -> bool {
    const SHARE_OF_TIME: [(&str, &str, f64); 3] = [
        ("cpu", "some", 70.0),
        ("memory", "full", 20.0),
        ("io", "full", 50.0),
    ];

    SHARE_OF_TIME.iter().any(|(of, who, at_most)| {
        fs::read_to_string(format!("/proc/pressure/{of}"))
            .ok()
            .and_then(|told| pressure_in(&told, who))
            .is_some_and(|share| share > *at_most)
    })
}

fn pressure_in(told: &str, who: &str) -> Option<f64> {
    told.lines()
        .find_map(|line| line.strip_prefix(who))?
        .split_whitespace()
        .find_map(|word| word.strip_prefix("avg10="))?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use std::{process::Command, thread, time::Duration};

    use rustix::process::{Pid, Signal, kill_process};

    use super::{is_stopped, pressure_in, state_in};

    #[test]
    fn a_process_is_stopped_from_when_it_is_paused_until_it_goes_on() {
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();

        let process = child.id().cast_signed();
        let sends = |signal| kill_process(Pid::from_raw(process).unwrap(), signal).unwrap();
        let becomes = |is_wanted: bool| {
            (0..500).any(|_| {
                thread::sleep(Duration::from_millis(2));
                is_stopped(process) == is_wanted
            })
        };

        assert!(!is_stopped(process));

        sends(Signal::STOP);

        let was_stopped = becomes(true);

        sends(Signal::CONT);

        let went_on = becomes(false);

        child.kill().unwrap();
        child.wait().unwrap();

        assert!(was_stopped && went_on);
    }

    #[test]
    fn the_state_of_a_process_is_found_behind_a_name_that_looks_like_one() {
        assert_eq!(state_in("12 (a) T (b) S 1 12"), Some('S'));
        assert_eq!(state_in("12 (sleep) T 1 12"), Some('T'));
        assert_eq!(state_in(""), None);
    }

    #[test]
    fn how_long_others_waited_is_read_from_the_line_of_who_waited() {
        let told = "some avg10=71.25 avg60=3.00 avg300=1.00 total=9\n\
                    full avg10=0.50 avg60=0.00 avg300=0.00 total=1\n";

        assert_eq!(pressure_in(told, "some"), Some(71.25));
        assert_eq!(pressure_in(told, "full"), Some(0.5));
        assert_eq!(pressure_in("", "some"), None);
    }
}
