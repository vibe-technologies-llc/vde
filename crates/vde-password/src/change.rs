use std::{
    io::{Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use vde_core::Secret;
use zeroize::Zeroizing;

use crate::error::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Turn {
    Asks { said: Vec<String>, prompt: String },
    Changed { said: Vec<String> },
    Unchanged { said: Vec<String> },
}

#[derive(Clone, Copy, Debug)]
enum Stream {
    Told,
    Warned,
}

#[derive(Debug)]
pub struct Changing {
    child: Child,
    typing: Option<ChildStdin>,
    heard: Receiver<(Stream, Vec<u8>)>,
    patience: Duration,
}

#[derive(Debug, Default)]
struct Lines {
    said: Vec<String>,
    told: Vec<u8>,
    warned: Vec<u8>,
}

impl Changing {
    pub fn begun(mut program: Command) -> Result<Self> {
        const PATIENCE: Duration = Duration::from_secs(60);

        let mut child = program
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| Error::NotStarted { source })?;
        let (says, heard) = channel();

        if let Some(told) = child.stdout.take() {
            is_read(told, Stream::Told, says.clone());
        }

        if let Some(warned) = child.stderr.take() {
            is_read(warned, Stream::Warned, says);
        }

        Ok(Self {
            typing: child.stdin.take(),
            child,
            heard,
            patience: PATIENCE,
        })
    }

    pub fn answer(&mut self, secret: &Secret) -> Result<Turn> {
        let typed = secret.reveal();

        if typed.contains(['\n', '\0']) {
            return Err(Error::NotOneLine);
        }

        let mut line = Zeroizing::new(Vec::with_capacity(typed.len() + 1));

        line.extend_from_slice(typed.as_bytes());
        line.push(b'\n');

        if let Some(typing) = &mut self.typing {
            let _ = typing.write_all(&line);
        }

        self.turn()
    }

    pub fn turn(&mut self) -> Result<Turn> {
        const QUIET: Duration = Duration::from_millis(300);

        let until = Instant::now() + self.patience;
        let mut lines = Lines::default();

        loop {
            let left = until.saturating_duration_since(Instant::now());
            let is_asking = !lines.warned.is_empty();

            let waits = if is_asking { QUIET.min(left) } else { left };

            match self.heard.recv_timeout(waits) {
                Ok((stream, bytes)) => lines.hear(stream, &bytes),
                Err(RecvTimeoutError::Timeout) if is_asking => return Ok(lines.asks()),
                Err(RecvTimeoutError::Disconnected) => return self.ended(lines, until),

                Err(RecvTimeoutError::Timeout) => {
                    return Err(Error::Silent {
                        waited: self.patience,
                    });
                }
            }
        }
    }

    fn ended(&mut self, lines: Lines, until: Instant) -> Result<Turn> {
        const LOOKS_EVERY: Duration = Duration::from_millis(20);

        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    let said = lines.all();

                    return Ok(if status.success() {
                        Turn::Changed { said }
                    } else {
                        Turn::Unchanged { said }
                    });
                }

                Ok(None) if Instant::now() < until => thread::sleep(LOOKS_EVERY),

                Ok(None) => {
                    return Err(Error::Silent {
                        waited: self.patience,
                    });
                }

                Err(source) => return Err(Error::NotStarted { source }),
            }
        }
    }
}

impl Drop for Changing {
    fn drop(&mut self) {
        const ENDS_WITHIN: Duration = Duration::from_secs(2);
        const LOOKS_EVERY: Duration = Duration::from_millis(20);

        self.typing = None;

        let until = Instant::now() + ENDS_WITHIN;

        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < until {
            thread::sleep(LOOKS_EVERY);
        }

        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Lines {
    fn hear(&mut self, stream: Stream, bytes: &[u8]) {
        let pending = match stream {
            Stream::Told => &mut self.told,
            Stream::Warned => &mut self.warned,
        };

        pending.extend_from_slice(bytes);

        while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending.drain(..=end).collect();

            keep(&mut self.said, &line);
        }
    }

    fn asks(mut self) -> Turn {
        let prompt = readable(&std::mem::take(&mut self.warned));

        Turn::Asks {
            said: self.all(),
            prompt,
        }
    }

    fn all(mut self) -> Vec<String> {
        for pending in [self.told, self.warned] {
            keep(&mut self.said, &pending);
        }

        self.said
    }
}

fn keep(said: &mut Vec<String>, line: &[u8]) {
    const MOST: usize = 6;
    const IS_SEEN_ANYWAY: [&str; 3] = [
        "Changing password for ",
        "passwd: password unchanged",
        "passwd: password updated",
    ];

    let line = readable(line);
    let is_seen_anyway = IS_SEEN_ANYWAY.iter().any(|known| line.starts_with(known));

    if !line.is_empty() && !is_seen_anyway {
        said.push(line);

        if said.len() > MOST {
            said.remove(0);
        }
    }
}

fn readable(line: &[u8]) -> String {
    const LONGEST: usize = 300;

    String::from_utf8_lossy(line)
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .take(LONGEST)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn is_read(from: impl Read + Send + 'static, stream: Stream, says: Sender<(Stream, Vec<u8>)>) {
    const MOST: u64 = 64 * 1024;
    const AT_ONCE: usize = 1024;

    thread::spawn(move || {
        let mut from = from.take(MOST);
        let mut heard = [0; AT_ONCE];

        while let Ok(long @ 1..) = from.read(&mut heard) {
            if says.send((stream, heard[..long].to_vec())).is_err() {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::{process::Command, time::Duration};

    use vde_core::Secret;

    use super::{Changing, Turn};
    use crate::error::Error;

    const AS_PASSWD: &str = r#"
        echo "Changing password for someone."
        printf 'Current password: ' >&2
        read -r old
        [ "$old" = old ] || { echo "passwd: Authentication token manipulation error" >&2; exit 10; }
        printf 'New password: ' >&2
        read -r new
        [ "${#new}" -ge 4 ] || { echo "BAD PASSWORD: it is too short" >&2; exit 10; }
        printf 'Retype new password: ' >&2
        read -r again
        [ "$new" = "$again" ] || { echo "Sorry, passwords do not match." >&2; exit 10; }
        echo "passwd: password updated successfully"
    "#;

    fn begun(script: &str) -> Changing {
        let mut program = Command::new("/bin/sh");

        program.args(["-c", script]);
        Changing::begun(program).unwrap()
    }

    fn asked(turn: &Turn) -> &str {
        match turn {
            Turn::Asks { prompt, .. } => prompt,
            other => panic!("{other:?}"),
        }
    }

    fn said(turn: &Turn) -> &[String] {
        match turn {
            Turn::Asks { said, .. } | Turn::Changed { said } | Turn::Unchanged { said } => said,
        }
    }

    #[test]
    fn each_question_is_passed_on_as_it_is_asked_and_what_is_typed_answers_it() {
        let mut changing = begun(AS_PASSWD);

        let first = changing.turn().unwrap();

        assert_eq!(asked(&first), "Current password:");

        let typed =
            |changing: &mut Changing, typed: &str| changing.answer(&Secret::of(typed)).unwrap();

        assert_eq!(asked(&typed(&mut changing, "old")), "New password:");
        assert_eq!(
            asked(&typed(&mut changing, "new one")),
            "Retype new password:"
        );

        let done = typed(&mut changing, "new one");

        assert_eq!(done, Turn::Changed { said: Vec::new() });
    }

    #[test]
    fn a_password_that_is_refused_stays_and_why_is_told_as_it_was_said() {
        let mut changing = begun(AS_PASSWD);

        changing.turn().unwrap();
        changing.answer(&Secret::of("old")).unwrap();

        let refused = changing.answer(&Secret::of("ab")).unwrap();

        assert!(matches!(refused, Turn::Unchanged { .. }), "{refused:?}");
        assert!(
            said(&refused)
                .iter()
                .any(|line| line == "BAD PASSWORD: it is too short"),
            "{refused:?}"
        );
    }

    #[test]
    fn what_has_more_than_one_line_is_never_typed() {
        let mut changing = begun(AS_PASSWD);

        changing.turn().unwrap();

        for typed in ["old\nnew one", "old\0"] {
            assert!(matches!(
                changing.answer(&Secret::of(typed)),
                Err(Error::NotOneLine)
            ));
        }
    }

    #[test]
    fn a_program_that_says_nothing_is_not_waited_for_without_end() {
        let mut changing = begun("exec sleep 30");

        changing.patience = Duration::from_millis(200);

        assert!(matches!(changing.turn(), Err(Error::Silent { .. })));
    }
}
