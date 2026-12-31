use std::{
    env,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use vde_config::{Large, OnDesktop};
use vde_core::Rect;
use vde_toolkit::{
    Desk, Post, own_name,
    wayland::{self, OpenWindow, open_windows_now, windows_seen},
};

use super::{Asked, things::Now};
use crate::{
    Message,
    error::{Error, Result},
    pages::screens::Known,
    window_picker,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Running {
    pub identifier: String,
    pub program: String,
    pub title: String,
    pub desktop: Option<u32>,
    pub screen: String,
    pub area: Option<Rect>,
}

#[derive(Clone, Debug)]
pub enum Sighting {
    Windows(Vec<Running>),
    Withheld,
}

impl Running {
    pub fn now(&self, screens: &[Known]) -> Now {
        let scale = screens
            .iter()
            .find(|screen| screen.name() == self.screen)
            .map(Known::scale)
            .filter(|scale| *scale > 0.0);
        let logical = |pixels: i32| scale.map(|scale| (f64::from(pixels) / scale).round() as i32);
        let area = self.area.and_then(|area| {
            Some((
                logical(area.origin.x)?,
                logical(area.origin.y)?,
                logical(area.size.width)?,
                logical(area.size.height)?,
            ))
        });
        let large = |side: i32| u16::try_from(side).ok();

        Now {
            desktop: Some(self.desktop.map_or(OnDesktop::All, OnDesktop::One)),
            size: area.and_then(|(.., width, height)| {
                Some(Large {
                    width: large(width)?,
                    height: large(height)?,
                })
            }),
            place: area.map(|(x, y, ..)| (x, y)),
            screen: Some(self.screen.clone()).filter(|screen| !screen.is_empty()),
        }
    }

    fn all(windows: Vec<OpenWindow>) -> Vec<Self> {
        let seen = windows_seen().unwrap_or_else(|error| {
            eprintln!("vde-settings: where the windows are is not known: {error}");
            Vec::new()
        });

        windows
            .into_iter()
            .filter(|window| window.app_id != own_name() && !window.app_id.is_empty())
            .map(|window| {
                let OpenWindow {
                    identifier,
                    title,
                    app_id,
                    screen,
                    desk,
                    ..
                } = window;
                let area = seen
                    .iter()
                    .find(|seen| seen.identifier == identifier)
                    .map(|seen| seen.area);

                Self {
                    identifier,
                    program: app_id,
                    title,
                    desktop: desk,
                    screen,
                    area,
                }
            })
            .collect()
    }
}

pub fn look(post: Post<Message>) {
    thread::spawn(move || post.send(Message::WindowRules(Asked::Looked(sighted()))));
}

pub fn sighting(windows: wayland::Result<Vec<OpenWindow>>) -> Sighting {
    match windows {
        Ok(windows) => Sighting::Windows(Running::all(windows)),
        Err(wayland::Error::NotOffered { .. }) => Sighting::Withheld,

        Err(error) => {
            eprintln!("vde-settings: the open windows are not known: {error}");
            Sighting::Windows(Vec::new())
        }
    }
}

fn sighted() -> Sighting {
    sighting(open_windows_now())
}

pub fn pick(desk: &mut Desk<Message>) {
    const SETTLES: Duration = Duration::from_millis(250);

    let post = desk.post();

    desk.minimize();
    thread::spawn(move || {
        thread::sleep(SETTLES);

        let picked = picked();

        come_back();

        let sighting = sighted();
        let running = match &sighting {
            Sighting::Windows(running) => running.as_slice(),
            Sighting::Withheld => &[],
        };
        let picked = picked
            .map(|identifier| {
                let found = running
                    .iter()
                    .find(|one| Some(&one.identifier) == identifier.as_ref())?;

                Some(Box::new(found.clone()))
            })
            .map_err(|error| error.to_string());

        post.send(Message::WindowRules(Asked::Looked(sighting)));
        post.send(Message::WindowRules(Asked::Picked(picked)));
    });
}

fn picked() -> Result<Option<String>> {
    let started = |source| Error::PickerNotStarted { source };

    let mut picker = Command::new(env::current_exe().map_err(started)?)
        .arg(window_picker::ASKED_BY)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(started)?;

    let held = picker.stdin.take();

    let ended = picker
        .wait_with_output()
        .map_err(|source| Error::PickerNotHeard { source })?;

    drop(held);

    if !ended.status.success() {
        return Err(Error::PickerFailed {
            status: ended.status,
        });
    }

    let said = String::from_utf8_lossy(&ended.stdout);

    Ok(said
        .lines()
        .next()
        .map(str::to_owned)
        .filter(|identifier| !identifier.is_empty()))
}

fn come_back() {
    let own = own_name();

    match open_windows_now() {
        Ok(windows) => {
            if let Some(window) = windows.iter().find(|window| window.app_id == own) {
                window.activate_and_wait();
            }
        }

        Err(error) => eprintln!("vde-settings: its own window is not found: {error}"),
    }
}
