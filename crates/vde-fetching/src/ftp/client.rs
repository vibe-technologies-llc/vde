use std::{io, net::TcpStream, ops::Range, time::Duration};

use rustls::pki_types::ServerName;
use smol::{Async, Timer, future::FutureExt};

use crate::{
    Address, Garbled, Reason, Scheme, Via,
    disk::Version,
    ftp::{
        reply::{Reply, ReplyError, ReplyParser},
        state::{Action, Credentials, FtpMachine, Goal},
    },
    http::{Bit, Client, Halt, Line, Manners, why_not},
    protocol::{FreshOpened, Inspected, Opened, RangeOpened, ResumeOpened, Stream},
};

const PATIENCE: Duration = Duration::from_secs(30);
const ABORT_PATIENCE: Duration = Duration::from_millis(500);

pub(crate) struct FtpBody {
    data: Option<Line>,
    control: Option<Control>,
    host: String,
    remaining: Option<u64>,
    is_measured: bool,
    ended: bool,
}

struct Control {
    line: Line,
    parser: ReplyParser,
    queued: Vec<Reply>,
    host: String,
}

impl Control {
    fn new(line: Line, host: String) -> Self {
        Self {
            line,
            parser: ReplyParser::new(),
            queued: Vec::new(),
            host,
        }
    }

    async fn read_reply(&mut self) -> Result<Reply, Reason> {
        if !self.queued.is_empty() {
            return Ok(self.queued.remove(0));
        }

        let mut room = [0_u8; 4096];

        loop {
            let read = within_io(PATIENCE, &self.host, self.line.read(&mut room)).await?;

            if read == 0 {
                let _ = self.parser.finish();

                return Err(Reason::Garbled {
                    host: self.host.clone(),
                    what: Garbled::Reply,
                });
            }

            let parsed = self
                .parser
                .feed(&room[..read])
                .map_err(|error| reply_reason(&self.host, error))?;

            if !parsed.is_empty() {
                self.queued.extend(parsed);

                return Ok(self.queued.remove(0));
            }
        }
    }

    async fn send(&mut self, command: &str) -> Result<(), Reason> {
        within_io(
            PATIENCE,
            &self.host,
            self.line.write_all(command.as_bytes()),
        )
        .await
    }

    async fn upgrade_tls(self, client: &Client) -> Result<Self, Reason> {
        let Line::Plain(socket) = self.line else {
            return Ok(self);
        };

        if !self.queued.is_empty() || self.parser.finish().is_err() {
            return Err(Reason::Garbled {
                host: self.host,
                what: Garbled::Reply,
            });
        }

        let config = client.tls_config_without_alpn(&self.host)?;
        let name = ServerName::try_from(self.host.clone()).map_err(|_| Reason::HostNotFound {
            host: self.host.clone(),
        })?;

        let encrypted =
            within_io(PATIENCE, &self.host, Line::encrypted(socket, config, name)).await?;

        Ok(Self {
            line: encrypted,
            parser: ReplyParser::new(),
            queued: Vec::new(),
            host: self.host,
        })
    }

    async fn finish_transfer(mut self, aborted: bool) {
        let host = self.host.clone();

        if aborted {
            let _ = within_io(ABORT_PATIENCE, &host, self.line.write_all(b"ABOR\r\n")).await;
            let _ = within_reason(ABORT_PATIENCE, &host, self.read_reply()).await;
        } else {
            let _ = self.read_reply().await;
        }

        let _ = within_io(ABORT_PATIENCE, &host, self.line.write_all(b"QUIT\r\n")).await;
    }
}

impl FtpBody {
    pub(crate) async fn next(&mut self, room: &mut [u8]) -> Result<Bit, Reason> {
        if self.ended {
            return Ok(Bit::End);
        }

        if let Some(remaining) = self.remaining
            && remaining == 0
        {
            self.ended = true;
            self.data.take();

            if let Some(control) = self.control.take() {
                control.finish_transfer(true).await;
            }

            return Ok(Bit::End);
        }

        let Some(data) = self.data.as_mut() else {
            self.ended = true;

            return Ok(Bit::End);
        };
        let limit = self
            .remaining
            .map_or(room.len(), |left| room.len().min(left as usize));

        let read = within_io(PATIENCE, &self.host, data.read(&mut room[..limit])).await?;

        if read == 0 {
            self.ended = true;
            self.data.take();

            if let Some(mut control) = self.control.take() {
                let final_reply = control.read_reply().await;
                let _ = control.send("QUIT\r\n").await;

                let is_whole =
                    final_reply.map_or(self.is_measured, |reply| (200..300).contains(&reply.code));

                if !is_whole {
                    return Err(Reason::ConnectionLost {
                        host: self.host.clone(),
                    });
                }
            }

            return Ok(Bit::End);
        }

        if let Some(remaining) = &mut self.remaining {
            *remaining = remaining.saturating_sub(read as u64);
        }

        Ok(Bit::Filled(read))
    }
}

pub(crate) async fn inspect(
    client: &Client,
    address: &Address,
    manners: &Manners,
    expected: Option<u64>,
) -> Result<Inspected, Halt> {
    client.check_non_http_proxy(address)?;

    let (mut control, mut machine) = start_session(client, address, manners, Goal::Inspect).await?;

    let mut action = machine.on_reply(control.read_reply().await?)?;

    loop {
        match action {
            Action::Send(command) => {
                control.send(&command).await?;
                action = machine.on_reply(control.read_reply().await?)?;
            }

            Action::UpgradeTls => match control.upgrade_tls(client).await {
                Ok(upgraded) => {
                    control = upgraded;
                    action = machine.on_tls_established()?;
                }

                Err(reason) => return Err(machine.on_tls_failed(reason)),
            },

            Action::Inspected {
                size, can_resume, ..
            } => {
                let _ = control.send("QUIT\r\n").await;

                if let (Some(expected), Some(found)) = (expected, size)
                    && expected != found
                {
                    return Err(Reason::LengthDiffers { expected, found }.into());
                }

                return Ok(Inspected {
                    address: address.clone(),
                    name: None,
                    size,
                    in_parts: can_resume,
                });
            }

            Action::ConnectData { .. } | Action::ReadyToRead { .. } | Action::RestRefused => {
                return Err(Reason::Garbled {
                    host: address.bare_host().to_owned(),
                    what: Garbled::Reply,
                }
                .into());
            }
        }
    }
}

pub(crate) async fn open_fresh(
    client: &Client,
    address: &Address,
    manners: &Manners,
    expected: Option<u64>,
    single: bool,
) -> Result<FreshOpened, Halt> {
    let opened = open_transfer(client, address, manners, 0, None, !single, expected).await?;

    match opened {
        Transfer::Opened(opened) => {
            if opened.size == Some(0) {
                Ok(FreshOpened::Empty)
            } else {
                Ok(FreshOpened::Opened(opened))
            }
        }

        Transfer::RestRefused => Err(Reason::Garbled {
            host: address.bare_host().to_owned(),
            what: Garbled::Reply,
        }
        .into()),
    }
}

pub(crate) async fn open_resume(
    client: &Client,
    address: &Address,
    range: Range<u64>,
    known: Option<&Version>,
    expected_size: u64,
    manners: &Manners,
) -> Result<ResumeOpened, Halt> {
    let transfer = open_transfer(
        client,
        address,
        manners,
        range.start,
        Some(range.end - range.start),
        false,
        None,
    )
    .await?;

    let Transfer::Opened(opened) = transfer else {
        return Ok(ResumeOpened::StartOver);
    };

    if opened.size.is_some_and(|found| found != expected_size) {
        return Ok(ResumeOpened::StartOver);
    }

    if let (Some(known), Some(found)) = (known, &opened.version)
        && !known.fits(found)
    {
        return Ok(ResumeOpened::StartOver);
    }

    Ok(ResumeOpened::Opened(opened))
}

pub(crate) async fn check_end(
    client: &Client,
    address: &Address,
    size: u64,
    known: Option<&Version>,
    manners: &Manners,
) -> Result<ResumeOpened, Halt> {
    open_resume(
        client,
        address,
        size.saturating_sub(1)..size,
        known,
        size,
        manners,
    )
    .await
}

pub(crate) async fn open_range(
    client: &Client,
    address: &Address,
    range: Range<u64>,
    version: Option<&Version>,
    expected_size: Option<u64>,
    manners: &Manners,
) -> Result<RangeOpened, Halt> {
    let transfer = open_transfer(
        client,
        address,
        manners,
        range.start,
        Some(range.end - range.start),
        false,
        None,
    )
    .await?;

    let Transfer::Opened(opened) = transfer else {
        return Ok(RangeOpened::WithoutRanges);
    };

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

    Ok(RangeOpened::Opened(opened))
}

enum Transfer {
    Opened(Box<Opened>),
    RestRefused,
}

async fn open_transfer(
    client: &Client,
    address: &Address,
    manners: &Manners,
    offset: u64,
    limit: Option<u64>,
    probe_rest: bool,
    expected: Option<u64>,
) -> Result<Transfer, Halt> {
    client.check_non_http_proxy(address)?;

    let (mut control, mut machine) = start_session(
        client,
        address,
        manners,
        Goal::Retrieve { offset, probe_rest },
    )
    .await?;
    let mut data_socket: Option<Async<TcpStream>> = None;

    let mut action = machine.on_reply(control.read_reply().await?)?;

    loop {
        match action {
            Action::Send(command) => {
                control.send(&command).await?;
                action = machine.on_reply(control.read_reply().await?)?;
            }

            Action::UpgradeTls => match control.upgrade_tls(client).await {
                Ok(upgraded) => {
                    control = upgraded;
                    action = machine.on_tls_established()?;
                }

                Err(reason) => return Err(machine.on_tls_failed(reason)),
            },

            Action::ConnectData { port, .. } => {
                let host = address.bare_host();
                let socket = within_reason(PATIENCE, host, client.dial_tcp(host, port)).await?;

                data_socket = Some(socket);
                action = machine.on_data_connected()?;
            }

            Action::RestRefused => {
                let _ = control.send("QUIT\r\n").await;

                return Ok(Transfer::RestRefused);
            }

            Action::ReadyToRead {
                size,
                modified,
                can_resume,
                encrypted,
            } => {
                if let (Some(expected), Some(found)) = (expected, size)
                    && expected != found
                {
                    let _ = control.send("QUIT\r\n").await;

                    return Err(Reason::LengthDiffers { expected, found }.into());
                }

                let socket = data_socket.ok_or_else(|| Reason::Garbled {
                    host: address.bare_host().to_owned(),
                    what: Garbled::Reply,
                })?;
                let host = address.bare_host();

                let data = if encrypted {
                    let config = client.tls_config_without_alpn(host)?;
                    let name = ServerName::try_from(host.to_owned()).map_err(|_| {
                        Reason::HostNotFound {
                            host: host.to_owned(),
                        }
                    })?;

                    match within_io(PATIENCE, host, Line::encrypted(socket, config, name)).await {
                        Ok(encrypted) => encrypted,
                        Err(reason) => return Err(machine.on_tls_failed(reason)),
                    }
                } else {
                    Line::Plain(socket)
                };
                let peer = data.peer().or_else(|| control.line.peer());
                let via = if encrypted { Via::Ftps } else { Via::Ftp };
                let version = modified.map(Version::from_modified);
                let body = FtpBody {
                    data: Some(data),
                    control: Some(control),
                    host: host.to_owned(),
                    remaining: limit,
                    is_measured: size.is_some(),
                    ended: false,
                };

                return Ok(Transfer::Opened(Box::new(Opened {
                    address: address.clone(),
                    peer,
                    via,
                    encrypted,
                    size,
                    in_parts: can_resume,
                    version,
                    name: None,
                    checksum: None,
                    mirrors: Vec::new(),
                    body: Stream::Ftp(Box::new(body)),
                })));
            }

            Action::Inspected { .. } => {
                return Err(Reason::Garbled {
                    host: address.bare_host().to_owned(),
                    what: Garbled::Reply,
                }
                .into());
            }
        }
    }
}

async fn start_session(
    client: &Client,
    address: &Address,
    manners: &Manners,
    goal: Goal,
) -> Result<(Control, FtpMachine), Halt> {
    let implicit_tls = address.scheme() == Scheme::Ftps;
    let credentials = credentials_of(address, manners);

    let machine = FtpMachine::new(
        address.clone(),
        credentials,
        goal,
        implicit_tls,
        manners.may_leave_encryption(),
    )?;
    let host = address.bare_host();
    let socket = within_reason(PATIENCE, host, client.dial_tcp(host, address.port())).await?;

    let line = if implicit_tls {
        let config = client.tls_config_without_alpn(host)?;
        let name = ServerName::try_from(host.to_owned()).map_err(|_| Reason::HostNotFound {
            host: host.to_owned(),
        })?;

        within_io(PATIENCE, host, Line::encrypted(socket, config, name)).await?
    } else {
        Line::Plain(socket)
    };

    Ok((Control::new(line, host.to_owned()), machine))
}

fn credentials_of(address: &Address, manners: &Manners) -> Credentials {
    if let Some((user, password)) = manners.password_for(address) {
        if user.eq_ignore_ascii_case("anonymous") {
            return Credentials::Anonymous;
        }

        return Credentials::Named {
            user,
            password: password.reveal().to_owned(),
        };
    }

    if let Some(user) = address.user()
        && !user.eq_ignore_ascii_case("anonymous")
    {
        return Credentials::Named {
            user: user.to_owned(),
            password: String::new(),
        };
    }

    Credentials::Anonymous
}

fn reply_reason(host: &str, _error: ReplyError) -> Reason {
    Reason::Garbled {
        host: host.to_owned(),
        what: Garbled::Reply,
    }
}

fn io_reason(host: &str, trouble: &io::Error) -> Reason {
    if let Some(tls) = trouble
        .get_ref()
        .and_then(|source| source.downcast_ref::<rustls::Error>())
    {
        return why_not(host, tls);
    }

    match trouble.kind() {
        io::ErrorKind::ConnectionRefused => Reason::ConnectionRefused {
            host: host.to_owned(),
        },
        io::ErrorKind::TimedOut => Reason::Silent {
            host: host.to_owned(),
            seconds: PATIENCE.as_secs(),
        },
        _ => Reason::ConnectionLost {
            host: host.to_owned(),
        },
    }
}

async fn within_io<T>(
    limit: Duration,
    host: &str,
    work: impl std::future::Future<Output = io::Result<T>>,
) -> Result<T, Reason> {
    async { work.await.map_err(|trouble| io_reason(host, &trouble)) }
        .or(async {
            Timer::after(limit).await;

            Err(Reason::Silent {
                host: host.to_owned(),
                seconds: limit.as_secs(),
            })
        })
        .await
}

async fn within_reason<T>(
    limit: Duration,
    host: &str,
    work: impl std::future::Future<Output = Result<T, Reason>>,
) -> Result<T, Reason> {
    work.or(async {
        Timer::after(limit).await;

        Err(Reason::Silent {
            host: host.to_owned(),
            seconds: limit.as_secs(),
        })
    })
    .await
}
