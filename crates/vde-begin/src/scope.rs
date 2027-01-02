use std::{
    ffi::OsString,
    fmt::Write,
    fs,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use vde_kin::{SCOPE_OF_VDE, notes_the_script_of, told_apart_by};
use zbus::{Connection, OwnedObjectPath, Variant, block_on};

type Properties = Vec<(&'static str, Variant<'static>)>;

pub struct Scope {
    process: Sender<u32>,
    moved: Receiver<zbus::Result<()>>,
}

impl Scope {
    pub fn asked_for(id: &str, command: &[OsString]) -> Self {
        let (id, command) = (id.to_owned(), command.to_vec());
        let (process, whose) = channel();
        let (says, moved) = channel();

        thread::spawn(move || {
            let bus = block_on(Connection::session());
            let Ok(process) = whose.recv() else {
                return;
            };
            let moved = bus.and_then(|bus| moved_into_one_of(&bus, &id, process));

            if moved.is_ok()
                && let Err(error) = notes_the_script_of(&command, process)
            {
                eprintln!("vde-begin: this program is known only by what it says it is: {error}");
            }

            let _ = says.send(moved);
        });

        Self { process, moved }
    }

    pub fn takes(self, process: u32) {
        const PATIENCE: Duration = Duration::from_millis(500);

        let _ = self.process.send(process);

        if let Ok(Err(error)) = self.moved.recv_timeout(PATIENCE) {
            eprintln!("vde-begin: this program gets no scope of its own: {error}");
        }
    }
}

fn moved_into_one_of(bus: &Connection, id: &str, process: u32) -> zbus::Result<()> {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();

    let scope = named(id, &told_apart_by(process, since.subsec_nanos()));

    block_on(opened(bus, &scope, id, process))?;
    wait_until_it_is_in(&scope, process);
    Ok(())
}

async fn opened(
    bus: &Connection,
    scope: &str,
    id: &str,
    process: u32,
) -> zbus::Result<OwnedObjectPath> {
    const SYSTEMD: &str = "org.freedesktop.systemd1";
    const SYSTEMD_AT: &str = "/org/freedesktop/systemd1";
    const MANAGER: &str = "org.freedesktop.systemd1.Manager";
    const TIME_TO_END: Duration = Duration::from_secs(5);

    let properties: Properties = vec![
        ("Description", id.to_owned().into()),
        ("PIDs", vec![process].into()),
        ("Slice", "app.slice".into()),
        ("PartOf", vec!["graphical-session.target"].into()),
        ("CollectMode", "inactive-or-failed".into()),
        ("TimeoutStopUSec", (TIME_TO_END.as_micros() as u64).into()),
    ];
    let others: Vec<(&str, Properties)> = Vec::new();

    bus.call_method(
        Some(SYSTEMD),
        SYSTEMD_AT,
        Some(MANAGER),
        "StartTransientUnit",
        &(scope, "fail", properties, others),
    )
    .await?
    .body()
    .deserialize()
}

fn wait_until_it_is_in(scope: &str, process: u32) {
    const LOOKS: u32 = 100;
    const BETWEEN: Duration = Duration::from_micros(500);

    for _ in 0..LOOKS {
        let is_in = fs::read_to_string(format!("/proc/{process}/cgroup"))
            .is_ok_and(|groups| groups.trim_end().ends_with(scope));

        if is_in {
            return;
        }

        thread::sleep(BETWEEN);
    }
}

fn named(id: &str, by_chance: &str) -> String {
    const LONGEST: usize = 160;

    let mut escaped = String::new();

    for byte in id.bytes() {
        let is_plain = byte.is_ascii_alphanumeric()
            || matches!(byte, b'_' | b':')
            || (byte == b'.' && !escaped.is_empty());

        if escaped.len() >= LONGEST {
            break;
        }

        if is_plain {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, r"\x{byte:02x}");
        }
    }

    format!("{SCOPE_OF_VDE}{escaped}-{by_chance}.scope")
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_scope_is_named_so_that_portals_find_the_application_in_it() {
        for (id, scope) in [
            ("org.gnome.Geary", "app-VDE-org.gnome.Geary-7f.scope"),
            ("vde-files", r"app-VDE-vde\x2dfiles-7f.scope"),
            (".hidden/ä", r"app-VDE-\x2ehidden\x2f\xc3\xa4-7f.scope"),
        ] {
            assert_eq!(named(id, "7f"), scope);
        }
    }

    #[test]
    fn a_name_without_end_is_cut_to_what_systemd_takes() {
        assert!(named(&"-".repeat(4096), "7f").len() < 255);
    }
}
