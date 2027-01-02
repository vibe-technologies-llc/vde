use std::{net::SocketAddr, ops::Range, sync::Arc};

use crate::{
    Address, Checksum, Garbled, Reason, Scheme, Via,
    disk::Version,
    ftp::{self, FtpBody},
    http::{Arrived, Ask, Bit, Body as HttpBody, Client, Halt, Head, Manners, Place},
    sftp::{SftpBody, SftpClient},
};

pub(crate) struct Protocols {
    http: Arc<Client>,
    sftp: SftpClient,
}

pub(crate) struct Opened {
    pub(crate) address: Address,
    pub(crate) peer: Option<SocketAddr>,
    pub(crate) via: Via,
    pub(crate) encrypted: bool,
    pub(crate) size: Option<u64>,
    pub(crate) in_parts: bool,
    pub(crate) version: Option<Version>,
    pub(crate) name: Option<String>,
    pub(crate) checksum: Option<Checksum>,
    pub(crate) mirrors: Vec<Address>,
    pub(crate) body: Stream,
}

pub(crate) struct Inspected {
    pub(crate) address: Address,
    pub(crate) name: Option<String>,
    pub(crate) size: Option<u64>,
    pub(crate) in_parts: bool,
}

pub(crate) enum FreshOpened {
    Opened(Box<Opened>),
    Empty,
}

pub(crate) enum ResumeOpened {
    Opened(Box<Opened>),
    StartOver,
}

pub(crate) enum RangeOpened {
    Opened(Box<Opened>),
    Changed,
    WithoutRanges,
}

pub(crate) enum Stream {
    Http(HttpBody),
    Ftp(Box<FtpBody>),
    Sftp(Box<SftpBody>),
}

impl Stream {
    pub(crate) async fn next(&mut self, room: &mut [u8]) -> Result<Bit, Reason> {
        match self {
            Self::Http(body) => body.next(room).await,
            Self::Ftp(body) => body.next(room).await,
            Self::Sftp(body) => body.next(room).await,
        }
    }
}

impl Protocols {
    pub(crate) const fn new(http: Arc<Client>, sftp: SftpClient) -> Self {
        Self { http, sftp }
    }

    pub(crate) const fn http(&self) -> &Arc<Client> {
        &self.http
    }

    pub(crate) fn place(&self, host: &str, most: Option<u32>) -> Option<Place> {
        self.http.place(host, most)
    }

    pub(crate) fn drop_idle(&self) {
        self.http.drop_idle();
    }

    pub(crate) async fn inspect(
        &self,
        address: &Address,
        manners: &Manners,
        expected: Option<u64>,
    ) -> Result<Inspected, Halt> {
        match address.scheme() {
            Scheme::Ftp | Scheme::Ftps => {
                ftp::inspect(&self.http, address, manners, expected).await
            }

            Scheme::Http | Scheme::Https => {
                match self.open_fresh(address, manners, expected, false).await? {
                    FreshOpened::Opened(opened) => Ok(Inspected {
                        address: opened.address,
                        name: opened.name,
                        size: opened.size,
                        in_parts: opened.in_parts,
                    }),
                    FreshOpened::Empty => Ok(Inspected {
                        address: address.clone(),
                        name: None,
                        size: Some(0),
                        in_parts: false,
                    }),
                }
            }

            Scheme::Sftp => self.sftp.inspect(&self.http, address, expected).await,
        }
    }

    pub(crate) async fn open_fresh(
        &self,
        address: &Address,
        manners: &Manners,
        expected: Option<u64>,
        single: bool,
    ) -> Result<FreshOpened, Halt> {
        match address.scheme() {
            Scheme::Ftp | Scheme::Ftps => {
                return ftp::open_fresh(&self.http, address, manners, expected, single).await;
            }

            Scheme::Sftp => {
                return self
                    .sftp
                    .open_fresh(&self.http, address, expected, single)
                    .await;
            }

            Scheme::Http | Scheme::Https => {}
        }

        let mut range = (!single).then_some((0, None));

        loop {
            let arrived = self
                .http
                .travel(
                    Ask {
                        address: address.clone(),
                        range,
                        if_range: None,
                        apart: false,
                    },
                    manners,
                )
                .await?;
            let head = &arrived.head;
            let garbled = |what| Reason::Garbled {
                host: arrived.address.bare_host().to_owned(),
                what,
            };

            let length = head.length().map_err(garbled)?;
            let (size, in_parts) = match head.status {
                200..=205 => (length, false),

                206 => {
                    let part = head
                        .part()
                        .filter(|part| {
                            part.start == 0
                                && part.size == Some(part.end)
                                && length.is_none_or(|length| length == part.end)
                        })
                        .filter(|_| range.is_some());

                    let Some(part) = part else {
                        if range.take().is_none() {
                            return Err(garbled(Garbled::Part).into());
                        }

                        continue;
                    };

                    (part.size, true)
                }

                416 if range.is_some() => {
                    if head.size_of_a_refused_range() == Some(0) {
                        return Ok(FreshOpened::Empty);
                    }

                    range = None;
                    continue;
                }

                _ => return Err(status_reason(head)),
            };

            if let (Some(expected), Some(found)) = (expected, size)
                && expected != found
            {
                return Err(Reason::LengthDiffers { expected, found }.into());
            }

            return Ok(FreshOpened::Opened(Box::new(opened_from_http(
                arrived, size, in_parts,
            ))));
        }
    }

    pub(crate) async fn open_resume(
        &self,
        address: &Address,
        range: Range<u64>,
        known: Option<&Version>,
        expected_size: u64,
        manners: &Manners,
    ) -> Result<ResumeOpened, Halt> {
        match address.scheme() {
            Scheme::Ftp | Scheme::Ftps => {
                return ftp::open_resume(&self.http, address, range, known, expected_size, manners)
                    .await;
            }

            Scheme::Sftp => {
                return self
                    .sftp
                    .open_resume(&self.http, address, range, known, expected_size)
                    .await;
            }

            Scheme::Http | Scheme::Https => {}
        }

        let arrived = self
            .http
            .travel(
                Ask {
                    address: address.clone(),
                    range: Some((range.start, Some(range.end))),
                    if_range: known.and_then(Version::condition),
                    apart: false,
                },
                manners,
            )
            .await?;

        let version = Version::of(&arrived.head);

        match arrived.head.status {
            206 => {}
            200..=205 | 416 => return Ok(ResumeOpened::StartOver),
            _ => return Err(status_reason(&arrived.head)),
        }

        let fits = arrived.head.part().is_some_and(|part| {
            part.start == range.start
                && part.end == range.end
                && part.size.is_none_or(|found| found == expected_size)
        }) && known.is_none_or(|known| known.fits(&version));

        if !fits {
            return Ok(ResumeOpened::StartOver);
        }

        Ok(ResumeOpened::Opened(Box::new(opened_from_http(
            arrived,
            Some(expected_size),
            true,
        ))))
    }

    pub(crate) async fn check_end(
        &self,
        address: &Address,
        size: u64,
        known: Option<&Version>,
        manners: &Manners,
    ) -> Result<ResumeOpened, Halt> {
        match address.scheme() {
            Scheme::Ftp | Scheme::Ftps => {
                return ftp::check_end(&self.http, address, size, known, manners).await;
            }

            Scheme::Sftp => {
                return self.sftp.check_end(&self.http, address, size, known).await;
            }

            Scheme::Http | Scheme::Https => {}
        }

        let arrived = self
            .http
            .travel(
                Ask {
                    address: address.clone(),
                    range: Some((size.saturating_sub(1), Some(size))),
                    if_range: known.and_then(Version::condition),
                    apart: false,
                },
                manners,
            )
            .await?;
        let version = Version::of(&arrived.head);

        let unchanged = arrived.head.status == 206
            && arrived
                .head
                .part()
                .and_then(|part| part.size)
                .is_none_or(|found| found == size)
            && known.is_none_or(|known| known.fits(&version));

        if !unchanged {
            return Ok(ResumeOpened::StartOver);
        }

        Ok(ResumeOpened::Opened(Box::new(opened_from_http(
            arrived,
            Some(size),
            true,
        ))))
    }

    pub(crate) async fn open_range(
        &self,
        address: &Address,
        range: Range<u64>,
        version: Option<&Version>,
        expected_size: Option<u64>,
        manners: &Manners,
    ) -> Result<RangeOpened, Halt> {
        match address.scheme() {
            Scheme::Ftp | Scheme::Ftps => {
                return ftp::open_range(
                    &self.http,
                    address,
                    range,
                    version,
                    expected_size,
                    manners,
                )
                .await;
            }

            Scheme::Sftp => {
                return self
                    .sftp
                    .open_range(&self.http, address, range, version, expected_size)
                    .await;
            }

            Scheme::Http | Scheme::Https => {}
        }

        let arrived = self
            .http
            .travel(
                Ask {
                    address: address.clone(),
                    range: Some((range.start, Some(range.end))),
                    if_range: version.and_then(Version::condition),
                    apart: true,
                },
                manners,
            )
            .await?;
        let found = Version::of(&arrived.head);

        match arrived.head.status {
            206 => {}

            200 if version.is_none() => {
                return Err(Reason::UnexpectedStatus { status: 200 }.into());
            }

            200 | 416 => {
                let is_same = version.is_some_and(|version| version.fits(&found))
                    && arrived.head.length().ok().flatten() == expected_size;

                return Ok(if is_same {
                    RangeOpened::WithoutRanges
                } else {
                    RangeOpened::Changed
                });
            }

            _ => return Err(status_reason(&arrived.head)),
        }

        let length = arrived.head.length().ok().flatten();
        let Some(part) = arrived.head.part() else {
            return Ok(RangeOpened::WithoutRanges);
        };

        if let (Some(expected), Some(other)) = (expected_size, part.size)
            && expected != other
        {
            return match version {
                Some(_) => Ok(RangeOpened::Changed),
                None => Err(Reason::LengthDiffers {
                    expected,
                    found: other,
                }
                .into()),
            };
        }

        if part.start != range.start
            || part.end != range.end
            || length.is_some_and(|length| length != part.end - part.start)
        {
            return Ok(RangeOpened::WithoutRanges);
        }

        if let Some(known) = version
            && !known.fits(&found)
        {
            return Ok(RangeOpened::Changed);
        }

        Ok(RangeOpened::Opened(Box::new(opened_from_http(
            arrived,
            expected_size.or(part.size),
            true,
        ))))
    }
}

fn opened_from_http(arrived: Arrived, size: Option<u64>, in_parts: bool) -> Opened {
    let version = Some(Version::of(&arrived.head));
    let name = arrived.head.name();
    let checksum = arrived.head.checksum();
    let mirrors = if in_parts {
        arrived.head.mirrors(&arrived.address)
    } else {
        Vec::new()
    };
    let encrypted = arrived.address.is_secure();

    Opened {
        address: arrived.address,
        peer: arrived.peer,
        via: arrived.via,
        encrypted,
        size,
        in_parts,
        version,
        name,
        checksum,
        mirrors,
        body: Stream::Http(arrived.body),
    }
}

fn status_reason(head: &Head) -> Halt {
    let status = head.status;
    let reason = match status {
        404 | 410 => Reason::NotThere { status },
        403 | 451 => Reason::NotAllowed { status },
        408 | 425 | 429 | 503 | 509 => Reason::ServerBusy { status },
        500..=599 => Reason::ServerTrouble { status },
        _ => Reason::UnexpectedStatus { status },
    };

    Halt::Failed {
        reason: Box::new(reason),
        wait: head.wait(),
    }
}
