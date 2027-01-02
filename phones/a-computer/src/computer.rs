use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process,
    sync::{Arc, OnceLock, Weak},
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
