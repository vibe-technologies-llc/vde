use std::{
    env, fs,
    fs::File,
    path::{Path, PathBuf},
    process,
};

use gif::{Encoder, Repeat};
use vde_core::{Pixels, Size};
use vde_picture::Format;

pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-view-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub fn at(&self, name: &str) -> PathBuf {
        if name.is_empty() {
            self.0.clone()
        } else {
            self.0.join(name)
        }
    }

    pub fn picture(&self, name: &str, (width, height): (i32, i32)) -> PathBuf {
        let path = self.at(name);

        written(&path, (width, height));
        path
    }

    pub fn wider_picture(&self, name: &str, size: (i32, i32)) -> PathBuf {
        const AFTER_THE_HEADER: usize = 33;
        const IN_DISPLAY_P3: [u8; 4] = [12, 13, 0, 1];

        let path = self.at(name);
        let png = Format::Png.encoded(&shaded(size)).unwrap();

        let (header, rest) = png.split_at(AFTER_THE_HEADER);
        let code_points = [
            &4_u32.to_be_bytes()[..],
            b"cICP",
            &IN_DISPLAY_P3,
            &0x6e03_e3ef_u32.to_be_bytes(),
        ]
        .concat();

        fs::write(&path, [header, &code_points, rest].concat()).unwrap();
        path
    }

    pub fn picture_with_a_map(&self, name: &str, (width, height): (i32, i32)) -> PathBuf {
        const SAID: &str =
            "hdrgm:Version=\"1.0\" hdrgm:GainMapMax=\"2\" hdrgm:HDRCapacityMax=\"2\"";
        const INDEX: usize = 8 + 2 + 12 + 4;
        const ENTRIES: usize = 32;
        const LENGTH_OF_THE_INDEX: usize = 4 + 4 + INDEX + ENTRIES;
        const BEGINS_AT: usize = 2 + 4 + 4;

        let path = self.at(name);
        let base = Format::Jpeg.encoded(&shaded((width, height))).unwrap();
        let plain_map = Format::Jpeg.encoded(&shaded((8, 8))).unwrap();

        let segment = |kind: u8, body: &[u8]| {
            let length = (body.len() as u16 + 2).to_be_bytes();

            [&[0xff, kind], &length[..], body].concat()
        };
        let xmp = format!("http://ns.adobe.com/xap/1.0/\0<x {SAID}/>");

        let map = [
            &plain_map[..2],
            &segment(0xe1, xmp.as_bytes()),
            &plain_map[2..],
        ]
        .concat();
        let primary = base.len() + LENGTH_OF_THE_INDEX;
        let entry = |length: usize, offset: usize| {
            [0, length as u32, offset as u32, 0]
                .map(u32::to_be_bytes)
                .concat()
        };

        let index = [
            &b"MPF\0MM\0*"[..],
            &8_u32.to_be_bytes(),
            &1_u16.to_be_bytes(),
            &0xb002_u16.to_be_bytes(),
            &7_u16.to_be_bytes(),
            &(ENTRIES as u32).to_be_bytes(),
            &(INDEX as u32).to_be_bytes(),
            &0_u32.to_be_bytes(),
            &entry(primary, 0),
            &entry(map.len(), primary - BEGINS_AT),
        ]
        .concat();

        fs::write(
            &path,
            [&base[..2], &segment(0xe2, &index), &base[2..], &map].concat(),
        )
        .unwrap();
        path
    }

    pub fn deep_picture(&self, name: &str, (width, height): (u32, u32)) -> PathBuf {
        let path = self.at(name);
        let samples: Vec<u8> = (0..width * height)
            .flat_map(|at| (at as u16).wrapping_mul(7).to_be_bytes())
            .collect();

        let mut encoder = png::Encoder::new(File::create(&path).unwrap(), width, height);

        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&samples)
            .unwrap();
        path
    }

    pub fn clear_deep_picture(
        &self,
        name: &str,
        (width, height): (u32, u32),
        grey_and_alpha: impl Fn(u32) -> [u16; 2],
    ) -> PathBuf {
        let path = self.at(name);
        let samples: Vec<u8> = (0..width * height)
            .flat_map(grey_and_alpha)
            .flat_map(u16::to_be_bytes)
            .collect();

        let mut encoder = png::Encoder::new(File::create(&path).unwrap(), width, height);

        encoder.set_color(png::ColorType::GrayscaleAlpha);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&samples)
            .unwrap();
        path
    }

    pub fn deep_moving(&self, name: &str, greys: &[u16]) -> PathBuf {
        const PIXELS: usize = 4;

        let path = self.at(name);
        let mut encoder = png::Encoder::new(File::create(&path).unwrap(), 2, 2);

        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder.set_animated(greys.len() as u32, 0).unwrap();
        encoder.set_frame_delay(3, 100).unwrap();

        let mut writer = encoder.write_header().unwrap();

        for grey in greys {
            writer
                .write_image_data(&grey.to_be_bytes().repeat(PIXELS))
                .unwrap();
        }

        writer.finish().unwrap();
        path
    }

    pub fn raw(&self, name: &str, (width, height): (i32, i32)) -> PathBuf {
        const HEADER: u32 = 8;
        const LONG: u16 = 4;

        let path = self.at(name);
        let jpeg = Format::Jpeg.encoded(&shaded((width, height))).unwrap();

        let tag = |number: u16, value: u32| {
            [
                &number.to_le_bytes()[..],
                &LONG.to_le_bytes(),
                &1_u32.to_le_bytes(),
                &value.to_le_bytes(),
            ]
            .concat()
        };
        let file = [
            &b"II*\0"[..],
            &(HEADER + jpeg.len() as u32).to_le_bytes(),
            &jpeg,
            &3_u16.to_le_bytes(),
            &tag(0x0201, HEADER),
            &tag(0x0202, jpeg.len() as u32),
            &tag(0xc612, 1),
            &[0; 4],
        ]
        .concat();

        fs::write(&path, file).unwrap();
        path
    }

    pub fn moving(&self, name: &str, frames: u8) -> PathBuf {
        const HUNDREDTHS: u16 = 3;

        let path = self.at(name);
        let mut encoder = Encoder::new(File::create(&path).unwrap(), 2, 2, &[]).unwrap();

        encoder.set_repeat(Repeat::Infinite).unwrap();

        for number in 1..=frames {
            let mut frame =
                gif::Frame::from_grayscale_with_alpha(2, 2, &[number * 40, 255].repeat(4));

            frame.delay = HUNDREDTHS;
            encoder.write_frame(&frame).unwrap();
        }

        drop(encoder);
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn written(path: &Path, size: (i32, i32)) {
    vde_picture::write_a_png(&shaded(size), File::create(path).unwrap()).unwrap();
}

fn shaded((width, height): (i32, i32)) -> Pixels {
    Pixels {
        size: Size { width, height },
        bytes: (0..width * height)
            .flat_map(|at| [at as u8, (at / width) as u8, 80, 255])
            .collect(),
    }
}
