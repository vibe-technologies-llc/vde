use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process,
};

use vde_config::{Administrator, Offered, Powers, Protocol};

use super::Rules;

struct Etc(PathBuf);

impl Etc {
    fn at(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("vde-etc-{name}-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        mode_of(&folder, 0o755);
        Self(folder)
    }

    fn folder(&self) -> PathBuf {
        self.0.join("vde")
    }

    fn file(&self) -> PathBuf {
        self.folder().join("protocols.toml")
    }

    fn rules(&self) -> Rules {
        Rules::at(self.file(), fs::metadata(&self.0).unwrap().uid())
    }

    fn is_told(&self, text: &str) {
        fs::create_dir_all(self.folder()).unwrap();
        mode_of(&self.folder(), 0o755);
        fs::write(self.file(), text).unwrap();
        mode_of(&self.file(), 0o644);
    }
}

impl Drop for Etc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode_of(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn holds(rules: &mut Rules, interface: &str) -> Offered {
    rules
        .permit(&BTreeMap::new(), &Powers::default())
        .offered(Protocol::named(interface).unwrap())
}

#[test]
fn rules_written_while_the_desktop_runs_are_heard_of_and_hold() {
    const LAYERS: &str = "zwlr_layer_shell_v1";

    let etc = Etc::at("written");
    let mut rules = etc.rules();

    assert!(rules.watch().is_some());
    assert_eq!(holds(&mut rules, LAYERS), Offered::OutsideSandboxes);

    etc.is_told("[protocols]\nzwlr_layer_shell_v1 = \"nobody\"\n");

    assert!(rules.may_have_changed());
    assert_eq!(holds(&mut rules, LAYERS), Offered::Nobody);

    mode_of(&etc.file(), 0o666);

    assert!(rules.may_have_changed());
    assert!(matches!(
        rules
            .permit(&BTreeMap::new(), &Powers::default())
            .administrator,
        Administrator::Unusable(_)
    ));

    mode_of(&etc.file(), 0o644);

    assert!(rules.may_have_changed());
    assert_eq!(holds(&mut rules, LAYERS), Offered::Nobody);

    fs::remove_file(etc.file()).unwrap();

    assert!(rules.may_have_changed());
    assert_eq!(holds(&mut rules, LAYERS), Offered::OutsideSandboxes);
    assert!(!rules.may_have_changed());
}

#[test]
fn what_is_named_for_nothing_and_what_cannot_be_believed_is_said() {
    let etc = Etc::at("said");
    let mut rules = etc.rules();
    let person = BTreeMap::from([
        ("wl_shm".to_owned(), Offered::Nobody),
        ("zwp_not_a_thing_v1".to_owned(), Offered::Nobody),
    ]);
    let file = etc.file().display().to_string();

    etc.is_told("[protocols]\nxdg_wm_base = \"nobody\"\n");
    rules.permit(&person, &Powers::default());

    assert_eq!(
        rules.warned,
        [
            "the settings file names wl_shm, which has no effect: no program can do without it"
                .to_owned(),
            "the settings file names zwp_not_a_thing_v1, which has no effect: VDE offers nothing \
             of that name"
                .to_owned(),
            format!("{file} names xdg_wm_base, which has no effect: no program can do without it"),
        ]
    );

    etc.is_told("[protocols\n");
    rules.permit(&BTreeMap::new(), &Powers::default());

    let [warning] = rules.warned.as_slice() else {
        panic!("{:?}", rules.warned);
    };

    assert!(warning.starts_with("every power is kept from all but VDE's own"));
    assert!(warning.contains(&format!("{file} is not a valid rules file")));
}
