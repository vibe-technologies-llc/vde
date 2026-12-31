use std::{thread, time::Instant};

use vde_coding::{Coder, Nv12, Tempo};
use vde_core::{DmaBuf, Rect, Size};
use vde_vk::{Device, Fetcher, Sheet};

use crate::error::Result;

pub struct Filmer(By);

enum By {
    TheCard {
        filmer: Box<vde_vk::Filmer>,
        at_most_a_second: u32,
    },
    TheProcessor(Box<Processor>),
}

struct Processor {
    fetcher: Fetcher,
    coder: Coder,
    tempo: Tempo,
    filmed_at: Option<Instant>,
}

impl Filmer {
    pub(crate) fn new(
        device: &Device,
        of: Size,
        part: Rect,
        at_most_a_second: u32,
    ) -> Result<Self> {
        const LARGEST_BY_THE_PROCESSOR: Size = Size {
            width: 4096,
            height: 2304,
        };

        if device.codes_films() {
            return Ok(Self(By::TheCard {
                filmer: Box::new(vde_vk::Filmer::new(device, of, part, at_most_a_second)?),
                at_most_a_second,
            }));
        }

        let threads = thread::available_parallelism().map_or(1, Into::into);
        let at_most = Tempo::fitting(at_most_a_second, threads);
        let fetcher = Fetcher::new(device, of, part, at_most, LARGEST_BY_THE_PROCESSOR)?;

        let coder = Coder::new(fetcher.size(), at_most, Coder::threads_for(threads))?;

        Ok(Self(By::TheProcessor(Box::new(Processor {
            fetcher,
            coder,
            tempo: Tempo::of(at_most),
            filmed_at: None,
        }))))
    }

    pub const fn is_by_the_processor(&self) -> bool {
        matches!(self.0, By::TheProcessor(_))
    }

    pub fn pictures_a_second(&self) -> u32 {
        match &self.0 {
            By::TheCard {
                at_most_a_second, ..
            } => *at_most_a_second,
            By::TheProcessor(processor) => processor.tempo.pictures_a_second(),
        }
    }

    pub fn looks_at(&mut self, of: Size, part: Rect) -> Result<()> {
        match &mut self.0 {
            By::TheCard { filmer, .. } => filmer.looks_at(of, part)?,
            By::TheProcessor(processor) => processor.fetcher.looks_at(of, part)?,
        }

        Ok(())
    }

    pub fn size(&self) -> Size {
        match &self.0 {
            By::TheCard { filmer, .. } => filmer.size(),
            By::TheProcessor(processor) => processor.fetcher.size(),
        }
    }

    pub fn head(&self) -> &[u8] {
        match &self.0 {
            By::TheCard { filmer, .. } => filmer.head(),
            By::TheProcessor(processor) => processor.coder.head(),
        }
    }

    pub fn sheet(&self, picture: &DmaBuf) -> Result<Sheet> {
        Ok(match &self.0 {
            By::TheCard { filmer, .. } => filmer.sheet(picture)?,
            By::TheProcessor(processor) => processor.fetcher.sheet(picture)?,
        })
    }

    pub fn film(&mut self, sheet: &Sheet, is_key: bool) -> Result<&[u8]> {
        Ok(match &mut self.0 {
            By::TheCard { filmer, .. } => filmer.film(sheet, is_key)?,

            By::TheProcessor(processor) => {
                processor.codes(is_key, |fetcher| fetcher.fetch(sheet))?
            }
        })
    }

    pub fn film_pixels(&mut self, pixels: &[u8], is_key: bool) -> Result<&[u8]> {
        Ok(match &mut self.0 {
            By::TheCard { filmer, .. } => filmer.film_pixels(pixels, is_key)?,

            By::TheProcessor(processor) => {
                processor.codes(is_key, |fetcher| fetcher.fetch_pixels(pixels))?
            }
        })
    }
}

impl Processor {
    fn codes(
        &mut self,
        is_key: bool,
        fetches: impl FnOnce(&mut Fetcher) -> vde_vk::Result<(&[u8], &[u8])>,
    ) -> Result<&[u8]> {
        let began = Instant::now();
        let since_the_last = self
            .filmed_at
            .replace(began)
            .map_or_else(Default::default, |last| began.duration_since(last));

        let (luma, chroma) = fetches(&mut self.fetcher)?;

        let coded = self
            .coder
            .code(Nv12 { luma, chroma }, since_the_last, is_key)?;

        self.tempo.took(began.elapsed());
        Ok(coded)
    }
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

    use vde_coding::stand_in::{self, Scene};
    use vde_core::{Rect, Size};
    use vde_vk::{Device, Instance, Priority};

    use super::Filmer;

    fn devices() -> Option<(Option<Device>, Device)> {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();
        let adapter = adapters
            .iter()
            .find(|adapter| adapter.can_draw_the_desktop())?;

        Some((
            instance.device_that_films(adapter).ok(),
            instance.device(adapter, Priority::Ordinary).ok()?,
        ))
    }

    fn lights_read_back(path: &Path, size: Size) -> Vec<u8> {
        let decoded = Command::new("ffmpeg")
            .args(["-v", "error", "-xerror", "-err_detect", "explode", "-i"])
            .arg(path)
            .args([
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "yuv420p",
                "-",
            ])
            .output()
            .unwrap();

        assert_eq!(String::from_utf8_lossy(&decoded.stderr), "");
        assert!(decoded.status.success());

        let pixels = (size.width * size.height) as usize;

        decoded
            .stdout
            .chunks_exact(pixels * 3 / 2)
            .flat_map(|picture| &picture[..pixels])
            .copied()
            .collect()
    }

    fn closeness(read: &[u8], wanted: &[u8]) -> f64 {
        let squares: u64 = read
            .iter()
            .zip(wanted)
            .map(|(read, wanted)| u64::from(read.abs_diff(*wanted)).pow(2))
            .sum();

        10.0 * (255.0 * 255.0 * read.len() as f64 / squares.max(1) as f64).log10()
    }

    fn lights(size: Size, pixels: &[u8]) -> Vec<u8> {
        assert_eq!(pixels.len(), (size.width * size.height) as usize * 4);

        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[blue, green, red, _]| {
                let light =
                    0.2126 * f32::from(red) + 0.7152 * f32::from(green) + 0.0722 * f32::from(blue);

                (16.0 + 219.0 / 255.0 * light).round() as u8
            })
            .collect()
    }

    fn filmed(filmer: &mut Filmer, pictures: &[Vec<u8>]) -> (Vec<u8>, usize) {
        let mut stream = filmer.head().to_vec();
        let mut first = 0;

        let began = Instant::now();

        for (at, picture) in pictures.iter().enumerate() {
            let due = began + Duration::from_secs(1) / 60 * at as u32;

            thread::sleep(due.saturating_duration_since(Instant::now()));

            let coded = filmer.film_pixels(picture, false).unwrap();

            if at == 0 {
                first = coded.len();
            }

            stream.extend(coded);
        }

        (stream, first)
    }

    #[test]
    #[ignore = "needs a GPU and ffmpeg"]
    fn by_the_processor_a_film_begun_with_a_change_of_size_is_read_back_and_close_to_the_cards() {
        const PICTURES: u32 = 30;

        let Some((card, processor)) = devices() else {
            return;
        };

        let [width, height] = [1366, 768];

        let size = Size { width, height };
        let whole = Rect::new(0, 0, width, height);

        for scene in Scene::ALL {
            let pictures: Vec<Vec<u8>> = (0..PICTURES)
                .map(|at| stand_in::pixels(size, scene, at))
                .collect();
            let wanted: Vec<u8> = pictures
                .iter()
                .flat_map(|picture| lights(size, picture))
                .collect();

            let measured = |device: &Device, name: &str| {
                let mut filmer = Filmer::new(device, size, whole, 60).unwrap();

                filmer.looks_at(size, whole).unwrap();

                let (stream, first) = filmed(&mut filmer, &pictures);
                let path =
                    env::temp_dir().join(format!("vde-render-{}-{name}.h264", std::process::id()));

                fs::write(&path, &stream).unwrap();

                let read = lights_read_back(&path, size);

                fs::remove_file(&path).unwrap();

                assert_eq!(read.len(), wanted.len(), "{name} {scene:?}");

                println!(
                    "{width}x{height} {scene:?} {name}: {} kB first, {} kB the rest, {:.1} dB",
                    first / 1000,
                    (stream.len() - first) / 1000,
                    closeness(&read, &wanted),
                );
                closeness(&read, &wanted)
            };

            let by_the_processor = measured(&processor, "processor");

            if let Some(card) = &card {
                measured(card, "card");
            }

            assert!(by_the_processor > 34.0, "{scene:?}");
        }
    }
}
