use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::Duration,
};

pub type Extent = (u16, u16);

pub const PLUGGED_IN: Extent = (1280, 720);
pub const UNPLUGGED: Extent = (0, 0);

const VERSION: &[u8; 12] = b"RFB 003.008\n";
const WITHOUT_A_PASSWORD: u8 = 1;
const BESIDE_OTHERS: u8 = 1;
const SET_THE_SIZE: u8 = 251;
const ONE_SCREEN: u8 = 1;
const ASK_FOR_THE_PICTURE: u8 = 3;
const PLAIN: [u8; 4] = [0; 4];
const ONLY_PLAIN_RECTANGLES: [u8; 8] = [2, 0, 0, 1, 0, 0, 0, 0];
const PLAIN_PIXELS: [u8; 20] = [
    0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0,
];
const BYTES_A_PIXEL: usize = 4;
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Viewer {
    line: UnixStream,
    extent: Extent,
}

pub struct Seen {
    pub extent: Extent,
    pub pixels: Vec<[u8; 3]>,
}

pub fn turns_into(socket: &Path, extent: Extent) -> io::Result<()> {
    let mut viewer = Viewer::on(socket)?;

    viewer.line.write_all(&asked_for(extent))?;
    read::<1>(&mut viewer.line).map(drop)
}

impl Viewer {
    pub fn on(socket: &Path) -> io::Result<Self> {
        const FORMAT: usize = 16;

        let mut line = UnixStream::connect(socket)?;

        line.set_read_timeout(Some(PATIENCE))?;
        read::<{ VERSION.len() }>(&mut line)?;
        line.write_all(VERSION)?;

        let [ways] = read(&mut line)?;

        skip(&mut line, ways.into())?;
        line.write_all(&[WITHOUT_A_PASSWORD])?;
        read::<4>(&mut line)?;
        line.write_all(&[BESIDE_OTHERS])?;

        let extent = extent_of(read(&mut line)?);

        read::<FORMAT>(&mut line)?;

        let name = u32::from_be_bytes(read(&mut line)?);

        skip(&mut line, name.into())?;
        Ok(Self { line, extent })
    }

    pub fn sees(&mut self) -> io::Result<Seen> {
        const ANEW: u8 = 0;
        const OF_THE_PICTURE: u8 = 0;

        let (width, height) = self.extent;

        self.line.write_all(
            &[
                &PLAIN_PIXELS[..],
                &ONLY_PLAIN_RECTANGLES,
                &[ASK_FOR_THE_PICTURE, ANEW, 0, 0, 0, 0],
                &width.to_be_bytes(),
                &height.to_be_bytes(),
            ]
            .concat(),
        )?;

        let mut pixels = vec![[0; 3]; usize::from(width) * usize::from(height)];

        let mut left = pixels.len();

        while left > 0 {
            let [kind, _, many, few] = read(&mut self.line)?;

            if kind != OF_THE_PICTURE {
                return Err(io::ErrorKind::InvalidData.into());
            }

            for _ in 0..u16::from_be_bytes([many, few]) {
                left = left.saturating_sub(self.takes_a_rectangle(&mut pixels)?);
            }
        }

        Ok(Seen {
            extent: self.extent,
            pixels,
        })
    }

    fn takes_a_rectangle(&mut self, pixels: &mut [[u8; 3]]) -> io::Result<usize> {
        let (x, y) = extent_of(read(&mut self.line)?);
        let (width, height) = extent_of(read(&mut self.line)?);

        if read::<4>(&mut self.line)? != PLAIN {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let mut row = vec![0; usize::from(width) * BYTES_A_PIXEL];

        for line in 0..usize::from(height) {
            self.line.read_exact(&mut row)?;

            let begins = (usize::from(y) + line) * usize::from(self.extent.0) + usize::from(x);
            let of_the_line = pixels
                .get_mut(begins..begins + usize::from(width))
                .ok_or(io::ErrorKind::InvalidData)?;

            for (pixel, [blue, green, red, _]) in of_the_line
                .iter_mut()
                .zip(row.as_chunks().0.iter().copied())
            {
                *pixel = [red, green, blue];
            }
        }

        Ok(usize::from(width) * usize::from(height))
    }
}

fn extent_of([many, few, more, less]: [u8; 4]) -> Extent {
    (
        u16::from_be_bytes([many, few]),
        u16::from_be_bytes([more, less]),
    )
}

fn asked_for((width, height): Extent) -> Vec<u8> {
    const PADDING: u8 = 0;
    const PLACE: [u8; 4] = [0; 4];
    const NUMBER_AND_FLAGS: [u8; 4] = [0; 4];

    let extent = [width.to_be_bytes(), height.to_be_bytes()].concat();

    [
        &[SET_THE_SIZE, PADDING][..],
        &extent,
        &[ONE_SCREEN, PADDING],
        &NUMBER_AND_FLAGS,
        &PLACE,
        &extent,
        &NUMBER_AND_FLAGS,
    ]
    .concat()
}

fn read<const N: usize>(viewer: &mut UnixStream) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];

    viewer.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn skip(viewer: &mut UnixStream, count: u64) -> io::Result<()> {
    io::copy(&mut viewer.take(count), &mut io::sink()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::{PLUGGED_IN, asked_for};

    #[test]
    fn a_size_is_asked_for_as_the_protocol_says() {
        let asked = asked_for(PLUGGED_IN);

        assert_eq!(asked.len(), 24);
        assert_eq!(asked[..8], [251, 0, 5, 0, 2, 208, 1, 0]);
        assert_eq!(asked[16..20], [5, 0, 2, 208]);
    }
}
