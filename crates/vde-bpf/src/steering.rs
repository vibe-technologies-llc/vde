use std::{
    fs::{self, DirBuilder},
    net::{Ipv4Addr, Ipv6Addr},
    os::{fd::AsFd, unix::fs::DirBuilderExt},
    path::Path,
};

use aya::{
    Ebpf,
    maps::{Array, MapData},
    programs::{CgroupAttachMode, CgroupSock, CgroupSockAddr, links::FdLink},
};

use crate::{
    asm::{
        EIGHTH, FIFTH, FIRST, FOURTH, Helper, Jump, MAP_ARRAY, MAP_LRU_HASH, MapSpec, NINTH,
        ProgramSpec, RESULT, SECOND, SEVENTH, SIXTH, STACK, Step, THIRD, Written, build_elf,
    },
    error::{Error, Result},
};

pub const CONFIG_MAP: &str = "config";
pub const PEERS4_MAP: &str = "peers4";
pub const PEERS6_MAP: &str = "peers6";

pub const BYPASS_MARK: u32 = 0x5645;
pub const TUNNEL_APP_MARK: u32 = 0x5646;

pub const MOST_MATCH_V4: usize = 4;
pub const MOST_MATCH_V6: usize = 3;

pub const SOCK_CREATE: &str = "sock_create";
pub const CONNECT4: &str = "connect4";
pub const CONNECT6: &str = "connect6";
pub const SENDMSG4: &str = "sendmsg4";
pub const SENDMSG6: &str = "sendmsg6";
pub const RECVMSG4: &str = "recvmsg4";
pub const RECVMSG6: &str = "recvmsg6";
pub const GETPEERNAME4: &str = "getpeername4";
pub const GETPEERNAME6: &str = "getpeername6";

pub const PROGRAMS: [&str; 9] = [
    SOCK_CREATE,
    CONNECT4,
    CONNECT6,
    SENDMSG4,
    SENDMSG6,
    RECVMSG4,
    RECVMSG6,
    GETPEERNAME4,
    GETPEERNAME6,
];

const CONFIG_SIZE: usize = 100;
const PEERS_MAX_ENTRIES: u32 = 4_096;

const ALLOW: i32 = 1;
const DENY: i32 = 0;

const SOCK_MARK_OFFSET: i16 = 16;
const ADDR_IP4_OFFSET: i16 = 4;
const ADDR_IP6_OFFSET: i16 = 8;
const ADDR_PORT_OFFSET: i16 = 24;

const CFG_MARK_OFFSET: i16 = 0;
const CFG_FLAGS_OFFSET: i16 = 4;
const CFG_TARGET_V4_OFFSET: i16 = 8;
const CFG_TARGET_V6_OFFSET: i16 = 12;
const CFG_MATCH_V4_COUNT_OFFSET: i16 = 28;
const CFG_MATCH_V4_OFFSET: i16 = 32;
const CFG_MATCH_V6_COUNT_OFFSET: i16 = 48;
const CFG_MATCH_V6_OFFSET: i16 = 52;

const FLAG_REWRITE_ALL_DNS: u32 = 1 << 0;
const FLAG_HAS_TARGET_V4: u32 = 1 << 1;
const FLAG_HAS_TARGET_V6: u32 = 1 << 2;
const FLAG_BLOCK_LOOPBACK_DNS_V4: u32 = 1 << 3;
const FLAG_BLOCK_LOOPBACK_DNS_V6: u32 = 1 << 4;

const DNS_PORT: u16 = 53;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub rewrite_all_dns: bool,
    pub block_loopback_dns_v4: bool,
    pub block_loopback_dns_v6: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteeringConfig {
    pub mark: u32,
    pub flags: Flags,
    pub target_v4: Option<Ipv4Addr>,
    pub target_v6: Option<Ipv6Addr>,
    pub match_v4: Vec<Ipv4Addr>,
    pub match_v6: Vec<Ipv6Addr>,
}

#[derive(Debug)]
pub struct Attached {
    kernel: Ebpf,
}

impl SteeringConfig {
    pub fn encoded(&self) -> [u8; CONFIG_SIZE] {
        let mut out = [0_u8; CONFIG_SIZE];
        let mut flag_bits = 0_u32;

        if self.flags.rewrite_all_dns {
            flag_bits |= FLAG_REWRITE_ALL_DNS;
        }

        if self.target_v4.is_some() {
            flag_bits |= FLAG_HAS_TARGET_V4;
        }

        if self.target_v6.is_some() {
            flag_bits |= FLAG_HAS_TARGET_V6;
        }

        if self.flags.block_loopback_dns_v4 {
            flag_bits |= FLAG_BLOCK_LOOPBACK_DNS_V4;
        }

        if self.flags.block_loopback_dns_v6 {
            flag_bits |= FLAG_BLOCK_LOOPBACK_DNS_V6;
        }

        put_u32(&mut out, CFG_MARK_OFFSET as usize, self.mark);
        put_u32(&mut out, CFG_FLAGS_OFFSET as usize, flag_bits);

        if let Some(ip) = self.target_v4 {
            out[CFG_TARGET_V4_OFFSET as usize..CFG_TARGET_V4_OFFSET as usize + 4]
                .copy_from_slice(&ip.octets());
        }

        if let Some(ip) = self.target_v6 {
            out[CFG_TARGET_V6_OFFSET as usize..CFG_TARGET_V6_OFFSET as usize + 16]
                .copy_from_slice(&ip.octets());
        }

        let v4_count = self.match_v4.len().min(MOST_MATCH_V4);

        put_u32(
            &mut out,
            CFG_MATCH_V4_COUNT_OFFSET as usize,
            v4_count as u32,
        );

        for (index, ip) in self.match_v4.iter().take(MOST_MATCH_V4).enumerate() {
            let start = CFG_MATCH_V4_OFFSET as usize + index * 4;

            out[start..start + 4].copy_from_slice(&ip.octets());
        }

        let v6_count = self.match_v6.len().min(MOST_MATCH_V6);

        put_u32(
            &mut out,
            CFG_MATCH_V6_COUNT_OFFSET as usize,
            v6_count as u32,
        );

        for (index, ip) in self.match_v6.iter().take(MOST_MATCH_V6).enumerate() {
            let start = CFG_MATCH_V6_OFFSET as usize + index * 16;

            out[start..start + 16].copy_from_slice(&ip.octets());
        }

        out
    }
}

impl Attached {
    pub fn update(&mut self, config: &SteeringConfig) -> Result<()> {
        let map = self
            .kernel
            .map_mut(CONFIG_MAP)
            .ok_or(Error::Missing { name: CONFIG_MAP })?;
        let mut array: Array<_, [u8; CONFIG_SIZE]> = Array::try_from(map)?;

        array.set(0, &config.encoded(), 0)?;
        Ok(())
    }
}

pub fn attach_in_memory<T: AsFd>(cgroup: T, config: &SteeringConfig) -> Result<Attached> {
    let mut kernel = Ebpf::load(&object_that_steers()?)?;

    write_config(&mut kernel, config)?;
    load_and_attach(&mut kernel, cgroup.as_fd(), None)?;
    Ok(Attached { kernel })
}

pub fn all_pins_present(pin_dir: &Path) -> bool {
    PROGRAMS
        .into_iter()
        .chain([CONFIG_MAP])
        .all(|name| pin_dir.join(name).exists())
}

pub fn next_gen_name(uid_dir: &Path) -> String {
    let highest = fs::read_dir(uid_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()?
                .strip_prefix("g-")?
                .parse::<u64>()
                .ok()
        })
        .max()
        .unwrap_or(0);

    format!("g-{}", highest + 1)
}

pub fn attach_and_pin_into<T: AsFd>(
    cgroup: T,
    gen_dir: &Path,
    config: &SteeringConfig,
) -> Result<()> {
    ensure_pin_dir(gen_dir)?;

    let mut kernel = Ebpf::load(&object_that_steers()?)?;

    write_config(&mut kernel, config)?;

    let outcome = (|| -> Result<()> {
        let config_map = kernel
            .map(CONFIG_MAP)
            .ok_or(Error::Missing { name: CONFIG_MAP })?;

        config_map.pin(gen_dir.join(CONFIG_MAP))?;
        load_and_attach(&mut kernel, cgroup.as_fd(), Some(gen_dir))?;
        Ok(())
    })();

    if outcome.is_err() {
        let _ = remove_pin_dir(gen_dir);
    }

    outcome
}

pub fn attach_and_pin<T: AsFd>(cgroup: T, uid_dir: &Path, config: &SteeringConfig) -> Result<()> {
    let keep = next_gen_name(uid_dir);
    let gen_dir = uid_dir.join(&keep);

    attach_and_pin_into(cgroup, &gen_dir, config)?;
    cleanup_other_pins(uid_dir, &keep)
}

pub fn update_pinned(pin_dir: &Path, config: &SteeringConfig) -> Result<()> {
    let map = MapData::from_pin(pin_dir.join(CONFIG_MAP))?;
    let mut array: Array<_, [u8; CONFIG_SIZE]> = Array::try_from(aya::maps::Map::Array(map))?;

    array.set(0, &config.encoded(), 0)?;
    Ok(())
}

pub fn cleanup_other_pins(uid_dir: &Path, keep_name: &str) -> Result<()> {
    if !uid_dir.exists() {
        return Ok(());
    }

    let entries = fs::read_dir(uid_dir).map_err(|source| Error::Io {
        path: uid_dir.to_path_buf(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| Error::Io {
            path: uid_dir.to_path_buf(),
            source,
        })?;

        if entry.file_name().to_str() == Some(keep_name) {
            continue;
        }

        let path = entry.path();

        if path.is_dir() {
            remove_pin_dir(&path)?;
        } else if let Err(source) = fs::remove_file(&path)
            && source.kind() != std::io::ErrorKind::NotFound
        {
            return Err(Error::Io { path, source });
        }
    }

    Ok(())
}

pub fn unpin_all(uid_dir: &Path) -> Result<()> {
    if !uid_dir.exists() {
        return Ok(());
    }

    cleanup_other_pins(uid_dir, "")?;

    if let Err(source) = fs::remove_dir(uid_dir)
        && source.kind() != std::io::ErrorKind::NotFound
    {
        return Err(Error::Io {
            path: uid_dir.to_path_buf(),
            source,
        });
    }

    Ok(())
}

fn remove_pin_dir(pin_dir: &Path) -> Result<()> {
    if !pin_dir.exists() {
        return Ok(());
    }

    for name in PROGRAMS.into_iter().chain([CONFIG_MAP]) {
        let path = pin_dir.join(name);

        if let Err(source) = fs::remove_file(&path)
            && source.kind() != std::io::ErrorKind::NotFound
        {
            return Err(Error::Io { path, source });
        }
    }

    if let Err(source) = fs::remove_dir(pin_dir)
        && source.kind() != std::io::ErrorKind::NotFound
    {
        return Err(Error::Io {
            path: pin_dir.to_path_buf(),
            source,
        });
    }

    Ok(())
}

pub fn object_that_steers() -> Result<Vec<u8>> {
    let maps = [
        MapSpec {
            name: CONFIG_MAP,
            kind: MAP_ARRAY,
            key_size: 4,
            value_size: CONFIG_SIZE as u32,
            max_entries: 1,
            flags: 0,
        },
        MapSpec {
            name: PEERS4_MAP,
            kind: MAP_LRU_HASH,
            key_size: 8,
            value_size: 4,
            max_entries: PEERS_MAX_ENTRIES,
            flags: 0,
        },
        MapSpec {
            name: PEERS6_MAP,
            kind: MAP_LRU_HASH,
            key_size: 8,
            value_size: 16,
            max_entries: PEERS_MAX_ENTRIES,
            flags: 0,
        },
    ];
    let programs = [
        ProgramSpec {
            name: SOCK_CREATE,
            section: "cgroup/sock_create",
            written: sock_create_program(),
        },
        ProgramSpec {
            name: CONNECT4,
            section: "cgroup/connect4",
            written: redirect_v4_program(),
        },
        ProgramSpec {
            name: SENDMSG4,
            section: "cgroup/sendmsg4",
            written: redirect_v4_program(),
        },
        ProgramSpec {
            name: RECVMSG4,
            section: "cgroup/recvmsg4",
            written: restore_v4_program(),
        },
        ProgramSpec {
            name: GETPEERNAME4,
            section: "cgroup/getpeername4",
            written: restore_v4_program(),
        },
        ProgramSpec {
            name: CONNECT6,
            section: "cgroup/connect6",
            written: redirect_v6_program(),
        },
        ProgramSpec {
            name: SENDMSG6,
            section: "cgroup/sendmsg6",
            written: redirect_v6_program(),
        },
        ProgramSpec {
            name: RECVMSG6,
            section: "cgroup/recvmsg6",
            written: restore_v6_program(),
        },
        ProgramSpec {
            name: GETPEERNAME6,
            section: "cgroup/getpeername6",
            written: restore_v6_program(),
        },
    ];

    Ok(build_elf(&maps, &programs)?)
}

fn ensure_pin_dir(pin_dir: &Path) -> Result<()> {
    if pin_dir.is_dir() {
        return Ok(());
    }

    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(pin_dir)
        .map_err(|source| Error::Io {
            path: pin_dir.to_path_buf(),
            source,
        })
}

fn write_config(kernel: &mut Ebpf, config: &SteeringConfig) -> Result<()> {
    let map = kernel
        .map_mut(CONFIG_MAP)
        .ok_or(Error::Missing { name: CONFIG_MAP })?;
    let mut array: Array<_, [u8; CONFIG_SIZE]> = Array::try_from(map)?;

    array.set(0, &config.encoded(), 0)?;
    Ok(())
}

fn load_and_attach(
    kernel: &mut Ebpf,
    cgroup: std::os::fd::BorrowedFd<'_>,
    pin_dir: Option<&Path>,
) -> Result<()> {
    let sock: &mut CgroupSock = kernel
        .program_mut(SOCK_CREATE)
        .ok_or(Error::Missing { name: SOCK_CREATE })?
        .try_into()?;

    sock.load()?;

    let link_id = sock.attach(cgroup, CgroupAttachMode::Single)?;

    if let Some(pin_dir) = pin_dir {
        let link = sock.take_link(link_id)?;
        let fd_link: FdLink = link.try_into()?;

        fd_link.pin(pin_dir.join(SOCK_CREATE))?;
    }

    for name in [
        CONNECT4,
        CONNECT6,
        SENDMSG4,
        SENDMSG6,
        RECVMSG4,
        RECVMSG6,
        GETPEERNAME4,
        GETPEERNAME6,
    ] {
        let program: &mut CgroupSockAddr = kernel
            .program_mut(name)
            .ok_or(Error::Missing { name })?
            .try_into()?;

        program.load()?;

        let link_id = program.attach(cgroup, CgroupAttachMode::Single)?;

        if let Some(pin_dir) = pin_dir {
            let link = program.take_link(link_id)?;
            let fd_link: FdLink = link.try_into()?;

            fd_link.pin(pin_dir.join(name))?;
        }
    }

    Ok(())
}

fn sock_create_program() -> Written {
    const KEY_AT: i16 = -4;

    let mut all = Written::default();

    all.does([
        Step::copies(SIXTH, FIRST),
        Step::writes_32_bits_imm(STACK, KEY_AT, 0),
    ]);
    all.loads_map(FIRST, CONFIG_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(KEY_AT)),
        Step::calls(Helper::LooksUp),
    ]);

    let missing = all.jumps(Step::goes_on_later_if_it_is(RESULT, 0));

    all.does([Step::reads_32_bits(FIRST, RESULT, CFG_MARK_OFFSET)]);

    let zero_mark = all.jumps(Step::goes_on_later_if_it_is(FIRST, 0));

    all.does([Step::writes_32_bits(SIXTH, SOCK_MARK_OFFSET, FIRST)]);
    all.lands(&missing);
    all.lands(&zero_mark);
    all.does([Step::sets(RESULT, ALLOW), Step::ends()]);
    all
}

fn redirect_v4_program() -> Written {
    const KEY_AT: i16 = -4;
    const COOKIE_AT: i16 = -16;
    const ORIG_AT: i16 = -24;

    let mut all = Written::default();
    let mut to_allow: Vec<Jump> = Vec::new();
    let mut to_rewrite: Vec<Jump> = Vec::new();

    all.does([
        Step::copies(SIXTH, FIRST),
        Step::reads_32_bits(SECOND, SIXTH, ADDR_PORT_OFFSET),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, dns_port_be())));

    all.does([Step::writes_32_bits_imm(STACK, KEY_AT, 0)]);
    all.loads_map(FIRST, CONFIG_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(KEY_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    all.does([
        Step::copies(SEVENTH, RESULT),
        Step::reads_32_bits(EIGHTH, SIXTH, ADDR_IP4_OFFSET),
        Step::reads_32_bits(NINTH, SEVENTH, CFG_FLAGS_OFFSET),
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_REWRITE_ALL_DNS as i32),
    ]);
    to_rewrite.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));

    all.does([
        Step::copies(SECOND, EIGHTH),
        Step::sets_32(THIRD, ipv4_first_octet_mask()),
        Step::masks_reg(SECOND, THIRD),
        Step::sets_32(THIRD, ipv4_loopback_net()),
    ]);
    to_rewrite.push(all.jumps(Step::goes_on_later_if_same(SECOND, THIRD)));

    all.does([Step::reads_32_bits(
        THIRD,
        SEVENTH,
        CFG_MATCH_V4_COUNT_OFFSET,
    )]);

    for index in 0..MOST_MATCH_V4 {
        to_allow.push(all.jumps(Step::goes_on_later_if_at_most(THIRD, index as i32)));
        all.does([Step::reads_32_bits(
            FOURTH,
            SEVENTH,
            CFG_MATCH_V4_OFFSET + (index as i16) * 4,
        )]);
        to_rewrite.push(all.jumps(Step::goes_on_later_if_same(EIGHTH, FOURTH)));
    }

    to_allow.push(all.jumps(Step::goes_on_later()));

    for jump in &to_rewrite {
        all.lands(jump);
    }

    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_HAS_TARGET_V4 as i32),
    ]);

    let no_target = all.jumps(Step::goes_on_later_if_it_is(SECOND, 0));

    all.does([Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V4_OFFSET)]);
    to_allow.push(all.jumps(Step::goes_on_later_if_same(EIGHTH, THIRD)));

    all.does([
        Step::copies(FIRST, SIXTH),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, COOKIE_AT, RESULT),
        Step::writes_32_bits(STACK, ORIG_AT, EIGHTH),
    ]);
    all.loads_map(FIRST, PEERS4_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(COOKIE_AT)),
        Step::copies(THIRD, STACK),
        Step::adds(THIRD, i32::from(ORIG_AT)),
        Step::sets(FOURTH, 0),
        Step::calls(Helper::PutsIn),
        Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V4_OFFSET),
        Step::writes_32_bits(SIXTH, ADDR_IP4_OFFSET, THIRD),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later()));

    all.lands(&no_target);
    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_BLOCK_LOOPBACK_DNS_V4 as i32),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(SECOND, 0)));

    all.does([
        Step::copies(SECOND, EIGHTH),
        Step::sets_32(THIRD, ipv4_first_octet_mask()),
        Step::masks_reg(SECOND, THIRD),
        Step::sets_32(THIRD, ipv4_loopback_net()),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));

    all.does([Step::sets(RESULT, DENY), Step::ends()]);

    for jump in &to_allow {
        all.lands(jump);
    }

    all.does([Step::sets(RESULT, ALLOW), Step::ends()]);
    all
}

fn restore_v4_program() -> Written {
    const KEY_AT: i16 = -4;
    const COOKIE_AT: i16 = -16;

    let mut all = Written::default();
    let mut to_allow: Vec<Jump> = Vec::new();

    all.does([
        Step::copies(SIXTH, FIRST),
        Step::reads_32_bits(SECOND, SIXTH, ADDR_PORT_OFFSET),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, dns_port_be())));

    all.does([Step::writes_32_bits_imm(STACK, KEY_AT, 0)]);
    all.loads_map(FIRST, CONFIG_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(KEY_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    all.does([
        Step::copies(SEVENTH, RESULT),
        Step::reads_32_bits(SECOND, SEVENTH, CFG_FLAGS_OFFSET),
        Step::masks(SECOND, FLAG_HAS_TARGET_V4 as i32),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(SECOND, 0)));

    all.does([
        Step::reads_32_bits(SECOND, SIXTH, ADDR_IP4_OFFSET),
        Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V4_OFFSET),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));

    all.does([
        Step::copies(FIRST, SIXTH),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, COOKIE_AT, RESULT),
    ]);
    all.loads_map(FIRST, PEERS4_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(COOKIE_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    all.does([
        Step::reads_32_bits(SECOND, RESULT, 0),
        Step::writes_32_bits(SIXTH, ADDR_IP4_OFFSET, SECOND),
    ]);

    for jump in &to_allow {
        all.lands(jump);
    }

    all.does([Step::sets(RESULT, ALLOW), Step::ends()]);
    all
}

fn redirect_v6_program() -> Written {
    const KEY_AT: i16 = -4;
    const ORIG_AT: i16 = -24;
    const COOKIE_AT: i16 = -32;

    let mut all = Written::default();
    let mut to_allow: Vec<Jump> = Vec::new();
    let mut to_deny: Vec<Jump> = Vec::new();

    all.does([
        Step::copies(SIXTH, FIRST),
        Step::reads_32_bits(SECOND, SIXTH, ADDR_PORT_OFFSET),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, dns_port_be())));

    all.does([Step::writes_32_bits_imm(STACK, KEY_AT, 0)]);
    all.loads_map(FIRST, CONFIG_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(KEY_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    all.does([
        Step::copies(SEVENTH, RESULT),
        Step::reads_32_bits(NINTH, SEVENTH, CFG_FLAGS_OFFSET),
    ]);

    for word in 0..4_i16 {
        all.does([
            Step::reads_32_bits(SECOND, SIXTH, ADDR_IP6_OFFSET + word * 4),
            Step::writes_32_bits(STACK, ORIG_AT + word * 4, SECOND),
        ]);
    }

    let mut not_mapped = Vec::with_capacity(3);

    all.does([Step::reads_32_bits(SECOND, STACK, ORIG_AT)]);
    not_mapped.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));
    all.does([Step::reads_32_bits(SECOND, STACK, ORIG_AT + 4)]);
    not_mapped.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));
    all.does([
        Step::reads_32_bits(SECOND, STACK, ORIG_AT + 8),
        Step::sets_32(THIRD, ipv4_mapped_word2()),
    ]);
    not_mapped.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));

    let mut mapped_rewrite: Vec<Jump> = Vec::new();

    all.does([
        Step::reads_32_bits(EIGHTH, STACK, ORIG_AT + 12),
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_REWRITE_ALL_DNS as i32),
    ]);
    mapped_rewrite.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));

    all.does([
        Step::copies(SECOND, EIGHTH),
        Step::sets_32(THIRD, ipv4_first_octet_mask()),
        Step::masks_reg(SECOND, THIRD),
        Step::sets_32(THIRD, ipv4_loopback_net()),
    ]);
    mapped_rewrite.push(all.jumps(Step::goes_on_later_if_same(SECOND, THIRD)));

    all.does([Step::reads_32_bits(
        THIRD,
        SEVENTH,
        CFG_MATCH_V4_COUNT_OFFSET,
    )]);

    for index in 0..MOST_MATCH_V4 {
        to_allow.push(all.jumps(Step::goes_on_later_if_at_most(THIRD, index as i32)));
        all.does([Step::reads_32_bits(
            FOURTH,
            SEVENTH,
            CFG_MATCH_V4_OFFSET + (index as i16) * 4,
        )]);
        mapped_rewrite.push(all.jumps(Step::goes_on_later_if_same(EIGHTH, FOURTH)));
    }

    to_allow.push(all.jumps(Step::goes_on_later()));

    for jump in &mapped_rewrite {
        all.lands(jump);
    }

    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_HAS_TARGET_V4 as i32),
    ]);

    let mapped_no_target = all.jumps(Step::goes_on_later_if_it_is(SECOND, 0));

    all.does([Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V4_OFFSET)]);
    to_allow.push(all.jumps(Step::goes_on_later_if_same(EIGHTH, THIRD)));

    all.does([
        Step::copies(FIRST, SIXTH),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, COOKIE_AT, RESULT),
    ]);
    all.loads_map(FIRST, PEERS4_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(COOKIE_AT)),
        Step::copies(THIRD, STACK),
        Step::adds(THIRD, i32::from(ORIG_AT + 12)),
        Step::sets(FOURTH, 0),
        Step::calls(Helper::PutsIn),
        Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V4_OFFSET),
        Step::writes_32_bits(SIXTH, ADDR_IP6_OFFSET + 12, THIRD),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later()));

    all.lands(&mapped_no_target);
    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_BLOCK_LOOPBACK_DNS_V4 as i32),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(SECOND, 0)));

    all.does([
        Step::copies(SECOND, EIGHTH),
        Step::sets_32(THIRD, ipv4_first_octet_mask()),
        Step::masks_reg(SECOND, THIRD),
        Step::sets_32(THIRD, ipv4_loopback_net()),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));
    to_deny.push(all.jumps(Step::goes_on_later()));

    for jump in &not_mapped {
        all.lands(jump);
    }

    let mut to_rewrite: Vec<Jump> = Vec::new();

    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_REWRITE_ALL_DNS as i32),
    ]);
    to_rewrite.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));

    let loopback_v6 = Ipv6Addr::LOCALHOST.octets();
    let mut not_v6_loopback = Vec::with_capacity(4);

    for word in 0..4_i16 {
        let expected = u32::from_ne_bytes(
            loopback_v6[(word as usize) * 4..(word as usize) * 4 + 4]
                .try_into()
                .unwrap(),
        );

        all.does([
            Step::reads_32_bits(SECOND, STACK, ORIG_AT + word * 4),
            Step::sets_32(THIRD, expected),
        ]);
        not_v6_loopback.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));
    }

    to_rewrite.push(all.jumps(Step::goes_on_later()));

    for jump in &not_v6_loopback {
        all.lands(jump);
    }

    all.does([Step::reads_32_bits(
        THIRD,
        SEVENTH,
        CFG_MATCH_V6_COUNT_OFFSET,
    )]);

    for index in 0..MOST_MATCH_V6 {
        to_allow.push(all.jumps(Step::goes_on_later_if_at_most(THIRD, index as i32)));

        let mut mismatches = Vec::with_capacity(4);

        for word in 0..4_i16 {
            all.does([
                Step::reads_32_bits(FOURTH, STACK, ORIG_AT + word * 4),
                Step::reads_32_bits(
                    FIFTH,
                    SEVENTH,
                    CFG_MATCH_V6_OFFSET + (index as i16) * 16 + word * 4,
                ),
            ]);
            mismatches.push(all.jumps(Step::goes_on_later_unless_same(FOURTH, FIFTH)));
        }

        to_rewrite.push(all.jumps(Step::goes_on_later()));

        for mismatch in &mismatches {
            all.lands(mismatch);
        }
    }

    to_allow.push(all.jumps(Step::goes_on_later()));

    for jump in &to_rewrite {
        all.lands(jump);
    }

    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_HAS_TARGET_V6 as i32),
    ]);

    let no_target = all.jumps(Step::goes_on_later_if_it_is(SECOND, 0));

    let mut differs = Vec::with_capacity(4);

    for word in 0..4_i16 {
        all.does([
            Step::reads_32_bits(FOURTH, STACK, ORIG_AT + word * 4),
            Step::reads_32_bits(FIFTH, SEVENTH, CFG_TARGET_V6_OFFSET + word * 4),
        ]);
        differs.push(all.jumps(Step::goes_on_later_unless_same(FOURTH, FIFTH)));
    }

    to_allow.push(all.jumps(Step::goes_on_later()));

    for diff in &differs {
        all.lands(diff);
    }

    all.does([
        Step::copies(FIRST, SIXTH),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, COOKIE_AT, RESULT),
    ]);
    all.loads_map(FIRST, PEERS6_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(COOKIE_AT)),
        Step::copies(THIRD, STACK),
        Step::adds(THIRD, i32::from(ORIG_AT)),
        Step::sets(FOURTH, 0),
        Step::calls(Helper::PutsIn),
    ]);

    for word in 0..4_i16 {
        all.does([
            Step::reads_32_bits(SECOND, SEVENTH, CFG_TARGET_V6_OFFSET + word * 4),
            Step::writes_32_bits(SIXTH, ADDR_IP6_OFFSET + word * 4, SECOND),
        ]);
    }

    to_allow.push(all.jumps(Step::goes_on_later()));

    all.lands(&no_target);
    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_BLOCK_LOOPBACK_DNS_V6 as i32),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(SECOND, 0)));

    for word in 0..4_i16 {
        let expected = u32::from_ne_bytes(
            loopback_v6[(word as usize) * 4..(word as usize) * 4 + 4]
                .try_into()
                .unwrap(),
        );

        all.does([
            Step::reads_32_bits(SECOND, STACK, ORIG_AT + word * 4),
            Step::sets_32(THIRD, expected),
        ]);
        to_allow.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));
    }

    for jump in &to_deny {
        all.lands(jump);
    }

    all.does([Step::sets(RESULT, DENY), Step::ends()]);

    for jump in &to_allow {
        all.lands(jump);
    }

    all.does([Step::sets(RESULT, ALLOW), Step::ends()]);
    all
}

fn restore_v6_program() -> Written {
    const KEY_AT: i16 = -4;
    const COOKIE_AT: i16 = -16;

    let mut all = Written::default();
    let mut to_allow: Vec<Jump> = Vec::new();

    all.does([
        Step::copies(SIXTH, FIRST),
        Step::reads_32_bits(SECOND, SIXTH, ADDR_PORT_OFFSET),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, dns_port_be())));

    all.does([Step::writes_32_bits_imm(STACK, KEY_AT, 0)]);
    all.loads_map(FIRST, CONFIG_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(KEY_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    all.does([
        Step::copies(SEVENTH, RESULT),
        Step::reads_32_bits(NINTH, SEVENTH, CFG_FLAGS_OFFSET),
    ]);

    let mut not_mapped = Vec::with_capacity(3);

    all.does([Step::reads_32_bits(SECOND, SIXTH, ADDR_IP6_OFFSET)]);
    not_mapped.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));
    all.does([Step::reads_32_bits(SECOND, SIXTH, ADDR_IP6_OFFSET + 4)]);
    not_mapped.push(all.jumps(Step::goes_on_later_unless_it_is(SECOND, 0)));
    all.does([
        Step::reads_32_bits(SECOND, SIXTH, ADDR_IP6_OFFSET + 8),
        Step::sets_32(THIRD, ipv4_mapped_word2()),
    ]);
    not_mapped.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));

    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_HAS_TARGET_V4 as i32),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(SECOND, 0)));

    all.does([
        Step::reads_32_bits(SECOND, SIXTH, ADDR_IP6_OFFSET + 12),
        Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V4_OFFSET),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));

    all.does([
        Step::copies(FIRST, SIXTH),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, COOKIE_AT, RESULT),
    ]);
    all.loads_map(FIRST, PEERS4_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(COOKIE_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    all.does([
        Step::reads_32_bits(SECOND, RESULT, 0),
        Step::writes_32_bits(SIXTH, ADDR_IP6_OFFSET + 12, SECOND),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later()));

    for jump in &not_mapped {
        all.lands(jump);
    }

    all.does([
        Step::copies(SECOND, NINTH),
        Step::masks(SECOND, FLAG_HAS_TARGET_V6 as i32),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(SECOND, 0)));

    for word in 0..4_i16 {
        all.does([
            Step::reads_32_bits(SECOND, SIXTH, ADDR_IP6_OFFSET + word * 4),
            Step::reads_32_bits(THIRD, SEVENTH, CFG_TARGET_V6_OFFSET + word * 4),
        ]);
        to_allow.push(all.jumps(Step::goes_on_later_unless_same(SECOND, THIRD)));
    }

    all.does([
        Step::copies(FIRST, SIXTH),
        Step::calls(Helper::TellsTheSocket),
        Step::writes(STACK, COOKIE_AT, RESULT),
    ]);
    all.loads_map(FIRST, PEERS6_MAP);
    all.does([
        Step::copies(SECOND, STACK),
        Step::adds(SECOND, i32::from(COOKIE_AT)),
        Step::calls(Helper::LooksUp),
    ]);
    to_allow.push(all.jumps(Step::goes_on_later_if_it_is(RESULT, 0)));

    for word in 0..4_i16 {
        all.does([
            Step::reads_32_bits(SECOND, RESULT, word * 4),
            Step::writes_32_bits(SIXTH, ADDR_IP6_OFFSET + word * 4, SECOND),
        ]);
    }

    for jump in &to_allow {
        all.lands(jump);
    }

    all.does([Step::sets(RESULT, ALLOW), Step::ends()]);
    all
}

fn dns_port_be() -> i32 {
    i32::from(u16::from_ne_bytes(DNS_PORT.to_be_bytes()))
}

fn ipv4_first_octet_mask() -> u32 {
    u32::from_ne_bytes([0xff, 0, 0, 0])
}

fn ipv4_loopback_net() -> u32 {
    u32::from_ne_bytes([127, 0, 0, 0])
}

fn ipv4_mapped_word2() -> u32 {
    u32::from_ne_bytes([0, 0, 0xff, 0xff])
}

fn put_u32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_ne_bytes());
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        net::{Ipv4Addr, Ipv6Addr},
    };

    use object::Object;

    use super::{
        ADDR_IP4_OFFSET, ADDR_IP6_OFFSET, ADDR_PORT_OFFSET, ALLOW, BYPASS_MARK, CFG_FLAGS_OFFSET,
        CFG_MARK_OFFSET, CFG_MATCH_V4_COUNT_OFFSET, CFG_MATCH_V4_OFFSET, CFG_MATCH_V6_COUNT_OFFSET,
        CFG_MATCH_V6_OFFSET, CFG_TARGET_V4_OFFSET, CFG_TARGET_V6_OFFSET, CONFIG_MAP, CONFIG_SIZE,
        DENY, DNS_PORT, FLAG_BLOCK_LOOPBACK_DNS_V4, FLAG_BLOCK_LOOPBACK_DNS_V6, FLAG_HAS_TARGET_V4,
        FLAG_HAS_TARGET_V6, FLAG_REWRITE_ALL_DNS, Flags, PEERS4_MAP, PEERS6_MAP, SOCK_MARK_OFFSET,
        SteeringConfig, TUNNEL_APP_MARK, object_that_steers, redirect_v4_program,
        redirect_v6_program, restore_v4_program, restore_v6_program, sock_create_program,
    };
    use crate::asm::{Helper, Step, Written};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Value {
        Uninitialized,
        Scalar(u64),
        Ctx,
        Stack(i32),
        MapPtr(&'static str),
        MapEntry(&'static str, u64),
    }

    struct BpfEnv {
        config: [u8; CONFIG_SIZE],
        peers4: HashMap<u64, [u8; 4]>,
        peers6: HashMap<u64, [u8; 16]>,
        cookie: u64,
    }

    fn run_bpf(
        written: &Written,
        ctx: &mut [u8],
        env: &mut BpfEnv,
        allowed_ctx_writes: &[i16],
    ) -> u64 {
        let map_at: HashMap<usize, &'static str> = written.map_refs.iter().copied().collect();
        let mut regs = [Value::Uninitialized; 11];
        let mut stack = [0_u8; 512];
        let mut stack_init = [false; 512];

        regs[1] = Value::Ctx;
        regs[10] = Value::Stack(512);

        let mut pc = 0_usize;
        let mut steps_run = 0_usize;

        while pc < written.steps.len() {
            steps_run += 1;

            assert!(steps_run <= 4096, "program did not terminate");

            let step = written.steps[pc];
            let dst = usize::from(step.to);
            let src = usize::from(step.from);

            match step.code {
                0x18 => {
                    let map = map_at[&pc];

                    regs[dst] = Value::MapPtr(map);
                    pc += 2;
                    continue;
                }

                0xb7 => regs[dst] = Value::Scalar(i64::from(step.number).cast_unsigned()),

                0xb4 => regs[dst] = Value::Scalar(u64::from(step.number.cast_unsigned())),

                0xbf => {
                    assert_ne!(
                        regs[src],
                        Value::Uninitialized,
                        "uninitialized r{src} at {pc}"
                    );

                    regs[dst] = regs[src];
                }

                0x07 => match regs[dst] {
                    Value::Stack(off) => regs[dst] = Value::Stack(off + step.number),

                    Value::Scalar(v) => {
                        regs[dst] =
                            Value::Scalar(v.wrapping_add(i64::from(step.number).cast_unsigned()));
                    }

                    other => panic!("unexpected add target {other:?} at {pc}"),
                },

                0x57 => match regs[dst] {
                    Value::Scalar(v) => {
                        regs[dst] = Value::Scalar(v & i64::from(step.number).cast_unsigned());
                    }

                    other => panic!("unexpected mask target {other:?} at {pc}"),
                },

                0x5f => match (regs[dst], regs[src]) {
                    (Value::Scalar(left), Value::Scalar(right)) => {
                        regs[dst] = Value::Scalar(left & right);
                    }

                    (left, right) => panic!("unexpected mask_reg {left:?} & {right:?} at {pc}"),
                },

                0x61 => {
                    let val = match regs[src] {
                        Value::Ctx => {
                            let at = usize::try_from(step.offset).unwrap();

                            u32::from_ne_bytes(ctx[at..at + 4].try_into().unwrap())
                        }

                        Value::Stack(base) => {
                            let at = usize::try_from(base + i32::from(step.offset)).unwrap();

                            assert!(stack_init[at..at + 4].iter().all(|init| *init));
                            u32::from_ne_bytes(stack[at..at + 4].try_into().unwrap())
                        }

                        Value::MapEntry(name, key) => {
                            let at = usize::try_from(step.offset).unwrap();
                            let bytes: &[u8] = match name {
                                CONFIG_MAP => &env.config,
                                PEERS4_MAP => &env.peers4[&key],
                                PEERS6_MAP => &env.peers6[&key],
                                _ => panic!("unknown map {name}"),
                            };

                            u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
                        }

                        other => panic!("invalid ldxw base {other:?} at {pc}"),
                    };

                    regs[dst] = Value::Scalar(u64::from(val));
                }

                0x62 => {
                    let Value::Stack(base) = regs[dst] else {
                        panic!("unexpected stw base {:?} at {pc}", regs[dst]);
                    };
                    let at = usize::try_from(base + i32::from(step.offset)).unwrap();

                    stack[at..at + 4].copy_from_slice(&step.number.to_ne_bytes());
                    stack_init[at..at + 4].fill(true);
                }

                0x63 => {
                    let Value::Scalar(val) = regs[src] else {
                        panic!("unexpected stxw value {:?} at {pc}", regs[src]);
                    };
                    let raw = (val as u32).to_ne_bytes();

                    match regs[dst] {
                        Value::Ctx => {
                            assert!(
                                allowed_ctx_writes.contains(&step.offset),
                                "disallowed ctx write at offset {}",
                                step.offset
                            );

                            let at = usize::try_from(step.offset).unwrap();

                            ctx[at..at + 4].copy_from_slice(&raw);
                        }

                        Value::Stack(base) => {
                            let at = usize::try_from(base + i32::from(step.offset)).unwrap();

                            stack[at..at + 4].copy_from_slice(&raw);
                            stack_init[at..at + 4].fill(true);
                        }

                        other => panic!("unexpected stxw base {other:?} at {pc}"),
                    }
                }

                0x7b => {
                    let Value::Scalar(val) = regs[src] else {
                        panic!("unexpected stxdw value {:?} at {pc}", regs[src]);
                    };
                    let Value::Stack(base) = regs[dst] else {
                        panic!("unexpected stxdw base {:?} at {pc}", regs[dst]);
                    };
                    let at = usize::try_from(base + i32::from(step.offset)).unwrap();

                    assert_eq!(at % 8, 0, "unaligned 64-bit stack write at {at}");

                    stack[at..at + 8].copy_from_slice(&val.to_ne_bytes());
                    stack_init[at..at + 8].fill(true);
                }

                0x85 => {
                    let result = if step.number == Helper::LooksUp as i32 {
                        let Value::MapPtr(map) = regs[1] else {
                            panic!("lookup r1 not map at {pc}");
                        };
                        let Value::Stack(key_at) = regs[2] else {
                            panic!("lookup r2 not stack at {pc}");
                        };
                        let key_at = usize::try_from(key_at).unwrap();

                        match map {
                            CONFIG_MAP => {
                                assert!(stack_init[key_at..key_at + 4].iter().all(|b| *b));

                                let key = u32::from_ne_bytes(
                                    stack[key_at..key_at + 4].try_into().unwrap(),
                                );

                                if key == 0 {
                                    Value::MapEntry(CONFIG_MAP, 0)
                                } else {
                                    Value::Scalar(0)
                                }
                            }

                            PEERS4_MAP => {
                                assert!(stack_init[key_at..key_at + 8].iter().all(|b| *b));

                                let key = u64::from_ne_bytes(
                                    stack[key_at..key_at + 8].try_into().unwrap(),
                                );

                                if env.peers4.contains_key(&key) {
                                    Value::MapEntry(PEERS4_MAP, key)
                                } else {
                                    Value::Scalar(0)
                                }
                            }

                            PEERS6_MAP => {
                                assert!(stack_init[key_at..key_at + 8].iter().all(|b| *b));

                                let key = u64::from_ne_bytes(
                                    stack[key_at..key_at + 8].try_into().unwrap(),
                                );

                                if env.peers6.contains_key(&key) {
                                    Value::MapEntry(PEERS6_MAP, key)
                                } else {
                                    Value::Scalar(0)
                                }
                            }

                            _ => panic!("unknown map {map}"),
                        }
                    } else if step.number == Helper::PutsIn as i32 {
                        let Value::MapPtr(map) = regs[1] else {
                            panic!("update r1 not map at {pc}");
                        };
                        let Value::Stack(key_at) = regs[2] else {
                            panic!("update r2 not stack at {pc}");
                        };
                        let Value::Stack(val_at) = regs[3] else {
                            panic!("update r3 not stack at {pc}");
                        };
                        let Value::Scalar(0) = regs[4] else {
                            panic!("update r4 not 0 at {pc}");
                        };
                        let key_at = usize::try_from(key_at).unwrap();
                        let val_at = usize::try_from(val_at).unwrap();

                        assert!(stack_init[key_at..key_at + 8].iter().all(|b| *b));

                        let key = u64::from_ne_bytes(stack[key_at..key_at + 8].try_into().unwrap());

                        match map {
                            PEERS4_MAP => {
                                assert!(stack_init[val_at..val_at + 4].iter().all(|b| *b));

                                env.peers4
                                    .insert(key, stack[val_at..val_at + 4].try_into().unwrap());
                            }

                            PEERS6_MAP => {
                                assert!(stack_init[val_at..val_at + 16].iter().all(|b| *b));

                                env.peers6
                                    .insert(key, stack[val_at..val_at + 16].try_into().unwrap());
                            }

                            _ => panic!("unexpected update map {map}"),
                        }

                        Value::Scalar(0)
                    } else if step.number == Helper::TellsTheSocket as i32 {
                        assert_eq!(regs[1], Value::Ctx, "cookie helper r1 must be ctx");
                        Value::Scalar(env.cookie)
                    } else {
                        panic!("unexpected helper {} at {pc}", step.number);
                    };

                    regs[0] = result;

                    for reg in &mut regs[1..=5] {
                        *reg = Value::Uninitialized;
                    }
                }

                0x05 => {
                    pc = pc + 1 + usize::try_from(step.offset).unwrap();
                    continue;
                }

                0x15 | 0x55 | 0xb5 => {
                    let imm = i64::from(step.number).cast_unsigned();
                    let take = match regs[dst] {
                        Value::Scalar(v) => match step.code {
                            0x15 => v == imm,
                            0x55 => v != imm,
                            0xb5 => v <= imm,
                            _ => unreachable!(),
                        },
                        Value::MapEntry(..) if imm == 0 => match step.code {
                            0x15 => false,
                            0x55 => true,
                            _ => panic!("ordered compare on pointer at {pc}"),
                        },
                        other => panic!("unexpected branch reg {other:?} at {pc}"),
                    };

                    if take {
                        pc = pc + 1 + usize::try_from(step.offset).unwrap();
                        continue;
                    }
                }

                0x1d | 0x5d => {
                    let (Value::Scalar(left), Value::Scalar(right)) = (regs[dst], regs[src]) else {
                        panic!(
                            "unexpected reg compare {:?} vs {:?} at {pc}",
                            regs[dst], regs[src]
                        );
                    };

                    let take = if step.code == 0x1d {
                        left == right
                    } else {
                        left != right
                    };

                    if take {
                        pc = pc + 1 + usize::try_from(step.offset).unwrap();
                        continue;
                    }
                }

                0x95 => {
                    let Value::Scalar(code) = regs[0] else {
                        panic!("exit r0 not scalar");
                    };

                    return code;
                }

                other => panic!("unhandled opcode {other:#x} at {pc}"),
            }

            pc += 1;
        }

        panic!("program fell off end without exit");
    }

    fn sock_addr_v4(ip: Ipv4Addr, port: u16) -> [u8; 64] {
        let mut ctx = [0_u8; 64];

        ctx[ADDR_IP4_OFFSET as usize..ADDR_IP4_OFFSET as usize + 4].copy_from_slice(&ip.octets());
        ctx[ADDR_PORT_OFFSET as usize..ADDR_PORT_OFFSET as usize + 2]
            .copy_from_slice(&port.to_be_bytes());
        ctx
    }

    fn read_v4(ctx: &[u8]) -> Ipv4Addr {
        let octets: [u8; 4] = ctx[ADDR_IP4_OFFSET as usize..ADDR_IP4_OFFSET as usize + 4]
            .try_into()
            .unwrap();

        Ipv4Addr::from(octets)
    }

    fn sock_addr_v6(ip: Ipv6Addr, port: u16) -> [u8; 64] {
        let mut ctx = [0_u8; 64];

        ctx[ADDR_IP6_OFFSET as usize..ADDR_IP6_OFFSET as usize + 16].copy_from_slice(&ip.octets());
        ctx[ADDR_PORT_OFFSET as usize..ADDR_PORT_OFFSET as usize + 2]
            .copy_from_slice(&port.to_be_bytes());
        ctx
    }

    fn read_v6(ctx: &[u8]) -> Ipv6Addr {
        let octets: [u8; 16] = ctx[ADDR_IP6_OFFSET as usize..ADDR_IP6_OFFSET as usize + 16]
            .try_into()
            .unwrap();

        Ipv6Addr::from(octets)
    }

    fn every_jump_is_forward_and_in_bounds(written: &Written) {
        assert_eq!(written.steps.last(), Some(&Step::ends()));

        for (at, step) in written.steps.iter().enumerate() {
            if matches!(step.code, 0x05 | 0x15 | 0x55 | 0x1d | 0x5d | 0xb5) {
                assert!(step.offset >= 0, "backward jump at {at}: {step:?}");

                let target = at + 1 + usize::try_from(step.offset).unwrap();

                assert!(
                    target < written.steps.len(),
                    "jump out of bounds at {at} -> {target} (len {})",
                    written.steps.len()
                );
            }
        }
    }

    #[test]
    fn every_steering_program_only_jumps_forward_and_lands_within_itself() {
        for written in [
            sock_create_program(),
            redirect_v4_program(),
            restore_v4_program(),
            redirect_v6_program(),
            restore_v6_program(),
        ] {
            every_jump_is_forward_and_in_bounds(&written);
        }
    }

    #[test]
    fn the_steering_object_is_a_valid_bpf_elf_with_all_programs_and_maps() {
        const MACHINE_AT: usize = 18;
        const BPF: u16 = 247;

        let object = object_that_steers().unwrap();

        assert!(object.starts_with(b"\x7fELF"));
        assert_eq!(object[MACHINE_AT..MACHINE_AT + 2], BPF.to_ne_bytes());

        let parsed = object::File::parse(&*object).unwrap();

        for section in [
            "license",
            "maps",
            "cgroup/sock_create",
            "cgroup/connect4",
            "cgroup/connect6",
            "cgroup/sendmsg4",
            "cgroup/sendmsg6",
            "cgroup/recvmsg4",
            "cgroup/recvmsg6",
            "cgroup/getpeername4",
            "cgroup/getpeername6",
        ] {
            assert!(
                parsed.section_by_name(section).is_some(),
                "missing section {section}"
            );
        }
    }

    #[test]
    fn sock_create_marks_new_sockets_and_skips_when_mark_is_zero() {
        let prog = sock_create_program();
        let mut env = BpfEnv {
            config: SteeringConfig {
                mark: TUNNEL_APP_MARK,
                ..SteeringConfig::default()
            }
            .encoded(),
            peers4: HashMap::new(),
            peers6: HashMap::new(),
            cookie: 1,
        };
        let mut sock = [0_u8; 64];

        assert_eq!(
            run_bpf(&prog, &mut sock, &mut env, &[SOCK_MARK_OFFSET]),
            ALLOW as u64
        );
        assert_eq!(
            u32::from_ne_bytes(
                sock[SOCK_MARK_OFFSET as usize..SOCK_MARK_OFFSET as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            TUNNEL_APP_MARK
        );

        env.config = SteeringConfig::default().encoded();

        let mut zero_sock = [0_u8; 64];

        assert_eq!(
            run_bpf(&prog, &mut zero_sock, &mut env, &[SOCK_MARK_OFFSET]),
            ALLOW as u64
        );
        assert_eq!(
            u32::from_ne_bytes(
                zero_sock[SOCK_MARK_OFFSET as usize..SOCK_MARK_OFFSET as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            0
        );
    }

    #[test]
    fn v4_dns_redirect_and_restore_handle_only_except_high_bit_ips_and_fail_closed_stub() {
        let redirect = redirect_v4_program();
        let restore = restore_v4_program();
        let mut env = BpfEnv {
            config: SteeringConfig {
                mark: TUNNEL_APP_MARK,
                flags: Flags {
                    rewrite_all_dns: true,
                    block_loopback_dns_v4: false,
                    block_loopback_dns_v6: true,
                },
                target_v4: Some(Ipv4Addr::new(10, 8, 0, 1)),
                target_v6: None,
                match_v4: Vec::new(),
                match_v6: Vec::new(),
            }
            .encoded(),
            peers4: HashMap::new(),
            peers6: HashMap::new(),
            cookie: 42,
        };

        let mut https = sock_addr_v4(Ipv4Addr::new(198, 51, 100, 9), 443);

        assert_eq!(
            run_bpf(&redirect, &mut https, &mut env, &[ADDR_IP4_OFFSET]),
            ALLOW as u64
        );
        assert_eq!(read_v4(&https), Ipv4Addr::new(198, 51, 100, 9));

        for original in [
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(127, 0, 0, 53),
            Ipv4Addr::new(127, 0, 0, 54),
            Ipv4Addr::new(127, 1, 2, 3),
            Ipv4Addr::new(192, 168, 77, 1),
            Ipv4Addr::new(203, 0, 113, 200),
        ] {
            env.cookie += 1;

            let mut ctx = sock_addr_v4(original, DNS_PORT);

            assert_eq!(
                run_bpf(&redirect, &mut ctx, &mut env, &[ADDR_IP4_OFFSET]),
                ALLOW as u64
            );
            assert_eq!(read_v4(&ctx), Ipv4Addr::new(10, 8, 0, 1));
            assert_eq!(
                run_bpf(&restore, &mut ctx, &mut env, &[ADDR_IP4_OFFSET]),
                ALLOW as u64
            );
            assert_eq!(read_v4(&ctx), original);
        }

        let mut other_dns = sock_addr_v4(Ipv4Addr::new(8, 8, 8, 8), DNS_PORT);

        assert_eq!(
            run_bpf(&restore, &mut other_dns, &mut env, &[ADDR_IP4_OFFSET]),
            ALLOW as u64
        );
        assert_eq!(read_v4(&other_dns), Ipv4Addr::new(8, 8, 8, 8));

        env.config = SteeringConfig {
            mark: BYPASS_MARK,
            flags: Flags {
                rewrite_all_dns: false,
                block_loopback_dns_v4: false,
                block_loopback_dns_v6: false,
            },
            target_v4: Some(Ipv4Addr::new(192, 168, 77, 1)),
            target_v6: None,
            match_v4: vec![Ipv4Addr::new(10, 8, 0, 1), Ipv4Addr::new(198, 51, 100, 200)],
            match_v6: Vec::new(),
        }
        .encoded();

        for loopback in [
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(127, 0, 0, 53),
            Ipv4Addr::new(127, 255, 0, 1),
        ] {
            env.cookie += 1;

            let mut ctx = sock_addr_v4(loopback, DNS_PORT);

            assert_eq!(
                run_bpf(&redirect, &mut ctx, &mut env, &[ADDR_IP4_OFFSET]),
                ALLOW as u64
            );
            assert_eq!(read_v4(&ctx), Ipv4Addr::new(192, 168, 77, 1));
        }

        let mut matched_high_bit = sock_addr_v4(Ipv4Addr::new(198, 51, 100, 200), DNS_PORT);

        assert_eq!(
            run_bpf(
                &redirect,
                &mut matched_high_bit,
                &mut env,
                &[ADDR_IP4_OFFSET]
            ),
            ALLOW as u64
        );
        assert_eq!(read_v4(&matched_high_bit), Ipv4Addr::new(192, 168, 77, 1));

        let mut untouched = sock_addr_v4(Ipv4Addr::new(1, 1, 1, 1), DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut untouched, &mut env, &[ADDR_IP4_OFFSET]),
            ALLOW as u64
        );
        assert_eq!(read_v4(&untouched), Ipv4Addr::new(1, 1, 1, 1));

        env.config = SteeringConfig {
            mark: TUNNEL_APP_MARK,
            flags: Flags {
                rewrite_all_dns: true,
                block_loopback_dns_v4: true,
                block_loopback_dns_v6: false,
            },
            target_v4: None,
            target_v6: Some("fd08::1".parse().unwrap()),
            match_v4: Vec::new(),
            match_v6: Vec::new(),
        }
        .encoded();

        for loopback in [
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(127, 0, 0, 53),
            Ipv4Addr::new(127, 0, 0, 54),
            Ipv4Addr::new(127, 42, 0, 9),
        ] {
            let mut ctx = sock_addr_v4(loopback, DNS_PORT);

            assert_eq!(
                run_bpf(&redirect, &mut ctx, &mut env, &[ADDR_IP4_OFFSET]),
                DENY as u64
            );
        }
    }

    #[test]
    fn v6_dns_redirect_and_restore_handle_only_except_mapped_v4_and_per_family_loopback() {
        let redirect = redirect_v6_program();
        let restore = restore_v6_program();
        let v6_writes = [
            ADDR_IP6_OFFSET,
            ADDR_IP6_OFFSET + 4,
            ADDR_IP6_OFFSET + 8,
            ADDR_IP6_OFFSET + 12,
        ];
        let tun_dns_v4 = Ipv4Addr::new(10, 8, 0, 1);
        let lan_dns_v4 = Ipv4Addr::new(192, 168, 77, 1);
        let tun_dns: Ipv6Addr = "fd08::1".parse().unwrap();
        let lan_dns: Ipv6Addr = "2001:db8:77::1".parse().unwrap();

        let mut env = BpfEnv {
            config: SteeringConfig {
                mark: TUNNEL_APP_MARK,
                flags: Flags {
                    rewrite_all_dns: true,
                    block_loopback_dns_v4: false,
                    block_loopback_dns_v6: false,
                },
                target_v4: Some(tun_dns_v4),
                target_v6: Some(tun_dns),
                match_v4: Vec::new(),
                match_v6: Vec::new(),
            }
            .encoded(),
            peers4: HashMap::new(),
            peers6: HashMap::new(),
            cookie: 99,
        };

        let mut ctx = sock_addr_v6(lan_dns, DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut ctx, &mut env, &v6_writes),
            ALLOW as u64
        );
        assert_eq!(read_v6(&ctx), tun_dns);
        assert_eq!(
            run_bpf(&restore, &mut ctx, &mut env, &v6_writes),
            ALLOW as u64
        );
        assert_eq!(read_v6(&ctx), lan_dns);

        for mapped_orig in [
            Ipv4Addr::new(127, 0, 0, 1).to_ipv6_mapped(),
            Ipv4Addr::new(127, 0, 0, 53).to_ipv6_mapped(),
            lan_dns_v4.to_ipv6_mapped(),
        ] {
            env.cookie += 1;

            let mut mapped_ctx = sock_addr_v6(mapped_orig, DNS_PORT);

            assert_eq!(
                run_bpf(&redirect, &mut mapped_ctx, &mut env, &v6_writes),
                ALLOW as u64
            );
            assert_eq!(read_v6(&mapped_ctx), tun_dns_v4.to_ipv6_mapped());
            assert_eq!(
                run_bpf(&restore, &mut mapped_ctx, &mut env, &v6_writes),
                ALLOW as u64
            );
            assert_eq!(read_v6(&mapped_ctx), mapped_orig);
        }

        let mut other = sock_addr_v6("2606:4700:4700::1111".parse().unwrap(), DNS_PORT);

        assert_eq!(
            run_bpf(&restore, &mut other, &mut env, &v6_writes),
            ALLOW as u64
        );
        assert_eq!(
            read_v6(&other),
            "2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap()
        );

        env.config = SteeringConfig {
            mark: BYPASS_MARK,
            flags: Flags {
                rewrite_all_dns: false,
                block_loopback_dns_v4: false,
                block_loopback_dns_v6: false,
            },
            target_v4: Some(lan_dns_v4),
            target_v6: Some(lan_dns),
            match_v4: vec![tun_dns_v4],
            match_v6: vec![tun_dns],
        }
        .encoded();

        for orig in [tun_dns, Ipv6Addr::LOCALHOST] {
            env.cookie += 1;

            let mut matched = sock_addr_v6(orig, DNS_PORT);

            assert_eq!(
                run_bpf(&redirect, &mut matched, &mut env, &v6_writes),
                ALLOW as u64
            );
            assert_eq!(read_v6(&matched), lan_dns);
            assert_eq!(
                run_bpf(&restore, &mut matched, &mut env, &v6_writes),
                ALLOW as u64
            );
            assert_eq!(read_v6(&matched), orig);
        }

        for orig_v4 in [
            Ipv4Addr::new(127, 0, 0, 1),
            Ipv4Addr::new(127, 0, 0, 53),
            tun_dns_v4,
        ] {
            env.cookie += 1;

            let mapped_orig = orig_v4.to_ipv6_mapped();
            let mut matched = sock_addr_v6(mapped_orig, DNS_PORT);

            assert_eq!(
                run_bpf(&redirect, &mut matched, &mut env, &v6_writes),
                ALLOW as u64
            );
            assert_eq!(read_v6(&matched), lan_dns_v4.to_ipv6_mapped());
            assert_eq!(
                run_bpf(&restore, &mut matched, &mut env, &v6_writes),
                ALLOW as u64
            );
            assert_eq!(read_v6(&matched), mapped_orig);
        }

        let mut unmatched_mapped =
            sock_addr_v6(Ipv4Addr::new(1, 1, 1, 1).to_ipv6_mapped(), DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut unmatched_mapped, &mut env, &v6_writes),
            ALLOW as u64
        );
        assert_eq!(
            read_v6(&unmatched_mapped),
            Ipv4Addr::new(1, 1, 1, 1).to_ipv6_mapped()
        );

        let mut unmatched = sock_addr_v6("2606:4700:4700::1111".parse().unwrap(), DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut unmatched, &mut env, &v6_writes),
            ALLOW as u64
        );
        assert_eq!(
            read_v6(&unmatched),
            "2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap()
        );

        env.config = SteeringConfig {
            mark: TUNNEL_APP_MARK,
            flags: Flags {
                rewrite_all_dns: true,
                block_loopback_dns_v4: false,
                block_loopback_dns_v6: true,
            },
            target_v4: Some(tun_dns_v4),
            target_v6: None,
            match_v4: Vec::new(),
            match_v6: Vec::new(),
        }
        .encoded();

        let mut loopback_v6 = sock_addr_v6(Ipv6Addr::LOCALHOST, DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut loopback_v6, &mut env, &v6_writes),
            DENY as u64
        );

        let mut mapped_stub_when_v4_present =
            sock_addr_v6(Ipv4Addr::new(127, 0, 0, 53).to_ipv6_mapped(), DNS_PORT);

        assert_eq!(
            run_bpf(
                &redirect,
                &mut mapped_stub_when_v4_present,
                &mut env,
                &v6_writes
            ),
            ALLOW as u64
        );
        assert_eq!(
            read_v6(&mapped_stub_when_v4_present),
            tun_dns_v4.to_ipv6_mapped()
        );

        env.config = SteeringConfig {
            mark: TUNNEL_APP_MARK,
            flags: Flags {
                rewrite_all_dns: true,
                block_loopback_dns_v4: true,
                block_loopback_dns_v6: false,
            },
            target_v4: None,
            target_v6: Some(tun_dns),
            match_v4: Vec::new(),
            match_v6: Vec::new(),
        }
        .encoded();

        let mut mapped_loopback_denied =
            sock_addr_v6(Ipv4Addr::new(127, 0, 0, 1).to_ipv6_mapped(), DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut mapped_loopback_denied, &mut env, &v6_writes),
            DENY as u64
        );

        let mut v6_loopback_rewritten = sock_addr_v6(Ipv6Addr::LOCALHOST, DNS_PORT);

        assert_eq!(
            run_bpf(&redirect, &mut v6_loopback_rewritten, &mut env, &v6_writes),
            ALLOW as u64
        );
        assert_eq!(read_v6(&v6_loopback_rewritten), tun_dns);
    }

    #[test]
    fn steering_config_encodes_marks_flags_and_network_order_addresses() {
        let config = SteeringConfig {
            mark: BYPASS_MARK,
            flags: Flags {
                rewrite_all_dns: true,
                block_loopback_dns_v4: true,
                block_loopback_dns_v6: true,
            },
            target_v4: Some(Ipv4Addr::new(10, 8, 0, 1)),
            target_v6: Some("fd08::1".parse::<Ipv6Addr>().unwrap()),
            match_v4: vec![Ipv4Addr::new(192, 168, 77, 1)],
            match_v6: vec!["2001:db8:77::1".parse::<Ipv6Addr>().unwrap()],
        };
        let raw = config.encoded();

        assert_eq!(
            u32::from_ne_bytes(
                raw[CFG_MARK_OFFSET as usize..CFG_MARK_OFFSET as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            BYPASS_MARK
        );
        assert_eq!(
            u32::from_ne_bytes(
                raw[CFG_FLAGS_OFFSET as usize..CFG_FLAGS_OFFSET as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            FLAG_REWRITE_ALL_DNS
                | FLAG_HAS_TARGET_V4
                | FLAG_HAS_TARGET_V6
                | FLAG_BLOCK_LOOPBACK_DNS_V4
                | FLAG_BLOCK_LOOPBACK_DNS_V6
        );
        assert_eq!(
            &raw[CFG_TARGET_V4_OFFSET as usize..CFG_TARGET_V4_OFFSET as usize + 4],
            &[10, 8, 0, 1]
        );
        assert_eq!(
            &raw[CFG_TARGET_V6_OFFSET as usize..CFG_TARGET_V6_OFFSET as usize + 16],
            &"fd08::1".parse::<Ipv6Addr>().unwrap().octets()
        );
        assert_eq!(
            u32::from_ne_bytes(
                raw[CFG_MATCH_V4_COUNT_OFFSET as usize..CFG_MATCH_V4_COUNT_OFFSET as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            1
        );
        assert_eq!(
            &raw[CFG_MATCH_V4_OFFSET as usize..CFG_MATCH_V4_OFFSET as usize + 4],
            &[192, 168, 77, 1]
        );
        assert_eq!(
            u32::from_ne_bytes(
                raw[CFG_MATCH_V6_COUNT_OFFSET as usize..CFG_MATCH_V6_COUNT_OFFSET as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            1
        );
        assert_eq!(
            &raw[CFG_MATCH_V6_OFFSET as usize..CFG_MATCH_V6_OFFSET as usize + 16],
            &"2001:db8:77::1".parse::<Ipv6Addr>().unwrap().octets()
        );
    }
}
