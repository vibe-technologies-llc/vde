use std::{collections::BTreeMap, env::consts::ARCH};

use libc::{CLONE_THREAD, PROT_EXEC, c_int, c_long};
use seccompiler::{
    BackendError, BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition,
    SeccompFilter, SeccompRule, TargetArch, apply_filter,
};

use crate::error::{Error, Result};

const ALWAYS: &[c_long] = &[
    libc::SYS_brk,
    libc::SYS_clock_gettime,
    libc::SYS_clone3,
    libc::SYS_close,
    libc::SYS_exit,
    libc::SYS_exit_group,
    libc::SYS_futex,
    libc::SYS_getrandom,
    libc::SYS_gettid,
    libc::SYS_lseek,
    libc::SYS_madvise,
    libc::SYS_mremap,
    libc::SYS_munmap,
    #[cfg(target_arch = "x86_64")]
    libc::SYS_poll,
    libc::SYS_ppoll,
    libc::SYS_read,
    libc::SYS_recvmsg,
    libc::SYS_restart_syscall,
    libc::SYS_rseq,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigreturn,
    libc::SYS_sched_getaffinity,
    libc::SYS_sched_yield,
    libc::SYS_set_robust_list,
    libc::SYS_sigaltstack,
    libc::SYS_write,
];
const UNLESS_IT_CAN_BE_RUN: [c_long; 2] = [libc::SYS_mmap, libc::SYS_mprotect];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Besides {
    Nothing,
    AskingAboutFiles,
}

pub fn may_only_reckon() -> Result<()> {
    is_shut_in(Besides::Nothing)
}

pub fn is_shut_in(besides: Besides) -> Result<()> {
    for program in [old_threads_alone(), bounds(besides)] {
        let program = program.map_err(|source| Error::NotBound {
            source: Box::new(source.into()),
        })?;

        apply_filter(&program).map_err(|source| Error::NotBound {
            source: Box::new(source),
        })?;
    }

    Ok(())
}

fn old_threads_alone() -> std::result::Result<BpfProgram, BackendError> {
    SeccompFilter::new(
        BTreeMap::from([(libc::SYS_clone3, Vec::new())]),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::ENOSYS.cast_unsigned()),
        TargetArch::try_from(ARCH)?,
    )?
    .try_into()
}

fn bounds(besides: Besides) -> std::result::Result<BpfProgram, BackendError> {
    const FLAGS: u8 = 0;
    const PROTECTION: u8 = 2;
    const COMMAND: u8 = 1;

    let cannot_be_run = given(PROTECTION, PROT_EXEC, false)?;
    let mut commands = vec![is(COMMAND, libc::F_GET_SEALS)?];
    let mut asked_about: Vec<c_long> = Vec::new();

    if besides == Besides::AskingAboutFiles {
        commands.push(is(COMMAND, libc::F_DUPFD_CLOEXEC)?);
        asked_about.extend([libc::SYS_fstat, libc::SYS_statx, libc::SYS_newfstatat]);
    }

    let allowed: BTreeMap<i64, Vec<SeccompRule>> = ALWAYS
        .iter()
        .chain(&asked_about)
        .map(|call| (*call, Vec::new()))
        .chain(UNLESS_IT_CAN_BE_RUN.map(|call| (call, vec![cannot_be_run.clone()])))
        .chain([
            (libc::SYS_clone, vec![given(FLAGS, CLONE_THREAD, true)?]),
            (libc::SYS_fcntl, commands),
        ])
        .collect();

    SeccompFilter::new(
        allowed,
        SeccompAction::Errno(libc::EPERM.cast_unsigned()),
        SeccompAction::Allow,
        TargetArch::try_from(ARCH)?,
    )?
    .try_into()
}

fn is(argument: u8, value: c_int) -> std::result::Result<SeccompRule, BackendError> {
    SeccompRule::new(vec![SeccompCondition::new(
        argument,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::Eq,
        u64::from(value.cast_unsigned()),
    )?])
}

fn given(
    argument: u8,
    flag: c_int,
    is_set: bool,
) -> std::result::Result<SeccompRule, BackendError> {
    let flag = u64::from(flag.cast_unsigned());
    let wanted = if is_set { flag } else { 0 };

    SeccompRule::new(vec![SeccompCondition::new(
        argument,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::MaskedEq(flag),
        wanted,
    )?])
}
