use std::{
    collections::VecDeque,
    ffi::OsString,
    ops::Range,
    os::unix::ffi::OsStringExt,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use bytes::Bytes;
use rustix::io::Errno;
use smol::channel::Receiver;
use vde_sftp::{Destination, Opens, Pending, Sftp, Ssh, Unreached, sftp};

use crate::{
    Address, Reason, Scheme, Via,
    disk::Version,
    http::{Bit, Client, Halt},
    protocol::{FreshOpened, Inspected, Opened, RangeOpened, ResumeOpened, Stream},
};

const IN_FLIGHT: usize = 32;
const FILE_TYPE_MASK: u32 = 0o170_000;
const DIRECTORY_MODE: u32 = 0o040_000;

pub type SftpDial =
    Arc<dyn Fn(&str, Option<&str>, Option<u16>) -> Result<Sftp, Unreached> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct SftpClient {
    ssh: Ssh,
    custom_dial: Option<SftpDial>,
}

pub(crate) struct SftpBody {
    chunks: Receiver<Result<Vec<u8>, Reason>>,
    cancelled: Arc<AtomicBool>,
    ended: bool,
}

impl SftpClient {
    pub(crate) fn new(ssh: Option<Ssh>, custom_dial: Option<SftpDial>) -> Self {
        Self {
            ssh: ssh.unwrap_or_else(Ssh::of_the_system),
            custom_dial,
        }
    }

    pub(crate) async fn inspect(
        &self,
        http: &Client,
        address: &Address,
        expected: Option<u64>,
    ) -> Result<Inspected, Halt> {
        http.check_non_http_proxy(address)?;

        let path = path_of(address)?;
        let sftp = self.connect(address).await?;
        let host = address.bare_host().to_owned();

        let attrs = smol::unblock(move || {
            let asked = sftp.stat(&path);

            sftp.get(asked).and_then(sftp::attrs)
        })
        .await
        .map_err(|errno| errno_reason(&host, errno))?;

        if attrs
            .permissions
            .is_some_and(|mode| (mode & FILE_TYPE_MASK) == DIRECTORY_MODE)
        {
            return Err(Reason::IsAFolder.into());
        }

        if let (Some(expected), Some(found)) = (expected, attrs.size)
            && expected != found
        {
            return Err(Reason::LengthDiffers { expected, found }.into());
        }

        Ok(Inspected {
            address: address.clone(),
            name: None,
            size: attrs.size,
            in_parts: attrs.size.is_some(),
        })
    }

    pub(crate) async fn open_fresh(
        &self,
        http: &Client,
        address: &Address,
        expected: Option<u64>,
        single: bool,
    ) -> Result<FreshOpened, Halt> {
        let opened = self
            .open_at(http, address, 0, None, expected, single)
            .await?;

        if opened.size == Some(0) {
            Ok(FreshOpened::Empty)
        } else {
            Ok(FreshOpened::Opened(Box::new(opened)))
        }
    }

    pub(crate) async fn open_resume(
        &self,
        http: &Client,
        address: &Address,
        range: Range<u64>,
        known: Option<&Version>,
        expected_size: u64,
    ) -> Result<ResumeOpened, Halt> {
        let opened = self
            .open_at(http, address, range.start, Some(range.end), None, false)
            .await?;

        if opened.size.is_some_and(|found| found != expected_size) {
            return Ok(ResumeOpened::StartOver);
        }

        if let (Some(known), Some(found)) = (known, &opened.version)
            && !known.fits(found)
        {
            return Ok(ResumeOpened::StartOver);
        }

        Ok(ResumeOpened::Opened(Box::new(opened)))
    }

    pub(crate) async fn check_end(
        &self,
        http: &Client,
        address: &Address,
        size: u64,
        known: Option<&Version>,
    ) -> Result<ResumeOpened, Halt> {
        self.open_resume(http, address, size.saturating_sub(1)..size, known, size)
            .await
    }

    pub(crate) async fn open_range(
        &self,
        http: &Client,
        address: &Address,
        range: Range<u64>,
        version: Option<&Version>,
        expected_size: Option<u64>,
    ) -> Result<RangeOpened, Halt> {
        let opened = self
            .open_at(http, address, range.start, Some(range.end), None, false)
            .await?;

        if let (Some(expected), Some(found)) = (expected_size, opened.size)
            && expected != found
        {
            return Ok(RangeOpened::Changed);
        }

        if let (Some(known), Some(found)) = (version, &opened.version)
            && !known.fits(found)
        {
            return Ok(RangeOpened::Changed);
        }

        Ok(RangeOpened::Opened(Box::new(opened)))
    }

    async fn open_at(
        &self,
        http: &Client,
        address: &Address,
        start: u64,
        end: Option<u64>,
        expected: Option<u64>,
        single: bool,
    ) -> Result<Opened, Halt> {
        http.check_non_http_proxy(address)?;

        let path = path_of(address)?;
        let sftp = Arc::new(self.connect(address).await?);
        let host = address.bare_host().to_owned();
        let opened_sftp = Arc::clone(&sftp);

        let (handle, attrs) = smol::unblock(move || {
            let stated = opened_sftp.stat(&path);
            let attrs = opened_sftp.get(stated).and_then(sftp::attrs)?;

            if attrs
                .permissions
                .is_some_and(|mode| (mode & FILE_TYPE_MASK) == DIRECTORY_MODE)
            {
                return Err(Errno::ISDIR);
            }

            let opens = Opens {
                is_read: true,
                ..Opens::default()
            };
            let asked = opened_sftp.open(&path, opens, vde_sftp::Attrs::default());
            let handle = opened_sftp.get(asked).and_then(sftp::handle)?;

            Ok((handle, attrs))
        })
        .await
        .map_err(|errno| errno_reason(&host, errno))?;

        if let (Some(expected), Some(found)) = (expected, attrs.size)
            && expected != found
        {
            return Err(Reason::LengthDiffers { expected, found }.into());
        }

        let version = attrs
            .times
            .map(|(_, modified)| Version::from_modified(modified.to_string()));
        let effective_end = end.or(attrs.size);
        let body = start_reader(sftp, handle, host, start, effective_end);

        Ok(Opened {
            address: address.clone(),
            peer: None,
            via: Via::Sftp,
            encrypted: true,
            size: attrs.size,
            in_parts: !single && attrs.size.is_some(),
            version,
            name: None,
            checksum: None,
            mirrors: Vec::new(),
            body: Stream::Sftp(Box::new(body)),
        })
    }

    async fn connect(&self, address: &Address) -> Result<Sftp, Halt> {
        let host = address.bare_host().to_owned();
        let user = address.user().map(str::to_owned);
        let port = Some(address.port()).filter(|port| *port != Scheme::Sftp.default_port());

        let target = Destination::new(&host, user.as_deref(), port)
            .ok_or_else(|| Reason::HostNotFound { host: host.clone() })?;
        let ssh = self.ssh.clone();
        let custom_dial = self.custom_dial.clone();

        smol::unblock(move || {
            let result = match custom_dial {
                Some(dial) => dial(target.host(), target.user(), target.port()),
                None => ssh.dials(&target, false, &|| false),
            };

            result.map_err(unreached_reason)
        })
        .await
        .map_err(Halt::from)
    }
}

impl SftpBody {
    pub(crate) async fn next(&mut self, _room: &mut [u8]) -> Result<Bit, Reason> {
        if self.ended {
            return Ok(Bit::End);
        }

        match self.chunks.recv().await {
            Ok(Ok(bytes)) => Ok(Bit::Given(Bytes::from(bytes))),

            Ok(Err(reason)) => {
                self.ended = true;
                Err(reason)
            }

            Err(_) => {
                self.ended = true;
                Ok(Bit::End)
            }
        }
    }
}

impl Drop for SftpBody {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

fn start_reader(
    sftp: Arc<Sftp>,
    handle: Vec<u8>,
    host: String,
    start: u64,
    end: Option<u64>,
) -> SftpBody {
    let (sender, receiver) = smol::channel::bounded(IN_FLIGHT);
    let cancelled = Arc::new(AtomicBool::new(false));
    let reader_cancelled = Arc::clone(&cancelled);

    thread::spawn(move || {
        let piece = u64::from(sftp.can.read_piece.max(4096));
        let mut next_offset = start;
        let mut expected_offset = start;
        let mut in_flight: VecDeque<(u64, u32, Pending)> = VecDeque::with_capacity(IN_FLIGHT);

        let enqueue = |next_offset: &mut u64, in_flight: &mut VecDeque<(u64, u32, Pending)>| {
            while in_flight.len() < IN_FLIGHT {
                let want = match end {
                    Some(end) if *next_offset >= end => break,
                    Some(end) => (end - *next_offset).min(piece) as u32,
                    None => piece as u32,
                };
                let pending = sftp.read(&handle, *next_offset, want);

                in_flight.push_back((*next_offset, want, pending));
                *next_offset += u64::from(want);
            }
        };

        enqueue(&mut next_offset, &mut in_flight);

        while let Some((offset, asked, pending)) = in_flight.pop_front() {
            if reader_cancelled.load(Ordering::Acquire) {
                break;
            }

            match sftp.get(pending).and_then(sftp::data) {
                Ok(Some(bytes)) if !bytes.is_empty() => {
                    let got = bytes.len() as u64;

                    if offset == expected_offset {
                        expected_offset += got;

                        if sender.send_blocking(Ok(bytes)).is_err() {
                            break;
                        }

                        if got < u64::from(asked) {
                            in_flight.clear();
                            next_offset = expected_offset;
                        }

                        enqueue(&mut next_offset, &mut in_flight);
                    } else {
                        in_flight.clear();
                        next_offset = expected_offset;
                        enqueue(&mut next_offset, &mut in_flight);
                    }
                }

                Ok(Some(_)) | Ok(None) => break,

                Err(errno) => {
                    let _ = sender.send_blocking(Err(errno_reason(&host, errno)));

                    break;
                }
            }
        }

        let _ = sftp.close(&handle);

        if reader_cancelled.load(Ordering::Acquire) {
            sftp.cut();
        }
    });

    SftpBody {
        chunks: receiver,
        cancelled,
        ended: false,
    }
}

fn path_of(address: &Address) -> Result<PathBuf, Halt> {
    let raw = address.decoded_path();

    if raw.is_empty() || raw.ends_with(b"/") {
        return Err(Reason::IsAFolder.into());
    }

    if raw.contains(&0) {
        return Err(Reason::NotThere { status: 404 }.into());
    }

    Ok(PathBuf::from(OsString::from_vec(raw)))
}

fn errno_reason(host: &str, errno: Errno) -> Reason {
    match errno {
        Errno::ISDIR => Reason::IsAFolder,
        Errno::NOENT => Reason::NotThere { status: 404 },
        Errno::ACCESS => Reason::NotAllowed { status: 403 },
        _ => Reason::ConnectionLost {
            host: host.to_owned(),
        },
    }
}

fn unreached_reason(why: Unreached) -> Reason {
    match why {
        Unreached::NotReached { host } | Unreached::CalledOff { host } => {
            Reason::HostUnreachable { host }
        }

        Unreached::NotKnown { host } => Reason::HostNotFound { host },
        Unreached::KeyChanged { host } => Reason::HostKeyChanged { host },
        Unreached::NotTrusted { host } => Reason::HostKeyNotTrusted { host },
        Unreached::Refused { .. } => Reason::NotAllowed { status: 403 },
        Unreached::NoSftp { host } => Reason::NoSftp { host },
        Unreached::NoSsh { .. } => Reason::SshNotInstalled,
    }
}
