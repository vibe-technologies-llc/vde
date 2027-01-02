use std::{
    collections::HashMap,
    env,
    io::{self, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use parking_lot::Mutex;
use rustix::process::{DumpableBehavior, geteuid, set_dumpable_behavior};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use vde_programs::Mimes;
use vde_words::Language;
use zeroize::Zeroizing;

use crate::{
    bin::Bin,
    copying::{Going, Told},
    error::{Error, Result},
    folder::Folder,
    said,
    share::{self, ToJoin, ToJoinNfs},
    trouble::Trouble,
    work::{Outcome, Work},
};

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
enum Request {
    Read(u64, #[serde(with = "said::path")] PathBuf),
    Do(u64, Work),
    Stop(u64),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Errand {
    Join(ToJoin),
    JoinNfs(ToJoinNfs),
    PartWith(#[serde(with = "said::path")] PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Answer {
    IsReady,
    Read(u64, std::result::Result<Folder, Trouble>),
    GoesOn(u64, Told),
    IsDone(u64, Outcome),
    IsGone,
}

#[derive(Clone, Debug)]
pub struct Helper {
    asks: Sender<Request>,
}

impl Helper {
    pub fn started(told: impl Fn(Answer) -> bool + Send + 'static) -> Result<Self> {
        let (mut child, into, from) = started_with("files")?;

        let helper = Self::over(from, into, told);

        thread::spawn(move || child.wait());
        Ok(helper)
    }

    fn over(
        from: impl Read + Send + 'static,
        mut into: impl Write + Send + 'static,
        told: impl Fn(Answer) -> bool + Send + 'static,
    ) -> Self {
        let (asks, asked): (Sender<Request>, Receiver<Request>) = channel();

        thread::spawn(move || {
            for request in asked {
                if say_secret(&mut into, &request).is_err() {
                    return;
                }
            }
        });
        thread::spawn(move || {
            let mut from = BufReader::new(from);

            while let Ok(answer) = hear(&mut from) {
                if !told(answer) {
                    return false;
                }
            }

            told(Answer::IsGone)
        });

        Self { asks }
    }

    pub fn read(&self, number: u64, path: PathBuf) {
        let _ = self.asks.send(Request::Read(number, path));
    }

    pub fn does(&self, number: u64, work: Work) {
        let _ = self.asks.send(Request::Do(number, work));
    }

    pub fn stop(&self, number: u64) {
        let _ = self.asks.send(Request::Stop(number));
    }
}

pub fn serve(from: impl Read, into: impl Write + Send + 'static) -> Result<()> {
    let bin = if geteuid().is_root() {
        Bin::of_the_asker()
    } else {
        Bin::of_the_person()
    };

    serve_with(from, into, bin)
}

fn serve_with(from: impl Read, into: impl Write + Send + 'static, bin: Bin) -> Result<()> {
    let mut from = BufReader::new(from);
    let into = Arc::new(Mutex::new(into));
    let going: Arc<Mutex<HashMap<u64, Arc<Going>>>> = Arc::default();
    let mimes = Arc::new(Mimes::load());
    let bin = Arc::new(bin);

    say(&mut *into.lock(), &Answer::IsReady)?;

    loop {
        let request = match hear(&mut from) {
            Ok(request) => request,
            Err(Error::NotHelped { .. }) => break,
            Err(error) => return Err(error),
        };
        let (into, mimes, all, bin) = (
            Arc::clone(&into),
            Arc::clone(&mimes),
            Arc::clone(&going),
            Arc::clone(&bin),
        );

        match request {
            Request::Read(number, path) => {
                thread::spawn(move || {
                    let read = Folder::read_with(path, &mimes, &bin).map_err(Trouble::from);

                    say(&mut *into.lock(), &Answer::Read(number, read))
                });
            }

            Request::Do(number, work) => {
                let says = Arc::clone(&into);
                let going = Arc::new(Going::new(move |told| {
                    let _ = say(&mut *says.lock(), &Answer::GoesOn(number, told));
                }));

                all.lock().insert(number, Arc::clone(&going));
                thread::spawn(move || {
                    let outcome = work.done_by(&bin, &going);

                    all.lock().remove(&number);
                    say(&mut *into.lock(), &Answer::IsDone(number, outcome))
                });
            }

            Request::Stop(number) => {
                if let Some(going) = all.lock().get(&number) {
                    going.stop();
                }
            }
        }
    }

    for going in going.lock().values() {
        going.stop();
    }

    Ok(())
}

pub fn join(to_join: ToJoin) -> std::result::Result<PathBuf, Trouble> {
    run(Errand::Join(to_join))
}

pub fn join_nfs(to_join: ToJoinNfs) -> std::result::Result<PathBuf, Trouble> {
    run(Errand::JoinNfs(to_join))
}

pub fn part_with(share: PathBuf) -> std::result::Result<PathBuf, Trouble> {
    run(Errand::PartWith(share))
}

pub fn serve_shares(mut from: impl Read, mut into: impl Write) -> Result<()> {
    let done = match hear_secret(&mut from)? {
        Errand::Join(to_join) => to_join.join(),
        Errand::JoinNfs(to_join) => to_join.join(),
        Errand::PartWith(path) => share::part_with(&path).map(|()| path),
    };

    say(&mut into, &done.map_err(Trouble::from))
}

fn run(errand: Errand) -> std::result::Result<PathBuf, Trouble> {
    const DISMISSED: i32 = 126;
    const REFUSED: i32 = 127;

    match asked_once("shares", errand)? {
        (Err(_), Some(DISMISSED | REFUSED)) => Err(Error::NotAllowed.into()),
        (answer, _) => answer?,
    }
}

pub(crate) fn asked_once<T: DeserializeOwned>(
    part: &str,
    errand: impl Serialize,
) -> Result<(Result<T>, Option<i32>)> {
    let (mut child, mut into, mut from) = started_with(part)?;

    let sent = say_secret(&mut into, &errand);

    drop(errand);

    let answer = sent.and_then(|()| hear(&mut from));
    let ended = child.wait().ok().and_then(|ended| ended.code());

    Ok((answer, ended))
}

pub(crate) fn asked_once_large<T: DeserializeOwned>(
    part: &str,
    errand: &impl Serialize,
) -> Result<(Result<T>, Option<i32>)> {
    let (mut child, mut into, mut from) = started_with(part)?;

    let sent = say(&mut into, errand);

    drop(into);

    let answer = sent.and_then(|()| hear(&mut from));
    let ended = child.wait().ok().and_then(|ended| ended.code());

    Ok((answer, ended))
}

pub fn answer_in(language: &str) {
    vde_words::settle(Language::coded(language));
}

fn asked_as(part: &str) -> [&str; 2] {
    [part, vde_words::spoken().code()]
}

pub(crate) fn started_with(part: &str) -> Result<(Child, ChildStdin, ChildStdout)> {
    let refused = |source| Error::NotHelped { source };

    set_dumpable_behavior(DumpableBehavior::NotDumpable).map_err(|errno| refused(errno.into()))?;

    let program = env::current_exe()
        .map_err(refused)?
        .with_file_name("vde-helper");
    let mut child = Command::new("pkexec")
        .arg("--disable-internal-agent")
        .arg(program)
        .args(asked_as(part))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(refused)?;

    match (child.stdin.take(), child.stdout.take()) {
        (Some(into), Some(from)) => Ok((child, into, from)),
        _ => Err(refused(io::ErrorKind::BrokenPipe.into())),
    }
}

pub(crate) fn say_secret(into: &mut impl Write, said: &impl Serialize) -> Result<()> {
    let size = postcard::experimental::serialized_size(said)
        .map_err(|source| Error::NotUnderstood { source })?;
    let mut bytes = Zeroizing::new(vec![0_u8; size]);

    let written =
        postcard::to_slice(said, &mut bytes).map_err(|source| Error::NotUnderstood { source })?;
    let length = (written.len() as u64).to_le_bytes();

    into.write_all(&length)
        .and_then(|()| into.write_all(written))
        .and_then(|()| into.flush())
        .map_err(|source| Error::NotHelped { source })
}

pub(crate) fn hear_secret<T: DeserializeOwned>(from: &mut impl Read) -> Result<T> {
    const MOST: u64 = 1 << 20;

    let lost = |source| Error::NotHelped { source };
    let mut length = [0; 8];

    from.read_exact(&mut length).map_err(lost)?;

    let length = u64::from_le_bytes(length);

    if length > MOST {
        return Err(lost(io::ErrorKind::InvalidData.into()));
    }

    let mut bytes = Zeroizing::new(vec![0_u8; length as usize]);

    from.read_exact(&mut bytes).map_err(lost)?;
    postcard::from_bytes(&bytes).map_err(|source| Error::NotUnderstood { source })
}

pub(crate) fn say(into: &mut impl Write, said: &impl Serialize) -> Result<()> {
    let bytes = postcard::to_stdvec(said).map_err(|source| Error::NotUnderstood { source })?;
    let length = (bytes.len() as u64).to_le_bytes();

    into.write_all(&length)
        .and_then(|()| into.write_all(&bytes))
        .and_then(|()| into.flush())
        .map_err(|source| Error::NotHelped { source })
}

pub(crate) fn hear<T: DeserializeOwned>(from: &mut impl Read) -> Result<T> {
    const MOST: u64 = 1 << 30;

    hear_up_to(from, MOST)
}

pub(crate) fn hear_up_to<T: DeserializeOwned>(from: &mut impl Read, most: u64) -> Result<T> {
    const HELD_AT_FIRST: u64 = 1 << 20;

    let lost = |source| Error::NotHelped { source };
    let mut length = [0; 8];

    from.read_exact(&mut length).map_err(lost)?;

    let length = u64::from_le_bytes(length);

    if length > most {
        return Err(lost(io::ErrorKind::InvalidData.into()));
    }

    let mut bytes = Zeroizing::new(Vec::with_capacity(length.min(HELD_AT_FIRST) as usize));

    let read = from.take(length).read_to_end(&mut bytes).map_err(lost)?;

    if read as u64 != length {
        return Err(lost(io::ErrorKind::UnexpectedEof.into()));
    }

    postcard::from_bytes(&bytes).map_err(|source| Error::NotUnderstood { source })
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString, fs, io, os::unix::ffi::OsStringExt, path::PathBuf, sync::mpsc::channel,
        thread, time::Duration,
    };

    use rustix::process::{getgid, getuid};
    use vde_core::Secret;
    use vde_words::Language;

    use super::{
        Answer, Errand, Helper, answer_in, asked_as, hear_secret, say_secret, serve, serve_with,
    };
    use crate::{
        bin::Bin,
        scratch::Scratch,
        share::{NfsVersion, ToJoin, ToJoinNfs},
        work::{Done, Work},
    };

    #[test]
    fn what_the_helper_says_of_a_failure_is_in_the_language_of_the_one_who_asks() {
        vde_words::settle(Some(Language::German));

        let [part, language] = asked_as("shares");

        vde_words::settle(Some(Language::English));

        assert_eq!(part, "shares");

        answer_in(language);

        assert_eq!(vde_words::spoken(), Language::German);
    }

    #[test]
    fn a_share_to_join_goes_over_the_pipe_and_back_and_debug_hides_its_password() {
        let to_join = ToJoin {
            host: "nas".to_owned(),
            share: "Music".to_owned(),
            domain: "WORK".to_owned(),
            name: "someone".to_owned(),
            password: Secret::of("hunter2"),
            group: 1000,
        };
        let errand = Errand::Join(to_join.clone());

        assert!(!format!("{errand:?}").contains("hunter2"));

        let (mut from, mut into) = io::pipe().unwrap();

        say_secret(&mut into, &errand).unwrap();

        let Errand::Join(heard) = hear_secret(&mut from).unwrap() else {
            panic!("not a join errand");
        };

        assert_eq!(heard, to_join);
        assert_eq!(heard.password.reveal(), "hunter2");
    }

    #[test]
    fn an_nfs_share_to_join_goes_over_the_pipe_and_back() {
        let to_join = ToJoinNfs {
            host: "nas".to_owned(),
            export: "/srv/music".to_owned(),
            port: Some(2049),
            mount_port: Some(20048),
            version: NfsVersion::V4_2,
        };
        let errand = Errand::JoinNfs(to_join.clone());
        let (mut from, mut into) = io::pipe().unwrap();

        say_secret(&mut into, &errand).unwrap();

        let Errand::JoinNfs(heard) = hear_secret(&mut from).unwrap() else {
            panic!("not an nfs join errand");
        };

        assert_eq!(heard, to_join);
    }

    #[test]
    fn a_helper_reads_and_works_for_the_one_who_asks_whatever_files_are_called() {
        const LONG: Duration = Duration::from_secs(10);

        let scratch = Scratch::new("helper");
        let odd = scratch
            .at(".")
            .join(OsString::from_vec(vec![b'a', 0xff, b'b']));
        let (requests, asks) = io::pipe().unwrap();
        let (answers, says) = io::pipe().unwrap();

        let serving = thread::spawn(move || serve(requests, says));
        let (says, heard) = channel();
        let helper = Helper::over(answers, asks, move |answer| says.send(answer).is_ok());
        let next = || heard.recv_timeout(LONG).unwrap();

        assert_eq!(next(), Answer::IsReady);

        helper.does(1, Work::MakeAFolder(odd.clone()));

        let Answer::IsDone(1, outcome) = next() else {
            panic!("nothing was done");
        };

        assert!(outcome.failed.is_empty());
        assert!(odd.is_dir());

        fs::write(scratch.at("b.txt"), "b").unwrap();
        helper.read(2, scratch.at("."));

        let Answer::Read(2, Ok(folder)) = next() else {
            panic!("nothing was read");
        };

        helper.does(
            4,
            Work::Rename {
                path: scratch.at("b.txt"),
                name: OsString::from_vec(vec![b'b', 0xff]),
            },
        );

        let Answer::IsDone(4, renamed) = next() else {
            panic!("nothing was renamed");
        };

        assert!(matches!(renamed.done.as_slice(), [Done::Moved { .. }]));

        assert_eq!(folder.entries.len(), 2);

        helper.read(3, PathBuf::from("/nonexistent"));

        assert!(matches!(next(), Answer::Read(3, Err(_))));

        drop(helper);

        assert!(serving.join().unwrap().is_ok());
        assert_eq!(next(), Answer::IsGone);
    }

    #[test]
    fn a_helper_bins_puts_back_and_undoes_in_the_askers_bin() {
        const LONG: Duration = Duration::from_secs(10);

        let scratch = Scratch::new("helper-bin");
        let home = scratch.at("home");
        let file = scratch.at("a.txt");
        let (person, group) = (getuid().as_raw(), getgid().as_raw());

        fs::create_dir(&home).unwrap();
        fs::write(&file, "hello").unwrap();

        let bin = Bin::in_their_home(home.clone(), person, group);
        let (requests, asks) = io::pipe().unwrap();
        let (answers, says) = io::pipe().unwrap();

        let serving = thread::spawn(move || serve_with(requests, says, bin));
        let (says, heard) = channel();
        let helper = Helper::over(answers, asks, move |answer| says.send(answer).is_ok());
        let next = || heard.recv_timeout(LONG).unwrap();

        assert_eq!(next(), Answer::IsReady);

        helper.does(1, Work::Bin(vec![file.clone()]));

        let Answer::IsDone(1, binned) = next() else {
            panic!("nothing was binned");
        };

        assert!(binned.failed.is_empty());
        assert!(!file.exists());

        let in_bin = home.join(".local/share/Trash/files/a.txt");

        assert!(in_bin.is_file());

        helper.does(2, Work::PutBack(vec![in_bin.clone()]));

        let Answer::IsDone(2, put_back) = next() else {
            panic!("nothing was put back");
        };

        assert!(put_back.failed.is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello");
        assert!(!in_bin.exists());

        helper.does(3, Work::Undo(put_back.done));

        let Answer::IsDone(3, rebinned) = next() else {
            panic!("nothing was undone");
        };

        assert!(rebinned.failed.is_empty());
        assert!(!file.exists());
        assert!(in_bin.is_file());

        helper.does(4, Work::Undo(binned.done));

        let Answer::IsDone(4, undone) = next() else {
            panic!("nothing was undone again");
        };

        assert!(undone.failed.is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello");

        drop(helper);

        assert!(serving.join().unwrap().is_ok());
    }

    #[test]
    fn a_helper_without_an_asker_refuses_to_bin_anything() {
        const LONG: Duration = Duration::from_secs(10);

        let scratch = Scratch::new("helper-nobody");
        let file = scratch.at("a.txt");

        fs::write(&file, "keep").unwrap();

        let (requests, asks) = io::pipe().unwrap();
        let (answers, says) = io::pipe().unwrap();

        let serving = thread::spawn(move || serve_with(requests, says, Bin::nobody()));
        let (says, heard) = channel();
        let helper = Helper::over(answers, asks, move |answer| says.send(answer).is_ok());
        let next = || heard.recv_timeout(LONG).unwrap();

        assert_eq!(next(), Answer::IsReady);

        helper.does(1, Work::Bin(vec![file.clone()]));

        let Answer::IsDone(1, outcome) = next() else {
            panic!("nothing was returned");
        };

        assert_eq!(outcome.failed.len(), 1);
        assert!(outcome.done.is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "keep");

        drop(helper);

        assert!(serving.join().unwrap().is_ok());
    }
}
