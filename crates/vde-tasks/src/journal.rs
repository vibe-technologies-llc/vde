use std::{
    io::{self, BufRead, BufReader, Read},
    mem,
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;

use crate::services::Whose;

pub const LINES_AT_FIRST: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub at: Option<u64>,
    pub from: Arc<str>,
    pub priority: u8,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NotStarted { why: io::ErrorKind },
    NotRead { why: io::ErrorKind },
    Stopped { code: Option<i32> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    Lines(Vec<Line>),
    Failed(Failure),
}

#[derive(Debug)]
pub struct Following {
    state: Arc<Mutex<State>>,
}

#[derive(Debug)]
enum State {
    Starts,
    Runs(Child),
    IsLeft,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Entry {
    at: Option<u64>,
    priority: Option<u8>,
    identifier: String,
    process: String,
    message: Vec<u8>,
}

impl Following {
    pub fn of(command: Command, tell: impl Fn(Told) -> bool + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State::Starts));
        let shared = Arc::clone(&state);

        thread::spawn(move || follows(command, &shared, &tell));
        Self { state }
    }
}

impl Drop for Following {
    fn drop(&mut self) {
        let state = mem::replace(&mut *self.state.lock(), State::IsLeft);

        if let State::Runs(mut child) = state {
            let _ = child.kill();

            thread::spawn(move || child.wait());
        }
    }
}

impl Entry {
    fn hears(&mut self, name: &[u8], value: Vec<u8>) {
        let number = || std::str::from_utf8(&value).ok()?.parse::<u64>().ok();

        match name {
            b"__REALTIME_TIMESTAMP" => self.at = number(),
            b"PRIORITY" => self.priority = number().and_then(|number| number.try_into().ok()),
            b"SYSLOG_IDENTIFIER" => self.identifier = String::from_utf8_lossy(&value).into_owned(),
            b"_PID" => self.process = String::from_utf8_lossy(&value).into_owned(),
            b"MESSAGE" => self.message = value,
            _ => {}
        }
    }

    fn into_lines(self, lines: &mut Vec<Line>) {
        const USUAL: u8 = 6;

        let from: Arc<str> = match (self.identifier.is_empty(), self.process.is_empty()) {
            (false, false) => format!("{}[{}]", self.identifier, self.process).into(),
            (false, true) => self.identifier.into(),
            _ => Arc::from(""),
        };
        let priority = self.priority.unwrap_or(USUAL);
        let message = String::from_utf8_lossy(&self.message);
        let mut at = self.at;

        for text in message.trim_end_matches('\n').split('\n') {
            lines.push(Line {
                at: at.take(),
                from: Arc::clone(&from),
                priority,
                text: readable(text),
            });
        }
    }
}

pub fn of_a_service(whose: Whose, unit: &str) -> Command {
    if cfg!(test) {
        return Command::new("true");
    }

    let mut command = Command::new("journalctl");

    command
        .arg(match whose {
            Whose::Yours => "--user",
            Whose::TheSystems => "--system",
        })
        .args([
            "--follow",
            "--quiet",
            "--output=export",
            "--output-fields=PRIORITY,SYSLOG_IDENTIFIER,_PID,MESSAGE",
        ])
        .arg(format!("--lines={LINES_AT_FIRST}"))
        .arg(format!("--unit={unit}"));
    command
}

fn follows(mut command: Command, state: &Mutex<State>, tell: &impl Fn(Told) -> bool) {
    let spawned = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,

        Err(error) => {
            tell(Told::Failed(Failure::NotStarted { why: error.kind() }));
            return;
        }
    };

    let out = child.stdout.take();

    {
        let mut state = state.lock();

        if matches!(*state, State::IsLeft) {
            let _ = child.kill();
            let _ = child.wait();

            return;
        }

        *state = State::Runs(child);
    }

    let read = out.map_or(Ok(()), |out| reads(out, tell));

    let State::Runs(mut child) = mem::replace(&mut *state.lock(), State::IsLeft) else {
        return;
    };

    if let Err(error) = read {
        let _ = child.kill();
        let _ = child.wait();

        tell(Told::Failed(Failure::NotRead { why: error.kind() }));
        return;
    }

    match child.wait() {
        Ok(ended) if ended.success() => {}

        ended => {
            let code = ended.ok().and_then(|ended| ended.code());

            tell(Told::Failed(Failure::Stopped { code }));
        }
    }
}

fn reads(out: impl Read, tell: &impl Fn(Told) -> bool) -> io::Result<()> {
    const AT_ONCE: usize = 64 * 1024;
    const GATHERS_FOR: Duration = Duration::from_millis(20);

    let mut from = BufReader::with_capacity(AT_ONCE, out);
    let mut lines = Vec::new();

    while let Some(entry) = entry_of(&mut from)? {
        entry.into_lines(&mut lines);

        let has_another_at_hand = from.buffer().windows(2).any(|two| two == b"\n\n");

        if !has_another_at_hand {
            if !tell(Told::Lines(mem::take(&mut lines))) {
                return Ok(());
            }

            thread::sleep(GATHERS_FOR);
        }
    }

    Ok(())
}

fn entry_of(from: &mut impl BufRead) -> io::Result<Option<Entry>> {
    let mut entry = Entry::default();

    loop {
        let Some(mut name) = line_of(from)? else {
            return Ok(None);
        };

        if name.is_empty() {
            return Ok(Some(entry));
        }

        if let Some(at) = name.iter().position(|byte| *byte == b'=') {
            let value = name.split_off(at + 1);

            name.truncate(at);
            entry.hears(&name, value);
        } else {
            let value = sized_value_of(from)?;

            entry.hears(&name, value);
        }
    }
}

fn line_of(from: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    const LONGEST: usize = 8192;

    let mut line = Vec::new();

    loop {
        let there = from.fill_buf()?;

        if there.is_empty() {
            return Ok(None);
        }

        let end = there.iter().position(|byte| *byte == b'\n');
        let taken = end.unwrap_or(there.len());
        let kept = taken.min(LONGEST - line.len());

        line.extend_from_slice(&there[..kept]);
        from.consume(taken + usize::from(end.is_some()));

        if end.is_some() {
            return Ok(Some(line));
        }
    }
}

fn sized_value_of(from: &mut impl BufRead) -> io::Result<Vec<u8>> {
    const LONGEST: u64 = 8192;

    let mut length = [0; 8];

    from.read_exact(&mut length)?;

    let length = u64::from_le_bytes(length);
    let mut value = Vec::new();

    from.by_ref()
        .take(length.min(LONGEST))
        .read_to_end(&mut value)?;
    io::copy(
        &mut from.by_ref().take(length.saturating_sub(LONGEST)),
        &mut io::sink(),
    )?;
    from.read_exact(&mut [0])?;
    Ok(value)
}

fn readable(text: &str) -> String {
    const LONGEST: usize = 2000;
    const A_TAB: &str = "    ";

    let mut shown = String::new();
    let mut letters = text.chars();
    let mut count = 0;

    while let Some(letter) = letters.next() {
        if count >= LONGEST {
            shown.push('\u{2026}');
            break;
        }

        match letter {
            '\u{1b}' => {
                if letters.next() == Some('[') {
                    letters.find(|letter| ('@'..='~').contains(letter));
                }
            }

            '\t' => {
                shown.push_str(A_TAB);
                count += A_TAB.len();
            }

            letter if letter.is_control() => {}

            letter => {
                shown.push(letter);
                count += 1;
            }
        }
    }

    shown
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        process::Command,
        sync::mpsc::{RecvTimeoutError, channel},
        time::{Duration, Instant},
    };

    use super::{Failure, Following, Line, Told, readable, reads};

    const PATIENCE: Duration = Duration::from_secs(10);

    fn line(at: Option<u64>, from: &str, priority: u8, text: &str) -> Line {
        Line {
            at,
            from: from.into(),
            priority,
            text: text.to_owned(),
        }
    }

    fn read(bytes: &[u8]) -> Vec<Line> {
        let (says, heard) = channel();

        reads(bytes, &|told| says.send(told).is_ok()).unwrap();
        heard
            .try_iter()
            .flat_map(|told| match told {
                Told::Lines(lines) => lines,
                Told::Failed(failure) => panic!("{failure:?}"),
            })
            .collect()
    }

    fn stand_in(script: &str) -> Command {
        let mut command = Command::new("sh");

        command.args(["-c", script]);
        command
    }

    #[test]
    fn entries_of_the_journal_are_read_with_values_that_span_lines_given_by_their_length() {
        let mut told = b"__CURSOR=s=1;i=2\n__REALTIME_TIMESTAMP=1700000000000000\n\
            PRIORITY=6\nSYSLOG_IDENTIFIER=standin\n_PID=41\nMESSAGE=Started = twice\n\n\
            __REALTIME_TIMESTAMP=1700000001000000\nPRIORITY=3\n_PID=41\n\
            SYSLOG_IDENTIFIER=standin\nMESSAGE\n"
            .to_vec();

        told.extend(22_u64.to_le_bytes());
        told.extend(b"first line\nsecond line\n\n");
        told.extend(b"__REALTIME_TIMESTAMP=1700000002000000\nMESSAGE=bare\n\n");

        assert_eq!(
            read(&told),
            [
                line(
                    Some(1_700_000_000_000_000),
                    "standin[41]",
                    6,
                    "Started = twice"
                ),
                line(Some(1_700_000_001_000_000), "standin[41]", 3, "first line"),
                line(None, "standin[41]", 3, "second line"),
                line(Some(1_700_000_002_000_000), "", 6, "bare"),
            ]
        );
    }

    #[test]
    fn what_is_too_long_is_cut_and_what_comes_after_it_is_still_read() {
        let long = "x".repeat(100_000);
        let mut told = format!("MESSAGE={long}\n\nMESSAGE\n").into_bytes();

        told.extend((long.len() as u64).to_le_bytes());
        told.extend(format!("{long}\n\nMESSAGE=after\n\nMESSAGE=cut off").into_bytes());

        let lines = read(&told);
        let lengths: Vec<usize> = lines.iter().map(|line| line.text.chars().count()).collect();

        assert_eq!(lengths, [2001, 2001, 5]);
        assert_eq!(lines[2].text, "after");
    }

    #[test]
    fn colours_and_other_signs_of_a_terminal_are_left_out() {
        assert_eq!(
            readable("\u{1b}[1;31mred\u{1b}[0m\ta\r\u{7}b z\u{17c}"),
            "red    ab z\u{17c}"
        );
    }

    #[test]
    fn a_log_is_followed_as_it_is_written_and_its_reader_ends_once_it_is_left() {
        let pid_at = std::env::temp_dir().join(format!("vde-tasks-follow-{}", std::process::id()));
        let script = format!(
            "echo $$ > '{}'; printf 'MESSAGE=one\\n\\n'; sleep 0.1; printf 'MESSAGE=two\\n\\n'; exec sleep 60",
            pid_at.display()
        );
        let (says, heard) = channel();

        let following = Following::of(stand_in(&script), move |told| says.send(told).is_ok());

        for text in ["one", "two"] {
            assert_eq!(
                heard.recv_timeout(PATIENCE).unwrap(),
                Told::Lines(vec![line(None, "", 6, text)])
            );
        }

        let pid = fs::read_to_string(&pid_at).unwrap().trim().to_owned();

        drop(following);

        assert_eq!(
            heard.recv_timeout(PATIENCE),
            Err(RecvTimeoutError::Disconnected)
        );

        let until = Instant::now() + PATIENCE;

        while fs::metadata(format!("/proc/{pid}")).is_ok() {
            assert!(Instant::now() < until, "the reader is still there");

            std::thread::sleep(Duration::from_millis(5));
        }

        fs::remove_file(pid_at).unwrap();
    }

    #[test]
    fn a_log_that_cannot_be_read_is_told_of() {
        for (command, failure) in [
            (stand_in("exit 3"), Failure::Stopped { code: Some(3) }),
            (
                Command::new("/nowhere/journalctl"),
                Failure::NotStarted {
                    why: std::io::ErrorKind::NotFound,
                },
            ),
        ] {
            let (says, heard) = channel();
            let _following = Following::of(command, move |told| says.send(told).is_ok());

            assert_eq!(heard.recv_timeout(PATIENCE).unwrap(), Told::Failed(failure));
        }
    }
}
