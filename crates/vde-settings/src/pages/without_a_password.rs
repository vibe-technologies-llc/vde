use std::{
    env, fs,
    process::{Command, Stdio},
    thread,
};

use vde_password::{KeptWays, Person, Ways};
use vde_toolkit::Post;

use crate::Message;

pub fn logs_in_by_vde() -> bool {
    const DISPLAY_MANAGER: &str = "/etc/systemd/system/display-manager.service";

    fs::read_link(DISPLAY_MANAGER)
        .is_ok_and(|to| to.file_name().is_some_and(|name| name == "vde-dm.service"))
}

pub fn ways_of(person: &Person) -> Ways {
    KeptWays::of_the_system()
        .of(person)
        .inspect_err(|error| eprintln!("vde-settings: how you sign in is not known: {error}"))
        .unwrap_or_default()
}

pub const fn on_or_off(is_on: bool) -> &'static str {
    if is_on { "on" } else { "off" }
}

pub fn asks_the_helper(
    said: &'static [&'static str],
    is_wanted: bool,
    then: fn(bool) -> Message,
    post: Post<Message>,
) {
    const DISMISSED: i32 = 126;

    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        let ended = env::current_exe().and_then(|own| {
            Command::new("pkexec")
                .arg("--disable-internal-agent")
                .arg(own.with_file_name("vde-helper"))
                .args(said)
                .arg(on_or_off(is_wanted))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status()
        });
        let is_done = ended
            .as_ref()
            .is_ok_and(|status| status.success() || status.code() == Some(DISMISSED));

        post.send(then(is_done));
    });
}
