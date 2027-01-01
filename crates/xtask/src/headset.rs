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
const PATIENCE: Duration = Duration::from_secs(5);

pub fn turns_into(socket: &Path, extent: Extent) -> io::Result<()> {
    let mut viewer = UnixStream::connect(socket)?;

    viewer.set_read_timeout(Some(PATIENCE))?;
    is_met(&mut viewer)?;
    viewer.write_all(&asked_for(extent))?;
    read::<1>(&mut viewer).map(drop)
}

fn is_met(viewer: &mut UnixStream) -> io::Result<()> {
    const SIZE_AND_FORMAT: usize = 20;

    read::<{ VERSION.len() }>(viewer)?;
    viewer.write_all(VERSION)?;

    let [ways] = read(viewer)?;

    skip(viewer, ways.into())?;
    viewer.write_all(&[WITHOUT_A_PASSWORD])?;
    read::<4>(viewer)?;
    viewer.write_all(&[BESIDE_OTHERS])?;
    read::<SIZE_AND_FORMAT>(viewer)?;

    let name = u32::from_be_bytes(read(viewer)?);

    skip(viewer, name.into())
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
