use std::{
    process::{Child, ExitStatus},
    time::Duration,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{Pid, PidfdFlags, pidfd_open},
};

pub fn ended_within(program: &mut Child, patience: Duration) -> Option<ExitStatus> {
    let pidfd = pidfd_open(Pid::from_child(program), PidfdFlags::empty()).ok()?;
    let mut polled = [PollFd::new(&pidfd, PollFlags::IN)];

    poll(&mut polled, Some(&Timespec::try_from(patience).ok()?)).ok()?;
    program.try_wait().ok()?
}

#[cfg(test)]
mod tests {
    use std::{
        process::Command,
        time::{Duration, Instant},
    };

    use super::ended_within;

    #[test]
    fn what_ends_in_time_tells_how_and_what_goes_on_is_left_alone() {
        let mut quick = Command::new("sh").args(["-c", "exit 7"]).spawn().unwrap();
        let mut slow = Command::new("sleep").arg("60").spawn().unwrap();
        let began = Instant::now();

        let ended = ended_within(&mut quick, Duration::from_secs(30));

        assert_eq!(ended.and_then(|status| status.code()), Some(7));
        assert_eq!(ended_within(&mut slow, Duration::from_millis(50)), None);
        assert!(began.elapsed() < Duration::from_secs(30));
        assert!(slow.try_wait().unwrap().is_none());

        slow.kill().unwrap();
        slow.wait().unwrap();
    }
}
