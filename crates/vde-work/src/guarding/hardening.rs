use serde::{Deserialize, Serialize};

const IPV4: &str = "net/ipv4/conf";
const IPV6: &str = "net/ipv6/conf";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Hardening {
    Tracing,
    UserNamespaces,
    Performance,
    Bpf,
    CoreDumps,
    KernelAddresses,
    KernelMessages,
    Kexec,
    SysRq,
    Links,
    SharedFiles,
    Redirects,
    SourceRoutes,
    ReversePath,
    SynCookies,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Joined {
    Most,
    Least,
    ByItself,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Key {
    One(&'static str),
    EachInterface {
        folder: &'static str,
        name: &'static str,
        joined: Joined,
    },
}

impl Key {
    pub(super) fn patterns(self) -> Vec<String> {
        match self {
            Self::One(path) => vec![path.to_owned()],

            Self::EachInterface { folder, name, .. } => ["all", "default", "*"]
                .map(|interface| format!("{folder}/{interface}/{name}"))
                .into(),
        }
    }
}

impl Hardening {
    pub const ALL: [Self; 15] = [
        Self::Tracing,
        Self::UserNamespaces,
        Self::Performance,
        Self::Bpf,
        Self::CoreDumps,
        Self::KernelAddresses,
        Self::KernelMessages,
        Self::Kexec,
        Self::SysRq,
        Self::Links,
        Self::SharedFiles,
        Self::Redirects,
        Self::SourceRoutes,
        Self::ReversePath,
        Self::SynCookies,
    ];

    pub const fn values_from_the_weakest(self) -> &'static [i64] {
        match self {
            Self::Tracing | Self::KernelAddresses | Self::SharedFiles => &[0, 1, 2],
            Self::Performance => &[1, 2, 3],
            Self::Bpf => &[0, 2],
            Self::CoreDumps => &[2, 0],
            Self::SysRq => &[1, 16, 0],
            Self::ReversePath => &[0, 2, 1],
            Self::KernelMessages | Self::Kexec | Self::Links | Self::SynCookies => &[0, 1],
            Self::UserNamespaces | Self::Redirects | Self::SourceRoutes => &[1, 0],
        }
    }

    pub const fn holds_until_a_restart(self, value: i64) -> bool {
        matches!(
            (self, value),
            (Self::Tracing, 3) | (Self::Bpf | Self::Kexec, 1)
        )
    }

    pub(super) const fn keys(self) -> &'static [Key] {
        match self {
            Self::Tracing => &[Key::One("kernel/yama/ptrace_scope")],
            Self::UserNamespaces => &[Key::One("kernel/unprivileged_userns_clone")],
            Self::Performance => &[Key::One("kernel/perf_event_paranoid")],
            Self::Bpf => &[Key::One("kernel/unprivileged_bpf_disabled")],
            Self::CoreDumps => &[Key::One("fs/suid_dumpable")],
            Self::KernelAddresses => &[Key::One("kernel/kptr_restrict")],
            Self::KernelMessages => &[Key::One("kernel/dmesg_restrict")],
            Self::Kexec => &[Key::One("kernel/kexec_load_disabled")],
            Self::SysRq => &[Key::One("kernel/sysrq")],

            Self::Links => &[
                Key::One("fs/protected_hardlinks"),
                Key::One("fs/protected_symlinks"),
            ],

            Self::SharedFiles => &[
                Key::One("fs/protected_fifos"),
                Key::One("fs/protected_regular"),
            ],

            Self::Redirects => &[
                Key::EachInterface {
                    folder: IPV4,
                    name: "accept_redirects",
                    joined: Joined::Most,
                },
                Key::EachInterface {
                    folder: IPV4,
                    name: "send_redirects",
                    joined: Joined::Most,
                },
                Key::EachInterface {
                    folder: IPV6,
                    name: "accept_redirects",
                    joined: Joined::ByItself,
                },
            ],

            Self::SourceRoutes => &[
                Key::EachInterface {
                    folder: IPV4,
                    name: "accept_source_route",
                    joined: Joined::Least,
                },
                Key::EachInterface {
                    folder: IPV6,
                    name: "accept_source_route",
                    joined: Joined::Least,
                },
            ],

            Self::ReversePath => &[Key::EachInterface {
                folder: IPV4,
                name: "rp_filter",
                joined: Joined::Most,
            }],

            Self::SynCookies => &[Key::One("net/ipv4/tcp_syncookies")],
        }
    }

    pub(super) fn patterns(self) -> impl Iterator<Item = String> {
        self.keys().iter().flat_map(|key| key.patterns())
    }

    pub(super) fn strength_of(self, value: i64) -> Option<usize> {
        self.values_from_the_weakest()
            .iter()
            .position(|known| *known == value)
    }
}
