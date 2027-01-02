use std::{
    env, fs,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    process,
    sync::{Arc, OnceLock, Weak},
    time::Duration,
};

use thiserror::Error;
use vde_tether::{
    CannotStart, Computer, Event, Few, IntoFolder, PublicKey, Refused, Sending, Settings, Store,
    Text, TooLong, TransferId, gathered,
    words::{
        Battery, Button, Clip, FileOffer, Kind, Link, Notice, NoticeAnswered, NoticeEnded,
        NoticePress, NoticePutAway, PlayerCommand, PlayerOrder, Playing, PlayingEnded,
        PlayingState, Refusal, Ring, Word,
    },
};
use zeroize::Zeroizing;

use crate::{
    asked::{Asked, Takes},
    told::{Told, say},
    wishes::{NoWish, Wishes},
};

const PLAYER: &str = "a-computer";

#[derive(Debug, Error)]
pub(crate) enum Failed {
    #[error(transparent)]
    Wish(#[from] NoWish),
    #[error("the input cannot be read")]
    Stdin(#[source] io::Error),
    #[error("the computer cannot begin")]
    Start(#[from] CannotStart),
    #[error("{} cannot be used", path.display())]
    File {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Refused(#[from] Refused),
    #[error(transparent)]
    TooLong(#[from] TooLong),
    #[error("it went away")]
    IsAway,
    #[error("no phone is known")]
    NoPhone,
    #[error("there is no randomness")]
    NoChance(#[from] vde_tether::NoChance),
    #[error("browsing failed: {message}")]
    Browse { message: String },
}

pub(crate) struct Stand {
    wishes: Wishes,
    shelf: Arc<Shelf>,
    manners: Arc<Manners>,
    port: u16,
    computer: Option<Arc<Computer>>,
}

struct Shelf {
    file: Option<PathBuf>,
    held: parking_lot::Mutex<Option<Zeroizing<Vec<u8>>>>,
}

struct Manners {
    into: PathBuf,
    how: parking_lot::Mutex<How>,
}

#[derive(Clone, Copy, Default)]
struct How {
    takes: Takes,
    echoes: bool,
}

impl Store for Shelf {
    fn load(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let Some(file) = &self.file else {
            return Ok(self.held.lock().clone());
        };

        match fs::read(file) {
            Ok(bytes) => Ok(Some(bytes.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn save(&self, bytes: &[u8]) -> io::Result<()> {
        match &self.file {
            Some(file) => fs::write(file, bytes),

            None => {
                *self.held.lock() = Some(bytes.to_vec().into());
                Ok(())
            }
        }
    }
}

impl Stand {
    pub(crate) fn begin(wishes: Wishes) -> Result<Self, Failed> {
        let into = wishes
            .into
            .clone()
            .unwrap_or_else(|| env::temp_dir().join(format!("a-computer-{}", process::id())));

        fs::create_dir_all(&into).map_err(|source| Failed::File {
            path: into.clone(),
            source,
        })?;

        let mut stand = Self {
            shelf: Arc::new(Shelf {
                file: wishes.keep.clone(),
                held: parking_lot::Mutex::default(),
            }),
            manners: Arc::new(Manners {
                into,
                how: parking_lot::Mutex::default(),
            }),
            port: wishes.port,
            wishes,
            computer: None,
        };

        stand.comes_back()?;
        Ok(stand)
    }

    fn comes_back(&mut self) -> Result<(), Failed> {
        if self.computer.is_some() {
            return Ok(());
        }

        let places = (!self.wishes.places.is_empty()).then(|| {
            self.wishes
                .places
                .iter()
                .map(|place| place.at(self.port))
                .collect()
        });
        let settings = Settings {
            port: self.port,
            places,
            is_on_the_network: self.wishes.is_on_the_network,
            code_lives: self.wishes.code_lives,
            system: Text::cut("a-computer"),
            version: Text::cut(env!("CARGO_PKG_VERSION")),
            ..Settings::new(&self.wishes.name, Kind::Computer)
        };
        let itself: Arc<OnceLock<Weak<Computer>>> = Arc::default();
        let listening = Arc::clone(&itself);
        let manners = Arc::clone(&self.manners);

        let computer = Arc::new(Computer::start(
            settings,
            Arc::clone(&self.shelf) as _,
            Arc::new(move |event| {
                let computer = listening.wait().upgrade();

                say(&Told::Happened(&event));

                if let Some(computer) = computer {
                    manners.answer(&computer, event);
                }
            }),
        )?);
        let port = computer.port();

        let _ = itself.set(Arc::downgrade(&computer));

        if self.port != port {
            self.port = port;

            if !self.wishes.places.is_empty() {
                computer.stop();
                return self.comes_back();
            }
        }

        say(&Told::Ready {
            port,
            key: computer.key(),
        });
        self.computer = Some(computer);
        Ok(())
    }

    pub(crate) fn goes_away(&mut self) {
        if let Some(computer) = self.computer.take() {
            computer.stop();
            say(&Told::Gone);
        }
    }

    fn here(&self) -> Result<&Computer, Failed> {
        self.computer.as_deref().ok_or(Failed::IsAway)
    }

    fn tells(&self, word: impl Into<Word>) -> Result<(), Failed> {
        let word = word.into();

        self.to_each_phone(|computer, phone| Ok(computer.tell(phone, word.clone())?))
    }

    fn to_each_phone(
        &self,
        does: impl Fn(&Computer, &PublicKey) -> Result<(), Failed>,
    ) -> Result<(), Failed> {
        let computer = self.here()?;
        let phones = computer.known();

        if phones.is_empty() {
            return Err(Failed::NoPhone);
        }

        phones
            .iter()
            .try_for_each(|phone| does(computer, &phone.key))
    }

    pub(crate) fn does(&mut self, asked: Asked) -> Result<(), Failed> {
        match asked {
            Asked::Invite => say(&Told::Code {
                text: &self.here()?.invite()?.text,
            }),

            Asked::TakeBack => self.here()?.take_invitation_back(),

            Asked::Known => {
                for known in self.here()?.known() {
                    say(&Told::Known { known: &known });
                }
            }

            Asked::Forget => {
                self.to_each_phone(|computer, phone| Ok(computer.forget(phone)?))?;
            }

            Asked::Name(name) => {
                self.here()?.rename(&name);
                self.wishes.name = name;
            }

            Asked::Allow(powers) => {
                self.to_each_phone(|computer, phone| Ok(computer.allow(phone, powers)?))?;
            }

            Asked::Battery {
                percent,
                is_charging,
            } => self.tells(Battery {
                percent,
                is_charging,
            })?,

            Asked::Clipboard(text) => self.tells(Clip {
                text: Text::new(text)?,
            })?,

            Asked::Link(address) => self.tells(Link {
                address: Text::new(address)?,
            })?,

            Asked::Ring(rings) => self.tells(Ring { rings })?,

            Asked::Notice {
                key,
                picture,
                title,
                text,
            } => {
                let picture = match picture {
                    Some(path) => Some(self.here()?.keep_picture(&read(&path)?)?),
                    None => None,
                };

                self.tells(Notice {
                    key: Text::new(key)?,
                    app: Text::cut("A computer"),
                    app_id: Text::cut(PLAYER),
                    app_picture: None,
                    title: Text::cut(&title),
                    text: Text::cut(&text),
                    posted_at_ms: now_ms(),
                    can_be_put_away: true,
                    is_secret: false,
                    is_silent: false,
                    picture,
                    buttons: Few::first([
                        Button {
                            number: 1,
                            label: Text::cut("Open"),
                            answer_hint: None,
                        },
                        Button {
                            number: 2,
                            label: Text::cut("Answer"),
                            answer_hint: Some(Text::cut("Message")),
                        },
                    ]),
                })?;
            }

            Asked::NoticeEnds(key) => self.tells(NoticeEnded {
                key: Text::new(key)?,
            })?,

            Asked::Press { key, button } => self.tells(NoticePress {
                key: Text::new(key)?,
                button,
            })?,

            Asked::Answer {
                key,
                button,
                answer,
            } => self.tells(NoticeAnswered {
                key: Text::new(key)?,
                button,
                answer: Text::new(answer)?,
            })?,

            Asked::PutAway(key) => self.tells(NoticePutAway {
                key: Text::new(key)?,
            })?,

            Asked::Playing { title, artist } => self.tells(Playing {
                player: Text::cut(PLAYER),
                name: Text::cut("A computer"),
                state: PlayingState::Plays,
                title: Text::cut(&title),
                artist: Text::cut(&artist),
                album: Text::default(),
                art: None,
                position_ms: Some(0),
                position_age_ms: 0,
                length_ms: Some(180_000),
                volume_percent: Some(50),
                can: Few::first([
                    PlayerCommand::PlayOrPause,
                    PlayerCommand::Next,
                    PlayerCommand::Previous,
                    PlayerCommand::SeekTo,
                    PlayerCommand::SetVolume,
                ]),
            })?,

            Asked::PlayingEnds => self.tells(PlayingEnded {
                player: Text::cut(PLAYER),
            })?,

            Asked::Order {
                key,
                command,
                value,
            } => self.tells(PlayerOrder {
                player: Text::new(key)?,
                command,
                value,
            })?,

            Asked::Send { path, again } => self.sends(&path, FileOffer::Files, again)?,
            Asked::Picture(path) => self.sends(&path, FileOffer::ClipboardPicture, None)?,
            Asked::Takes(takes) => self.manners.how.lock().takes = takes,
            Asked::Echo(echoes) => self.manners.how.lock().echoes = echoes,
            Asked::Take(transfer) => self.manners.takes(self.here()?, transfer)?,
            Asked::Refuse(transfer) => self.here()?.refuse(transfer, Refusal::ByThePerson)?,
            Asked::CallOff(transfer) => self.here()?.call_off(transfer)?,
            Asked::Browse(path) => self.browses(&path)?,
            Asked::ReadFile(path) => self.reads_file(&path)?,
            Asked::GoAway | Asked::Quit => self.goes_away(),
            Asked::ComeBack => self.comes_back()?,

            Asked::BeginAnew => {
                self.goes_away();
                self.comes_back()?;
            }
        }

        Ok(())
    }

    fn sends(
        &self,
        path: &Path,
        offered_as: FileOffer,
        again: Option<TransferId>,
    ) -> Result<(), Failed> {
        self.to_each_phone(|computer, phone| {
            let (items, source) = gathered(&[path]).map_err(|source| Failed::File {
                path: path.to_owned(),
                source,
            })?;
            let transfer = match again {
                Some(transfer) => transfer,
                None => TransferId::by_chance()?,
            };

            say(&Told::Sending { transfer });

            Ok(computer.send(
                phone,
                Sending {
                    transfer,
                    offered_as,
                    items,
                    source: Box::new(source),
                },
            )?)
        })
    }

    #[cfg(unix)]
    fn browses(&self, path: &str) -> Result<(), Failed> {
        self.to_each_phone(|computer, phone| {
            let mut stream = computer.open_files(phone, Duration::from_secs(10))?;

            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .map_err(|error| Failed::Browse {
                    message: error.to_string(),
                })?;

            sftp_init(&mut stream)?;

            let mut open = Vec::new();

            open.extend_from_slice(&1_u32.to_be_bytes());
            sftp_put_bytes(&mut open, path.as_bytes());
            sftp_send(&mut stream, 11, &open)?;

            let (kind, body) = sftp_recv(&mut stream)?;

            if kind != 102 {
                return Err(Failed::Browse {
                    message: format!("opendir refused ({kind})"),
                });
            }

            let handle = sftp_take_bytes(&body[4..])?;
            let mut names = Vec::new();
            let mut id = 2_u32;

            loop {
                let mut req = Vec::new();

                req.extend_from_slice(&id.to_be_bytes());
                sftp_put_bytes(&mut req, &handle);
                id += 1;
                sftp_send(&mut stream, 12, &req)?;

                let (kind, body) = sftp_recv(&mut stream)?;

                if kind == 101 {
                    let status = u32::from_be_bytes(body[4..8].try_into().unwrap_or([0; 4]));

                    if status == 1 {
                        break;
                    }

                    return Err(Failed::Browse {
                        message: format!("readdir status {status}"),
                    });
                }

                if kind != 104 {
                    return Err(Failed::Browse {
                        message: format!("unexpected reply {kind}"),
                    });
                }

                let mut at = 4;

                let count = sftp_take_u32(&body, &mut at)?;

                for _ in 0..count {
                    let name = sftp_take_slice(&body, &mut at)?;
                    let _long = sftp_take_slice(&body, &mut at)?;

                    sftp_skip_attrs(&body, &mut at)?;
                    names.push(String::from_utf8_lossy(name).into_owned());
                }
            }

            names.sort();
            say(&Told::Browsed { names: &names });
            Ok(())
        })
    }

    #[cfg(not(unix))]
    fn browses(&self, _: &str) -> Result<(), Failed> {
        Err(Failed::Browse {
            message: "unsupported on this platform".to_owned(),
        })
    }

    #[cfg(unix)]
    fn reads_file(&self, path: &str) -> Result<(), Failed> {
        self.to_each_phone(|computer, phone| {
            let mut stream = computer.open_files(phone, Duration::from_secs(10))?;

            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .map_err(|error| Failed::Browse {
                    message: error.to_string(),
                })?;

            sftp_init(&mut stream)?;

            let mut open = Vec::new();

            open.extend_from_slice(&1_u32.to_be_bytes());
            sftp_put_bytes(&mut open, path.as_bytes());
            open.extend_from_slice(&1_u32.to_be_bytes());
            open.extend_from_slice(&0_u32.to_be_bytes());
            sftp_send(&mut stream, 3, &open)?;

            let (kind, body) = sftp_recv(&mut stream)?;

            if kind != 102 {
                return Err(Failed::Browse {
                    message: format!("open refused ({kind})"),
                });
            }

            let handle = sftp_take_bytes(&body[4..])?;
            let mut req = Vec::new();

            req.extend_from_slice(&2_u32.to_be_bytes());
            sftp_put_bytes(&mut req, &handle);
            req.extend_from_slice(&0_u64.to_be_bytes());
            req.extend_from_slice(&65536_u32.to_be_bytes());
            sftp_send(&mut stream, 5, &req)?;

            let (kind, body) = sftp_recv(&mut stream)?;

            if kind != 103 {
                return Err(Failed::Browse {
                    message: format!("read refused ({kind})"),
                });
            }

            let data = sftp_take_bytes(&body[4..])?;
            let text = String::from_utf8_lossy(&data);

            say(&Told::ReadText { text: &text });
            Ok(())
        })
    }

    #[cfg(not(unix))]
    fn reads_file(&self, _: &str) -> Result<(), Failed> {
        Err(Failed::Browse {
            message: "unsupported on this platform".to_owned(),
        })
    }
}

#[cfg(unix)]
fn sftp_put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

#[cfg(unix)]
fn sftp_send(
    stream: &mut std::os::unix::net::UnixStream,
    kind: u8,
    payload: &[u8],
) -> Result<(), Failed> {
    let len = (1 + payload.len()) as u32;
    let map = |error: io::Error| Failed::Browse {
        message: error.to_string(),
    };

    stream.write_all(&len.to_be_bytes()).map_err(map)?;
    stream.write_all(&[kind]).map_err(map)?;
    stream.write_all(payload).map_err(map)?;
    stream.flush().map_err(map)
}

#[cfg(unix)]
fn sftp_recv(stream: &mut std::os::unix::net::UnixStream) -> Result<(u8, Vec<u8>), Failed> {
    let map = |error: io::Error| Failed::Browse {
        message: error.to_string(),
    };
    let mut head = [0_u8; 5];

    stream.read_exact(&mut head).map_err(map)?;

    let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;

    if len == 0 || len > 512 * 1024 {
        return Err(Failed::Browse {
            message: format!("invalid sftp packet len {len}"),
        });
    }

    let mut body = vec![0_u8; len - 1];

    stream.read_exact(&mut body).map_err(map)?;
    Ok((head[4], body))
}

#[cfg(unix)]
fn sftp_init(stream: &mut std::os::unix::net::UnixStream) -> Result<(), Failed> {
    sftp_send(stream, 1, &3_u32.to_be_bytes())?;

    let (kind, _) = sftp_recv(stream)?;

    if kind != 2 {
        return Err(Failed::Browse {
            message: format!("expected version reply, got {kind}"),
        });
    }

    Ok(())
}

#[cfg(unix)]
fn sftp_take_u32(body: &[u8], at: &mut usize) -> Result<u32, Failed> {
    let end = at.saturating_add(4);
    let chunk: [u8; 4] = body
        .get(*at..end)
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| Failed::Browse {
            message: "short sftp reply".to_owned(),
        })?;

    *at = end;
    Ok(u32::from_be_bytes(chunk))
}

#[cfg(unix)]
fn sftp_take_slice<'a>(body: &'a [u8], at: &mut usize) -> Result<&'a [u8], Failed> {
    let len = sftp_take_u32(body, at)? as usize;
    let end = at.saturating_add(len);
    let slice = body.get(*at..end).ok_or_else(|| Failed::Browse {
        message: "short sftp string".to_owned(),
    })?;

    *at = end;
    Ok(slice)
}

#[cfg(unix)]
fn sftp_take_bytes(body: &[u8]) -> Result<Vec<u8>, Failed> {
    let mut at = 0;

    Ok(sftp_take_slice(body, &mut at)?.to_vec())
}

#[cfg(unix)]
fn sftp_skip_attrs(body: &[u8], at: &mut usize) -> Result<(), Failed> {
    let flags = sftp_take_u32(body, at)?;

    if flags & 0x01 != 0 {
        *at = at.saturating_add(8);
    }

    if flags & 0x02 != 0 {
        *at = at.saturating_add(8);
    }

    if flags & 0x04 != 0 {
        *at = at.saturating_add(4);
    }

    if flags & 0x08 != 0 {
        *at = at.saturating_add(8);
    }

    if flags & 0x8000_0000 != 0 {
        let count = sftp_take_u32(body, at)?;

        for _ in 0..count {
            let _ = sftp_take_slice(body, at)?;
            let _ = sftp_take_slice(body, at)?;
        }
    }

    Ok(())
}

impl Manners {
    fn takes(&self, computer: &Computer, transfer: TransferId) -> Result<(), Refused> {
        computer.accept(transfer, Box::new(IntoFolder::new(&self.into, transfer)))
    }

    fn answer(&self, computer: &Computer, event: Event) {
        let How { takes, echoes } = *self.how.lock();

        let answered = match event {
            Event::Offered { offer, .. } => match takes {
                Takes::Yes => self.takes(computer, offer.transfer),
                Takes::No => computer.refuse(offer.transfer, Refusal::ByThePerson),
                Takes::Ask => Ok(()),
            },

            Event::Told {
                by,
                word: Word::Clip(clip),
            } if echoes => computer.tell(
                &by,
                Clip {
                    text: Text::cut(&format!("echo: {}", clip.text.as_str())),
                },
            ),

            Event::PictureArrived { picture, .. } => {
                say(&Told::PictureCame {
                    picture,
                    bytes: computer.picture(picture).map_or(0, |bytes| bytes.len()),
                });
                Ok(())
            }

            _ => Ok(()),
        };

        if let Err(refused) = answered {
            say(&Told::Failed { why: &refused });
        }
    }
}

fn read(path: &Path) -> Result<Vec<u8>, Failed> {
    fs::read(path).map_err(|source| Failed::File {
        path: path.to_owned(),
        source,
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}
