use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    pin::pin,
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use smb2::{ClientConfig, SmbClient, types::status::NtStatus};
use smol::{
    Timer,
    channel::{Receiver, Sender, bounded},
    future::or,
};

use crate::{
    joined::{MOUNTED, plain},
    keyring::{KeyringLine, Place},
    listed::{Login, meant},
};

#[derive(Debug)]
pub struct Stops(#[expect(dead_code, reason = "its end is what is waited for")] Sender<()>);

#[derive(Debug)]
pub struct Stopped(Receiver<()>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Changed,
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    UntilStopped,
    NoMore,
}

#[derive(Clone, Debug, Default)]
pub struct Notices {
    silent: Arc<Mutex<HashSet<(String, String)>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Within {
    host: String,
    share: String,
    below: String,
    person: Option<(String, String)>,
}

#[derive(Clone, Copy, Debug)]
struct Pace {
    settles: Duration,
    rests: Duration,
    first_silence: Duration,
    silence: Duration,
}

pub fn stoppable() -> (Stops, Stopped) {
    let (stops, stopped) = bounded(1);

    (Stops(stops), Stopped(stopped))
}

impl Stopped {
    pub fn is_within(&self, time: Duration) -> bool {
        smol::block_on(or(
            async {
                self.comes().await;
                true
            },
            async {
                Timer::after(time).await;
                false
            },
        ))
    }

    async fn comes(&self) {
        let _ = self.0.recv().await;
    }
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            settles: Duration::from_millis(200),
            rests: Duration::from_secs(1),
            first_silence: Duration::from_secs(1),
            silence: Duration::from_secs(60),
        }
    }
}

impl Within {
    fn of(folder: &Path, table: &str) -> Option<Self> {
        const ROOT: usize = 3;
        const PLACE: usize = 4;

        let (at, root, mounted) = table
            .lines()
            .filter_map(|line| {
                let (mount, mounted) = line.split_once(" - ")?;
                let mount: Vec<&str> = mount.split(' ').collect();

                Some((
                    PathBuf::from(plain(mount.get(PLACE)?)),
                    PathBuf::from(plain(mount.get(ROOT)?)),
                    mounted,
                ))
            })
            .filter(|(at, ..)| folder.starts_with(at))
            .max_by_key(|(at, ..)| at.as_os_str().len())?;

        let mut mounted = mounted.split(' ');

        if !matches!(mounted.next()?, "cifs" | "smb3") {
            return None;
        }

        let source = plain(mounted.next()?).into_string().ok()?;
        let (host, share) = source.strip_prefix("//")?.split_once('/')?;

        if share.is_empty() || share.contains('/') {
            return None;
        }

        let told = mounted.next().unwrap_or_default();
        let said = |key: &str| {
            told.split(',')
                .filter_map(|option| option.split_once('='))
                .find(|(said, _)| *said == key)
                .and_then(|(_, value)| plain(value).into_string().ok())
        };
        let below = root.join(folder.strip_prefix(&at).ok()?);

        Some(Self {
            host: host.to_owned(),
            share: share.to_owned(),
            below: below.to_str()?.trim_matches('/').to_owned(),
            person: said("username").map(|name| (said("domain").unwrap_or_default(), name)),
        })
    }

    fn names(&self) -> Option<[String; 2]> {
        let guest = Login::of_a_guest().name;

        self.person
            .as_ref()
            .filter(|(_, name)| !name.eq_ignore_ascii_case(&guest))
            .map(|(domain, name)| [name.clone(), format!("{domain}\\{name}")])
    }

    fn login(&self, line: &KeyringLine) -> Option<Login> {
        let Some(names) = self.names() else {
            return Some(Login::of_a_guest());
        };
        let keyring = line.keyring().ok()?;

        names.into_iter().find_map(|name| {
            let place = Place {
                host: self.host.clone(),
                share: Some(self.share.clone()),
                person: Some(name),
            };

            keyring
                .remembered_if_open(&place)
                .ok()?
                .map(|kept| kept.login)
        })
    }

    fn named(&self) -> (String, String) {
        (self.host.to_lowercase(), self.share.to_lowercase())
    }
}

impl Notices {
    pub fn listens(
        &self,
        folder: &Path,
        keyring: &KeyringLine,
        stopped: &Stopped,
        told: impl FnMut(Notice) -> bool,
    ) -> Heard {
        let table = fs::read_to_string(MOUNTED).unwrap_or_default();
        let Some(within) = Within::of(folder, &table) else {
            return Heard::NoMore;
        };

        if self.silent.lock().contains(&within.named()) {
            return Heard::NoMore;
        }

        let Some(login) = within.login(keyring) else {
            return Heard::NoMore;
        };
        let heard = listened(
            meant(&within.host, &login),
            (&within.share, &within.below),
            Pace::default(),
            stopped,
            told,
        );

        match heard {
            Ok(heard) => heard,

            Err(error) => {
                eprintln!("vde-files: {} tells of no changes: {error}", within.host);
                self.silent.lock().insert(within.named());
                Heard::NoMore
            }
        }
    }
}

fn listened(
    meant: ClientConfig,
    (share, below): (&str, &str),
    pace: Pace,
    stopped: &Stopped,
    mut told: impl FnMut(Notice) -> bool,
) -> smb2::Result<Heard> {
    let listens = async {
        let mut client = SmbClient::connect(meant).await?;

        let tree = client.connect_share(share).await?;
        let mut watcher = client.watch(&tree, below, false).await?;

        let mut silence = pace.first_silence;
        let mut has_held = false;

        loop {
            let mut events = pin!(watcher.next_events());

            let heard = loop {
                let heard = or(async { Some(events.as_mut().await) }, async {
                    Timer::after(silence).await;
                    None
                })
                .await;

                if let Some(heard) = heard {
                    break heard;
                }

                silence = pace.silence;
                has_held = true;

                if !told(Notice::Silent) {
                    return Ok(Heard::UntilStopped);
                }
            };

            match heard {
                Ok(events) if events.is_empty() => continue,
                Ok(_) => {}

                Err(smb2::Error::Protocol { status, .. })
                    if status == NtStatus::NOTIFY_ENUM_DIR => {}

                Err(_) if has_held => return Ok(Heard::NoMore),
                Err(error) => return Err(error),
            }

            has_held = true;
            Timer::after(pace.settles).await;

            if !told(Notice::Changed) {
                return Ok(Heard::UntilStopped);
            }

            Timer::after(pace.rests).await;
        }
    };

    smol::block_on(or(
        async {
            stopped.comes().await;
            Ok(Heard::UntilStopped)
        },
        listens,
    ))
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, TcpListener, TcpStream},
        path::Path,
        sync::mpsc::{self, Receiver, Sender, channel},
        thread,
        time::Duration,
    };

    use smb2::{
        ClientConfig,
        msg::{
            change_notify::ChangeNotifyResponse,
            create::{CreateAction, CreateRequest, CreateResponse},
            header::{ErrorResponse, Header},
            negotiate::NegotiateResponse,
            session_setup::{SessionFlags, SessionSetupResponse},
            tree_connect::{ShareType, TreeConnectResponse},
        },
        pack::{FileTime, Guid, Pack, ReadCursor, Unpack, WriteCursor},
        types::{
            Command, CreditCharge, Dialect, FileId, OplockLevel, SessionId, TreeId,
            flags::{Capabilities, SecurityMode, ShareCapabilities, ShareFlags},
            status::NtStatus,
        },
    };

    use super::{Heard, Notice, Pace, Within, listened, stoppable};
    use crate::listed::{Login, meant};

    const PATIENCE: Duration = Duration::from_secs(10);

    #[derive(Debug, PartialEq, Eq)]
    enum Seen {
        Opens(String),
        Waits,
        LeftAlone,
    }

    enum Says {
        Changed,
        Overflowed,
        Nothing,
        Refuses,
    }

    fn packed(head: &Header, body: &dyn Pack) -> Vec<u8> {
        let mut into = WriteCursor::new();

        head.pack(&mut into);
        body.pack(&mut into);
        into.into_inner()
    }

    fn challenge() -> Vec<u8> {
        const FLAGS: u32 = 0xe088_0231;

        let mut said = b"NTLMSSP\0".to_vec();

        said.extend(2_u32.to_le_bytes());
        said.extend([0; 4]);
        said.extend(56_u32.to_le_bytes());
        said.extend(FLAGS.to_le_bytes());
        said.extend([7; 8]);
        said.extend([0; 8]);
        said.extend([4, 0, 4, 0]);
        said.extend(56_u32.to_le_bytes());
        said.extend([0; 8]);
        said.extend([0; 4]);
        said
    }

    fn one_file_came() -> Vec<u8> {
        const ADDED: u32 = 1;

        let name: Vec<u8> = "new".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut event = 0_u32.to_le_bytes().to_vec();

        event.extend(ADDED.to_le_bytes());
        event.extend((name.len() as u32).to_le_bytes());
        event.extend(name);
        event
    }

    fn answer(head: &Header, body: &[u8], setups: &mut u32, seen: &Sender<Seen>) -> Vec<u8> {
        let mut back = Header::new_request(head.command);

        back.flags.set_response();
        back.credits = 32;
        back.credit_charge = CreditCharge(1);
        back.message_id = head.message_id;
        back.session_id = SessionId(5);
        back.tree_id = Some(TreeId(3));

        let body: Box<dyn Pack> = match head.command {
            Command::Negotiate => Box::new(NegotiateResponse {
                security_mode: SecurityMode::new(SecurityMode::SIGNING_ENABLED),
                dialect_revision: Dialect::Smb3_0_2,
                server_guid: Guid::default(),
                capabilities: Capabilities::default(),
                max_transact_size: 1 << 20,
                max_read_size: 1 << 20,
                max_write_size: 1 << 20,
                system_time: 0,
                server_start_time: 0,
                security_buffer: Vec::new(),
                negotiate_contexts: Vec::new(),
            }),

            Command::SessionSetup => {
                *setups += 1;

                let is_first = *setups == 1;

                if is_first {
                    back.status = NtStatus::MORE_PROCESSING_REQUIRED;
                }

                Box::new(SessionSetupResponse {
                    session_flags: SessionFlags(if is_first { 0 } else { SessionFlags::IS_GUEST }),
                    security_buffer: if is_first { challenge() } else { Vec::new() },
                })
            }

            Command::TreeConnect => Box::new(TreeConnectResponse {
                share_type: ShareType::Disk,
                share_flags: ShareFlags::default(),
                capabilities: ShareCapabilities::default(),
                maximal_access: 0x001f_01ff,
            }),

            Command::Create => {
                let asked = CreateRequest::unpack(&mut ReadCursor::new(body)).unwrap();

                seen.send(Seen::Opens(asked.name)).unwrap();
                Box::new(CreateResponse {
                    oplock_level: OplockLevel::None,
                    flags: 0,
                    create_action: CreateAction::FileOpened,
                    creation_time: FileTime::ZERO,
                    last_access_time: FileTime::ZERO,
                    last_write_time: FileTime::ZERO,
                    change_time: FileTime::ZERO,
                    allocation_size: 0,
                    end_of_file: 0,
                    file_attributes: 0x10,
                    file_id: FileId {
                        persistent: 1,
                        volatile: 1,
                    },
                    create_contexts: Vec::new(),
                })
            }

            _ => {
                back.status = NtStatus::NOT_SUPPORTED;
                Box::new(ErrorResponse {
                    error_context_count: 0,
                    error_data: Vec::new(),
                })
            }
        };

        packed(&back, &*body)
    }

    fn sends(line: &mut TcpStream, packet: &[u8]) {
        line.write_all(&(packet.len() as u32).to_be_bytes())
            .and_then(|()| line.write_all(packet))
            .unwrap();
    }

    fn hears(line: &mut TcpStream) -> Option<Vec<u8>> {
        let mut length = [0; 4];

        line.read_exact(&mut length).ok()?;

        let mut packet = vec![0; u32::from_be_bytes(length) as usize];

        line.read_exact(&mut packet).ok()?;
        Some(packet)
    }

    fn serves(mut line: TcpStream, says: &Receiver<Says>, seen: &Sender<Seen>) {
        let mut setups = 0;
        let mut waiting: Vec<Header> = Vec::new();

        while let Some(packet) = hears(&mut line) {
            let head = Header::unpack(&mut ReadCursor::new(&packet)).unwrap();

            if head.command != Command::ChangeNotify {
                if head.command == Command::Cancel {
                    continue;
                }

                sends(
                    &mut line,
                    &answer(&head, &packet[Header::SIZE..], &mut setups, seen),
                );
                continue;
            }

            waiting.push(head);

            if waiting.len() < 2 {
                continue;
            }

            let _ = seen.send(Seen::Waits);
            let Ok(said) = says.recv() else {
                continue;
            };
            let mut back = waiting.remove(0);

            back.flags.set_response();
            back.credits = 32;

            let changed = ChangeNotifyResponse {
                output_data: one_file_came(),
            };
            let nothing = ErrorResponse {
                error_context_count: 0,
                error_data: Vec::new(),
            };

            let packet = match said {
                Says::Changed => packed(&back, &changed),

                Says::Nothing => packed(
                    &back,
                    &ChangeNotifyResponse {
                        output_data: Vec::new(),
                    },
                ),

                Says::Overflowed => {
                    back.status = NtStatus::NOTIFY_ENUM_DIR;
                    packed(&back, &nothing)
                }

                Says::Refuses => {
                    back.status = NtStatus::NOT_SUPPORTED;
                    packed(&back, &nothing)
                }
            };

            sends(&mut line, &packet);
        }

        let _ = seen.send(Seen::LeftAlone);
    }

    fn a_computer() -> (ClientConfig, Sender<Says>, Receiver<Seen>) {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let config = ClientConfig {
            addr: door.local_addr().unwrap().to_string(),
            ..meant("box", &Login::of_a_guest())
        };
        let (says, said) = channel();
        let (sees, seen) = mpsc::channel();

        thread::spawn(move || serves(door.accept().unwrap().0, &said, &sees));
        (config, says, seen)
    }

    fn quick(silence: Duration) -> Pace {
        Pace {
            settles: Duration::from_millis(1),
            rests: Duration::from_millis(1),
            first_silence: silence,
            silence,
        }
    }

    #[test]
    fn a_change_another_computer_makes_is_told_until_nobody_listens() {
        let (config, says, seen) = a_computer();
        let (stops, stopped) = stoppable();
        let (tells, told) = channel();

        let listening = thread::spawn(move || {
            listened(
                config,
                ("photos", "summer/sea"),
                quick(PATIENCE),
                &stopped,
                |notice| tells.send(notice).is_ok(),
            )
            .unwrap()
        });

        assert_eq!(
            seen.recv_timeout(PATIENCE),
            Ok(Seen::Opens("summer\\sea".to_owned()))
        );

        for said in [Says::Changed, Says::Nothing, Says::Overflowed] {
            assert_eq!(seen.recv_timeout(PATIENCE), Ok(Seen::Waits));

            says.send(said).unwrap();
        }

        assert_eq!(seen.recv_timeout(PATIENCE), Ok(Seen::Waits));
        assert_eq!(told.recv_timeout(PATIENCE), Ok(Notice::Changed));
        assert_eq!(told.recv_timeout(PATIENCE), Ok(Notice::Changed));
        assert!(told.try_recv().is_err());

        drop(stops);

        assert_eq!(listening.join().unwrap(), Heard::UntilStopped);

        drop(says);

        assert_eq!(seen.recv_timeout(PATIENCE), Ok(Seen::LeftAlone));
    }

    #[test]
    fn a_computer_that_sends_no_notices_is_told_apart_from_one_where_nothing_changes() {
        let (config, says, _seen) = a_computer();
        let (_stops, stopped) = stoppable();

        says.send(Says::Refuses).unwrap();

        let refused = listened(config, ("photos", ""), quick(PATIENCE), &stopped, |_| true);

        assert!(refused.is_err());

        let (config, _says, _seen) = a_computer();
        let (_stops, stopped) = stoppable();
        let mut silent = 0;

        let heard = listened(
            config,
            ("photos", ""),
            quick(Duration::from_millis(5)),
            &stopped,
            |notice| {
                silent += u32::from(notice == Notice::Silent);
                silent < 3
            },
        );

        assert_eq!(heard.unwrap(), Heard::UntilStopped);
        assert_eq!(silent, 3);
    }

    #[test]
    fn a_folder_is_named_as_the_computer_that_shares_it_knows_it() {
        let table = "\
22 1 0:20 / / rw shared:1 - btrfs /dev/nvme0n1p2 rw\n\
50 22 0:44 / /run/vde/shares/7/box/My\\040Music rw - smb3 //box/My\\040Music rw,vers=3.1.1,username=ada,domain=WORK,uid=7\n\
51 22 0:45 /summer /home/a/sea rw - cifs //box/photos rw,username=Guest\n\
52 22 0:46 / /srv rw - nfs4 other:/srv rw\n\
53 22 0:47 / /mnt/deep rw - cifs //box/photos/deep rw\n";
        let of = |folder: &str| Within::of(Path::new(folder), table);

        let music = of("/run/vde/shares/7/box/My Music/a/b").unwrap();

        assert_eq!((&*music.host, &*music.share), ("box", "My Music"));
        assert_eq!(music.below, "a/b");
        assert_eq!(
            music.names(),
            Some(["ada".to_owned(), "WORK\\ada".to_owned()])
        );

        let sea = of("/home/a/sea/shells").unwrap();

        assert_eq!(sea.below, "summer/shells");
        assert_eq!(sea.names(), None);
        assert_eq!(of("/run/vde/shares/7/box/My Music").unwrap().below, "");

        for elsewhere in ["/home/a", "/srv/b", "/mnt/deep"] {
            assert_eq!(of(elsewhere), None, "{elsewhere}");
        }
    }
}
