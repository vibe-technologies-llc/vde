use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process, thread,
    time::{Duration, Instant},
};

use super::{Finds, ScreenReader, Unread};

struct Scratch(PathBuf);

impl Scratch {
    fn made(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("vde-greeter-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn program(&self, script: &str) -> PathBuf {
        let program = self.0.join("stand-in");

        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn finds(program: Option<PathBuf>, runtime_folder: &Path) -> Finds {
    Finds {
        program,
        can_speak: true,
        runtime_folder: Some(runtime_folder.to_owned()),
        starts_the_sound: || {},
    }
}

fn waited_for<T>(found: impl Fn() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(20);

    loop {
        if let Some(found) = found() {
            return found;
        }

        assert!(Instant::now() < until, "nothing came of it");

        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn turned_on_orca_is_begun_where_it_may_write_and_turned_off_it_is_ended() {
    let scratch = Scratch::made("reads");
    let program = scratch.program(
        "#!/bin/sh\necho \"$$ $1 $XDG_CONFIG_HOME $XDG_DATA_HOME\" > \"$XDG_CONFIG_HOME.said\"\nexec sleep 60\n",
    );

    let finds = finds(Some(program), &scratch.0);
    let may_write_into = scratch.0.join("orca");
    let said_at = scratch.0.join("orca.said");
    let mut screen_reader = ScreenReader::default();

    let unread = screen_reader.turned(true, &finds);

    let said = waited_for(|| {
        fs::read_to_string(&said_at)
            .ok()
            .filter(|said| said.ends_with('\n'))
    });
    let (pid, told) = said.trim_end().split_once(' ').unwrap();
    let runs = Path::new("/proc").join(pid);
    let folder = may_write_into.display();

    assert_eq!(unread, None);
    assert_eq!(told, format!("--replace {folder} {folder}"));
    assert!(may_write_into.is_dir());
    assert!(screen_reader.is_on() && runs.exists());

    let unread = screen_reader.turned(false, &finds);

    assert_eq!(unread, None);
    assert!(!screen_reader.is_on());

    waited_for(|| (!runs.exists()).then_some(()));
}

#[test]
fn what_keeps_the_screen_from_being_read_aloud_is_said() {
    let scratch = Scratch::made("unread");
    let program = scratch.program("#!/bin/sh\n");
    let without_orca = finds(None, &scratch.0);

    let without_speech = Finds {
        can_speak: false,
        ..finds(Some(program), &scratch.0)
    };
    let broken = finds(Some(scratch.0.join("nothing")), &scratch.0);
    let mut screen_reader = ScreenReader::default();

    assert_eq!(
        screen_reader.turned(true, &without_orca),
        Some(Unread::NoScreenReader)
    );
    assert!(screen_reader.is_on());
    assert_eq!(
        screen_reader.turned(true, &without_speech),
        Some(Unread::NoSpeech)
    );
    assert_eq!(
        screen_reader.turned(true, &broken),
        Some(Unread::DidNotStart)
    );
    assert_eq!(screen_reader.turned(false, &broken), None);
}
