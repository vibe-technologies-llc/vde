use std::{
    fs::File,
    io,
    os::{fd::OwnedFd, unix::fs::FileExt},
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
    },
};

use vde_core::{DmaBuf, Size};
use vde_render::Depth;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    protocol::{
        wl_shm::{self, Format, WlShm},
        wl_shm_pool::{self, WlShmPool},
    },
};

use super::{
    Shell, buffer,
    offering::Audience,
    tally::{Counted, Counts},
};

#[derive(Debug)]
enum Memory {
    Shared {
        file: File,
        _counted: Option<Counted>,
    },
    Pixel([u8; 4]),
}

pub struct Pool {
    memory: Arc<Memory>,
    length: AtomicI32,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    memory: Arc<Memory>,
    offset: u64,
    pub size: Size,
    pub stride: u32,
    pub format: Format,
    pub has_alpha: bool,
}

impl Memory {
    fn write_at(&self, bytes: &[u8], at: u64) -> io::Result<()> {
        match self {
            Self::Shared { file, .. } => file.write_all_at(bytes, at),
            Self::Pixel(_) => Err(io::ErrorKind::ReadOnlyFilesystem.into()),
        }
    }

    fn read_at(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        match self {
            Self::Shared { file, .. } => file.read_exact_at(into, at),

            Self::Pixel(pixel) => {
                let start = usize::try_from(at).unwrap_or(usize::MAX);
                let asked = pixel
                    .get(start..)
                    .and_then(|rest| rest.get(..into.len()))
                    .ok_or(io::ErrorKind::UnexpectedEof)?;

                into.copy_from_slice(asked);
                Ok(())
            }
        }
    }
}

impl Buffer {
    fn within(pool: &Pool, offset: i32, size: Size, stride: i32, format: Format) -> Option<Self> {
        let (depth, has_alpha) = properties_of(format)?;
        let bytes_of_a_pixel = depth.bytes_of_a_pixel() as i64;
        let is_whole = offset >= 0 && size.width > 0 && size.height > 0;
        let row = i64::from(size.width) * bytes_of_a_pixel;
        let end = i64::from(offset) + i64::from(stride) * i64::from(size.height);

        let fits = i64::from(stride) >= row
            && i64::from(stride) % bytes_of_a_pixel == 0
            && end <= i64::from(pool.length.load(Ordering::Relaxed));

        (is_whole && fits).then_some(Self {
            memory: Arc::clone(&pool.memory),
            offset: u64::try_from(offset).ok()?,
            size,
            stride: u32::try_from(stride).ok()?,
            format,
            has_alpha,
        })
    }

    pub const fn depth(&self) -> Depth {
        match self.format {
            Format::Argb8888 | Format::Xrgb8888 => Depth::Eight,
            Format::Argb2101010 | Format::Xrgb2101010 => Depth::Ten,
            Format::Xbgr16161616f => Depth::Half,
            _ => Depth::Eight,
        }
    }

    pub const fn format_code(&self) -> u32 {
        match self.format {
            Format::Argb8888 => DmaBuf::ARGB8888,
            Format::Xrgb8888 => DmaBuf::XRGB8888,
            Format::Argb2101010 => DmaBuf::ARGB2101010,
            Format::Xrgb2101010 => DmaBuf::XRGB2101010,
            Format::Xbgr16161616f => DmaBuf::XBGR16161616F,
            _ => 0,
        }
    }

    pub const fn is_for_windows(&self) -> bool {
        matches!(self.format, Format::Argb8888 | Format::Xrgb8888)
    }

    pub fn of_one(pixel: [u8; 4]) -> Self {
        Self {
            memory: Arc::new(Memory::Pixel(pixel)),
            offset: 0,
            size: Size {
                width: 1,
                height: 1,
            },
            stride: Depth::Eight.bytes_of_a_pixel() as u32,
            format: Format::Argb8888,
            has_alpha: true,
        }
    }

    pub fn write(&self, rows: &[u8]) -> io::Result<()> {
        let row = self.size.width.unsigned_abs() as usize * self.depth().bytes_of_a_pixel();
        let needed = row.saturating_mul(self.size.height.unsigned_abs() as usize);

        if rows.len() != needed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the picture does not fit the buffer",
            ));
        }

        if self.stride as usize == row {
            return self.memory.write_at(rows, self.offset);
        }

        for (at, pixels) in rows.chunks_exact(row).enumerate() {
            let start = self.offset + at as u64 * u64::from(self.stride);

            self.memory.write_at(pixels, start)?;
        }

        Ok(())
    }

    pub fn read(&self, from_row: u32, into: &mut [u8]) -> io::Result<()> {
        let row = u64::from(from_row) * u64::from(self.stride);

        self.memory.read_at(into, self.offset + row)
    }
}

const fn properties_of(format: Format) -> Option<(Depth, bool)> {
    match format {
        Format::Argb8888 => Some((Depth::Eight, true)),
        Format::Xrgb8888 => Some((Depth::Eight, false)),
        Format::Argb2101010 => Some((Depth::Ten, true)),
        Format::Xrgb2101010 => Some((Depth::Ten, false)),
        Format::Xbgr16161616f => Some((Depth::Half, false)),
        _ => None,
    }
}

impl GlobalDispatch<WlShm, Audience> for Shell {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlShm>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let shm = data.init(new, ());

        shm.format(Format::Argb8888);
        shm.format(Format::Xrgb8888);
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<WlShm, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        shm: &WlShm,
        request: wl_shm::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm::Request::CreatePool { id, fd, size } = request {
            let memory: OwnedFd = fd;

            data.init(
                id,
                Pool {
                    memory: Arc::new(Memory::Shared {
                        file: memory.into(),
                        _counted: shell.count(shm, Counts::Files),
                    }),
                    length: AtomicI32::new(size),
                },
            );

            if size <= 0 {
                shm.post_error(wl_shm::Error::InvalidStride, "a pool is not empty");
            }
        }
    }
}

impl Dispatch<WlShmPool, Pool> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        raw: &WlShmPool,
        request: wl_shm_pool::Request,
        pool: &Pool,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_shm_pool::Request::CreateBuffer {
                id,
                offset,
                width,
                height,
                stride,
                format,
            } => {
                let known = match format {
                    WEnum::Value(format) if properties_of(format).is_some() => Some(format),
                    _ => None,
                };
                let made = known.and_then(|format| {
                    Buffer::within(pool, offset, Size { width, height }, stride, format)
                });

                if known.is_none() {
                    raw.post_error(wl_shm::Error::InvalidFormat, "the format was not offered");
                } else if made.is_none() {
                    raw.post_error(wl_shm::Error::InvalidStride, "the buffer leaves its pool");
                }

                data.init(id, made.map(buffer::Buffer::Written));
            }

            wl_shm_pool::Request::Resize { size } => {
                let before = pool.length.fetch_max(size, Ordering::Relaxed);

                if size < before {
                    raw.post_error(wl_shm::Error::InvalidFd, "a pool only grows");
                }
            }

            _ => {}
        }
    }
}
