mod alone;
mod asking;
mod bar;
mod board;
mod colours;
mod contrast;
mod cover;
mod drawing;
mod editor;
mod error;
mod filmed;
mod hearing;
mod hidden;
mod kept;
mod lately;
mod light;
mod loupe;
mod marks;
mod outline;
mod part;
mod parts;
mod picked;
#[cfg(test)]
mod pictures;
mod placing;
mod pointer;
mod screens;
mod shape;
mod signs;
mod size;
mod steering;
mod straight;
mod taker;
mod things;
mod tools;
mod upload;
mod waiting;
mod words;

use std::{
    collections::{BTreeSet, HashMap},
    env,
    ffi::{OsStr, OsString},
    io::{self, Read},
    os::unix::{ffi::OsStrExt, process::CommandExt},
    panic::resume_unwind,
    path::{self, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
};

use parking_lot::Mutex;
use vde_core::{Picture, Pixels, Point, Rect, address_of, scaled};
use vde_toolkit::{
    config::{Afterwards, Films, Pictures, Settings},
    reached, run_on_each_screen,
    wayland::{
        Pass, PointerApart, Screen, SeenDesk, SeenWindow, Taken, TakenApart, ToCast, picture_of,
        screens_here,
    },
};
use vde_work::Asked as AskedAlong;

use crate::{
    alone::Awaited,
    cover::{Aiming, Cover, Covers, Others as OtherCovers, Picked},
    error::{Error, Result},
    filmed::Filmed,
    hidden::Hidden,
    kept::Offer,
    light::Unclipped,
    part::{Lit, Share, seen_on},
    screens::{Screens, Seen},
    signs::Signs,
    taker::{Answer, Captured, How, Message, Others, Selection, Take, Taker},
    tools::{remember, remember_the_part, remember_the_pointer},
    waiting::{UNTIL_THE_COVER_IS_GONE, waits},
};

const KEEP: &str = "keep";
const HOLD: &str = "hold";
const HOLDS_WORDS: &str = "hold-words";
const EDIT: &str = "edit";
const FILMED: &str = "filmed";
const TELL: &str = "--tell";
const ON: &str = "--on";
const WAIT: &str = "wait";
const UPLOAD: &str = "upload";
const STAYS: &str = "--stays";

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
    seen: SeenDesk,
    screen: Option<String>,
    can_ask: bool,
    stays: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Starter {
    is_told: bool,
    waits_for_all: bool,
}

struct Shown {
    screen: Screen,
    name: String,
    area: Rect,
    picture: Picture,
    pointed: Option<Picture>,
    windows: Vec<Lit>,
}

impl Shown {
    fn seen(&self, has_the_pointer: bool) -> &Picture {
        self.pointed
            .as_ref()
            .filter(|_| has_the_pointer)
            .unwrap_or(&self.picture)
    }
}

impl Asked {
    const fn starter(&self) -> Starter {
        Starter {
            is_told: self.is_told,
            waits_for_all: self.stays,
        }
    }

    fn by(arguments: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut arguments = arguments.into_iter();
        let mut asked = Self {
            wish: Wish::APart,
            is_told: false,
            window: None,
            seen: SeenDesk::default(),
            screen: None,
            can_ask: false,
            stays: false,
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
                STAYS => asked.stays = true,
                ON => asked.screen = arguments.next(),
                SeenWindow::CAN_BE_ASKED_FOR => asked.can_ask = true,
                SeenDesk::SEES => asked
                    .seen
                    .sight
                    .windows
                    .extend(arguments.next().and_then(|window| window.parse().ok())),
                SeenDesk::SHOWS => asked
                    .seen
                    .panels
                    .extend(arguments.next().and_then(|panel| panel.parse().ok())),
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

        return waits(delay, None).then_some(()).ok_or(Error::Stopped);
    }

    if arguments.next_if(|said| said == HOLD).is_some() {
        return kept::hold();
    }

    if arguments.next_if(|said| said == HOLDS_WORDS).is_some() {
        let words = arguments.next().ok_or(Error::NothingChosen)?;

        return kept::hold_the_words(&words.to_string_lossy());
    }

    if arguments.next_if(|said| said == EDIT).is_some() {
        let said = arguments.next().ok_or(Error::NoFileNamed)?;

        return editor::run(path_said(said));
    }

    if arguments.next_if(|said| said == UPLOAD).is_some() {
        let said = arguments.next().ok_or(Error::NoFileNamed)?;

        return upload::run(&path_said(said));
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

    let can_upload = upload::can_be_offered(&pictures);
    let pictures = pictures.with_uploads(can_upload);
    let starter = asked.starter();

    if let Some(identifier) = asked.window {
        let pixels = picture_of(&ToCast::Window(identifier))?.ok_or(Error::NothingTaken)?;

        return keep(&pixels, How::AsUsual, &pictures, starter);
    }

    let mut pictures_to_take = pictures
        .clone()
        .with_uploads(can_upload && !starter.is_told);
    let mut seen = asked.seen;
    let mut is_a_film = asked.wish == Wish::AFilm;
    let is_a_colour = asked.wish == Wish::AColour;

    if is_a_colour && !asked.is_told {
        picked::puts_the_last_one_away();
    }

    let (shown, screens, take) = loop {
        let awaited = is_a_colour.then(|| light::Awaited::of(names_of_the_screens()));
        let shown = all_shown(asked.wish, pictures.shows_the_pointer, &seen)?;
        let light = awaited.map_or_else(Vec::new, light::Awaited::taken);

        if shown.is_empty() {
            return Err(Error::NothingTaken);
        }

        let screens = laid_out(&shown);

        let take = match asked.wish {
            Wish::AColour => {
                let chosen = colour_chosen(&shown, screens, light, &pictures, starter.is_told)?;
                let Some((picked, aiming)) = chosen else {
                    return Ok(());
                };

                if !asked.is_told {
                    let screen = shown[picked.screen].name.clone();

                    return picked::take(picked, screen, aiming, &pictures);
                }

                let [red, green, blue] = picked
                    .colour
                    .near
                    .map(|part| f64::from(part) / f64::from(u8::MAX));

                println!("{red} {green} {blue}");
                return Ok(());
            }

            Wish::APart | Wish::AFilm => {
                match part_chosen(&shown, &screens, &pictures_to_take, (is_a_film, films))? {
                    Some(Answer::Take(take)) => Some(take),

                    Some(Answer::Again {
                        delay,
                        films,
                        has_the_pointer,
                        screen,
                    }) => {
                        is_a_film = films;
                        pictures_to_take.delay = delay;
                        pictures_to_take.shows_the_pointer = has_the_pointer;

                        if waits(delay, Some(screens.get(screen).name.clone())) {
                            seen = if asked.can_ask {
                                seen_now()
                            } else {
                                SeenDesk::default()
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
                pictures.shows_the_pointer,
            )),
        };

        break (shown, screens, take);
    };
    let Some(take) = take else {
        return Ok(());
    };

    if matches!(asked.wish, Wish::APart | Wish::AFilm) {
        remember_the_part(&screens, take.area);

        if take.has_the_pointer != pictures.shows_the_pointer {
            remember_the_pointer(take.has_the_pointer);
        }
    }

    let captured: Vec<_> = shown
        .iter()
        .map(|shown| &**shown.seen(take.has_the_pointer))
        .collect();

    if let How::Film(films) = take.how {
        let first = screens.picture(take.area, &captured);
        let kept = thread::spawn(move || kept::for_a_program(&first));

        let _ = Settings::change(|settings| settings.films = films);

        thread::sleep(UNTIL_THE_COVER_IS_GONE);

        let seen = kept.join().ok().and_then(Result::ok);

        let what = match take.window {
            Some(window) => Filmed::Window(window),
            None => Filmed::part_of(&screens, take.area)?,
        };

        let recordings = Settings::load().unwrap_or_default().captures.recordings;

        return filmed::begins(&what, &films, recordings.as_deref(), seen.as_deref());
    }

    let in_the_frame = || kept::solid_where_anything_is(&screens.picture(take.area, &captured));

    let pixels = match (take.alone, take.marked) {
        (Some(alone), marked) => {
            let drawn = marked.map(|marked| marked.pixels());

            alone.taken(
                take.has_the_pointer,
                drawn.as_ref().map(|drawn| (take.area, drawn)),
            )
        }

        (None, Some(marked)) => {
            let drawn = marked.pixels();
            let size = screens.size_of(take.area);

            let drawn = if drawn.size == size {
                drawn
            } else {
                scaled(&drawn, size)
            };

            if drawn.is_opaque() {
                drawn
            } else {
                pointer::laid_over(&in_the_frame(), &drawn, Point::default())
            }
        }

        (None, None) => in_the_frame(),
    };

    keep(&pixels, take.how, &pictures, starter)
}

fn all_shown(wish: Wish, shows_the_pointer: bool, seen: &SeenDesk) -> Result<Vec<Shown>> {
    let wire = reached()?;
    let awaited = matches!(wish, Wish::APart | Wish::AFilm).then(|| alone::taken_of(seen));
    let taken = if wish == Wish::AColour {
        TakenApart {
            screens: wire.pictures_of_the_screens(false)?,
            pointer: PointerApart::On(Vec::new()),
        }
    } else {
        wire.pictures_and_the_pointer()?
    };

    let (screens, pointed) = match taken.pointer {
        PointerApart::On(pointed) => (taken.screens, pointed),

        PointerApart::NotTold if shows_the_pointer => {
            (wire.pictures_of_the_screens(true)?, Vec::new())
        }

        PointerApart::NotTold => (taken.screens, Vec::new()),
    };

    let pointed_on = |taken: &Taken| {
        pointed
            .iter()
            .find(|pointed| pointed.screen == taken.screen)
    };

    let (pointed, windows) = thread::scope(|scope| {
        let windows = scope.spawn(|| {
            let panels = awaited.as_ref().map_or(&[][..], |_| &seen.panels);
            let mut alone = awaited.map_or_else(HashMap::new, Awaited::taken);

            screens
                .iter()
                .map(|taken| {
                    seen_on(
                        taken,
                        (&seen.sight.windows, panels),
                        &mut alone,
                        pointed_on(taken),
                    )
                })
                .collect::<Vec<_>>()
        });
        let pointed: Vec<Option<Picture>> = screens
            .iter()
            .map(|taken| {
                pointed_on(taken).map(|pointed| {
                    pointer::laid_over(&taken.pixels, &pointed.pixels, pointed.origin).into()
                })
            })
            .collect();

        (pointed, windows.join())
    });
    let windows = windows.unwrap_or_else(|panicked| resume_unwind(panicked));

    Ok(screens
        .into_iter()
        .zip(pointed)
        .zip(windows)
        .map(|((taken, pointed), windows)| Shown {
            screen: taken.screen,
            name: taken.name,
            area: taken.area,
            picture: taken.pixels.into(),
            pointed,
            windows,
        })
        .collect())
}

fn names_of_the_screens() -> Vec<String> {
    screens_here()
        .unwrap_or_default()
        .into_iter()
        .filter(|screen| screen.is_on)
        .map(|screen| screen.name)
        .collect()
}

fn laid_out(shown: &[Shown]) -> Screens {
    let seen: Vec<_> = shown
        .iter()
        .map(|shown| Seen {
            name: shown.name.clone(),
            at: shown.area,
            pixels: shown.picture.size,
        })
        .collect();

    Screens::laid_out(&seen)
}

fn seen_now() -> SeenDesk {
    println!("{}", SeenWindow::ARE_ASKED_FOR);

    SeenDesk::heard(io::stdin().lock())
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

fn keep(pixels: &Pixels, how: How, pictures: &Pictures, starter: Starter) -> Result<()> {
    if pixels.bytes.is_empty() {
        return Err(Error::NothingChosen);
    }

    if starter.is_told {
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
        next.arg(EDIT)
            .arg(&path)
            .envs(vde_toolkit::said_to_a_new_program())
            .stdin(Stdio::null());

        if starter.waits_for_all {
            return Err(not_kept(takes_the_place_of_this(&mut next)));
        }

        return next.spawn().map(drop).map_err(not_kept);
    }

    if how == How::Upload || how == How::AsUsual && pictures.afterwards == Afterwards::Upload {
        next.arg(UPLOAD)
            .arg(&path)
            .envs(vde_toolkit::said_to_a_new_program())
            .stdin(Stdio::null());

        if starter.waits_for_all {
            return Err(not_kept(takes_the_place_of_this(&mut next)));
        }

        return next.spawn().map(drop).map_err(not_kept);
    }

    let offer = Offer {
        is_copied,
        is_saved,
        is_told: pictures.is_told,
        can_be_uploaded: pictures.is_told && pictures.uploads,
    };

    if !offer.is_copied && !offer.is_told {
        return Ok(());
    }

    next.arg(KEEP).args(offer.arguments()).arg(&path);

    if starter.waits_for_all {
        return Err(not_kept(takes_the_place_of_this(&mut next)));
    }

    once_it_is_in(next).map_err(not_kept)
}

fn takes_the_place_of_this(next: &mut Command) -> io::Error {
    next.env_remove(Pass::ENTERED_WITH)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .exec()
}

fn once_it_is_in(mut keeper: Command) -> io::Result<()> {
    let (mut heard, told) = io::pipe()?;

    keeper.stdin(told).spawn()?;
    drop(keeper);

    let _ = heard.read_exact(&mut [0; 1]);
    Ok(())
}

fn at_once(
    shown: &[Shown],
    screens: &Screens,
    wish: Wish,
    in_use: Option<&str>,
    has_the_pointer: bool,
) -> Take {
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
            let names = shown.iter().map(|shown| shown.name.as_str());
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
        alone: None,
        marked: None,
        has_the_pointer,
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
    let known: Vec<_> = shown.iter().map(|shown| shown.screen).collect();
    let windows: Vec<_> = shown.iter().map(|shown| shown.windows.clone()).collect();
    let last = pictures
        .last_part
        .as_ref()
        .and_then(|last| screens.found_again(last));

    let captured = Arc::new(
        Captured::of(
            screens.clone(),
            shown.iter().map(|shown| shown.picture.clone()).collect(),
            &windows,
        )
        .pointed_at(shown.iter().map(|shown| shown.pointed.clone()).collect()),
    );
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
            .measuring(hearing::of_the_microphone)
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

fn colour_chosen(
    shown: &[Shown],
    screens: Screens,
    mut light: Vec<(String, Unclipped)>,
    pictures: &Pictures,
    is_told: bool,
) -> Result<Option<(Picked, Aiming)>> {
    let known: Vec<_> = shown.iter().map(|shown| shown.screen).collect();
    let hidden = Hidden::now();
    let programs = hidden.programs();
    let light = shown
        .iter()
        .map(|shown| {
            let at = light.iter().position(|(name, _)| *name == shown.name)?;

            Some(light.swap_remove(at).1)
        })
        .collect();

    let covers = Arc::new(Covers {
        screens,
        pictures: shown.iter().map(|shown| shown.picture.clone()).collect(),
        light,
        hidden,
    });
    let aiming = Aiming::new(
        pictures.colour_sample,
        (!is_told).then_some(pictures.colour_format),
    );
    let (shared, others) = (Arc::new(Mutex::new(aiming)), OtherCovers::default());
    let kept = Arc::clone(&shared);
    let signs = Signs::default();
    let told = Arc::clone(&others);

    signs.look_for(programs, move || {
        for (_, cover) in told.lock().iter() {
            cover.send(cover::Message::Changed);
        }
    });

    let (picked, covering) = answered(move |says| {
        run_on_each_screen(move |screen| {
            let place = place_of(screen, known.iter().copied());

            Cover::over(
                (place, Arc::clone(&covers)),
                Arc::clone(&shared),
                says.clone(),
                Arc::clone(&others),
            )
            .naming(signs.clone())
        })
    })?;

    if picked.is_some() && !is_told {
        let _ = covering.join();
    }

    let aiming = *kept.lock();

    Ok(picked.map(|picked| (picked, aiming)))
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
    use vde_toolkit::wayland::{SeenDesk, SeenPanel, SeenWindow};

    use super::{Asked, Error, ON, STAYS, TELL, Wish, once_it_is_in, whole_one};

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

        let panel = SeenPanel {
            screen: "DP 1".to_owned(),
            area: Rect::new(1, 2, 3, 4),
            pieces: Vec::new(),
            is_one: false,
            is_exact: true,
            program: String::new(),
            window: None,
            identifier: "panel-7".to_owned(),
            windows_above: 1,
        };
        let told = asked(&[
            "window",
            TELL,
            ON,
            "DP-2",
            SeenDesk::SEES,
            &window.to_string(),
            SeenDesk::SHOWS,
            &panel.to_string(),
        ])
        .unwrap();

        assert!(told.is_told);
        assert!(!told.can_ask);
        assert_eq!(told.screen.as_deref(), Some("DP-2"));
        assert!(asked(&[SeenWindow::CAN_BE_ASKED_FOR]).unwrap().can_ask);
        assert!(!told.starter().waits_for_all);
        assert!(asked(&[STAYS]).unwrap().starter().waits_for_all);
        assert_eq!(told.wish, Wish::TheWindow);
        assert_eq!(told.seen.sight.windows, [window]);
        assert_eq!(told.seen.panels, [panel]);
        assert!(matches!(asked(&["moon"]), Err(Error::UnknownWish { .. })));
    }
}
