use std::{io::Write, net::Shutdown, os::unix::net::UnixStream, time::Duration};

use serde_json::json;

use crate::{
    client::{Client, encoded},
    error::{About, Error, Garbled},
    http::Answer,
    json::Fields,
    limits,
    listening::{Listening, Told},
    logs::{Demux, Said},
};

const ROOM: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub rows: u16,
    pub columns: u16,
}

#[derive(Clone, Debug)]
enum Of {
    Command(String),
    Container(String),
}

#[derive(Debug)]
pub struct Typing {
    stream: UnixStream,
    client: Client,
    of: Of,
}

pub struct Session {
    answer: Answer,
    demux: Option<Demux>,
    client: Client,
    of: Of,
}

impl Typing {
    pub fn types(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.stream.write_all(bytes).map_err(Error::from_io)
    }

    pub fn ends(&self) -> Result<(), Error> {
        self.stream
            .shutdown(Shutdown::Write)
            .map_err(Error::from_io)
    }

    pub fn resize(&self, terminal: Terminal) -> Result<(), Error> {
        let (path, about) = match &self.of {
            Of::Command(id) => (format!("/exec/{}", encoded(id)), About::Session),
            Of::Container(name) => (
                format!("/containers/{}", encoded(name)),
                About::Container(name.clone()),
            ),
        };
        let path = format!("{path}/resize?h={}&w={}", terminal.rows, terminal.columns);

        self.client
            .done("POST", &path, self.client.patience().answer, &about)?;

        Ok(())
    }

    pub fn exit_code(&self) -> Result<Option<i64>, Error> {
        match &self.of {
            Of::Command(id) => self.client.exit_code(id),

            Of::Container(name) => {
                let told = self.client.inspected(name)?;
                let state = told.at("State");

                Ok((state.flag("Running") == Some(false))
                    .then(|| state.signed("ExitCode"))
                    .flatten())
            }
        }
    }
}

impl Session {
    pub fn typing(&self) -> Result<Typing, Error> {
        Ok(Typing {
            stream: self.answer.line.stream().try_clone().map_err(Error::Io)?,
            client: self.client.clone(),
            of: self.of.clone(),
        })
    }

    fn pump(mut self, mut heard: impl FnMut(Said, &[u8]) -> bool) -> Result<(), Error> {
        let mut room = [0; ROOM];

        loop {
            let read = self.answer.read(&mut room)?;

            if read == 0 {
                break;
            }

            let going = match &mut self.demux {
                Some(demux) => demux.push(&room[..read], |said, bytes, _| heard(said, bytes))?,
                None => heard(Said::Out, &room[..read]),
            };

            if !going {
                return Ok(());
            }
        }

        match &self.demux {
            Some(demux) if !demux.is_between_frames() => Err(Error::CutOff),
            _ => Ok(()),
        }
    }

    pub(crate) fn collect(mut self, most: usize, patience: Duration) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();

        self.answer.line.within(patience);
        self.pump(|said, bytes| {
            if said == Said::Out {
                out.extend_from_slice(&bytes[..bytes.len().min(most - out.len())]);
            }

            out.len() < most
        })?;

        Ok(out)
    }

    pub fn listen(
        self,
        told: impl FnMut(Told<(Said, Vec<u8>)>) -> bool + Send + 'static,
    ) -> Listening {
        Listening::telling(told, move |ear, tell| {
            if !ear.hold(self.answer.line.stream())? {
                return Ok(());
            }

            self.pump(|said, bytes| tell((said, bytes.to_vec())))
        })
    }
}

impl Client {
    pub fn run_inside(
        &self,
        container: &str,
        command: &[&str],
        terminal: Option<Terminal>,
    ) -> Result<Session, Error> {
        let has_terminal = terminal.is_some();
        let about = About::Container(container.to_owned());

        let told = self.answered(
            "POST",
            &format!("/containers/{}/exec", encoded(container)),
            Some(&json!({
                "AttachStdin": true,
                "AttachStdout": true,
                "AttachStderr": true,
                "Tty": has_terminal,
                "Cmd": command,
            })),
            self.patience().answer,
            &about,
        )?;
        let id = told
            .text("Id")
            .ok_or(Error::NotUnderstood(Garbled::Shape))?;

        let answer = self.upgraded(
            &format!("/exec/{}/start", encoded(&id)),
            Some(&json!({ "Detach": false, "Tty": has_terminal })),
            &about,
        )?;
        let session = Session {
            answer,
            demux: (!has_terminal).then(Demux::default),
            client: self.clone(),
            of: Of::Command(id),
        };

        if let Some(terminal) = terminal {
            let _ = session.typing()?.resize(terminal);
        }

        Ok(session)
    }

    pub fn attach(&self, container: &str) -> Result<Session, Error> {
        let has_terminal = self
            .inspected(container)?
            .at("Config")
            .flag("Tty")
            .unwrap_or(false);
        let path = format!(
            "/containers/{}/attach?stream=true&stdin=true&stdout=true&stderr=true",
            encoded(container)
        );
        let answer = self.upgraded(&path, None, &About::Container(container.to_owned()))?;

        Ok(Session {
            answer,
            demux: (!has_terminal).then(Demux::default),
            client: self.clone(),
            of: Of::Container(container.to_owned()),
        })
    }

    pub(crate) fn exit_code(&self, command: &str) -> Result<Option<i64>, Error> {
        let path = format!("/exec/{}/json", encoded(command));
        let told = self.json(&path, &About::Session)?;

        Ok((told.flag("Running") != Some(true))
            .then(|| told.signed("ExitCode"))
            .flatten())
    }

    pub(crate) fn said_by(
        &self,
        container: &str,
        command: &[&str],
    ) -> Result<(Option<i64>, String), Error> {
        let session = self.run_inside(container, command, None)?;
        let typing = session.typing()?;
        let _ = typing.ends();
        let out = session.collect(limits::TEXT, self.patience().answer)?;

        Ok((
            typing.exit_code()?,
            String::from_utf8_lossy(&out).into_owned(),
        ))
    }
}
