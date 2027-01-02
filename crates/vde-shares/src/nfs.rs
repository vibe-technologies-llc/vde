use std::{
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    time::Duration,
};

use crate::{
    address::NFS_PORT,
    error::{Error, Result},
    rpc::{Auth, RpcCall, RpcError, XdrReader, XdrWriter, call},
};

const RPCBIND_PORT: u16 = 111;
const MOUNT_FALLBACK_PORT: u16 = 20048;
const RPCBIND_PROG: u32 = 100_000;
const NFS_PROG: u32 = 100_003;
const MOUNT_PROG: u32 = 100_005;
const PMAP_VERS: u32 = 2;
const RPCB_VERS: u32 = 3;
const GETPORT_PROC: u32 = 3;
const GETADDR_PROC: u32 = 3;
const IPPROTO_TCP: u32 = 6;
const MOUNT_VERS_3: u32 = 3;
const MOUNT_VERS_1: u32 = 1;
const MOUNT_NULL: u32 = 0;
const MOUNT_EXPORT: u32 = 5;
const NFS_VERS_4: u32 = 4;
const NFS4_NULL: u32 = 0;
const NFS4_COMPOUND: u32 = 1;
const OP_READDIR: u32 = 26;
const OP_PUTROOTFH: u32 = 34;
const NFS4_OK: u32 = 0;
const NFS4ERR_WRONGSEC: u32 = 10_016;
const AUTH_TOOWEAK: u32 = 5;
const MAX_EXPORTS: usize = 1024;
const MAX_GROUPS: usize = 256;
const MAX_DIRPATH: usize = 1024;
const MAX_GROUP_NAME: usize = 255;
const MAX_UADDR: usize = 255;
const MAX_V4_TAG: usize = 256;
const MAX_ATTR_WORDS: usize = 16;
const MAX_ATTR_BYTES: usize = 4096;
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NfsExport {
    pub path: String,
    pub groups: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NfsListed {
    pub exports: Vec<NfsExport>,
    pub mount_port: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum V4Root {
    Entries(Vec<String>),
    RootOnly,
    KerberosRequired,
}

pub fn nfs_shares_of(host: &str, port: Option<u16>) -> Result<NfsListed> {
    let bare = host.trim_matches(['[', ']']);
    let nfs_port = port.unwrap_or(NFS_PORT);

    let resolved: Vec<IpAddr> = (bare, nfs_port)
        .to_socket_addrs()
        .map_err(|_| Error::NotFound {
            host: host.to_owned(),
        })?
        .map(|address| address.ip())
        .collect();

    if resolved.is_empty() {
        return Err(Error::NotFound {
            host: host.to_owned(),
        });
    }

    let mut seen = Vec::new();

    for ip in resolved {
        if seen.contains(&ip) {
            continue;
        }

        seen.push(ip);

        if let Some(listed) = probe_host(host, ip, nfs_port, PATIENCE)? {
            return Ok(listed);
        }
    }

    Err(Error::NoAnswer {
        host: host.to_owned(),
    })
}

fn probe_host(
    host: &str,
    ip: IpAddr,
    nfs_port: u16,
    patience: Duration,
) -> Result<Option<NfsListed>> {
    let mut saw_empty_mount = None;

    if let Some((exports, mount_port)) = exports_via_mount(ip, patience) {
        if !exports.is_empty() {
            return Ok(Some(NfsListed {
                exports,
                mount_port: Some(mount_port),
            }));
        }

        saw_empty_mount = Some(mount_port);
    }

    match v4_root_entries(SocketAddr::new(ip, nfs_port), patience) {
        Ok(V4Root::Entries(names)) if !names.is_empty() => {
            let exports = names
                .into_iter()
                .map(|name| NfsExport {
                    path: format!("/{name}"),
                    groups: Vec::new(),
                })
                .collect();

            Ok(Some(NfsListed {
                exports,
                mount_port: saw_empty_mount,
            }))
        }

        Ok(V4Root::KerberosRequired) => Err(Error::KerberosNotSupported {
            host: host.to_owned(),
        }),

        Ok(V4Root::Entries(_) | V4Root::RootOnly) => Ok(Some(NfsListed {
            exports: vec![NfsExport {
                path: "/".to_owned(),
                groups: Vec::new(),
            }],
            mount_port: saw_empty_mount,
        })),

        Err(_) => Ok(saw_empty_mount.map(|mount_port| NfsListed {
            exports: Vec::new(),
            mount_port: Some(mount_port),
        })),
    }
}

fn exports_via_mount(ip: IpAddr, patience: Duration) -> Option<(Vec<NfsExport>, u16)> {
    let rpcbind = SocketAddr::new(ip, RPCBIND_PORT);
    let (port, needs_probe) = match rpcbind_port(rpcbind, MOUNT_PROG, MOUNT_VERS_3, patience) {
        Ok(Some(port)) => (port, false),
        _ => (MOUNT_FALLBACK_PORT, true),
    };
    let target = SocketAddr::new(ip, port);

    if needs_probe {
        mount_null(target, patience).ok()?;
    }

    let exports = mount_exports(target, patience).ok()?;

    Some((exports, port))
}

pub(crate) fn rpcbind_port(
    rpcbind: SocketAddr,
    program: u32,
    version: u32,
    patience: Duration,
) -> std::result::Result<Option<u16>, RpcError> {
    let netid = if rpcbind.is_ipv6() { "tcp6" } else { "tcp" };
    let mut args = XdrWriter::default();

    args.u32(program);
    args.u32(version);
    args.string(netid);
    args.string("");
    args.string("");

    let call_v3 = RpcCall {
        program: RPCBIND_PROG,
        version: RPCB_VERS,
        procedure: GETADDR_PROC,
        auth: Auth::None,
    };

    match call(rpcbind, call_v3, &args.into_bytes(), patience) {
        Ok(reply) => {
            let mut reader = XdrReader::new(&reply);

            let uaddr = reader.string(MAX_UADDR)?;

            if uaddr.is_empty() {
                return Ok(None);
            }

            parse_uaddr_port(&uaddr).ok_or(RpcError::BadReply).map(Some)
        }

        Err(RpcError::VersionMismatch { .. }) if rpcbind.is_ipv4() => {
            let mut args = XdrWriter::default();

            args.u32(program);
            args.u32(version);
            args.u32(IPPROTO_TCP);
            args.u32(0);

            let call_v2 = RpcCall {
                program: RPCBIND_PROG,
                version: PMAP_VERS,
                procedure: GETPORT_PROC,
                auth: Auth::None,
            };
            let reply = call(rpcbind, call_v2, &args.into_bytes(), patience)?;
            let mut reader = XdrReader::new(&reply);

            let port = reader.u32()?;

            if port == 0 {
                Ok(None)
            } else {
                u16::try_from(port)
                    .map(Some)
                    .map_err(|_| RpcError::BadReply)
            }
        }

        Err(error) => Err(error),
    }
}

pub(crate) fn mount_null(
    address: SocketAddr,
    patience: Duration,
) -> std::result::Result<(), RpcError> {
    let ask = |version| {
        call(
            address,
            RpcCall {
                program: MOUNT_PROG,
                version,
                procedure: MOUNT_NULL,
                auth: Auth::None,
            },
            &[],
            patience,
        )
    };

    match ask(MOUNT_VERS_3) {
        Ok(_) => Ok(()),
        Err(RpcError::VersionMismatch { .. }) => ask(MOUNT_VERS_1).map(|_| ()),
        Err(error) => Err(error),
    }
}

pub(crate) fn mount_exports(
    address: SocketAddr,
    patience: Duration,
) -> std::result::Result<Vec<NfsExport>, RpcError> {
    let ask = |version| {
        call(
            address,
            RpcCall {
                program: MOUNT_PROG,
                version,
                procedure: MOUNT_EXPORT,
                auth: Auth::None,
            },
            &[],
            patience,
        )
    };
    let reply = match ask(MOUNT_VERS_3) {
        Ok(reply) => reply,
        Err(RpcError::VersionMismatch { .. }) => ask(MOUNT_VERS_1)?,
        Err(error) => return Err(error),
    };

    parse_exports(&reply)
}

fn parse_exports(reply: &[u8]) -> std::result::Result<Vec<NfsExport>, RpcError> {
    let mut reader = XdrReader::new(reply);
    let mut exports = Vec::new();

    let mut told = 0;

    while reader.bool()? {
        told += 1;

        if told > MAX_EXPORTS {
            return Err(RpcError::TooManyItems);
        }

        let path = clean_export_path(&reader.string(MAX_DIRPATH)?);
        let mut groups = Vec::new();

        while reader.bool()? {
            if groups.len() >= MAX_GROUPS {
                return Err(RpcError::TooManyItems);
            }

            groups.push(reader.string(MAX_GROUP_NAME)?);
        }

        if let Ok(path) = path {
            exports.push(NfsExport { path, groups });
        }
    }

    exports.sort_by_cached_key(|export| export.path.to_lowercase());
    Ok(exports)
}

fn clean_export_path(path: &str) -> std::result::Result<String, RpcError> {
    if !path.starts_with('/')
        || path.contains(['\0', ',', '\\'])
        || path
            .chars()
            .any(|letter| letter.is_control() || letter.is_whitespace())
    {
        return Err(RpcError::InvalidPath);
    }

    let mut parts = Vec::new();

    for part in path.split('/') {
        match part {
            "" => {}
            "." | ".." => return Err(RpcError::InvalidPath),
            segment => parts.push(segment),
        }
    }

    if parts.is_empty() {
        Ok("/".to_owned())
    } else {
        Ok(format!("/{}", parts.join("/")))
    }
}

fn v4_root_entries(
    address: SocketAddr,
    patience: Duration,
) -> std::result::Result<V4Root, RpcError> {
    let uid = rustix::process::getuid().as_raw();
    let gid = rustix::process::getgid().as_raw();
    let mut args = XdrWriter::default();

    args.string("");
    args.u32(0);
    args.u32(2);
    args.u32(OP_PUTROOTFH);
    args.u32(OP_READDIR);
    args.u64(0);
    args.fixed(&[0_u8; 8]);
    args.u32(8192);
    args.u32(32_768);
    args.u32(0);

    let compound = RpcCall {
        program: NFS_PROG,
        version: NFS_VERS_4,
        procedure: NFS4_COMPOUND,
        auth: Auth::Sys { uid, gid },
    };

    match call(address, compound, &args.into_bytes(), patience) {
        Ok(reply) => parse_v4_readdir(&reply),

        Err(RpcError::AuthRejected { code: AUTH_TOOWEAK }) => {
            v4_null(address, patience)?;
            Ok(V4Root::RootOnly)
        }

        Err(error) => Err(error),
    }
}

fn v4_null(address: SocketAddr, patience: Duration) -> std::result::Result<(), RpcError> {
    call(
        address,
        RpcCall {
            program: NFS_PROG,
            version: NFS_VERS_4,
            procedure: NFS4_NULL,
            auth: Auth::None,
        },
        &[],
        patience,
    )
    .map(|_| ())
}

fn parse_v4_readdir(reply: &[u8]) -> std::result::Result<V4Root, RpcError> {
    let mut reader = XdrReader::new(reply);

    let status = reader.u32()?;
    let _tag = reader.string(MAX_V4_TAG)?;
    let op_count = reader.u32()?;

    if status == NFS4ERR_WRONGSEC {
        return Ok(V4Root::KerberosRequired);
    }

    if status != NFS4_OK {
        return Ok(V4Root::RootOnly);
    }

    if op_count != 2 {
        return Err(RpcError::BadReply);
    }

    if reader.u32()? != OP_PUTROOTFH || reader.u32()? != NFS4_OK {
        return Ok(V4Root::RootOnly);
    }

    if reader.u32()? != OP_READDIR || reader.u32()? != NFS4_OK {
        return Ok(V4Root::RootOnly);
    }

    let _verifier = reader.fixed(8)?;
    let mut names = Vec::new();

    while reader.bool()? {
        if names.len() >= MAX_EXPORTS {
            return Err(RpcError::TooManyItems);
        }

        let _cookie = reader.u64()?;
        let name = reader.string(MAX_GROUP_NAME)?;
        let bitmap_len = reader.u32()? as usize;

        if bitmap_len > MAX_ATTR_WORDS {
            return Err(RpcError::TooLong {
                length: bitmap_len,
                limit: MAX_ATTR_WORDS,
            });
        }

        for _ in 0..bitmap_len {
            let _word = reader.u32()?;
        }

        let _attrs = reader.bytes(MAX_ATTR_BYTES)?;

        let is_plain = !name.is_empty()
            && !matches!(name.as_str(), "." | "..")
            && !name.contains(['/', '\\', ',', '\0'])
            && !name.chars().any(char::is_whitespace);

        if is_plain {
            names.push(name);
        }
    }

    let _eof = reader.bool()?;

    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    Ok(V4Root::Entries(names))
}

fn parse_uaddr_port(uaddr: &str) -> Option<u16> {
    let mut parts = uaddr.rsplit('.');

    let low: u16 = parts.next()?.parse::<u8>().ok()?.into();
    let high: u16 = parts.next()?.parse::<u8>().ok()?.into();

    let port = (high << 8) | low;

    (port != 0).then_some(port)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
        thread,
        time::Duration,
    };

    use super::{
        AUTH_TOOWEAK, GETADDR_PROC, GETPORT_PROC, MOUNT_EXPORT, MOUNT_NULL, MOUNT_PROG,
        MOUNT_VERS_3, NFS_PROG, NFS_VERS_4, NFS4_COMPOUND, NFS4_OK, NFS4ERR_WRONGSEC, OP_PUTROOTFH,
        OP_READDIR, PMAP_VERS, RPCB_VERS, RPCBIND_PROG, V4Root, mount_exports, mount_null,
        parse_uaddr_port, rpcbind_port, v4_root_entries,
    };
    use crate::rpc::{RpcError, XdrReader, XdrWriter};

    const FAST: Duration = Duration::from_millis(300);

    struct CallHeader {
        xid: u32,
        program: u32,
        version: u32,
        procedure: u32,
    }

    fn read_record(stream: &mut TcpStream) -> Vec<u8> {
        let mut head = [0_u8; 4];

        stream.read_exact(&mut head).unwrap();

        let len = (u32::from_be_bytes(head) & 0x7fff_ffff) as usize;
        let mut body = vec![0_u8; len];

        stream.read_exact(&mut body).unwrap();
        body
    }

    fn parse_call(packet: &[u8]) -> CallHeader {
        let mut reader = XdrReader::new(packet);

        let xid = reader.u32().unwrap();
        let mtype = reader.u32().unwrap();
        let rpcvers = reader.u32().unwrap();
        let program = reader.u32().unwrap();
        let version = reader.u32().unwrap();
        let procedure = reader.u32().unwrap();

        assert_eq!((mtype, rpcvers), (0, 2));
        CallHeader {
            xid,
            program,
            version,
            procedure,
        }
    }

    fn accepted_reply(xid: u32, body: &[u8]) -> Vec<u8> {
        let mut out = XdrWriter::default();

        out.u32(xid);
        out.u32(1);
        out.u32(0);
        out.u32(0);
        out.u32(0);
        out.u32(0);

        let mut bytes = out.into_bytes();

        bytes.extend_from_slice(body);
        bytes
    }

    fn write_fragments(stream: &mut TcpStream, payload: &[u8], chunk: usize) {
        if payload.is_empty() {
            stream.write_all(&0x8000_0000_u32.to_be_bytes()).unwrap();
            return;
        }

        let chunks: Vec<&[u8]> = payload.chunks(chunk.max(1)).collect();

        for (index, piece) in chunks.iter().enumerate() {
            let last = if index + 1 == chunks.len() {
                0x8000_0000_u32
            } else {
                0
            };
            let head = last | (piece.len() as u32);

            stream.write_all(&head.to_be_bytes()).unwrap();
            stream.write_all(piece).unwrap();
        }

        stream.flush().unwrap();
    }

    fn spawn_server(serve: impl FnOnce(TcpStream) + Send + 'static) -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();

        thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                serve(stream);
            }
        });
        address
    }

    #[test]
    fn rpcbind_v3_and_portmap_v2_return_the_mount_port() {
        let address = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));

            assert_eq!(
                (head.program, head.version, head.procedure),
                (RPCBIND_PROG, RPCB_VERS, GETADDR_PROC)
            );

            let mut body = XdrWriter::default();

            body.string("0.0.0.0.78.80");
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                7,
            );
        });

        assert_eq!(
            rpcbind_port(address, MOUNT_PROG, MOUNT_VERS_3, FAST).unwrap(),
            Some(20048)
        );
        assert_eq!(parse_uaddr_port("::.78.80"), Some(20048));
        assert_eq!(parse_uaddr_port("0.0.0.0.0.0"), None);

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();

        thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let head = parse_call(&read_record(&mut first));

            assert_eq!(head.version, RPCB_VERS);

            let mut mismatch = XdrWriter::default();

            mismatch.u32(head.xid);
            mismatch.u32(1);
            mismatch.u32(0);
            mismatch.u32(0);
            mismatch.u32(0);
            mismatch.u32(2);
            mismatch.u32(2);
            mismatch.u32(2);
            write_fragments(&mut first, &mismatch.into_bytes(), 64);

            let (mut second, _) = listener.accept().unwrap();
            let head = parse_call(&read_record(&mut second));

            assert_eq!(
                (head.program, head.version, head.procedure),
                (RPCBIND_PROG, PMAP_VERS, GETPORT_PROC)
            );

            let mut body = XdrWriter::default();

            body.u32(32_767);
            write_fragments(
                &mut second,
                &accepted_reply(head.xid, &body.into_bytes()),
                64,
            );
        });

        assert_eq!(
            rpcbind_port(address, MOUNT_PROG, MOUNT_VERS_3, FAST).unwrap(),
            Some(32_767)
        );
    }

    #[test]
    fn mount_null_and_export_with_groups_work_over_fragmented_tcp_records() {
        let null_address = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));

            assert_eq!(
                (head.program, head.version, head.procedure),
                (MOUNT_PROG, MOUNT_VERS_3, MOUNT_NULL)
            );

            write_fragments(&mut stream, &accepted_reply(head.xid, &[]), 5);
        });

        assert!(mount_null(null_address, FAST).is_ok());

        let export_address = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));

            assert_eq!(
                (head.program, head.version, head.procedure),
                (MOUNT_PROG, MOUNT_VERS_3, MOUNT_EXPORT)
            );

            let mut body = XdrWriter::default();

            body.u32(1);
            body.string("/srv/photos");
            body.u32(1);
            body.string("192.168.1.0/24");
            body.u32(1);
            body.string("workstation.local");
            body.u32(0);

            body.u32(1);
            body.string("/srv/music/");
            body.u32(0);

            body.u32(0);

            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                3,
            );
        });

        let exports = mount_exports(export_address, FAST).unwrap();

        assert_eq!(exports.len(), 2);
        assert_eq!(exports[0].path, "/srv/music");
        assert!(exports[0].groups.is_empty());
        assert_eq!(exports[1].path, "/srv/photos");
        assert_eq!(exports[1].groups, ["192.168.1.0/24", "workstation.local"]);
    }

    #[test]
    fn a_path_that_cannot_be_opened_hides_no_other() {
        let address = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            for path in ["/srv/family photos", "/srv/../etc", "/srv/music"] {
                body.u32(1);
                body.string(path);
                body.u32(0);
            }

            body.u32(0);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                64,
            );
        });

        let exports = mount_exports(address, FAST).unwrap();

        assert_eq!(exports.len(), 1);
        assert_eq!(exports[0].path, "/srv/music");
    }

    #[test]
    fn an_empty_export_list_is_read_as_empty() {
        let address = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            body.u32(0);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                64,
            );
        });

        assert_eq!(mount_exports(address, FAST).unwrap(), []);
    }

    #[test]
    fn hostile_export_lists_lengths_xids_and_silent_servers_are_refused() {
        let endless = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            for index in 0..1026 {
                body.u32(1);
                body.string(&format!("/srv/e{index}"));
                body.u32(0);
            }

            body.u32(0);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                4096,
            );
        });

        assert!(matches!(
            mount_exports(endless, FAST),
            Err(RpcError::TooManyItems)
        ));

        let broken_length = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            body.u32(1);
            body.u32(5000);
            body.u32(0);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                64,
            );
        });

        assert!(matches!(
            mount_exports(broken_length, FAST),
            Err(RpcError::TooLong { .. })
        ));

        let huge_fragment = spawn_server(|mut stream| {
            let _ = parse_call(&read_record(&mut stream));
            let head = 0x8000_0000_u32 | 0x0100_0000;

            let _ = stream.write_all(&head.to_be_bytes());
        });

        assert!(matches!(
            mount_exports(huge_fragment, FAST),
            Err(RpcError::TooLarge { .. })
        ));

        let wrong_xid = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            body.u32(0);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid.wrapping_add(1), &body.into_bytes()),
                64,
            );
        });

        assert!(matches!(
            mount_exports(wrong_xid, FAST),
            Err(RpcError::WrongTransaction { .. })
        ));

        let control_chars = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            body.u32(1);
            body.string("/srv/bad\npath");
            body.u32(0);
            body.u32(0);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                64,
            );
        });

        assert!(matches!(
            mount_exports(control_chars, FAST),
            Err(RpcError::ControlCharacter)
        ));

        let silent = spawn_server(|mut stream| {
            let _ = parse_call(&read_record(&mut stream));

            thread::sleep(Duration::from_millis(600));
        });

        assert!(matches!(
            mount_exports(silent, Duration::from_millis(80)),
            Err(RpcError::TimedOut)
        ));
    }

    #[test]
    fn nfs4_compound_readdir_wrongsec_and_root_fallback_work() {
        let listed = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));

            assert_eq!(
                (head.program, head.version, head.procedure),
                (NFS_PROG, NFS_VERS_4, NFS4_COMPOUND)
            );

            let mut body = XdrWriter::default();

            body.u32(NFS4_OK);
            body.string("");
            body.u32(2);
            body.u32(OP_PUTROOTFH);
            body.u32(NFS4_OK);
            body.u32(OP_READDIR);
            body.u32(NFS4_OK);
            body.fixed(&[0_u8; 8]);
            body.u32(1);
            body.u64(1);
            body.string("photos");
            body.u32(0);
            body.bytes(&[]);
            body.u32(1);
            body.u64(2);
            body.string("music");
            body.u32(0);
            body.bytes(&[]);
            body.u32(0);
            body.u32(1);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                11,
            );
        });

        assert_eq!(
            v4_root_entries(listed, FAST).unwrap(),
            V4Root::Entries(vec!["music".to_owned(), "photos".to_owned()])
        );

        let kerberos = spawn_server(|mut stream| {
            let head = parse_call(&read_record(&mut stream));
            let mut body = XdrWriter::default();

            body.u32(NFS4ERR_WRONGSEC);
            body.string("");
            body.u32(1);
            body.u32(OP_PUTROOTFH);
            body.u32(NFS4ERR_WRONGSEC);
            write_fragments(
                &mut stream,
                &accepted_reply(head.xid, &body.into_bytes()),
                64,
            );
        });

        assert_eq!(
            v4_root_entries(kerberos, FAST).unwrap(),
            V4Root::KerberosRequired
        );

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let secure_port = listener.local_addr().unwrap();

        thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            let head = parse_call(&read_record(&mut first));
            let mut denied = XdrWriter::default();

            denied.u32(head.xid);
            denied.u32(1);
            denied.u32(1);
            denied.u32(1);
            denied.u32(AUTH_TOOWEAK);
            write_fragments(&mut first, &denied.into_bytes(), 64);

            let (mut second, _) = listener.accept().unwrap();
            let head = parse_call(&read_record(&mut second));

            assert_eq!(head.procedure, 0);

            write_fragments(&mut second, &accepted_reply(head.xid, &[]), 64);
        });

        assert_eq!(
            v4_root_entries(secure_port, FAST).unwrap(),
            V4Root::RootOnly
        );
    }
}
