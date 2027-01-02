use std::{
    fs, io,
    path::{Path, PathBuf},
};

use vde_password::{Checker, Person, Standing, may_log_in_by_themselves};

use crate::{
    desktops::Desktops,
    memory::Memory,
    threshold::{Chosen, Proof},
};

pub fn is_the_first_start_since_the_boot(kept_at: &Path, boot: &str) -> bool {
    if boot.is_empty() {
        return false;
    }

    match fs::read_to_string(kept_at) {
        Ok(kept) if kept == boot => return false,

        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "whether the machine has just started is not known"
            );
            return false;
        }

        _ => {}
    }

    let beside: PathBuf = kept_at.with_added_extension("new");

    fs::write(&beside, boot)
        .and_then(|()| fs::rename(&beside, kept_at))
        .inspect_err(|error| {
            tracing::warn!(
                error = error as &dyn std::error::Error,
                "the start of the machine is not written down, so nobody is logged in by themselves"
            );
        })
        .is_ok()
}

pub fn chosen(
    person: Person,
    checker: &Checker,
    memory: &Memory,
    desktops: &Desktops,
) -> Option<Chosen> {
    if !may_log_in_by_themselves(&person) {
        tracing::warn!(name = person.name, "who cannot be logged in by themselves");
        return None;
    }

    let standing = checker.standing_of(&person.name);

    if !matches!(standing, Ok(Standing::Open)) {
        tracing::warn!(
            name = person.name,
            ?standing,
            "the account is asked about at the login screen"
        );
        return None;
    }

    let found = memory
        .desktop_of(&person.name)
        .and_then(|desktop| desktops.named(desktop))
        .or_else(|| {
            let first = desktops.all().next()?;

            desktops.named(&first.id)
        })?
        .clone();

    Some(Chosen {
        person,
        found,
        proof: Proof::NotAskedFor,
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::PermissionsExt, path::PathBuf, process};

    use vde_password::{Checker, People, Person};

    use super::{chosen, is_the_first_start_since_the_boot};
    use crate::{desktops::Desktops, memory::Memory, threshold::Proof};

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-by-itself-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn person(line: &str) -> Person {
        People::read(line).first().unwrap().clone()
    }

    #[test]
    fn only_the_first_start_after_the_machine_did_is_the_first() {
        let folder = folder("boot");
        let kept_at = folder.join("started");
        let first = |boot| is_the_first_start_since_the_boot(&kept_at, boot);

        assert!(first("one\n"));
        assert!(!first("one\n"));
        assert!(!first("one\n"));
        assert!(first("two\n"));
        assert!(!first(""));

        assert!(!is_the_first_start_since_the_boot(
            &folder.join("nowhere").join("started"),
            "one\n"
        ));
        assert!(!is_the_first_start_since_the_boot(&folder, "one\n"));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn who_is_logged_in_by_themselves_gets_the_desktop_they_had_and_only_while_all_is_well() {
        let folder = folder("chosen");
        let desktops_in = folder.join("sessions");
        let program = folder.join("checker");

        fs::create_dir_all(&desktops_in).unwrap();

        for name in ["vde", "sway"] {
            fs::write(
                desktops_in.join(format!("{name}.desktop")),
                format!("[Desktop Entry]\nName={name}\nExec=/usr/bin/{name}\n"),
            )
            .unwrap();
        }

        fs::write(
            &program,
            "#!/bin/sh\ncase \"$1\" in old) exit 12 ;; gone) exit 13 ;; esac\n",
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        let checker = Checker::with(program);
        let desktops = Desktops::among(&[desktops_in], &[]);
        let mut memory = Memory::kept_at(folder.join("last"));
        let known =
            |name: &str, number: u32| person(&format!("{name}:x:{number}:1::/home/{name}:/bin/sh"));

        let desktop_of = |person, memory: &Memory| {
            chosen(person, &checker, memory, &desktops).map(|chosen| {
                assert!(matches!(chosen.proof, Proof::NotAskedFor));
                chosen.found.desktop.id
            })
        };

        assert_eq!(
            desktop_of(known("ada", 1000), &memory).as_deref(),
            Some("vde")
        );

        memory.keep("ada", "sway").unwrap();

        assert_eq!(
            desktop_of(known("ada", 1000), &memory).as_deref(),
            Some("sway")
        );

        for (name, number) in [("old", 1001), ("gone", 1002), ("root", 0), ("nora", 60_100)] {
            assert_eq!(desktop_of(known(name, number), &memory), None, "{name}");
        }

        assert_eq!(
            chosen(known("ada", 1000), &checker, &memory, &Desktops::default()).map(|_| ()),
            None
        );

        fs::remove_dir_all(folder).unwrap();
    }
}
