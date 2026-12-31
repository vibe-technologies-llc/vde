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

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::Path,
        process::Command,
        thread,
        time::{Duration, Instant},
    };

    use vde_coding::{
        Coder, Nv12,
        stand_in::{self, Scene},
    };
    use vde_core::Size;

    use super::Writer;
    use crate::{Microphones, is_key};

    fn said_by(program: &str, asked: &[&str], path: &Path) -> Vec<u8> {
        let said = Command::new(program)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(asked)
            .output()
            .unwrap();

        assert_eq!(String::from_utf8_lossy(&said.stderr), "");
        assert!(said.status.success());
        said.stdout
    }

    #[test]
    #[ignore = "needs ffmpeg"]
    fn a_film_coded_by_the_processor_is_read_back_with_its_silence_in_step() {
        const PICTURES: u32 = 60;

        let size = Size {
            width: 322,
            height: 182,
        };
        let path = env::temp_dir().join(format!("vde-filming-{}.mp4", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut coder = Coder::new(size, 30, 2).unwrap();
        let microphones = Microphones::of(vec![Box::new(|hears| {
            while hears(&[0.0; 1920]) {
                thread::sleep(Duration::from_millis(20));
            }
        })])
        .unwrap()
        .unwrap();

        let writer = Writer::begin(&path, size, coder.head(), Some(microphones.track())).unwrap();
        let begun = Instant::now();

        let sound = microphones.begin(begun, writer.says());
        let time_of = |at: u32| Duration::from_secs(1) * at / 30;

        for at in 0..PICTURES {
            thread::sleep((begun + time_of(at)).saturating_duration_since(Instant::now()));

            let picture = stand_in::desktop(size, Scene::Typing, at);
            let coded = coder
                .code(
                    Nv12 {
                        luma: &picture.luma,
                        chroma: &picture.chroma,
                    },
                    time_of(1),
                    false,
                )
                .unwrap()
                .to_vec();
            let is_key = is_key(&coded);

            writer.picture(coded, time_of(at), is_key).unwrap();
        }

        thread::sleep((begun + time_of(PICTURES)).saturating_duration_since(Instant::now()));
        sound.ends(begun + time_of(PICTURES));
        writer.ends(time_of(PICTURES)).unwrap();

        let told = Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-show_entries"])
            .arg("stream=codec_name,profile,width,height,nb_read_frames,duration")
            .args(["-of", "default=noprint_wrappers=1"])
            .arg(&path)
            .output()
            .unwrap();
        let told = String::from_utf8_lossy(&told.stdout).into_owned();
        let lasting: Vec<f64> = told
            .lines()
            .filter_map(|line| line.strip_prefix("duration=")?.parse().ok())
            .collect();
        let heard = said_by("ffmpeg", &["-map", "0:a", "-f", "f32le", "-"], &path);

        said_by("ffmpeg", &["-xerror", "-f", "null", "-"], &path);
        fs::remove_file(&path).unwrap();

        for said in [
            "codec_name=h264",
            "profile=Constrained Baseline",
            "width=322",
            "height=182",
            "nb_read_frames=60",
            "codec_name=opus",
        ] {
            assert!(told.contains(said), "{said} is not in {told}");
        }

        assert_eq!(lasting.len(), 2, "{told}");
        assert!(
            lasting.iter().all(|seconds| (seconds - 2.0).abs() < 0.05),
            "{lasting:?}"
        );
        assert!(
            heard
                .as_chunks::<4>()
                .0
                .iter()
                .all(|sample| f32::from_le_bytes(*sample).abs() < 0.001)
        );
    }
}
