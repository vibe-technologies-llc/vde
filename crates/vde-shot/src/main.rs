mod asking;
mod bar;
mod board;
mod cover;
mod drawing;
mod editor;
mod error;
mod filmed;
mod kept;
mod loupe;
mod marks;
mod outline;
mod part;
mod placing;
mod screens;
mod signs;
mod straight;
mod taker;
mod things;
mod tools;
mod waiting;
mod words;

use std::{
    collections::BTreeSet,
    env,
    ffi::{OsStr, OsString},
    io::{self, Read},
    os::unix::ffi::OsStrExt,
    path::{self, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
};

use parking_lot::Mutex;
use vde_core::{Picture, Pixels, Rect, address_of, scaled};
use vde_toolkit::{
    config::{Afterwards, Films, Pictures, Settings},
    reached, run_on_each_screen,
    wayland::{Screen, SeenWindow, Taken, ToCast, picture_of},
};
use vde_work::Asked as AskedAlong;

use crate::{
    cover::Cover,
    error::{Error, Result},
    filmed::Filmed,
    kept::Offer,
    part::{Lit, Share, windows_on},
    screens::{Screens, Seen},
    signs::Signs,
    taker::{Answer, Captured, How, Message, Others, Selection, Take, Taker},
    tools::{remember, remember_the_part},
    waiting::{UNTIL_THE_COVER_IS_GONE, waits},
};

const KEEP: &str = "keep";
const HOLD: &str = "hold";
const EDIT: &str = "edit";
const FILMED: &str = "filmed";
const TELL: &str = "--tell";
const SEES: &str = "--sees";
const ON: &str = "--on";
const WAIT: &str = "wait";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wish {
    APart,
    AColour,
    TheScreen,
    TheWindow,
    AFilm,
}

#[derive(Debug)]
struct Asked {
    wish: Wish,
    is_told: bool,
    window: Option<String>,
    seen: Vec<SeenWindow>,
    screen: Option<String>,
    can_ask: bool,
}

struct Shown {
    taken: Taken,
    picture: Picture,
    windows: Vec<Lit>,
}

impl Asked {
    fn by(arguments: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut arguments = arguments.into_iter();
        let mut asked = Self {
            wish: Wish::APart,
            is_told: false,
            window: None,
            seen: Vec::new(),
            screen: None,
            can_ask: false,
        };

        while let Some(said) = arguments.next() {
            match said.as_str() {
                "part" => asked.wish = Wish::APart,
                "colour" => asked.wish = Wish::AColour,
                "screen" => asked.wish = Wish::TheScreen,
                "window" => asked.wish = Wish::TheWindow,
                "film" => asked.wish = Wish::AFilm,
                "of" => asked.window = Some(arguments.next().ok_or(Error::NothingChosen)?),
                TELL => asked.is_told = true,
                ON => asked.screen = arguments.next(),
                SeenWindow::CAN_BE_ASKED_FOR => asked.can_ask = true,
                SEES => asked
                    .seen
                    .extend(arguments.next().and_then(|seen| seen.parse().ok())),
                _ => return Err(Error::UnknownWish { said }),
            }
        }

        Ok(asked)
    }
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-shot", done())
}

fn done() -> Result<()> {
    let mut arguments = env::args_os().skip(1).peekable();

    if arguments.next_if(|said| said == KEEP).is_some() {
        let mut offer = Offer::default();

        while arguments.next_if(|said| offer.hears(said)).is_some() {}

        let path = arguments.next().ok_or(Error::NothingChosen)?;

        return kept::offer(&PathBuf::from(path), offer);
    }

    if arguments.next_if(|said| said == FILMED).is_some() {
        return filmed::offered(arguments);
    }

    if arguments.next_if(|said| said == WAIT).is_some() {
        let delay = Settings::load().unwrap_or_default().pictures.delay;

        return waits(delay).then_some(()).ok_or(Error::Stopped);
    }

    if arguments.next_if(|said| said == HOLD).is_some() {
        return kept::hold();
    }

    if arguments.next_if(|said| said == EDIT).is_some() {
        let said = arguments.next().ok_or(Error::NoFileNamed)?;

        return editor::run(path_said(said));
    }

    if let Some(said) = arguments.next_if(|said| is_a_file(said)) {
        return editor::run(path_said(said));
    }

    let asked = Asked::by(arguments.map(|said| said.to_string_lossy().into_owned()))?;

    if asked.wish == Wish::AFilm && filmed::ends() {
        return Ok(());
    }

    let Settings {
        pictures, films, ..
    } = Settings::load().unwrap_or_default();

    if let Some(identifier) = asked.window {
        let pixels = picture_of(&ToCast::Window(identifier))?.ok_or(Error::NothingTaken)?;

        return keep(&pixels, How::AsUsual, &pictures, asked.is_told);
    }

    let mut pictures_to_take = pictures.clone();
    let mut seen = asked.seen;
    let mut is_a_film = asked.wish == Wish::AFilm;

    let (shown, screens, take) = loop {
        let shown: Vec<Shown> = reached()?
            .pictures_of_the_screens(pictures.shows_the_pointer && asked.wish != Wish::AColour)?
            .into_iter()
            .map(|taken| Shown {
                windows: windows_on(&taken, &seen),
                picture: taken.pixels.clone().into(),
                taken,
            })
            .collect();

        if shown.is_empty() {
            return Err(Error::NothingTaken);
        }

        let screens = laid_out(&shown);

        let take = match asked.wish {
            Wish::AColour => {
                if let Some(colour) = colour_chosen(&shown)? {
                    let [red, green, blue] =
                        colour.map(|part| f64::from(part) / f64::from(u8::MAX));

                    println!("{red} {green} {blue}");
                }

                return Ok(());
            }

            Wish::APart | Wish::AFilm => {
                match part_chosen(&shown, &screens, &pictures_to_take, (is_a_film, films))? {
                    Some(Answer::Take(take)) => Some(take),

                    Some(Answer::Again { delay, films }) => {
                        is_a_film = films;
                        pictures_to_take.delay = delay;

                        if waits(delay) {
                            seen = if asked.can_ask {
                                seen_now()
                            } else {
                                Vec::new()
                            };
                            continue;
                        }

                        None
                    }

                    None => None,
                }
            }

            Wish::TheScreen | Wish::TheWindow => Some(at_once(
                &shown,
                &screens,
                asked.wish,
                asked.screen.as_deref(),
            )),
        };

        break (shown, screens, take);
    };
    let Some(take) = take else {
        return Ok(());
    };

    if matches!(asked.wish, Wish::APart | Wish::AFilm) {
        remember_the_part(&screens, take.area);
    }

    let captured: Vec<&Pixels> = shown.iter().map(|shown| &shown.taken.pixels).collect();

    if let How::Film(films) = take.how {
        let first = screens.picture(take.area, &captured);
        let kept = thread::spawn(move || kept::for_a_program(&first));

        let _ = Settings::change(|settings| settings.films = films);

        thread::sleep(UNTIL_THE_COVER_IS_GONE);

        let seen = kept.join().ok().and_then(Result::ok);

        let what = match take.window {
            Some(window) => Filmed::Window(window),
            None => filmed_part(&screens, take.area)?,
        };

        return filmed::begins(&what, &films, seen.as_deref());
    }

    let pixels = match take.marked {
        Some(marked) => {
            let drawn = marked.pixels();
            let size = screens.size_of(take.area);

            if drawn.size == size {
                drawn
            } else {
                scaled(&drawn, size)
            }
        }

        None => screens.picture(take.area, &captured),
    };

    keep(&pixels, take.how, &pictures, asked.is_told)
}

fn laid_out(shown: &[Shown]) -> Screens {
    let seen: Vec<_> = shown
        .iter()
        .map(|Shown { taken, .. }| Seen {
            name: taken.name.clone(),
            at: taken.area,
            pixels: taken.pixels.size,
        })
        .collect();

    Screens::laid_out(&seen)
}

fn filmed_part(screens: &Screens, area: Rect) -> Result<Filmed> {
    let on_the_main_screen = screens
        .main_of(area)
        .and_then(|main| {
            screens
                .pieces(area)
                .into_iter()
                .find(|piece| piece.screen == main)
        })
        .ok_or(Error::NothingChosen)?;
    let name = screens.get(on_the_main_screen.screen).name.clone();

    Ok(Filmed::Part(name, on_the_main_screen.from))
}

fn seen_now() -> Vec<SeenWindow> {
    println!("{}", SeenWindow::ARE_ASKED_FOR);

    SeenWindow::heard(io::stdin().lock())
}

fn is_a_file(said: &OsStr) -> bool {
    [b"/".as_slice(), b"file:"]
        .iter()
        .any(|start| said.as_bytes().starts_with(start))
}

fn path_said(said: OsString) -> PathBuf {
    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| PathBuf::from(&said));

    path::absolute(&path).unwrap_or(path)
}

fn keep(pixels: &Pixels, how: How, pictures: &Pictures, is_told: bool) -> Result<()> {
    if pixels.bytes.is_empty() {
        return Err(Error::NothingChosen);
    }

    if is_told {
        println!("{}", address_of(&kept::for_a_program(pixels)?));
        return Ok(());
    }

    let (is_saved, is_copied) = match (how, pictures.afterwards) {
        (How::Copy, _) | (How::AsUsual, Afterwards::Copy) => (false, true),
        (How::AsUsual, Afterwards::SaveAndCopy) => (true, true),
        _ => (true, false),
    };

    let path = match how {
        How::SaveAs => {
            let beside = kept::place_for_the_person(pictures)?;
            let chosen = asking::chosen(&asking::beside(&beside), &AskedAlong::default())?;
            let Some(chosen) = chosen else {
                return Ok(());
            };

            kept::saved(pixels, &chosen)?
        }

        _ if is_saved => kept::for_the_person(pixels, pictures)?,
        _ => kept::for_a_program(pixels)?,
    };
    let not_kept = |source| Error::NotKept {
        path: path.clone(),
        source,
    };
    let mut next = Command::new(env::current_exe().map_err(not_kept)?);

    if how == How::Edit || how == How::AsUsual && pictures.afterwards == Afterwards::Edit {
        return next
            .arg(EDIT)
            .arg(&path)
            .envs(vde_toolkit::said_to_a_new_program())
            .stdin(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(not_kept);
    }

    let offer = Offer {
        is_copied,
        is_saved,
        is_told: pictures.is_told,
    };

    if !offer.is_copied && !offer.is_told {
        return Ok(());
    }

    next.arg(KEEP).args(offer.arguments()).arg(&path);
    once_it_is_in(next).map_err(not_kept)
}

fn once_it_is_in(mut keeper: Command) -> io::Result<()> {
    let (mut heard, told) = io::pipe()?;

    keeper.stdin(told).spawn()?;
    drop(keeper);

    let _ = heard.read_exact(&mut [0; 1]);
    Ok(())
}

fn at_once(shown: &[Shown], screens: &Screens, wish: Wish, in_use: Option<&str>) -> Take {
    let active = shown.iter().enumerate().find_map(|(screen, shown)| {
        shown
            .windows
            .iter()
            .find(|window| window.is_active)
            .map(|window| (screen, window.share))
    });
    let (screen, share) = match (active, wish) {
        (Some(active), Wish::TheWindow) => active,

        (active, _) => {
            let names = shown.iter().map(|shown| shown.taken.name.as_str());
            let of_the_window = active.map(|(screen, _)| screen);

            (whole_one(names, in_use, of_the_window), Share::WHOLE)
        }
    };
    let area = screens.area(screen);

    let within = share.of(area.size);

    Take {
        area: Rect::new(
            area.origin.x + within.origin.x,
            area.origin.y + within.origin.y,
            within.size.width,
            within.size.height,
        ),
        window: None,
        marked: None,
        how: How::AsUsual,
    }
}

fn whole_one<'a>(
    mut names: impl Iterator<Item = &'a str>,
    in_use: Option<&str>,
    of_the_window: Option<usize>,
) -> usize {
    in_use
        .and_then(|in_use| names.position(|name| name == in_use))
        .or(of_the_window)
        .unwrap_or_default()
}

fn part_chosen(
    shown: &[Shown],
    screens: &Screens,
    pictures: &Pictures,
    (is_a_film, films): (bool, Films),
) -> Result<Option<Answer>> {
    let pictures = pictures.clone();
    let others = Others::default();
    let known: Vec<_> = shown.iter().map(|shown| shown.taken.screen).collect();
    let windows: Vec<_> = shown.iter().map(|shown| shown.windows.clone()).collect();
    let last = pictures
        .last_part
        .as_ref()
        .and_then(|last| screens.found_again(last));

    let captured = Arc::new(Captured::of(
        screens.clone(),
        shown.iter().map(|shown| shown.picture.clone()).collect(),
        &windows,
    ));
    let selection = Arc::new(Mutex::new(
        Selection::new(&pictures)
            .filming(is_a_film, films)
            .offering_again(last),
    ));

    let signs = Signs::default();
    let programs: BTreeSet<String> = windows
        .iter()
        .flatten()
        .map(|window| window.program.clone())
        .filter(|program| !program.is_empty())
        .collect();
    let told = Arc::clone(&others);

    signs.look_for(programs.into_iter().collect(), move || {
        for (_, cover) in told.lock().iter() {
            cover.send(Message::Paint);
        }
    });

    let (answer, covering) = answered(move |says| {
        run_on_each_screen(move |screen| {
            let place = place_of(screen, known.iter().copied());

            Taker::over(
                (place, Arc::clone(&captured)),
                Arc::clone(&selection),
                &pictures,
                says.clone(),
                Arc::clone(&others),
            )
            .naming(signs.clone())
            .kept_by(remember)
        })
    })?;

    let is_waited_for = match &answer {
        Some(Answer::Again { .. }) => true,
        Some(Answer::Take(take)) => matches!(take.how, How::Film(_)),
        None => false,
    };

    if is_waited_for {
        let _ = covering.join();
    }

    Ok(answer)
}

fn colour_chosen(shown: &[Shown]) -> Result<Option<[u8; 3]>> {
    let covers: Vec<_> = shown
        .iter()
        .map(|shown| (shown.taken.screen, shown.picture.clone()))
        .collect();

    answered(move |says| {
        run_on_each_screen(move |screen| {
            let place = place_of(screen, covers.iter().map(|(known, _)| *known));

            Cover::over(covers[place].1.clone(), says.clone())
        })
    })
    .map(|(colour, _)| colour)
}

fn place_of(screen: Screen, mut known: impl Iterator<Item = Screen>) -> usize {
    known.position(|known| known == screen).unwrap_or_default()
}

fn answered<T: Send + 'static>(
    shows: impl FnOnce(Sender<Option<T>>) -> vde_toolkit::Result<()> + Send + 'static,
) -> Result<(Option<T>, JoinHandle<()>)> {
    let (says, said) = channel();
    let (failed, fails) = channel();

    let shown = thread::spawn(move || {
        if let Err(error) = shows(says) {
            let _ = failed.send(error);
        }
    });

    match said.recv() {
        Ok(answer) => Ok((answer, shown)),
        Err(_) => fails
            .recv()
            .map_or_else(|_| Ok((None, shown)), |error| Err(error.into())),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        process::{self, Command},
    };

    use vde_core::Rect;
    use vde_toolkit::wayland::SeenWindow;

    use super::{Asked, Error, ON, SEES, TELL, Wish, once_it_is_in, whole_one};

    #[test]
    fn the_keeper_is_waited_for_until_it_says_that_it_is_in() {
        let told = env::temp_dir().join(format!("vde-keeper-{}", process::id()));
        let script = format!(
            "sleep 0.2; : > '{}'; echo >&0; exec sleep 1 >/dev/null 2>&1",
            told.display()
        );
        let mut keeper = Command::new("sh");

        keeper.args(["-c", &script]);
        once_it_is_in(keeper).unwrap();

        assert!(told.exists());

        fs::remove_file(told).unwrap();
    }

    #[test]
    fn a_keeper_that_ends_without_a_word_is_not_waited_for() {
        once_it_is_in(Command::new("true")).unwrap();
    }

    #[test]
    fn the_whole_screen_is_the_one_the_pointer_is_on_and_not_the_one_of_the_active_window() {
        let names = || ["DP-1", "DP-2"].into_iter();

        assert_eq!(whole_one(names(), Some("DP-2"), Some(0)), 1);
        assert_eq!(whole_one(names(), Some("DP-3"), Some(1)), 1);
        assert_eq!(whole_one(names(), None, None), 0);
    }

    #[test]
    fn what_is_asked_for_is_read_from_the_command() {
        let window = SeenWindow {
            screen: "DP 1".to_owned(),
            area: Rect::new(1, 2, 3, 4),
            is_active: true,
            program: "org.example.Paint".to_owned(),
            identifier: "vde-3-7".to_owned(),
        };
        let asked = |said: &[&str]| Asked::by(said.iter().map(|said| (*said).to_owned()));

        assert_eq!(asked(&[]).unwrap().wish, Wish::APart);

        let told = asked(&["window", TELL, ON, "DP-2", SEES, &window.to_string()]).unwrap();

        assert!(told.is_told);
        assert!(!told.can_ask);
        assert_eq!(told.screen.as_deref(), Some("DP-2"));
        assert!(asked(&[SeenWindow::CAN_BE_ASKED_FOR]).unwrap().can_ask);
        assert_eq!(told.wish, Wish::TheWindow);
        assert_eq!(told.seen, [window]);
        assert!(matches!(asked(&["moon"]), Err(Error::UnknownWish { .. })));
    }
}
