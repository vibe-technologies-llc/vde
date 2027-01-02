use crate::guarding::lockdown::Lockdown;

pub const SKIPPED_BY: &str = "vde.lockdown=off";

const HEAD: &str =
    "# Written by VDE, Settings, System security. What is changed here by hand is lost.\n";
const WRITES: &str = "StandardInputText=";

pub fn written(level: Lockdown) -> String {
    let word = level.word();
    let is_lower = match level {
        Lockdown::Off | Lockdown::Integrity => "-qF [none]",
        Lockdown::Confidentiality => "-qvF [confidentiality]",
    };

    format!(
        "{HEAD}\
         [Unit]\n\
         Description=Kernel lockdown ({word})\n\
         Documentation=man:kernel_lockdown(7)\n\
         DefaultDependencies=no\n\
         Conflicts=shutdown.target\n\
         Before=systemd-modules-load.service systemd-udevd.service systemd-udev-trigger.service\n\
         Before=local-fs-pre.target sysinit.target shutdown.target\n\
         ConditionKernelCommandLine=!{SKIPPED_BY}\n\
         ConditionPathExists=/sys/kernel/security/lockdown\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         RemainAfterExit=yes\n\
         TimeoutStartSec=10s\n\
         ExecCondition=/usr/bin/grep {is_lower} /sys/kernel/security/lockdown\n\
         ExecStart=-/usr/bin/tee /sys/kernel/security/lockdown\n\
         StandardInput=data\n\
         {WRITES}{word}\n\
         StandardOutput=null\n\
         StandardError=null\n\
         \n\
         [Install]\n\
         WantedBy=sysinit.target\n"
    )
}

pub fn is_ours(text: &str) -> bool {
    text.starts_with(HEAD)
}

pub fn level_of(text: &str) -> Option<Lockdown> {
    text.lines()
        .find_map(|line| line.strip_prefix(WRITES))
        .and_then(Lockdown::of_the_word)
}
