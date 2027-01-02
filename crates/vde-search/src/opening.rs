use std::{env, io, process::Command, thread, time::Duration};

use vde_programs::Entry;
use vde_toolkit::wayland::Pass;

pub fn settings_at(page: &str, setting: Option<&str>) -> Option<Entry> {
    let mut settings = vde_programs::own("vde-settings")?;

    if !page.is_empty() {
        settings.command = format!("{} --page {}", settings.command, quoted(page));
    }

    if let Some(setting) = setting {
        settings.command = format!("{} --setting {}", settings.command, quoted(setting));
    }

    Some(settings)
}

pub fn settings_of_a_window(page: &str, identifier: &str) -> Option<Entry> {
    let settings = settings_at(page, None)?;

    Some(Entry {
        command: format!("{} --window {}", settings.command, quoted(identifier)),
        ..settings
    })
}

pub fn second_screen() -> Option<Entry> {
    let settings = vde_programs::own("vde-settings")?;

    Some(Entry {
        command: format!("{} --second-screen", settings.command),
        ..settings
    })
}

pub fn pick_a_color(once_it_is_gone: Duration) {
    thread::spawn(move || {
        thread::sleep(once_it_is_gone);

        if let Err(error) = picks() {
            eprintln!("no color can be picked: {error}");
        }
    });
}

fn picks() -> io::Result<()> {
    const PICKER: &str = "vde-shot";

    let pass = Pass::for_everything()
        .inspect_err(|error| eprintln!("nothing is let in to the screens: {error}"))
        .ok();

    Command::new(env::current_exe()?.with_file_name(PICKER))
        .args(["colour", "--stays"])
        .envs(pass.as_ref().map(Pass::handed_over))
        .spawn()?
        .wait()?;
    Ok(())
}

pub(crate) fn quoted(word: &str) -> String {
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn a_word_with_quotes_stays_one_word() {
        assert_eq!(quoted("Power and lock"), "\"Power and lock\"");
        assert_eq!(quoted("say \"a\\b\""), "\"say \\\"a\\\\b\\\"\"");
    }
}
