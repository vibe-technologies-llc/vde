use std::{
    cell::RefCell,
    collections::HashMap,
    env,
    ffi::{OsStr, OsString},
    fs::{self, File},
    future::poll_fn,
    io::{self, BufWriter, Read, Write},
    os::fd::AsFd,
    path::{Path, PathBuf},
    pin::Pin,
    process::{self, Child, Command, Stdio},
    sync::Arc,
    task::Poll,
    thread,
    time::{Duration, SystemTime},
};

use futures_core::Stream;
use jiff::ZonedDateTime;
use vde_core::{Pixels, address_of};
use vde_picture::Format;
use vde_programs::{Mimes, Openers, own_folder};
use vde_toolkit::{
    config::{PictureFile, Pictures},
    wayland::Pass,
};
use vde_words::common;
use wayland_client::Connection as Compositor;
use zbus::{Connection, MatchRule, Message, MessageStream, Variant, block_on, message::Type};

use crate::{
    error::{Error, Result},
    upload::{self, UPLOADS},
    words,
};

const DBUS: &str = "org.freedesktop.DBus";
pub const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
pub const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";
pub const OPENS: &str = "default";
const EDITS: &str = "document-edit";
pub const SHOWS: &str = "folder-open";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub is_copied: bool,
    pub is_saved: bool,
    pub is_told: bool,
    pub can_be_uploaded: bool,
}

pub struct Note<'a> {
    pub title: String,
    pub about: String,
    pub picture: Option<&'a Path>,
    pub actions: Vec<(&'static str, &'static str)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Showing {
    pub stays: bool,
    pub share: Option<u8>,
}

pub struct Signals {
    said: MessageStream,
    owned: MessageStream,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Noted {
    pub number: u32,
    pub by: Option<String>,
}

#[derive(Debug)]
pub enum Copied {
    Held(Child),
    ByTheWindow(Arc<[u8]>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Chosen(String),
    Over,
}

impl Noted {
    pub fn of(answer: &Message) -> zbus::Result<Self> {
        Ok(Self {
            number: answer.body().deserialize()?,
            by: answer.header().sender().map(ToString::to_string),
        })
    }

    pub fn is_shown_by_who_said(&self, signal: &Message) -> bool {
        signal.header().sender().map(|sender| sender.as_str()) == self.by.as_deref()
    }
}

impl Signals {
    pub async fn of(bus: &Connection) -> zbus::Result<Self> {
        let said = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(NOTIFICATIONS)
            .build()?;
        let owned = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(DBUS)
            .interface(DBUS)
            .member("NameOwnerChanged")
            .arg(0, NOTIFICATIONS)
            .build()?;

        Ok(Self {
            said: MessageStream::for_match_rule(said, bus, None).await?,
            owned: MessageStream::for_match_rule(owned, bus, None).await?,
        })
    }

    pub async fn next(&mut self) -> Option<zbus::Result<Message>> {
        poll_fn(
            |context| match Pin::new(&mut self.said).poll_next(context) {
                Poll::Ready(answer) => Poll::Ready(answer),
                Poll::Pending => Pin::new(&mut self.owned).poll_next(context),
            },
        )
        .await
    }
}

impl Offer {
    const COPIED: &str = "--copied";
    const SAVED: &str = "--saved";
    const TOLD: &str = "--told";
    const UPLOADABLE: &str = "--uploadable";

    pub fn arguments(self) -> impl Iterator<Item = &'static str> {
        [
            (self.is_copied, Self::COPIED),
            (self.is_saved, Self::SAVED),
            (self.is_told, Self::TOLD),
            (self.can_be_uploaded, Self::UPLOADABLE),
        ]
        .into_iter()
        .filter_map(|(is_wanted, said)| is_wanted.then_some(said))
    }

    pub fn hears(&mut self, said: &OsStr) -> bool {
        let part = if said == Self::COPIED {
            &mut self.is_copied
        } else if said == Self::SAVED {
            &mut self.is_saved
        } else if said == Self::TOLD {
            &mut self.is_told
        } else if said == Self::UPLOADABLE {
            &mut self.can_be_uploaded
        } else {
            return false;
        };

        *part = true;
        true
    }

    fn title(self) -> &'static str {
        match (self.is_saved, self.is_copied) {
            (true, true) => words::picture_saved_and_copied(),
            (false, true) => words::picture_copied(),
            _ => words::picture_saved(),
        }
    }
}

pub fn for_the_person(pixels: &Pixels, pictures: &Pictures) -> Result<PathBuf> {
    let name = name_now(&pictures.name);

    written(pixels, &folder_of(pictures)?, &name, format_of(pictures))
}

pub fn place_for_the_person(pictures: &Pictures) -> Result<PathBuf> {
    let (name, ending) = (name_now(&pictures.name), format_of(pictures).ending());

    Ok(folder_of(pictures)?.join(format!("{name}.{ending}")))
}

const fn format_of(pictures: &Pictures) -> Format {
    match pictures.file {
        PictureFile::Png => Format::Png,
        PictureFile::Jpeg => Format::Jpeg,
        PictureFile::Webp => Format::WebP,
    }
}

fn folder_of(pictures: &Pictures) -> Result<PathBuf> {
    pictures
        .folder
        .clone()
        .or_else(|| Some(own_folder("XDG_PICTURES_DIR", "Pictures")?.join("Screenshots")))
        .ok_or(Error::NoHome)
}

pub fn name_now(pattern: &str) -> String {
    let now = ZonedDateTime::now();
    let default = words::screen_file_name();
    let pattern = if pattern == Pictures::NAME {
        default
    } else {
        pattern
    };
    let named = |pattern: &str| {
        jiff::fmt::strtime::format(pattern, &now)
            .ok()
            .map(|name| name.replace(['/', '\0'], "-"))
            .map(|name| name.trim().trim_start_matches('.').to_owned())
            .filter(|name| !name.is_empty())
    };

    named(pattern)
        .or_else(|| named(default))
        .unwrap_or_default()
}

pub fn for_a_program(pixels: &Pixels) -> Result<PathBuf> {
    const LASTS: Duration = Duration::from_secs(24 * 60 * 60);

    let folder = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".cache")))
        .ok_or(Error::NoHome)?
        .join("vde/shots");
    let is_old = |path: &Path| {
        fs::metadata(path)
            .and_then(|known| known.modified())
            .is_ok_and(|changed| {
                SystemTime::now()
                    .duration_since(changed)
                    .is_ok_and(|age| age > LASTS)
            })
    };

    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        if is_old(&entry.path()) {
            let _ = fs::remove_file(entry.path());
        }
    }

    written(pixels, &folder, &name_now(Pictures::NAME), Format::Png)
}

fn written(pixels: &Pixels, folder: &Path, name: &str, format: Format) -> Result<PathBuf> {
    let not_kept = |path: &Path| {
        let path = path.to_path_buf();

        move |source| Error::NotKept { path, source }
    };

    fs::create_dir_all(folder).map_err(not_kept(folder))?;

    let path = unused(folder, name, format.ending());
    let mut file = File::create_new(&path).map_err(not_kept(&path))?;

    match format {
        Format::Png => {
            vde_picture::write_a_png(pixels, BufWriter::new(file)).map_err(not_kept(&path))?;
        }

        Format::WebP | Format::Jpeg => {
            file.write_all(&encoded(pixels, format)?)
                .map_err(not_kept(&path))?;
        }
    }

    Ok(path)
}

pub fn solid_where_anything_is(pixels: &Pixels) -> Pixels {
    let mut solid = pixels.copied();

    for [.., alpha] in solid.bytes.as_chunks_mut::<4>().0 {
        if *alpha > 0 {
            *alpha = u8::MAX;
        }
    }

    solid
}

fn encoded(pixels: &Pixels, format: Format) -> Result<Vec<u8>> {
    if format == Format::Jpeg && !pixels.is_opaque() {
        Ok(format.encoded(&on_white(pixels))?)
    } else {
        Ok(format.encoded(pixels)?)
    }
}

fn on_white(pixels: &Pixels) -> Pixels {
    let mut laid = pixels.copied();

    for pixel in laid.bytes.as_chunks_mut::<4>().0 {
        let left = u8::MAX - pixel[3];

        for part in pixel {
            *part = part.saturating_add(left);
        }
    }

    laid
}

pub fn unused(folder: &Path, stem: &str, ending: &str) -> PathBuf {
    let first = folder.join(format!("{stem}.{ending}"));

    std::iter::once(first)
        .chain((2_u32..).map(|count| folder.join(format!("{stem} ({count}).{ending}"))))
        .find(|path| !path.exists())
        .unwrap_or_default()
}

pub fn can_be_written_over(path: &Path) -> bool {
    match Format::of(path) {
        Some(Format::Png) => true,

        Some(Format::Jpeg | Format::WebP) => {
            vde_picture::shot(path).is_ok_and(|shot| shot.camera().is_none())
        }

        None => false,
    }
}

pub fn saved(pixels: &Pixels, chosen: &Path) -> Result<PathBuf> {
    let (path, format) = if let Some(format) = Format::of(chosen) {
        (chosen.to_path_buf(), format)
    } else {
        let folder = chosen.parent().unwrap_or(Path::new("."));
        let name = chosen.file_name().unwrap_or_default().to_string_lossy();

        (unused(folder, &name, Format::Png.ending()), Format::Png)
    };

    written_over(&encoded(pixels, format)?, &path).map_err(|source| Error::NotKept {
        path: path.clone(),
        source,
    })?;

    Ok(path)
}

fn written_over(bytes: &[u8], path: &Path) -> io::Result<()> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = OsString::from(".");

    name.push(target.file_name().unwrap_or_default());
    name.push(format!(".{}.part", process::id()));

    let part = target.with_file_name(name);
    let written = File::create_new(&part).and_then(|mut file| {
        file.write_all(bytes)?;

        if let Ok(known) = fs::metadata(&target) {
            file.set_permissions(known.permissions())?;
        }

        file.sync_all()?;
        fs::rename(&part, &target)
    });

    if written.is_err() {
        let _ = fs::remove_file(&part);
    }

    written
}

pub fn copied(pixels: &Pixels) -> Result<Copied> {
    let mut png = Vec::new();

    vde_picture::write_a_png(pixels, &mut png).map_err(|source| Error::NotCopied { source })?;

    if vde_toolkit::reached()?.can_keep_in_the_clipboard()? {
        held(&png).map(Copied::Held)
    } else {
        Ok(Copied::ByTheWindow(png.into()))
    }
}

fn held(png: &[u8]) -> Result<Child> {
    let not_copied = |source| Error::NotCopied { source };

    let mut holder = env::current_exe()
        .and_then(|program| {
            Command::new(program)
                .arg(crate::HOLD)
                .stdin(Stdio::piped())
                .spawn()
        })
        .map_err(not_copied)?;

    if let Some(mut into) = holder.stdin.take() {
        into.write_all(png).map_err(not_copied)?;
    }

    Ok(holder)
}

pub fn waited_for(mut holder: Child) -> Result<()> {
    let status = holder
        .wait()
        .map_err(|source| Error::NotCopied { source })?;

    status
        .success()
        .then_some(())
        .ok_or(Error::NotHeld { status })
}

pub fn hold() -> Result<()> {
    let mut bytes = Vec::new();

    io::stdin()
        .lock()
        .read_to_end(&mut bytes)
        .map_err(|source| Error::NotCopied { source })?;

    vde_toolkit::reached()?.keep_in_the_clipboard(vec![("image/png".to_owned(), bytes)])?;
    Ok(())
}

pub fn hold_the_words(words: &str) -> Result<()> {
    const KINDS: [&str; 4] = [
        "text/plain;charset=utf-8",
        "text/plain",
        "UTF8_STRING",
        "STRING",
    ];

    let wire = vde_toolkit::reached()?;

    lets_who_waits_go();
    wire.keep_in_the_clipboard(
        KINDS
            .map(|kind| (kind.to_owned(), words.as_bytes().to_vec()))
            .into(),
    )?;
    Ok(())
}

pub fn words_held(words: &str) -> Result<bool> {
    if !vde_toolkit::reached()?.can_keep_in_the_clipboard()? {
        return Ok(false);
    }

    let not_copied = |source| Error::NotCopied { source };
    let mut holder = Command::new(env::current_exe().map_err(not_copied)?);

    holder
        .arg(crate::HOLDS_WORDS)
        .arg(words)
        .env_remove(Pass::ENTERED_WITH)
        .stdout(Stdio::null());
    crate::once_it_is_in(holder).map_err(not_copied)?;
    Ok(true)
}

pub fn offer(path: &Path, offer: Offer) -> Result<()> {
    let png = offer.is_copied.then(|| as_a_png(path)).transpose()?;
    let address = address_of(path);
    let told = path.to_path_buf();

    let noticed = offer.is_told.then(|| {
        thread::spawn(move || {
            if let Err(error) = block_on(notice(&told, offer)) {
                eprintln!("vde-shot: nobody was told of the picture: {error}");
            }
        })
    });

    let kept = if let Some(png) = png {
        keep_in_the_clipboard(png, &address)
    } else {
        lets_who_waits_go();
        Ok(())
    };

    if let Some(noticed) = noticed {
        let _ = noticed.join();
    }

    kept
}

fn as_a_png(path: &Path) -> Result<Vec<u8>> {
    if Format::of(path) == Some(Format::Png) {
        return fs::read(path).map_err(|source| Error::NotKept {
            path: path.to_path_buf(),
            source,
        });
    }

    let picture = vde_picture::read_outside(path, 0, false)?;

    Ok(Format::Png.encoded(&picture.copied())?)
}

fn keep_in_the_clipboard(bytes: Vec<u8>, address: &str) -> Result<()> {
    let wire = vde_toolkit::reached()?;

    lets_who_waits_go();
    wire.keep_in_the_clipboard(vec![
        ("image/png".to_owned(), bytes),
        (
            "text/uri-list".to_owned(),
            format!("{address}\r\n").into_bytes(),
        ),
    ])?;
    Ok(())
}

fn lets_who_waits_go() {
    let _ = Compositor::connect_to_env().map(|probe| probe.roundtrip());
    let _ = io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .and_then(|told| File::from(told).write_all(b"\n"));
}

async fn notice(path: &Path, offer: Offer) -> zbus::Result<()> {
    let about = if offer.is_copied {
        words::can_be_pasted().to_owned()
    } else {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let mut actions = vec![(OPENS, common::open()), (EDITS, words::edit())];

    if offer.is_saved {
        actions.push((SHOWS, words::show_in_its_folder()));
    }

    if offer.can_be_uploaded {
        actions.push((UPLOADS, words::upload()));
    }

    let note = Note {
        title: offer.title().to_owned(),
        about,
        picture: Some(path),
        actions,
    };

    let begun = RefCell::new(Vec::new());

    let heard = told_and_heard(&note, |action| {
        begun.borrow_mut().extend(follow(action, path));
    })
    .await;

    stays_with(begun.into_inner());
    heard
}

fn stays_with(begun: Vec<Child>) {
    for mut editor in begun {
        let _ = editor.wait();
    }
}

pub async fn told(note: &Note<'_>) -> zbus::Result<()> {
    noted(&Connection::session().await?, note, (0, Showing::default()))
        .await
        .map(drop)
}

pub async fn told_and_heard(note: &Note<'_>, follow: impl Fn(&str)) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let mut signals = Signals::of(&bus).await?;
    let noted = noted(&bus, note, (0, Showing::default())).await?;

    while let Some(answer) = signals.next().await {
        match heard(&answer?, &noted) {
            Some(Heard::Chosen(action)) => follow(&action),
            Some(Heard::Over) => break,
            None => {}
        }
    }

    Ok(())
}

pub async fn closes(bus: &Connection, number: u32) -> zbus::Result<()> {
    bus.call_method(
        Some(NOTIFICATIONS),
        NOTIFICATIONS_AT,
        Some(NOTIFICATIONS),
        "CloseNotification",
        &number,
    )
    .await
    .map(drop)
}

pub async fn noted(
    bus: &Connection,
    note: &Note<'_>,
    (replaces, showing): (u32, Showing),
) -> zbus::Result<Noted> {
    const AS_USUAL: i32 = -1;
    const NEVER: i32 = 0;

    let mut hints = HashMap::from([("action-icons", Variant::from(true))]);

    if let Some(picture) = note.picture {
        hints.insert("image-path", Variant::from(picture.display().to_string()));
    }

    if let Some(share) = showing.share {
        hints.insert("value", Variant::from(i32::from(share)));
    }

    let actions: Vec<&str> = note
        .actions
        .iter()
        .flat_map(|(action, name)| [*action, *name])
        .collect();

    let answer = bus
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_AT,
            Some(NOTIFICATIONS),
            "Notify",
            &(
                words::screenshots(),
                replaces,
                "",
                note.title.as_str(),
                note.about.as_str(),
                actions,
                hints,
                if showing.stays { NEVER } else { AS_USUAL },
            ),
        )
        .await?;

    Noted::of(&answer)
}

pub fn heard(message: &Message, noted: &Noted) -> Option<Heard> {
    let header = message.header();
    let interface = header.interface()?.as_str();

    let is_believed = match interface {
        NOTIFICATIONS => noted.is_shown_by_who_said(message),
        _ => header.sender().is_some_and(|sender| *sender == DBUS),
    };

    if !is_believed {
        return None;
    }

    match (interface, header.member()?.as_str()) {
        (NOTIFICATIONS, "ActionInvoked") => {
            let (of, action): (u32, String) = message.body().deserialize().ok()?;

            (of == noted.number).then_some(Heard::Chosen(action))
        }

        (NOTIFICATIONS, "NotificationClosed") => {
            let (of, _why): (u32, u32) = message.body().deserialize().ok()?;

            (of == noted.number).then_some(Heard::Over)
        }

        (DBUS, "NameOwnerChanged") => {
            let (name, _old, new): (String, String, String) = message.body().deserialize().ok()?;

            (name == NOTIFICATIONS && new.is_empty()).then_some(Heard::Over)
        }

        _ => None,
    }
}

fn follow(action: &str, path: &Path) -> Option<Child> {
    if action == UPLOADS {
        return upload::begins(path);
    }

    if action == EDITS {
        let edited = env::current_exe().and_then(|program| {
            Command::new(program)
                .arg(crate::EDIT)
                .arg(path)
                .envs(vde_toolkit::said_to_a_new_program())
                .stdin(Stdio::null())
                .spawn()
        });

        return edited
            .inspect_err(|error| {
                eprintln!("vde-shot: the picture could not be edited: {error}");
            })
            .ok();
    }

    if action == SHOWS {
        show_in_its_folder(path);
    } else {
        open_with_its_program(path, "image/png");
    }

    None
}

pub fn show_in_its_folder(path: &Path) {
    let files = env::current_exe()
        .map(|program| program.with_file_name("vde-files"))
        .unwrap_or_default();
    let _ = Command::new(files).arg(path).stdin(Stdio::null()).spawn();
}

pub fn open_with_its_program(path: &Path, mime: &str) {
    let mimes = Mimes::load();
    let openers = Openers::load();

    if let Some(program) = openers.of(mime, &mimes).first() {
        let _ = vde_programs::open(
            program,
            &[path.to_path_buf()],
            &vde_toolkit::said_to_a_new_program(),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        process::{self, Command},
    };

    use vde_core::{Pixels, Size};
    use zbus::Message;

    use super::{
        DBUS, Format, Heard, NOTIFICATIONS, NOTIFICATIONS_AT, Noted, Offer, as_a_png,
        can_be_written_over, heard, name_now, saved, stays_with, written,
    };

    #[test]
    fn a_name_is_made_of_the_time_and_never_leads_out_of_the_folder() {
        assert_eq!(name_now("Shot"), "Shot");
        assert_eq!(name_now("%Y").len(), 4);
        assert_eq!(name_now("../a/b"), "-a-b");
        assert!(name_now("%!").starts_with("Screen "));
        assert!(name_now(" ").starts_with("Screen "));
    }

    #[test]
    fn what_is_offered_is_heard_as_it_was_said() {
        let offer = Offer {
            is_copied: true,
            is_saved: false,
            is_told: true,
            can_be_uploaded: true,
        };
        let mut heard = Offer::default();

        assert!(offer.arguments().all(|said| heard.hears(said.as_ref())));
        assert_eq!(heard, offer);
        assert!(!heard.hears("/a.png".as_ref()));
    }

    #[test]
    fn who_keeps_a_picture_stays_until_what_it_began_has_ended() {
        let told = env::temp_dir().join(format!("vde-edited-{}", process::id()));
        let script = format!("sleep 0.2; : > '{}'", told.display());

        stays_with(vec![
            Command::new("sh").args(["-c", &script]).spawn().unwrap(),
        ]);

        assert!(told.exists());

        fs::remove_file(told).unwrap();
    }

    #[test]
    fn two_pictures_of_one_moment_are_two_files() {
        let folder = env::temp_dir().join(format!("vde-shot-{}", process::id()));
        let mut pixels = Pixels::clear(Size {
            width: 3,
            height: 2,
        });

        pixels.bytes.fill(u8::MAX);

        let paths = [
            written(&pixels, &folder, "a", Format::Png).unwrap(),
            written(&pixels, &folder, "a", Format::Png).unwrap(),
        ];

        assert_ne!(paths[0], paths[1]);
        assert_eq!(vde_picture::read(&paths[0], 3).unwrap(), pixels);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn where_no_screen_is_a_picture_stays_clear_in_the_files_that_can_hold_that() {
        let folder = env::temp_dir().join(format!("vde-shot-clear-{}", process::id()));
        let mut pixels = Pixels::clear(Size {
            width: 2,
            height: 1,
        });

        pixels.bytes[..4].fill(u8::MAX);

        for format in [Format::Png, Format::WebP] {
            let path = written(&pixels, &folder, "a", format).unwrap();

            assert_eq!(vde_picture::read(&path, 2).unwrap().bytes[7], 0);
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_half_seen_through_stays_so_and_is_laid_on_white_in_a_file_that_cannot_hold_that() {
        let folder = env::temp_dir().join(format!("vde-shot-half-{}", process::id()));
        let size = Size {
            width: 8,
            height: 8,
        };
        let pixels = Pixels {
            size,
            bytes: [0, 0, 64, 128].repeat(64),
        };

        for format in [Format::Png, Format::WebP] {
            let path = written(&pixels, &folder, "a", format).unwrap();

            assert_eq!(vde_picture::read(&path, 8).unwrap().bytes[3], 128);
        }

        let path = written(&pixels, &folder, "a", Format::Jpeg).unwrap();
        let shown = vde_picture::read(&path, 8).unwrap();

        for (part, wanted) in shown.bytes[..4].iter().zip([127, 127, 191, 255_u8]) {
            assert!(part.abs_diff(wanted) <= 3, "{:?}", &shown.bytes[..4]);
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_is_saved_over_itself_and_never_over_one_that_was_not_named() {
        let folder = env::temp_dir().join(format!("vde-shot-saved-{}", process::id()));
        let mut pixels = Pixels::clear(Size {
            width: 3,
            height: 2,
        });

        pixels.bytes.fill(u8::MAX);
        fs::create_dir_all(&folder).unwrap();

        let over = folder.join("a.png");
        let other = folder.join("a.gif");

        fs::write(&over, b"before").unwrap();
        fs::write(folder.join("a.gif.png"), b"kept").unwrap();

        assert_eq!(saved(&pixels, &over).unwrap(), over);
        assert_eq!(vde_picture::read(&over, 3).unwrap(), pixels);
        assert_eq!(
            saved(&pixels, &other).unwrap(),
            folder.join("a.gif (2).png")
        );
        assert_eq!(fs::read(folder.join("a.gif.png")).unwrap(), b"kept");
        assert!(saved(&pixels, &folder.join("gone/a.png")).is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_is_kept_as_its_name_says_and_copied_as_png() {
        let folder = env::temp_dir().join(format!("vde-shot-kinds-{}", process::id()));
        let mut pixels = Pixels::clear(Size {
            width: 8,
            height: 8,
        });

        pixels.bytes.fill(90);
        pixels = pixels.made_opaque();

        for format in [Format::Png, Format::Jpeg, Format::WebP] {
            let path = written(&pixels, &folder, "a", format).unwrap();
            let shown = vde_picture::read(&path, 0).unwrap();

            assert_eq!(Format::of(&path), Some(format));
            assert_eq!(shown, pixels);
            assert!(can_be_written_over(&path));
            assert!(as_a_png(&path).unwrap().starts_with(b"\x89PNG"));
        }

        assert!(!can_be_written_over(&folder.join("a.gif")));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_notice_waits_for_its_own_closing_or_the_service_leaving() {
        const SHOWS_THEM: &str = ":1.5";
        const ANOTHER: &str = ":1.66";

        let noted = Noted {
            number: 7,
            by: Some(SHOWS_THEM.to_owned()),
        };
        let closed = |from, number: u32| {
            Message::signal(NOTIFICATIONS_AT, NOTIFICATIONS, "NotificationClosed")
                .sender(from)
                .build(&(number, 2_u32))
                .unwrap()
        };
        let chosen = |from, number: u32| {
            Message::signal(NOTIFICATIONS_AT, NOTIFICATIONS, "ActionInvoked")
                .sender(from)
                .build(&(number, "folder"))
                .unwrap()
        };
        let owned = |from, name: &str, old: &str, new: &str| {
            Message::signal("/org/freedesktop/DBus", DBUS, "NameOwnerChanged")
                .sender(from)
                .build(&(name, old, new))
                .unwrap()
        };
        let heard = |message: Message| heard(&message, &noted);

        assert_eq!(heard(closed(SHOWS_THEM, 7)), Some(Heard::Over));
        assert_eq!(heard(closed(SHOWS_THEM, 8)), None);
        assert_eq!(heard(closed(ANOTHER, 7)), None);
        assert_eq!(
            heard(chosen(SHOWS_THEM, 7)),
            Some(Heard::Chosen("folder".to_owned()))
        );
        assert_eq!(heard(chosen(SHOWS_THEM, 8)), None);
        assert_eq!(heard(chosen(ANOTHER, 7)), None);
        assert_eq!(
            heard(owned(DBUS, NOTIFICATIONS, SHOWS_THEM, "")),
            Some(Heard::Over)
        );
        assert_eq!(heard(owned(DBUS, NOTIFICATIONS, "", SHOWS_THEM)), None);
        assert_eq!(
            heard(owned(DBUS, "org.example.Other", SHOWS_THEM, "")),
            None
        );
        assert_eq!(heard(owned(ANOTHER, NOTIFICATIONS, SHOWS_THEM, "")), None);
    }
}
