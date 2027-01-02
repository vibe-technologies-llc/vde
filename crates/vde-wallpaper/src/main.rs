mod words;

use std::{
    env,
    path::PathBuf,
    process::ExitCode,
    rc::Rc,
    sync::{
        Arc, OnceLock,
        mpsc::{Sender, channel},
    },
    thread,
};

use parking_lot::Mutex;
use vde_greet::look_of;
use vde_scenery::Scenery;
use vde_toolkit::{App, Desk, Drawn, Element, Place, config::Settings, theme::Accent};

#[derive(Default)]
struct Shown {
    next: u64,
    all: Vec<(u64, Option<String>)>,
}

#[derive(Clone, Default)]
struct Primary {
    shown: Arc<Mutex<Shown>>,
    login_screen: Arc<OnceLock<Sender<Settings>>>,
}

struct Seat {
    primary: Primary,
    who: u64,
}

struct Wallpaper {
    screen: Option<String>,
    seat: Seat,
    scenery: Scenery,
    settings: Settings,
}

#[derive(Clone, Copy, Debug)]
enum Message {
    Ready,
}

impl Primary {
    fn join(&self, screen: Option<String>) -> Seat {
        let mut shown = self.shown.lock();

        let who = shown.next;

        shown.next += 1;
        shown.all.push((who, screen));

        Seat {
            primary: self.clone(),
            who,
        }
    }

    fn tells_the_login_screen(&self, settings: &Settings) {
        let Some(look) = env::var("USER").ok().and_then(|person| look_of(&person)) else {
            return;
        };

        let _ = self
            .login_screen
            .get_or_init(|| told_in_turn(look))
            .send(settings.clone());
    }

    fn owns_the_accent(&self, who: u64, settings: &Settings) -> bool {
        let shown = self.shown.lock();
        let main = settings
            .screens
            .iter()
            .find(|(_, screen)| screen.is_main)
            .map(|(name, _)| name.as_str());

        if let Some(main) = main
            && let Some((owner, _)) = shown
                .all
                .iter()
                .find(|(_, name)| name.as_deref() == Some(main))
        {
            return *owner == who;
        }

        let owner = shown
            .all
            .iter()
            .find(|(_, name)| {
                name.as_deref()
                    .is_none_or(|name| !settings.wallpaper.screens.contains_key(name))
            })
            .or_else(|| shown.all.first())
            .map(|(owner, _)| *owner);

        owner == Some(who)
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.primary
            .shown
            .lock()
            .all
            .retain(|(who, _)| *who != self.who);
    }
}

impl Wallpaper {
    fn on(screen: Option<String>, primary: &Primary) -> Self {
        Self {
            seat: primary.join(screen.clone()),
            screen,
            scenery: Scenery::in_its_own_colours(),
            settings: Settings::default(),
        }
    }

    fn tell_the_accent(&mut self) {
        if !self
            .seat
            .primary
            .owns_the_accent(self.seat.who, &self.settings)
        {
            return;
        }

        let accent = self.scenery.accent();
        let is_ready = accent.is_some() || self.scenery.is_of_the_theme();

        if self.settings.accent != Accent::Wallpaper
            || !is_ready
            || self.settings.wallpaper.accent == accent
        {
            return;
        }

        let done = Settings::change(|settings| settings.wallpaper.accent = accent);

        self.settings.wallpaper.accent = accent;

        if let Err(error) = done {
            eprintln!("vde-wallpaper: its colour is not kept: {error}");
        }
    }
}

impl App for Wallpaper {
    type Message = Message;

    fn title(&self) -> String {
        words::wallpaper().to_owned()
    }

    fn place(&self) -> Place {
        Place::Wallpaper
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let post = desk.post();
        let wall = settings.wallpaper.for_screen(self.screen.as_deref());

        self.settings = settings.clone();
        self.scenery.show(&wall, move || post.send(Message::Ready));
        self.tell_the_accent();
        self.seat.primary.tells_the_login_screen(settings);
    }

    fn view(&self) -> Element<Message> {
        let scenery = self.scenery.clone();

        Element::Drawn(Drawn {
            wide: None,
            tall: 0.0,
            draw: Rc::new(move |screen, on| scenery.draw(screen, on)),
        })
    }

    fn update(&mut self, message: Message, _: &mut Desk<Message>) {
        match message {
            Message::Ready => self.tell_the_accent(),
        }
    }
}

fn told_in_turn(look: PathBuf) -> Sender<Settings> {
    let (wished, heard) = channel::<Settings>();

    thread::spawn(move || {
        let mut told = None;

        while let Ok(settings) = heard.recv() {
            let latest = heard.try_iter().last().unwrap_or(settings);

            if told.as_ref() == Some(&latest) {
                continue;
            }

            if let Err(error) = latest.is_shown_at_the_login(&look) {
                eprintln!("vde-wallpaper: the login screen does not look like this: {error}");
            }

            told = Some(latest);
        }
    });

    wished
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();

    let primary = Primary::default();

    vde_core::outcome(
        "vde-wallpaper",
        vde_toolkit::run_on_each_named_screen(move |screen| Wallpaper::on(screen, &primary)),
    )
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config::{Painted, Screen, ScreenWallpaper, Settings};

    use super::Primary;

    #[test]
    fn only_one_screen_writes_the_wallpaper_accent() {
        let primary = Primary::default();
        let first = primary.join(Some("DP-1".to_owned()));
        let second = primary.join(Some("HDMI-A-1".to_owned()));
        let mut settings = Settings::default();

        assert!(primary.owns_the_accent(first.who, &settings));
        assert!(!primary.owns_the_accent(second.who, &settings));

        settings.wallpaper.screens.insert(
            "DP-1".to_owned(),
            ScreenWallpaper {
                painted: Some(Painted::Ember),
                ..ScreenWallpaper::default()
            },
        );

        assert!(!primary.owns_the_accent(first.who, &settings));
        assert!(primary.owns_the_accent(second.who, &settings));

        settings.screens.insert(
            "DP-1".to_owned(),
            Screen {
                is_main: true,
                ..Screen::default()
            },
        );

        assert!(primary.owns_the_accent(first.who, &settings));
        assert!(!primary.owns_the_accent(second.who, &settings));

        drop(first);

        assert!(primary.owns_the_accent(second.who, &settings));
    }
}
