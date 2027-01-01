use std::{
    env,
    io::{self, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::Arc,
};

use parking_lot::Mutex;

#[derive(Debug, Default)]
struct Asking {
    child: Option<Child>,
    is_stopped: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Asked(Arc<Mutex<Asking>>);

impl Asked {
    pub fn stop(&self) {
        let mut asking = self.0.lock();

        asking.is_stopped = true;

        if let Some(child) = &mut asking.child {
            let _ = child.kill();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.0.lock().is_stopped
    }

    fn begins(&self, program: &mut Command) -> io::Result<Option<(ChildStdin, ChildStdout)>> {
        let mut asking = self.0.lock();

        if asking.is_stopped {
            return Ok(None);
        }

        let mut child = program.spawn()?;

        let pipes = child.stdin.take().zip(child.stdout.take());

        asking.child = Some(child);
        Ok(pipes)
    }
}

pub fn answered_by(
    program: &str,
    arguments: impl IntoIterator<Item = String>,
    told: &[u8],
    asked: &Asked,
) -> io::Result<Option<Vec<u8>>> {
    answered_with(program, arguments, None, told, asked)
}

pub fn answered_with(
    program: &str,
    arguments: impl IntoIterator<Item = String>,
    handed_over: Option<(&str, &str)>,
    told: &[u8],
    asked: &Asked,
) -> io::Result<Option<Vec<u8>>> {
    let program = env::current_exe()?.with_file_name(program);

    answered(
        Command::new(program).args(arguments).envs(handed_over),
        told,
        asked,
    )
}

fn answered(program: &mut Command, told: &[u8], asked: &Asked) -> io::Result<Option<Vec<u8>>> {
    let program = program.stdin(Stdio::piped()).stdout(Stdio::piped());
    let Some((stdin, stdout)) = asked.begins(program)? else {
        return Ok(None);
    };

    let answer = put(stdin, stdout, told);
    let child = asked.0.lock().child.take();
    let is_done = match child {
        Some(mut child) => child.wait()?.success(),
        None => false,
    };

    if asked.is_stopped() {
        Ok(None)
    } else {
        let answer = answer?;

        Ok(is_done.then_some(answer))
    }
}

fn put(mut stdin: ChildStdin, mut stdout: ChildStdout, told: &[u8]) -> io::Result<Vec<u8>> {
    const ROOM_FOR_AN_ANSWER: usize = 4096;

    let mut answer = Vec::with_capacity(ROOM_FOR_AN_ANSWER);

    stdin.write_all(told)?;
    drop(stdin);
    stdout.read_to_end(&mut answer)?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use std::{process::Command, thread, time::Duration};

    use super::{Asked, answered};

    #[test]
    fn a_question_that_was_called_off_before_its_turn_is_never_put() {
        let asked = Asked::default();

        asked.stop();

        assert_eq!(
            answered(&mut Command::new("no-such-program"), b"", &asked).unwrap(),
            None
        );
    }

    #[test]
    fn a_question_that_is_called_off_is_not_answered() {
        let asked = Asked::default();
        let stops = asked.clone();

        assert_eq!(
            answered(&mut Command::new("cat"), b"yes", &Asked::default()).unwrap(),
            Some(b"yes".to_vec())
        );

        thread::spawn(move || {
            while stops.0.lock().child.is_none() {
                thread::sleep(Duration::from_millis(1));
            }

            stops.stop();
        });

        assert_eq!(
            answered(Command::new("sleep").arg("60"), b"", &asked).unwrap(),
            None
        );
    }
}
