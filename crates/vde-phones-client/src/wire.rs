use std::{
    env, fs,
    io::{self, IoSlice, IoSliceMut, Read, Write},
    mem::MaybeUninit,
    os::{
        fd::{BorrowedFd, OwnedFd},
        unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::{
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, sendmsg, sockopt::socket_peercred,
    },
    process::getuid,
};
use serde::{Serialize, de::DeserializeOwned};
use vde_kin::{Kin, Session};
use zeroize::Zeroizing;

use crate::{
    error::{Error, Result},
    types::{CodeShown, DeviceKey, Powers, Reply, Request, State, TransferId},
};

pub const VERSION: u8 = 1;
pub const LONGEST_MESSAGE: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct Line(UnixStream);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    SameSession,
    SameUser,
}

#[derive(Clone, Debug)]
pub struct Client {
    path: PathBuf,
    verify_session: bool,
}

pub struct Watching {
    stopped: Arc<AtomicBool>,
    stream: Arc<Mutex<Option<UnixStream>>>,
}

impl Gate {
    pub fn admits(self, session: &mut Session, stream: &UnixStream) -> bool {
        let Ok(peer) = socket_peercred(stream) else {
            return false;
        };

        if peer.uid != getuid() {
            return false;
        }

        match self {
            Self::SameUser => true,

            Self::SameSession => {
                session.knows_the_process(peer.pid) != Kin::Stranger
                    || session.is_from_home(peer.pid)
            }
        }
    }
}

impl Line {
    pub const fn over(stream: UnixStream) -> Self {
        Self(stream)
    }

    pub fn at(path: &Path) -> Result<Self> {
        let stream = UnixStream::connect(path).map_err(|source| Error::NobodyHome {
            path: path.to_path_buf(),
            source,
        })?;

        let _ = stream.set_read_timeout(Some(TIMEOUT));
        let _ = stream.set_write_timeout(Some(TIMEOUT));
        Ok(Self(stream))
    }

    pub fn here() -> Result<Self> {
        let path = door();
        let line = Self::at(&path)?;
        let mut session = Session::of_this_process();

        if !Gate::SameSession.admits(&mut session, line.stream()) {
            return Err(Error::NotOfThisSession { path });
        }

        Ok(line)
    }

    pub const fn stream(&self) -> &UnixStream {
        &self.0
    }

    pub fn clear_read_timeout(&self) {
        let _ = self.0.set_read_timeout(None);
    }

    pub fn asks(&mut self, request: &Request) -> Result<Reply> {
        self.says(request)?;
        self.hears()
    }

    pub fn says(&mut self, message: &impl Serialize) -> Result<()> {
        self.says_version(VERSION, message)
    }

    pub fn says_version(&mut self, version: u8, message: &impl Serialize) -> Result<()> {
        let body = Zeroizing::new(
            serde_json::to_vec(message).map_err(|source| Error::NotWorded { source })?,
        );
        let length = 1 + body.len();

        if length > LONGEST_MESSAGE {
            return Err(Error::TooLong {
                length,
                limit: LONGEST_MESSAGE,
            });
        }

        let header = (length as u32).to_le_bytes();
        let broke = |source| Error::LineBroke { source };

        self.0.write_all(&header).map_err(broke)?;
        self.0.write_all(&[version]).map_err(broke)?;
        self.0.write_all(&body).map_err(broke)?;
        Ok(())
    }

    pub fn says_with_fd(&mut self, message: &impl Serialize, fd: BorrowedFd<'_>) -> Result<()> {
        let body = Zeroizing::new(
            serde_json::to_vec(message).map_err(|source| Error::NotWorded { source })?,
        );
        let length = 1 + body.len();

        if length > LONGEST_MESSAGE {
            return Err(Error::TooLong {
                length,
                limit: LONGEST_MESSAGE,
            });
        }

        let header = (length as u32).to_le_bytes();
        let broke = |source| Error::LineBroke { source };
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];

        let mut ancillary = SendAncillaryBuffer::new(&mut space);

        let fds = [fd];

        ancillary.push(SendAncillaryMessage::ScmRights(&fds));

        let sent = sendmsg(
            &self.0,
            &[IoSlice::new(&header)],
            &mut ancillary,
            SendFlags::NOSIGNAL,
        )
        .map_err(|errno| Error::LineBroke {
            source: errno.into(),
        })?;

        if sent == 0 {
            return Err(Error::LineBroke {
                source: io::ErrorKind::WriteZero.into(),
            });
        }

        if sent < header.len() {
            self.0.write_all(&header[sent..]).map_err(broke)?;
        }

        self.0.write_all(&[VERSION]).map_err(broke)?;
        self.0.write_all(&body).map_err(broke)?;
        Ok(())
    }

    pub fn hears<M: DeserializeOwned>(&mut self) -> Result<M> {
        let broke = |source| Error::LineBroke { source };
        let mut header = [0; size_of::<u32>()];

        self.0.read_exact(&mut header).map_err(broke)?;
        self.hears_body(header)
    }

    pub fn hears_with_fd<M: DeserializeOwned>(&mut self) -> Result<(M, Option<OwnedFd>)> {
        let broke = |source| Error::LineBroke { source };
        let mut header = [0; size_of::<u32>()];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];

        let mut ancillary = RecvAncillaryBuffer::new(&mut space);

        let received = recvmsg(
            &self.0,
            &mut [IoSliceMut::new(&mut header)],
            &mut ancillary,
            RecvFlags::CMSG_CLOEXEC,
        )
        .map_err(|errno| Error::LineBroke {
            source: errno.into(),
        })?;

        if received.bytes == 0 {
            return Err(Error::LineBroke {
                source: io::ErrorKind::UnexpectedEof.into(),
            });
        }

        let mut received_fd = None;

        for message in ancillary.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = message {
                for fd in fds {
                    if received_fd.is_none() {
                        received_fd = Some(fd);
                    }
                }
            }
        }

        if received.bytes < header.len() {
            self.0
                .read_exact(&mut header[received.bytes..])
                .map_err(broke)?;
        }

        let message = self.hears_body(header)?;

        Ok((message, received_fd))
    }

    fn hears_body<M: DeserializeOwned>(&mut self, header: [u8; 4]) -> Result<M> {
        let broke = |source| Error::LineBroke { source };
        let length = u32::from_le_bytes(header) as usize;

        if length == 0 {
            return Err(Error::Empty);
        }

        if length > LONGEST_MESSAGE {
            return Err(Error::TooLong {
                length,
                limit: LONGEST_MESSAGE,
            });
        }

        let mut frame = Zeroizing::new(vec![0; length]);

        self.0.read_exact(&mut frame).map_err(broke)?;

        let version = frame[0];

        if version != VERSION {
            return Err(Error::UnsupportedVersion {
                got: version,
                supported: VERSION,
            });
        }

        serde_json::from_slice(&frame[1..]).map_err(|source| Error::Malformed { source })
    }
}

impl Client {
    pub fn here() -> Self {
        Self {
            path: door(),
            verify_session: true,
        }
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            verify_session: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect(&self) -> Result<Line> {
        if self.verify_session {
            let line = Line::at(&self.path)?;
            let mut session = Session::of_this_process();

            if !Gate::SameSession.admits(&mut session, line.stream()) {
                return Err(Error::NotOfThisSession {
                    path: self.path.clone(),
                });
            }

            Ok(line)
        } else {
            Line::at(&self.path)
        }
    }

    pub fn ask(&self, request: &Request) -> Result<Reply> {
        let mut line = self.connect()?;

        match line.asks(request)? {
            Reply::Refused { refusal } => Err(Error::Refused(refusal)),

            Reply::UnsupportedVersion { got, supported } => {
                Err(Error::UnsupportedVersion { got, supported })
            }

            Reply::Malformed => Err(Error::UnexpectedReply),
            reply => Ok(reply),
        }
    }

    pub fn state(&self) -> Result<State> {
        match self.ask(&Request::State)? {
            Reply::State(state) => Ok(*state),
            _ => Err(Error::UnexpectedReply),
        }
    }

    pub fn show_code(&self) -> Result<CodeShown> {
        match self.ask(&Request::ShowCode)? {
            Reply::Code(code) => Ok(*code),
            _ => Err(Error::UnexpectedReply),
        }
    }

    pub fn end_code(&self) -> Result<()> {
        expect_done(self.ask(&Request::EndCode)?)
    }

    pub fn forget(&self, device: DeviceKey) -> Result<()> {
        expect_done(self.ask(&Request::Forget { device })?)
    }

    pub fn set_powers(&self, device: DeviceKey, may: Powers, sends_clipboard: bool) -> Result<()> {
        expect_done(self.ask(&Request::SetPowers {
            device,
            may,
            sends_clipboard,
        })?)
    }

    pub fn rename(&self, device: DeviceKey, name: String) -> Result<()> {
        expect_done(self.ask(&Request::Rename { device, name })?)
    }

    pub fn ring(&self, device: DeviceKey) -> Result<()> {
        expect_done(self.ask(&Request::Ring { device })?)
    }

    pub fn send_files(&self, device: DeviceKey, paths: Vec<PathBuf>) -> Result<TransferId> {
        match self.ask(&Request::SendFiles { device, paths })? {
            Reply::Transfer { transfer } => Ok(transfer),
            _ => Err(Error::UnexpectedReply),
        }
    }

    pub fn send_link(&self, device: DeviceKey, address: String) -> Result<()> {
        expect_done(self.ask(&Request::SendLink { device, address })?)
    }

    pub fn accept(&self, transfer: TransferId) -> Result<()> {
        expect_done(self.ask(&Request::Accept { transfer })?)
    }

    pub fn refuse(&self, transfer: TransferId) -> Result<()> {
        expect_done(self.ask(&Request::Refuse { transfer })?)
    }

    pub fn stop(&self, transfer: TransferId) -> Result<()> {
        expect_done(self.ask(&Request::Stop { transfer })?)
    }

    pub fn open_files(&self, device: DeviceKey) -> Result<UnixStream> {
        let mut line = self.connect()?;

        line.says(&Request::OpenFiles { device })?;

        match line.hears_with_fd::<Reply>()? {
            (Reply::FilesOpened, Some(fd)) => Ok(UnixStream::from(fd)),
            (Reply::Refused { refusal }, _) => Err(Error::Refused(refusal)),

            (Reply::UnsupportedVersion { got, supported }, _) => {
                Err(Error::UnsupportedVersion { got, supported })
            }

            _ => Err(Error::UnexpectedReply),
        }
    }

    pub fn watch(&self, on_state: impl Fn(State) + Send + 'static) -> Result<Watching> {
        let client = self.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let is_stopped = Arc::clone(&stopped);
        let stream = Arc::new(Mutex::new(None));
        let held_stream = Arc::clone(&stream);

        thread::Builder::new()
            .name("vde-phones-watch".to_owned())
            .spawn(move || {
                if is_stopped.load(Ordering::Relaxed) {
                    return;
                }

                let Ok(mut line) = client.connect() else {
                    return;
                };

                if line.says(&Request::Watch).is_err() {
                    return;
                }

                line.clear_read_timeout();

                if let Ok(clone) = line.stream().try_clone() {
                    let mut slot = held_stream.lock();

                    if is_stopped.load(Ordering::Relaxed) {
                        let _ = clone.shutdown(std::net::Shutdown::Both);

                        return;
                    }

                    *slot = Some(clone);
                }

                while !is_stopped.load(Ordering::Relaxed) {
                    match line.hears::<Reply>() {
                        Ok(Reply::State(state)) => on_state(*state),
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }

                *held_stream.lock() = None;
            })
            .map_err(|source| Error::LineBroke { source })?;

        Ok(Watching { stopped, stream })
    }

    pub fn watch_until_gone(&self, on_state: impl Fn(State), stopped: &AtomicBool) -> Result<()> {
        if stopped.load(Ordering::Relaxed) {
            return Ok(());
        }

        let mut line = self.connect()?;

        line.says(&Request::Watch)?;
        line.clear_read_timeout();

        while !stopped.load(Ordering::Relaxed) {
            match line.hears::<Reply>() {
                Ok(Reply::State(state)) => on_state(*state),
                Ok(_) => {}
                Err(_) => break,
            }
        }

        Ok(())
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);

        if let Some(stream) = self.stream.lock().take() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn expect_done(reply: Reply) -> Result<()> {
    match reply {
        Reply::Done => Ok(()),
        _ => Err(Error::UnexpectedReply),
    }
}

pub fn door() -> PathBuf {
    const NAME: &str = "vde-phones";

    env::var_os("XDG_RUNTIME_DIR")
        .filter(|folder| !folder.is_empty())
        .map_or_else(
            || PathBuf::from(format!("/run/user/{}", getuid().as_raw())),
            PathBuf::from,
        )
        .join(NAME)
}

pub fn opened_door(path: &Path) -> Result<UnixListener> {
    const ONLY_THE_OWNER: u32 = 0o600;

    let opened = || {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }

        let listener = UnixListener::bind(path)?;

        fs::set_permissions(path, fs::Permissions::from_mode(ONLY_THE_OWNER))?;
        Ok(listener)
    };

    opened().map_err(|source| Error::NotWritten {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        io::Write,
        os::unix::{fs::PermissionsExt, net::UnixStream},
        process,
        sync::atomic::{AtomicU64, Ordering},
        thread,
    };

    use super::{Client, LONGEST_MESSAGE, Line, VERSION, opened_door};
    use crate::{
        error::Error,
        types::{CodeEnd, DeviceKey, Reply, Request, State},
    };

    fn scratch_door(name: &str) -> std::path::PathBuf {
        static COUNT: AtomicU64 = AtomicU64::new(0);

        let n = COUNT.fetch_add(1, Ordering::Relaxed);

        env::temp_dir().join(format!("vde-phones-client-{name}-{}-{n}", process::id()))
    }

    #[test]
    fn messages_over_the_door_carry_the_version_and_only_the_owner_may_connect() {
        let path = scratch_door("roundtrip");
        let door = opened_door(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;

        assert_eq!(mode, 0o600);

        let server = thread::spawn(move || {
            let (stream, _) = door.accept().unwrap();
            let mut line = Line::over(stream);

            assert_eq!(line.hears::<Request>().unwrap(), Request::State);

            line.says(&Reply::State(Box::new(State {
                last_code_ended: Some(CodeEnd::TooOld),
                port: 23833,
                ..State::default()
            })))
            .unwrap();
        });

        let state = Client::at(&path).state().unwrap();

        assert_eq!(state.last_code_ended, Some(CodeEnd::TooOld));
        assert_eq!(state.port, 23833);

        server.join().unwrap();

        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_frame_that_is_too_long_empty_malformed_or_of_another_version_is_refused() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();

        theirs
            .write_all(&((LONGEST_MESSAGE as u32) + 1).to_le_bytes())
            .unwrap();

        assert!(matches!(
            Line::over(ours).hears::<Request>(),
            Err(Error::TooLong { .. })
        ));

        let (ours, mut theirs) = UnixStream::pair().unwrap();

        theirs.write_all(&0_u32.to_le_bytes()).unwrap();

        assert!(matches!(
            Line::over(ours).hears::<Request>(),
            Err(Error::Empty)
        ));

        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let body = br#"{"kind":"state"}"#;

        theirs
            .write_all(&((1 + body.len()) as u32).to_le_bytes())
            .unwrap();
        theirs.write_all(&[VERSION + 1]).unwrap();
        theirs.write_all(body).unwrap();

        assert!(matches!(
            Line::over(ours).hears::<Request>(),
            Err(Error::UnsupportedVersion {
                got: 2,
                supported: 1
            })
        ));

        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let broken = b"{not json";

        theirs
            .write_all(&((1 + broken.len()) as u32).to_le_bytes())
            .unwrap();
        theirs.write_all(&[VERSION]).unwrap();
        theirs.write_all(broken).unwrap();

        assert!(matches!(
            Line::over(ours).hears::<Request>(),
            Err(Error::Malformed { .. })
        ));
    }

    #[test]
    fn a_caller_that_goes_away_mid_message_breaks_only_its_own_line() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();

        theirs.write_all(&50_u32.to_le_bytes()).unwrap();
        theirs.write_all(&[VERSION, b'{']).unwrap();
        drop(theirs);

        assert!(matches!(
            Line::over(ours).hears::<Request>(),
            Err(Error::LineBroke { .. })
        ));
    }

    #[test]
    fn device_keys_keep_their_bytes_through_json_and_hide_most_in_debug() {
        let key = DeviceKey([0xab; 32]);
        let json = serde_json::to_string(&key).unwrap();
        let parsed: DeviceKey = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed, key);
        assert_eq!(format!("{key:?}"), "DeviceKey(abababab…)");
    }

    #[test]
    fn open_files_hands_a_stream_descriptor_over_the_door() {
        use std::{io::Read, os::fd::AsFd};

        let path = scratch_door("open-files");
        let door = opened_door(&path).unwrap();
        let key = DeviceKey([0x42; 32]);

        let server = thread::spawn(move || {
            let (stream, _) = door.accept().unwrap();
            let mut line = Line::over(stream);

            assert_eq!(
                line.hears::<Request>().unwrap(),
                Request::OpenFiles { device: key }
            );

            let (mut ours, theirs) = UnixStream::pair().unwrap();

            line.says_with_fd(&Reply::FilesOpened, theirs.as_fd())
                .unwrap();
            ours.write_all(b"sftp-bytes").unwrap();
        });

        let mut received = Client::at(&path).open_files(key).unwrap();
        let mut buf = [0_u8; 10];

        received.read_exact(&mut buf).unwrap();

        assert_eq!(&buf, b"sftp-bytes");

        server.join().unwrap();

        let _ = fs::remove_file(path);
    }
}
