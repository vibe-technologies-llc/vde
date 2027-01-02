use vde_words::common;
use vde_work::{Hardening, Lockdown};

use crate::words;

pub fn name_and_about(hardening: Hardening) -> (&'static str, &'static str) {
    match hardening {
        Hardening::Tracing => (words::hardening_tracing(), words::hardening_tracing_about()),

        Hardening::UserNamespaces => (
            words::hardening_user_namespaces(),
            words::hardening_user_namespaces_about(),
        ),

        Hardening::Performance => (
            words::hardening_performance(),
            words::hardening_performance_about(),
        ),

        Hardening::Bpf => (words::hardening_bpf(), words::hardening_bpf_about()),

        Hardening::CoreDumps => (
            words::hardening_core_dumps(),
            words::hardening_core_dumps_about(),
        ),

        Hardening::KernelAddresses => (
            words::hardening_addresses(),
            words::hardening_addresses_about(),
        ),

        Hardening::KernelMessages => (
            words::hardening_messages(),
            words::hardening_messages_about(),
        ),

        Hardening::Kexec => (words::hardening_kexec(), words::hardening_kexec_about()),
        Hardening::SysRq => (words::hardening_sysrq(), words::hardening_sysrq_about()),
        Hardening::Links => (words::hardening_links(), words::hardening_links_about()),

        Hardening::SharedFiles => (
            words::hardening_shared_files(),
            words::hardening_shared_files_about(),
        ),

        Hardening::Redirects => (
            words::hardening_redirects(),
            words::hardening_redirects_about(),
        ),

        Hardening::SourceRoutes => (
            words::hardening_source_routes(),
            words::hardening_source_routes_about(),
        ),

        Hardening::ReversePath => (
            words::hardening_reverse_path(),
            words::hardening_reverse_path_about(),
        ),

        Hardening::SynCookies => (
            words::hardening_syn_cookies(),
            words::hardening_syn_cookies_about(),
        ),
    }
}

pub const fn is_on(hardening: Hardening, value: i64) -> Option<bool> {
    match hardening {
        Hardening::Bpf | Hardening::Kexec => Some(value == 0),

        Hardening::UserNamespaces
        | Hardening::Links
        | Hardening::Redirects
        | Hardening::SourceRoutes
        | Hardening::SynCookies => Some(value != 0),

        _ => None,
    }
}

pub fn value(hardening: Hardening, value: i64) -> String {
    let known = match (hardening, value) {
        (Hardening::Tracing, 0) => words::hardening_tracing_all(),
        (Hardening::Tracing, 1) => words::hardening_tracing_children(),
        (Hardening::Tracing, 3) => words::hardening_tracing_nobody(),

        (Hardening::Tracing | Hardening::CoreDumps, 2) | (Hardening::KernelMessages, 1) => {
            words::hardening_administrators_only()
        }

        (Hardening::Performance, ..=0) => words::hardening_performance_all(),
        (Hardening::Performance, 1) => words::hardening_performance_kernel(),
        (Hardening::Performance, 2) => words::hardening_performance_own(),
        (Hardening::Performance, _) => words::hardening_performance_none(),
        (Hardening::CoreDumps, 1) | (Hardening::KernelMessages, 0) => words::hardening_all_users(),
        (Hardening::KernelAddresses, 0) => words::hardening_addresses_visible(),
        (Hardening::KernelAddresses, 1) => words::hardening_addresses_hidden(),
        (Hardening::KernelAddresses, 2) => words::hardening_addresses_hidden_from_all(),
        (Hardening::SysRq, 16) => words::hardening_sysrq_sync(),
        (Hardening::SharedFiles, 2) | (Hardening::ReversePath, 1) => words::hardening_strict(),
        (Hardening::ReversePath, 2) => words::hardening_loose(),

        (Hardening::CoreDumps | Hardening::SysRq | Hardening::SharedFiles, 0)
        | (Hardening::ReversePath, 0) => common::off(),

        (Hardening::SysRq | Hardening::SharedFiles, 1) => common::on(),

        _ => match is_on(hardening, value) {
            Some(true) => common::on(),
            Some(false) => common::off(),
            None => return words::hardening_custom(value),
        },
    };

    known.to_owned()
}

pub const fn is_loose(hardening: Hardening, value: i64) -> bool {
    match hardening {
        Hardening::Tracing
        | Hardening::Bpf
        | Hardening::KernelAddresses
        | Hardening::KernelMessages
        | Hardening::Kexec
        | Hardening::Links
        | Hardening::SharedFiles => value == 0,

        Hardening::Performance => value <= 1,
        Hardening::CoreDumps | Hardening::SysRq => value == 1,

        Hardening::UserNamespaces
        | Hardening::Redirects
        | Hardening::SourceRoutes
        | Hardening::ReversePath
        | Hardening::SynCookies => false,
    }
}

pub fn lockdown(level: Lockdown) -> &'static str {
    match level {
        Lockdown::Off => common::off(),
        Lockdown::Integrity => words::hardening_lockdown_integrity(),
        Lockdown::Confidentiality => words::hardening_lockdown_confidentiality(),
    }
}

pub fn drivers(modules: &[String]) -> String {
    let mut names: Vec<&str> = Vec::new();

    for module in modules {
        let name = match module.as_str() {
            "vmmon" | "vmnet" => "VMware",
            "zfs" | "spl" => "ZFS",
            name if name.starts_with("nvidia") => "NVIDIA",
            name if name.starts_with("vbox") => "VirtualBox",
            name => name,
        };

        if !names.contains(&name) {
            names.push(name);
        }
    }

    names.join(", ")
}

pub fn security_module(name: &str) -> &str {
    const KNOWN: [(&str, &str); 13] = [
        ("apparmor", "AppArmor"),
        ("bpf", "BPF"),
        ("evm", "EVM"),
        ("ima", "IMA"),
        ("integrity", "Integrity"),
        ("ipe", "IPE"),
        ("landlock", "Landlock"),
        ("loadpin", "LoadPin"),
        ("lockdown", "Lockdown"),
        ("safesetid", "SafeSetID"),
        ("selinux", "SELinux"),
        ("smack", "Smack"),
        ("yama", "Yama"),
    ];

    KNOWN
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(name, |(_, name)| name)
}
