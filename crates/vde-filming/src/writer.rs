use std::{
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread::{self, JoinHandle},
    time::Duration,
};

use vde_core::Size;
use vde_reel::{Picture, Reel, Sound};

use crate::error::{Error, Result};

pub enum Said {
    Picture {
        coded: Vec<u8>,
        at: Duration,
        is_key: bool,
    },
    Sound {
        coded: Vec<u8>,
        samples: u32,
    },
    Over(Duration),
}

pub type Says = SyncSender<Said>;

pub struct Writer {
    says: Says,
    writes: JoinHandle<Result<()>>,
}

impl Writer {
    pub fn begin(path: &Path, size: Size, head: &[u8], sound: Option<Sound>) -> Result<Self> {
        const WAITING_AT_MOST: usize = 240;

        let path = path.to_path_buf();
        let file = File::create_new(&path).map_err(|source| Error::NotWritten {
            path: path.clone(),
            source,
        })?;
        let reel = Reel::begin(
            BufWriter::new(file),
            Picture {
                width: size.width as u16,
                height: size.height as u16,
                head,
            },
            sound,
        )?;
        let (says, said) = sync_channel(WAITING_AT_MOST);

        Ok(Self {
            says,
            writes: thread::spawn(move || written(reel, &said, path)),
        })
    }

    pub fn says(&self) -> Says {
        self.says.clone()
    }

    pub fn picture(&self, coded: Vec<u8>, at: Duration, is_key: bool) -> Result<()> {
        self.says
            .send(Said::Picture { coded, at, is_key })
            .map_err(|_| Error::WriterGone)
    }

    pub fn ends(self, at: Duration) -> Result<()> {
        let _ = self.says.send(Said::Over(at));

        self.writes.join().unwrap_or(Err(Error::WriterGone))
    }
}

fn written(mut reel: Reel<BufWriter<File>>, said: &Receiver<Said>, path: PathBuf) -> Result<()> {
    let mut until = Duration::ZERO;

    for said in said {
        match said {
            Said::Picture { coded, at, is_key } => {
                until = at;
                reel.picture(&coded, at, is_key)?;
            }

            Said::Sound { coded, samples } => reel.sound(&coded, samples),

            Said::Over(at) => {
                until = at;
                break;
            }
        }
    }

    let not_written = |source| Error::NotWritten { path, source };

    reel.ends(until)?
        .into_inner()
        .map_err(|error| error.into_error())
        .and_then(|file| file.sync_all())
        .map_err(not_written)
}
