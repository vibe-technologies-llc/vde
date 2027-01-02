use std::{
    ffi::OsStr,
    io,
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use fuser::{
    CopyFileRangeFlags, Errno, FileAttr, FileHandle, FileType, Filesystem, FopenFlags, Generation,
    INodeNo, InitFlags, KernelConfig, LockOwner, Mode, OpenAccMode, OpenFlags, Owner, RenameFlags,
    ReplyAttr, ReplyCopyFileRange, ReplyCreate, ReplyData, ReplyDirectory, ReplyDirectoryPlus,
    ReplyEmpty, ReplyEntry, ReplyOpen, ReplyStatfs, ReplyWrite, Request, SecurityContext, SetAttr,
    TimeOrNow, WriteFlags,
};
use parking_lot::Mutex;
use rustix::{
    fs::OFlags,
    process::{getegid, geteuid},
};
use vde_sftp::{Answer, Opens};

use crate::{
    served::{About, Change, Kind, Moment, Replacing, Served},
    tree::KEPT,
};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy)]
struct Looks {
    person: u32,
    group: u32,
}

struct Hands {
    jobs: mpsc::Sender<Job>,
}

pub struct Fuse<S> {
    served: Arc<S>,
    hands: Hands,
    looks: Looks,
}

impl Hands {
    fn new() -> Self {
        const MANY: usize = 16;

        let (jobs, waiting) = mpsc::channel::<Job>();
        let waiting = Arc::new(Mutex::new(waiting));

        for _ in 0..MANY {
            let waiting = Arc::clone(&waiting);

            thread::spawn(move || {
                loop {
                    let Ok(job) = waiting.lock().recv() else {
                        return;
                    };

                    job();
                }
            });
        }

        Self { jobs }
    }

    fn does(&self, job: impl FnOnce() + Send + 'static) {
        if self.jobs.send(Box::new(job)).is_err() {
            eprintln!("vde-afar: nobody is left to answer");
        }
    }
}

impl Looks {
    fn of(self, about: &About) -> FileAttr {
        const BLOCK: u64 = 512;
        const BEST_AT_ONCE: u32 = 128 << 10;

        let at = |seconds: u32| UNIX_EPOCH + Duration::from_secs(u64::from(seconds));

        FileAttr {
            ino: INodeNo(about.number),
            size: about.size,
            blocks: about.size.div_ceil(BLOCK),
            atime: at(about.read),
            mtime: at(about.changed),
            ctime: at(about.changed),
            crtime: UNIX_EPOCH,
            kind: kind_of(about.kind),
            perm: about.mode,
            nlink: 1,
            uid: self.person,
            gid: self.group,
            rdev: 0,
            blksize: BEST_AT_ONCE,
            flags: 0,
        }
    }

    fn entry(self, told: Answer<About>, reply: ReplyEntry) {
        match told {
            Ok(about) => reply.entry(&KEPT, &self.of(&about), Generation(0)),
            Err(errno) => reply.error(of(errno)),
        }
    }

    fn attr(self, told: Answer<About>, reply: ReplyAttr) {
        match told {
            Ok(about) => reply.attr(&KEPT, &self.of(&about)),
            Err(errno) => reply.error(of(errno)),
        }
    }
}

impl<S: Served> Fuse<S> {
    pub fn over(served: Arc<S>) -> Self {
        Self {
            served,
            hands: Hands::new(),
            looks: Looks {
                person: geteuid().as_raw(),
                group: getegid().as_raw(),
            },
        }
    }

    fn does(&self, job: impl FnOnce(&S, Looks) + Send + 'static) {
        let (served, looks) = (Arc::clone(&self.served), self.looks);

        self.hands.does(move || job(&served, looks));
    }
}

impl<S: Served> Filesystem for Fuse<S> {
    fn init(&mut self, _: &Request, config: &mut KernelConfig) -> io::Result<()> {
        const AT_ONCE: u32 = 1 << 20;
        const IN_THE_BACKGROUND: u16 = 64;

        for wanted in [
            InitFlags::FUSE_DO_READDIRPLUS,
            InitFlags::FUSE_PARALLEL_DIROPS,
            InitFlags::FUSE_ATOMIC_O_TRUNC,
        ] {
            if config.add_capabilities(wanted).is_err() {
                eprintln!("vde-afar: the kernel is without {wanted:?}");
            }
        }

        if let Err(most) = config.set_max_write(AT_ONCE) {
            let _ = config.set_max_write(most);
        }

        if let Err(most) = config.set_max_readahead(AT_ONCE) {
            let _ = config.set_max_readahead(most);
        }

        let _ = config.set_max_background(IN_THE_BACKGROUND);
        Ok(())
    }

    fn lookup(&self, _: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let name = name.to_owned();

        self.does(move |served, looks| looks.entry(served.looks_up(parent.0, &name), reply));
    }

    fn forget(&self, _: &Request, number: INodeNo, times: u64) {
        self.served.forgets(number.0, times);
    }

    fn getattr(&self, _: &Request, number: INodeNo, open: Option<FileHandle>, reply: ReplyAttr) {
        self.does(move |served, looks| {
            looks.attr(served.tells(number.0, open.map(|open| open.0)), reply);
        });
    }

    fn setattr(
        &self,
        _: &Request,
        number: INodeNo,
        changes: SetAttr,
        open: Option<FileHandle>,
        _: bool,
        reply: ReplyAttr,
    ) {
        let moment = |told: Option<TimeOrNow>| {
            told.map(|told| match told {
                TimeOrNow::Now => Moment::Now,
                TimeOrNow::SpecificTime(at) => Moment::At(seconds_of(at)),
            })
        };
        let change = Change {
            mode: changes.mode.map(|mode| u32::from(mode.bits())),
            person: changes.uid,
            group: changes.gid,
            size: changes.size,
            read: moment(changes.atime),
            changed: moment(changes.mtime),
        };

        self.does(move |served, looks| {
            looks.attr(
                served.changes(number.0, open.map(|open| open.0), change),
                reply,
            );
        });
    }

    fn readlink(&self, _: &Request, number: INodeNo, reply: ReplyData) {
        self.does(move |served, _| match served.reads_a_link(number.0) {
            Ok(target) => reply.data(target.as_os_str().as_bytes()),
            Err(errno) => reply.error(of(errno)),
        });
    }

    fn mknod(
        &self,
        _: &Request,
        parent: INodeNo,
        name: &OsStr,
        kind: FileType,
        mode: Mode,
        _: Mode,
        _: u32,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        if kind != FileType::RegularFile {
            return reply.error(Errno::EPERM);
        }

        let name = name.to_owned();

        self.does(move |served, looks| {
            looks.entry(
                served.makes_a_file(parent.0, &name, u32::from(mode.bits())),
                reply,
            );
        });
    }

    fn mkdir(
        &self,
        _: &Request,
        parent: INodeNo,
        name: &OsStr,
        mode: Mode,
        _: Mode,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        let name = name.to_owned();

        self.does(move |served, looks| {
            looks.entry(
                served.makes_a_folder(parent.0, &name, u32::from(mode.bits())),
                reply,
            );
        });
    }

    fn unlink(&self, _: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let name = name.to_owned();

        self.does(move |served, _| said(served.removes_a_file(parent.0, &name), reply));
    }

    fn rmdir(&self, _: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        let name = name.to_owned();

        self.does(move |served, _| said(served.removes_a_folder(parent.0, &name), reply));
    }

    fn symlink(
        &self,
        _: &Request,
        parent: INodeNo,
        name: &OsStr,
        target: &Path,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyEntry,
    ) {
        let (name, target) = (name.to_owned(), target.to_path_buf());

        self.does(move |served, looks| {
            looks.entry(served.makes_a_link(parent.0, &name, &target), reply);
        });
    }

    fn rename(
        &self,
        _: &Request,
        parent: INodeNo,
        name: &OsStr,
        new_parent: INodeNo,
        new_name: &OsStr,
        flags: RenameFlags,
        _: Option<Owner>,
        reply: ReplyEmpty,
    ) {
        let replacing = if flags.contains(RenameFlags::RENAME_EXCHANGE) {
            Replacing::Swaps
        } else if flags.contains(RenameFlags::RENAME_NOREPLACE) {
            Replacing::KeepsWhatIsThere
        } else {
            Replacing::Replaces
        };
        let (name, new_name) = (name.to_owned(), new_name.to_owned());

        self.does(move |served, _| {
            said(
                served.renames((parent.0, &name), (new_parent.0, &new_name), replacing),
                reply,
            );
        });
    }

    fn link(
        &self,
        _: &Request,
        number: INodeNo,
        new_parent: INodeNo,
        new_name: &OsStr,
        reply: ReplyEntry,
    ) {
        let new_name = new_name.to_owned();

        self.does(move |served, looks| {
            looks.entry(served.links(number.0, new_parent.0, &new_name), reply);
        });
    }

    fn open(&self, _: &Request, number: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        self.does(
            move |served, _| match served.opens(number.0, opens_of(flags)) {
                Ok(open) => reply.opened(FileHandle(open), FopenFlags::empty()),
                Err(errno) => reply.error(of(errno)),
            },
        );
    }

    fn create(
        &self,
        _: &Request,
        parent: INodeNo,
        name: &OsStr,
        mode: Mode,
        _: Mode,
        flags: OpenFlags,
        _: bool,
        _: Owner,
        _: &[SecurityContext<'_>],
        reply: ReplyCreate,
    ) {
        let name = name.to_owned();

        self.does(move |served, looks| {
            let made = served.creates(parent.0, &name, u32::from(mode.bits()), opens_of(flags));

            match made {
                Ok((about, open)) => reply.created(
                    &KEPT,
                    &looks.of(&about),
                    Generation(0),
                    FileHandle(open),
                    FopenFlags::empty(),
                ),
                Err(errno) => reply.error(of(errno)),
            }
        });
    }

    fn read(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
        self.does(move |served, _| match served.reads(open.0, offset, size) {
            Ok(data) => reply.data(&data),
            Err(errno) => reply.error(of(errno)),
        });
    }

    fn write(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        data: &[u8],
        _: WriteFlags,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyWrite,
    ) {
        let data = data.to_vec();

        self.does(
            move |served, _| match served.writes(open.0, offset, &data) {
                Ok(written) => reply.written(written),
                Err(errno) => reply.error(of(errno)),
            },
        );
    }

    fn flush(&self, _: &Request, _: INodeNo, open: FileHandle, _: LockOwner, reply: ReplyEmpty) {
        self.does(move |served, _| said(served.flushes(open.0), reply));
    }

    fn release(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        self.does(move |served, _| said(served.closes(open.0), reply));
    }

    fn fsync(&self, _: &Request, _: INodeNo, open: FileHandle, _: bool, reply: ReplyEmpty) {
        self.does(move |served, _| said(served.syncs(open.0), reply));
    }

    fn opendir(&self, _: &Request, number: INodeNo, _: OpenFlags, reply: ReplyOpen) {
        self.does(move |served, _| match served.opens_a_folder(number.0) {
            Ok(open) => reply.opened(FileHandle(open), FopenFlags::empty()),
            Err(errno) => reply.error(of(errno)),
        });
    }

    fn readdir(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        mut reply: ReplyDirectory,
    ) {
        self.does(move |served, _| {
            let listed = served.lists(open.0, offset, false, &mut |name, next, about| {
                reply.add(INodeNo(about.number), next, kind_of(about.kind), name)
            });

            match listed {
                Ok(()) => reply.ok(),
                Err(errno) => reply.error(of(errno)),
            }
        });
    }

    fn readdirplus(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        offset: u64,
        mut reply: ReplyDirectoryPlus,
    ) {
        self.does(move |served, looks| {
            let listed = served.lists(open.0, offset, true, &mut |name, next, about| {
                reply.add(next, name, &KEPT, &looks.of(about), Generation(0))
            });

            match listed {
                Ok(()) => reply.ok(),
                Err(errno) => reply.error(of(errno)),
            }
        });
    }

    fn releasedir(
        &self,
        _: &Request,
        _: INodeNo,
        open: FileHandle,
        _: OpenFlags,
        reply: ReplyEmpty,
    ) {
        self.served.closes_a_folder(open.0);
        reply.ok();
    }

    fn fsyncdir(&self, _: &Request, _: INodeNo, _: FileHandle, _: bool, reply: ReplyEmpty) {
        reply.ok();
    }

    fn statfs(&self, _: &Request, number: INodeNo, reply: ReplyStatfs) {
        self.does(move |served, _| match served.measures(number.0) {
            Ok(room) => reply.statfs(
                room.blocks,
                room.free,
                room.available,
                room.files,
                room.free_files,
                room.block,
                room.longest_name,
                room.unit,
            ),
            Err(errno) => reply.error(of(errno)),
        });
    }

    fn copy_file_range(
        &self,
        _: &Request,
        _: INodeNo,
        from: FileHandle,
        from_offset: u64,
        _: INodeNo,
        to: FileHandle,
        to_offset: u64,
        length: u64,
        _: CopyFileRangeFlags,
        reply: ReplyCopyFileRange,
    ) {
        self.does(move |served, _| {
            match served.copies((from.0, from_offset), (to.0, to_offset), length) {
                Ok(copied) => reply.copied(copied),
                Err(errno) => reply.error(of(errno)),
            }
        });
    }
}

fn of(errno: rustix::io::Errno) -> Errno {
    Errno::from_i32(errno.raw_os_error())
}

fn said(done: Answer<()>, reply: ReplyEmpty) {
    match done {
        Ok(()) => reply.ok(),
        Err(errno) => reply.error(of(errno)),
    }
}

const fn kind_of(kind: Kind) -> FileType {
    match kind {
        Kind::File => FileType::RegularFile,
        Kind::Folder => FileType::Directory,
        Kind::Link => FileType::Symlink,
        Kind::Other => FileType::Socket,
    }
}

fn seconds_of(at: SystemTime) -> u32 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u32::try_from(since.as_secs()).unwrap_or(u32::MAX)
    })
}

fn opens_of(flags: OpenFlags) -> Opens {
    let access = flags.acc_mode();
    let asked = OFlags::from_bits_retain(flags.0.cast_unsigned());

    Opens {
        is_read: access != OpenAccMode::O_WRONLY,
        is_written: access != OpenAccMode::O_RDONLY,
        appends: asked.contains(OFlags::APPEND),
        creates: false,
        truncates: asked.contains(OFlags::TRUNC),
        must_be_new: asked.contains(OFlags::EXCL),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, os::fd::OwnedFd, sync::Arc, thread};

    use fuser::{Config, Session, SessionACL};
    use rustix::{
        io::Errno,
        net::{
            AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, recv, send, socketpair,
        },
        process::{getegid, geteuid},
    };

    use super::Fuse;
    use crate::{
        served::TOP,
        stand_in::{Folder, Server, tree_of},
    };

    const LOOKUP: u32 = 1;
    const GETATTR: u32 = 3;
    const OPEN: u32 = 14;
    const READ: u32 = 15;
    const WRITE: u32 = 16;
    const STATFS: u32 = 17;
    const RELEASE: u32 = 18;
    const FLUSH: u32 = 25;
    const INIT: u32 = 26;
    const OPENDIR: u32 = 27;
    const RENAME: u32 = 12;
    const UNLINK: u32 = 10;
    const READDIRPLUS: u32 = 44;

    struct Kernel {
        line: OwnedFd,
        asked: u64,
    }

    impl Kernel {
        fn sends(&mut self, opcode: u32, node: u64, body: &[u8]) {
            const HEAD: usize = 40;

            self.asked += 1;

            let mut request = ((HEAD + body.len()) as u32).to_ne_bytes().to_vec();

            request.extend(opcode.to_ne_bytes());
            request.extend(self.asked.to_ne_bytes());
            request.extend(node.to_ne_bytes());
            request.extend(geteuid().as_raw().to_ne_bytes());
            request.extend(getegid().as_raw().to_ne_bytes());
            request.resize(HEAD, 0);
            request.extend(body);
            send(&self.line, &request, SendFlags::empty()).unwrap();
        }

        fn hears(&self) -> Result<Vec<u8>, i32> {
            const HEAD: usize = 16;

            let mut reply = vec![0; 1 << 18];

            let (length, _) = recv(&self.line, &mut reply[..], RecvFlags::empty()).unwrap();
            let unique = u64::from_ne_bytes(reply[8..16].try_into().unwrap());
            let error = i32::from_ne_bytes(reply[4..8].try_into().unwrap());

            assert_eq!(unique, self.asked);

            if error == 0 {
                Ok(reply[HEAD..length].to_vec())
            } else {
                Err(-error)
            }
        }

        fn asks(&mut self, opcode: u32, node: u64, body: &[u8]) -> Result<Vec<u8>, i32> {
            self.sends(opcode, node, body);
            self.hears()
        }
    }

    fn numbers(numbers: &[u32]) -> Vec<u8> {
        numbers
            .iter()
            .flat_map(|number| number.to_ne_bytes())
            .collect()
    }

    fn long(bytes: &[u8], at: usize) -> u64 {
        u64::from_ne_bytes(bytes[at..at + 8].try_into().unwrap())
    }

    fn short(bytes: &[u8], at: usize) -> u32 {
        u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    fn named(name: &str) -> Vec<u8> {
        [name.as_bytes(), &[0]].concat()
    }

    #[test]
    fn what_the_kernel_asks_is_answered_from_the_other_computer() {
        const EVERYTHING: u32 = u32::MAX;
        const ENTRY_ATTR: usize = 40;

        let folder = Folder::new("fuse");

        fs::write(folder.path().join("a"), "from afar").unwrap();

        let (_server, sftp) = Server::started();
        let served = Arc::new(tree_of(sftp, folder.path()));
        let (ours, theirs) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        let mut kernel = Kernel {
            line: ours,
            asked: 0,
        };

        kernel.sends(
            INIT,
            0,
            &numbers(&[
                7,
                41,
                1 << 20,
                EVERYTHING,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ]),
        );

        let session = Session::from_fd(
            Fuse::over(served),
            theirs,
            SessionACL::Owner,
            Config::default(),
        )
        .unwrap();
        let started = kernel.hears().unwrap();

        assert_eq!(short(&started, 20), 1 << 20);

        let running = thread::spawn(move || session.run());
        let entry = kernel.asks(LOOKUP, TOP, &named("a")).unwrap();
        let number = long(&entry, 0);
        let at = entry.len() - 88;

        assert_eq!(at, ENTRY_ATTR);
        assert_eq!(long(&entry, at + 8), 9);
        assert_eq!(
            kernel.asks(LOOKUP, TOP, &named("b")),
            Err(Errno::NOENT.raw_os_error())
        );

        let attr = kernel
            .asks(GETATTR, number, &numbers(&[0, 0, 0, 0]))
            .unwrap();

        assert_eq!(long(&attr, 16 + 8), 9);

        let opened = kernel.asks(OPEN, number, &numbers(&[2, 0])).unwrap();
        let open = long(&opened, 0);
        let transfer = |offset: u64, size: u32| {
            [
                open.to_ne_bytes().to_vec(),
                offset.to_ne_bytes().to_vec(),
                numbers(&[size, 0, 0, 0, 0, 0]),
            ]
            .concat()
        };

        assert_eq!(
            kernel.asks(READ, number, &transfer(5, 4096)).unwrap(),
            b"afar"
        );

        let written = kernel
            .asks(WRITE, number, &[transfer(0, 4), b"over".to_vec()].concat())
            .unwrap();

        assert_eq!(short(&written, 0), 4);

        let of_the_handle = [open.to_ne_bytes().to_vec(), numbers(&[0, 0, 0, 0])].concat();

        assert_eq!(kernel.asks(FLUSH, number, &of_the_handle), Ok(Vec::new()));
        assert_eq!(
            fs::read_to_string(folder.path().join("a")).unwrap(),
            "over afar"
        );
        assert_eq!(kernel.asks(RELEASE, number, &of_the_handle), Ok(Vec::new()));

        let listing = kernel.asks(OPENDIR, TOP, &numbers(&[0, 0])).unwrap();
        let listed = kernel
            .asks(
                READDIRPLUS,
                TOP,
                &[
                    listing[..8].to_vec(),
                    0_u64.to_ne_bytes().to_vec(),
                    numbers(&[4096, 0, 0, 0, 0, 0]),
                ]
                .concat(),
            )
            .unwrap();

        assert!(listed.windows(1).any(|byte| byte == b"a"));
        assert!(listed.len() > 3 * 128);

        let room = kernel.asks(STATFS, TOP, &[]).unwrap();

        assert!(long(&room, 0) > 0);

        let into_the_top = [TOP.to_ne_bytes().to_vec(), named("a"), named("c")].concat();

        assert_eq!(kernel.asks(RENAME, TOP, &into_the_top), Ok(Vec::new()));
        assert_eq!(kernel.asks(UNLINK, TOP, &named("c")), Ok(Vec::new()));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);

        drop(kernel);

        let _ = running.join().unwrap();
    }
}
