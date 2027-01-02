use std::{
    io::{Read, Write},
    os::unix::ffi::OsStrExt,
    path::Path,
    time::Duration,
};

use rustix::io::Errno;

use crate::{
    line::{self, Line, Pending},
    wire::{Attrs, Kind, Named, Parts, Reply, Request, Status},
};

const PATIENCE: Duration = Duration::from_secs(30);
const PATIENCE_WITH_WORK: Duration = Duration::from_secs(600);

pub type Answer<T> = Result<T, Errno>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Can {
    pub posix_rename: bool,
    pub statvfs: bool,
    pub hardlink: bool,
    pub fsync: bool,
    pub copy_data: bool,
    pub lsetstat: bool,
    pub limits: bool,
    pub read_piece: u32,
    pub write_piece: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    pub block: u32,
    pub unit: u32,
    pub blocks: u64,
    pub free: u64,
    pub available: u64,
    pub files: u64,
    pub free_files: u64,
    pub longest_name: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Opens {
    pub is_read: bool,
    pub is_written: bool,
    pub appends: bool,
    pub creates: bool,
    pub truncates: bool,
    pub must_be_new: bool,
}

pub struct Sftp {
    line: Line,
    pub can: Can,
    patience: Duration,
}

impl Default for Can {
    fn default() -> Self {
        const SURE: u32 = 32 << 10;

        Self {
            posix_rename: false,
            statvfs: false,
            hardlink: false,
            fsync: false,
            copy_data: false,
            lsetstat: false,
            limits: false,
            read_piece: SURE,
            write_piece: SURE,
        }
    }
}

impl Can {
    fn told(names: &[(Vec<u8>, Vec<u8>)]) -> Self {
        let mut can = Self::default();

        for (name, _) in names {
            match name.as_slice() {
                b"posix-rename@openssh.com" => can.posix_rename = true,
                b"statvfs@openssh.com" => can.statvfs = true,
                b"hardlink@openssh.com" => can.hardlink = true,
                b"fsync@openssh.com" => can.fsync = true,
                b"copy-data" => can.copy_data = true,
                b"lsetstat@openssh.com" => can.lsetstat = true,
                b"limits@openssh.com" => can.limits = true,
                _ => {}
            }
        }

        can
    }

    fn within(&mut self, limits: &[u8]) {
        const SMALLEST: u64 = 4 << 10;
        const LARGEST: u64 = 128 << 10;

        let mut parts = Parts::of(limits);

        let (Ok(_), Ok(read), Ok(write)) = (parts.long(), parts.long(), parts.long()) else {
            return;
        };
        let piece = |told: u64, sure: u32| match told {
            0 => sure,
            told => told.clamp(SMALLEST, LARGEST) as u32,
        };

        self.read_piece = piece(read, self.read_piece);
        self.write_piece = piece(write, self.write_piece);
    }
}

impl Opens {
    const fn flags(self) -> u32 {
        (self.is_read as u32)
            | ((self.is_written as u32) << 1)
            | ((self.appends as u32) << 2)
            | ((self.creates as u32) << 3)
            | ((self.truncates as u32) << 4)
            | ((self.must_be_new as u32) << 5)
    }
}

impl Sftp {
    pub fn over(
        from: impl Read + Send + 'static,
        into: impl Write + Send + 'static,
        hang_up: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        Self::over_with_patience(from, into, hang_up, PATIENCE)
    }

    pub fn over_with_patience(
        mut from: impl Read + Send + 'static,
        mut into: impl Write + Send + 'static,
        hang_up: impl FnOnce() + Send + 'static,
        patience: Duration,
    ) -> std::io::Result<Self> {
        let names = line::greeted(&mut from, &mut into)?;
        let mut sftp = Self {
            line: Line::over(from, into, hang_up),
            can: Can::told(&names),
            patience,
        };

        if sftp.can.limits
            && let Ok(Reply::Extended(limits)) = sftp.get(sftp.extended(b"limits@openssh.com"))
        {
            sftp.can.within(&limits);
        }

        Ok(sftp)
    }

    pub fn is_cut(&self) -> bool {
        self.line.is_cut()
    }

    pub fn cut(&self) {
        self.line.cut();
    }

    pub fn get(&self, asked: Pending) -> Answer<Reply> {
        asked.within(self.patience).map_err(|_| Errno::NOTCONN)
    }

    pub fn wait_for_work(&self, asked: Pending) -> Answer<Reply> {
        asked.within(PATIENCE_WITH_WORK).map_err(|_| Errno::NOTCONN)
    }

    pub fn lstat(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Lstat, path)
    }

    pub fn stat(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Stat, path)
    }

    pub fn fstat(&self, handle: &[u8]) -> Pending {
        self.line.ask(Request::new(Kind::Fstat).string(handle))
    }

    pub fn setstat(&self, path: &Path, attrs: Attrs) -> Pending {
        let request = Request::new(Kind::Setstat).string(path.as_os_str().as_bytes());

        self.line.ask(request.attrs(attrs))
    }

    pub fn lsetstat(&self, path: &Path, attrs: Attrs) -> Pending {
        let request = self.extension(b"lsetstat@openssh.com");

        self.line
            .ask(request.string(path.as_os_str().as_bytes()).attrs(attrs))
    }

    pub fn fsetstat(&self, handle: &[u8], attrs: Attrs) -> Pending {
        self.line
            .ask(Request::new(Kind::Fsetstat).string(handle).attrs(attrs))
    }

    pub fn opendir(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Opendir, path)
    }

    pub fn readdir(&self, handle: &[u8]) -> Pending {
        self.line.ask(Request::new(Kind::Readdir).string(handle))
    }

    pub fn open(&self, path: &Path, opens: Opens, attrs: Attrs) -> Pending {
        let request = Request::new(Kind::Open)
            .string(path.as_os_str().as_bytes())
            .number(opens.flags());

        self.line.ask(request.attrs(attrs))
    }

    pub fn close(&self, handle: &[u8]) -> Pending {
        self.line.ask(Request::new(Kind::Close).string(handle))
    }

    pub fn read(&self, handle: &[u8], offset: u64, length: u32) -> Pending {
        self.line.ask(
            Request::new(Kind::Read)
                .string(handle)
                .long(offset)
                .number(length),
        )
    }

    pub fn write(&self, handle: &[u8], offset: u64, data: &[u8]) -> Pending {
        self.line.ask(
            Request::new(Kind::Write)
                .string(handle)
                .long(offset)
                .string(data),
        )
    }

    pub fn remove(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Remove, path)
    }

    pub fn mkdir(&self, path: &Path, attrs: Attrs) -> Pending {
        let request = Request::new(Kind::Mkdir).string(path.as_os_str().as_bytes());

        self.line.ask(request.attrs(attrs))
    }

    pub fn rmdir(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Rmdir, path)
    }

    pub fn realpath(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Realpath, path)
    }

    pub fn readlink(&self, path: &Path) -> Pending {
        self.on_a_path(Kind::Readlink, path)
    }

    pub fn symlink(&self, target: &[u8], link: &Path) -> Pending {
        self.line.ask(
            Request::new(Kind::Symlink)
                .string(target)
                .string(link.as_os_str().as_bytes()),
        )
    }

    pub fn rename(&self, from: &Path, to: &Path) -> Pending {
        self.line.ask(
            Request::new(Kind::Rename)
                .string(from.as_os_str().as_bytes())
                .string(to.as_os_str().as_bytes()),
        )
    }

    pub fn posix_rename(&self, from: &Path, to: &Path) -> Pending {
        self.on_two_paths(b"posix-rename@openssh.com", from, to)
    }

    pub fn hardlink(&self, from: &Path, to: &Path) -> Pending {
        self.on_two_paths(b"hardlink@openssh.com", from, to)
    }

    pub fn fsync(&self, handle: &[u8]) -> Pending {
        self.line
            .ask(self.extension(b"fsync@openssh.com").string(handle))
    }

    pub fn copy_data(&self, from: (&[u8], u64), length: u64, to: (&[u8], u64)) -> Pending {
        self.line.ask(
            self.extension(b"copy-data")
                .string(from.0)
                .long(from.1)
                .long(length)
                .string(to.0)
                .long(to.1),
        )
    }

    pub fn room(&self, path: &Path) -> Answer<Room> {
        let request = self.extension(b"statvfs@openssh.com");
        let asked = self.line.ask(request.string(path.as_os_str().as_bytes()));
        let Reply::Extended(told) = self.get(asked)? else {
            return Err(Errno::IO);
        };

        room_of(&told).ok_or(Errno::IO)
    }

    fn extension(&self, name: &[u8]) -> Request {
        Request::new(Kind::Extended).string(name)
    }

    fn extended(&self, name: &[u8]) -> Pending {
        self.line.ask(self.extension(name))
    }

    fn on_a_path(&self, kind: Kind, path: &Path) -> Pending {
        self.line
            .ask(Request::new(kind).string(path.as_os_str().as_bytes()))
    }

    fn on_two_paths(&self, name: &[u8], from: &Path, to: &Path) -> Pending {
        self.line.ask(
            self.extension(name)
                .string(from.as_os_str().as_bytes())
                .string(to.as_os_str().as_bytes()),
        )
    }
}

pub const fn errno_of(status: Status) -> Errno {
    match status {
        Status::NoSuchFile => Errno::NOENT,
        Status::PermissionDenied => Errno::ACCESS,
        Status::Unsupported => Errno::OPNOTSUPP,
        Status::Ok | Status::Eof | Status::Failure | Status::Other(_) => Errno::IO,
    }
}

pub fn done(reply: Reply) -> Answer<()> {
    match reply {
        Reply::Status(Status::Ok) => Ok(()),
        reply => Err(refusal(&reply)),
    }
}

pub fn attrs(reply: Reply) -> Answer<Attrs> {
    match reply {
        Reply::Attrs(attrs) => Ok(attrs),
        reply => Err(refusal(&reply)),
    }
}

pub fn handle(reply: Reply) -> Answer<Vec<u8>> {
    match reply {
        Reply::Handle(handle) => Ok(handle),
        reply => Err(refusal(&reply)),
    }
}

pub fn data(reply: Reply) -> Answer<Option<Vec<u8>>> {
    match reply {
        Reply::Data(data) => Ok(Some(data)),
        Reply::Status(Status::Eof) => Ok(None),
        reply => Err(refusal(&reply)),
    }
}

pub fn names(reply: Reply) -> Answer<Option<Vec<Named>>> {
    match reply {
        Reply::Names(names) => Ok(Some(names)),
        Reply::Status(Status::Eof) => Ok(None),
        reply => Err(refusal(&reply)),
    }
}

const fn refusal(reply: &Reply) -> Errno {
    match reply {
        Reply::Status(status) => errno_of(*status),
        _ => Errno::IO,
    }
}

fn room_of(told: &[u8]) -> Option<Room> {
    const USUAL_BLOCK: u32 = 512;
    const LARGEST_BLOCK: u64 = 1 << 24;

    let mut parts = Parts::of(told);

    let mut number = || parts.long().ok();

    let mut size = || {
        number().map(|told| match told {
            0 => USUAL_BLOCK,
            told => told.min(LARGEST_BLOCK) as u32,
        })
    };

    let (block, unit) = (size()?, size()?);
    let [blocks, free, available, files, free_files] =
        [number()?, number()?, number()?, number()?, number()?];
    let longest_name = [number()?, number()?, number()?, number()?][3];

    let most = i64::MAX as u64 / u64::from(unit);
    let blocks = blocks.min(most);

    Some(Room {
        block,
        unit,
        blocks,
        free: free.min(blocks),
        available: available.min(blocks),
        files,
        free_files,
        longest_name: u32::try_from(longest_name).unwrap_or(u32::MAX).min(255),
    })
}

#[cfg(test)]
mod tests {
    use super::{Can, Opens, Room, room_of};

    #[test]
    fn what_a_server_says_it_takes_is_held_within_bounds() {
        let told = |read: u64, write: u64| {
            let mut can = Can::default();

            can.within(&[1 << 40, read, write, 0].map(u64::to_be_bytes).concat());
            (can.read_piece, can.write_piece)
        };

        assert_eq!(told(261_120, 261_120), (131_072, 131_072));
        assert_eq!(told(0, 1), (32_768, 4096));
        assert_eq!(told(u64::MAX, 65_536), (131_072, 65_536));
    }

    #[test]
    fn a_room_is_read_from_the_eleven_numbers_a_server_tells() {
        let told = [1, 2, 30, 4, 5, 6, 7, 8, 9, 10, 11_u64];
        let numbers: Vec<u8> = told.into_iter().flat_map(u64::to_be_bytes).collect();

        assert_eq!(
            room_of(&numbers),
            Some(Room {
                block: 1,
                unit: 2,
                blocks: 30,
                free: 4,
                available: 5,
                files: 6,
                free_files: 7,
                longest_name: 11,
            })
        );
        assert_eq!(room_of(&numbers[..80]), None);
    }

    #[test]
    fn numbers_of_a_room_that_could_not_be_reckoned_with_are_cut_down() {
        let wild: Vec<u8> = [0; 2]
            .into_iter()
            .chain([u64::MAX; 9])
            .flat_map(u64::to_be_bytes)
            .collect();
        let room = room_of(&wild).unwrap();

        assert_eq!((room.block, room.unit), (512, 512));
        assert!(room.blocks.checked_mul(u64::from(room.unit)).is_some());
        assert!(room.free <= room.blocks && room.available <= room.blocks);
    }

    #[test]
    fn how_a_file_is_opened_is_said_in_the_bits_of_the_protocol() {
        let opens = Opens {
            is_written: true,
            creates: true,
            must_be_new: true,
            ..Opens::default()
        };

        assert_eq!(opens.flags(), 0x2 | 0x8 | 0x20);
    }
}
