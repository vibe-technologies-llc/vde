use std::{
    fs::{self, Permissions},
    io,
    os::unix::fs::{MetadataExt, PermissionsExt, chown},
    path::Path,
};

use vde_greet::{LOOKS, look_in};
use vde_password::{People, Person};

const KEPT_BY_THE_SCREEN: &str = "/var/lib/vde-greeter/.cache";

pub fn have_a_place_each() {
    let made = fs::metadata(KEPT_BY_THE_SCREEN).and_then(|screen| {
        let people = People::here().map_err(io::Error::other)?;

        places_for(people.who_may_log_in(), Path::new(LOOKS), screen.gid())
    });

    if let Err(error) = made {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "the login screen cannot look like the desktops of the people"
        );
    }
}

fn places_for<'a>(
    people: impl Iterator<Item = &'a Person>,
    looks: &Path,
    read_by: u32,
) -> io::Result<()> {
    let read_by_the_screen_alone = Permissions::from_mode(0o750);

    for person in people {
        let Some(place) = look_in(looks, &person.name) else {
            continue;
        };

        match fs::create_dir(&place) {
            Ok(()) => {
                fs::set_permissions(&place, read_by_the_screen_alone.clone())?;
                chown(&place, Some(person.number), Some(read_by))?;
            }

            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::MetadataExt, path::PathBuf, process};

    use vde_password::Person;

    use super::places_for;

    #[test]
    fn a_name_that_leads_elsewhere_gets_no_place() {
        let folder = env::temp_dir().join(format!("vde-dm-looks-astray-{}", process::id()));
        let looks = folder.join("looks");

        fs::create_dir_all(&looks).unwrap();

        let own = fs::metadata(&looks).unwrap();
        let astray = Person {
            name: "../astray".to_owned(),
            called: "Astray".to_owned(),
            shell: PathBuf::from("/bin/sh"),
            number: own.uid(),
            is_checkable: true,
        };

        places_for([&astray].into_iter(), &looks, own.gid()).unwrap();

        assert!(!folder.join("astray").exists());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn each_person_has_a_place_that_only_they_write_to() {
        let looks = env::temp_dir().join(format!("vde-dm-looks-{}", process::id()));

        fs::create_dir_all(&looks).unwrap();

        let own = fs::metadata(&looks).unwrap();
        let nora = Person {
            name: "nora".to_owned(),
            called: "Nora".to_owned(),
            shell: PathBuf::from("/bin/sh"),
            number: own.uid(),
            is_checkable: true,
        };

        places_for([&nora].into_iter(), &looks, own.gid()).unwrap();
        places_for([&nora].into_iter(), &looks, own.gid()).unwrap();

        let place = fs::metadata(looks.join("nora")).unwrap();

        assert_eq!(place.uid(), own.uid());
        assert_eq!(place.mode() & 0o777, 0o750);

        fs::remove_dir_all(looks).unwrap();
    }
}
