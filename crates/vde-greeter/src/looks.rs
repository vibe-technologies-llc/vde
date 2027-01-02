use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, mpsc::channel},
    thread,
};

use vde_core::Picture;
use vde_greet::{Welcome, look_of};
use vde_password::is_a_name;
use vde_picture::{Cut, made_small_outside};
use vde_programs::{Dress, Icons, Shelf};
use vde_toolkit::config::Settings;

#[derive(Clone, Debug, Default)]
pub struct Looks {
    faces: HashMap<String, Picture>,
    desktops: HashMap<String, Picture>,
}

impl Looks {
    pub fn found(welcome: Welcome, dress: Dress, told: impl FnOnce(Self) + Send + 'static) {
        thread::spawn(move || {
            let mut shelf = Shelf::default();

            let icons = shelf.icons(&dress);
            let faces = welcome
                .people
                .iter()
                .filter_map(|guest| Some((guest.name.clone(), face(guest.picture.as_deref()?)?)))
                .collect();
            let desktops = welcome
                .desktops
                .iter()
                .filter_map(|desktop| Some((desktop.id.clone(), icon_of(&desktop.id, icons)?)))
                .collect();

            told(Self { faces, desktops });
        });
    }

    pub fn face_of(&self, person: &str) -> Option<&Picture> {
        self.faces.get(person)
    }

    pub fn icon_of(&self, desktop: &str) -> Option<&Picture> {
        self.desktops.get(desktop)
    }
}

pub fn worn() -> Arc<dyn Fn(&str) + Send + Sync> {
    let (wished, heard) = channel::<String>();

    thread::spawn(move || {
        while let Ok(person) = heard.recv() {
            let latest = heard.try_iter().last().unwrap_or(person);
            let Some(look) = look_of(&latest).filter(|_| is_a_name(&latest)) else {
                continue;
            };

            if let Err(error) = Settings::wears_the_look_in(&look, false) {
                eprintln!("vde-greeter: it looks as before: {error}");
            }
        }
    });

    Arc::new(move |person| {
        let _ = wished.send(person.to_owned());
    })
}

fn icon_of(desktop: &str, icons: &mut Icons) -> Option<Picture> {
    const SIDE: u32 = 48;
    const CALLED: [(&str, &str); 4] = [
        ("plasma", "kde"),
        ("gnome", "gnome-logo-icon"),
        ("cinnamon", "cinnamon"),
        ("xfce", "xfce4-logo"),
    ];

    let name = desktop.rsplit('/').next().unwrap_or(desktop).to_lowercase();
    let called = CALLED
        .iter()
        .find(|(begins, _)| name.starts_with(begins))
        .map_or(name.as_str(), |(_, icon)| *icon);

    icons.drawn(called, SIDE)
}

fn face(path: &Path) -> Option<Picture> {
    const SIDE: u32 = 256;

    made_small_outside(path, SIDE, Cut::Round)
        .inspect_err(|error| eprintln!("vde-greeter: a picture of a person is not shown: {error}"))
        .ok()
        .map(Into::into)
}
