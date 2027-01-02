use std::{env, fs, sync::Arc, time::Duration};

use vde_asking::{Flaw, FlawKind};
use vde_core::Secret;
use vde_document::Action;
use vde_toolkit::{Desk, widgets::Icon};

use super::{Asked, Known, Services, Tried, imported, listed};
use crate::{Checked, Imported, InMemory, Keys, Named, Shelf, Trade};

const KEY: &str = "tern-4711";

struct Person {
    services: Services,
    desk: Desk<Asked>,
    keyring: Arc<InMemory>,
    trade: Trade,
}

impl Person {
    fn new(name: &str) -> Self {
        Self::with(name, InMemory::default())
    }

    fn with(name: &str, keyring: InMemory) -> Self {
        let folder = env::temp_dir().join(format!("vde-services-{name}"));
        let _ = fs::remove_dir_all(&folder);
        let keyring = Arc::new(keyring);
        let said = || "said";

        let trade = Trade {
            shelf: Shelf::at(folder),
            keys: Keys::in_a("vde-test", Arc::clone(&keyring) as _),
            named: Named {
                icon: Icon::Cloud,
                all: said,
                add: said,
                none: said,
                none_about: said,
                imports: said,
            },
            example: "name = \"Mine\"\nhost = api.example\n",
            endings: &["toml"],
            checks,
            tries: |_, values, _| match values.written("key") {
                Some(key) if key == KEY => Ok(()),
                _ => Err("refused".to_owned()),
            },
            imports: |name, bytes| {
                Ok(Imported {
                    name: name.to_owned(),
                    text: String::from_utf8_lossy(bytes).into_owned(),
                    secrets: vec![("key".to_owned(), Secret::of(KEY))],
                })
            },
        };

        Self {
            services: Services::of(trade.clone()),
            desk: Desk::default(),
            keyring,
            trade,
        }
    }

    fn says(&mut self, asked: Asked) {
        self.services.take(asked, &mut self.desk);
    }

    fn hears_until(&mut self, holds: impl Fn(&Services) -> bool) {
        while !holds(&self.services) {
            let posted = self
                .desk
                .next_posted(Duration::from_secs(10))
                .expect("it never came");

            self.says(posted);
        }
    }

    fn types_the_key(&mut self, key: &str) {
        self.says(Asked::TypeKey("key".to_owned(), Secret::of(key)));
    }

    fn adds(&mut self) {
        self.says(Asked::Add);
        self.types_the_key(KEY);
        self.says(Asked::Save);
        self.hears_until(|services| {
            services.listed.as_ref().is_some_and(|all| all.len() == 1)
                && services
                    .opened
                    .as_ref()
                    .is_some_and(|opened| opened.id.is_some())
        });
    }

    fn writes(&mut self, text: &str) {
        self.says(Asked::Write(Action::SelectAll));
        self.says(Asked::Write(Action::Paste(text.to_owned())));
    }

    fn known(&self) -> Known {
        self.trade
            .keys
            .known("mine", "key", &["api.example".to_owned()])
    }

    fn text(&self) -> String {
        self.trade.shelf.one("mine").unwrap().text
    }
}

fn checks(text: &str) -> Result<Checked, Flaw> {
    let value = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(" = "))
            .map(str::to_owned)
            .ok_or_else(|| Flaw {
                kind: FlawKind::Missing {
                    name: name.to_owned(),
                },
                at: Some(0..1),
            })
    };
    let name = value("name")?;
    let host = value("host")?;
    let begins = text.find(&name).unwrap_or_default();

    Ok(Checked {
        name_at: begins..begins + name.len(),
        name: name.trim_matches('"').to_owned(),
        about: String::new(),
        secrets: vec![("key".to_owned(), "API key".to_owned())],
        hosts: vec![host],
        can_be_tried: true,
    })
}

#[test]
fn what_is_added_lies_in_a_file_and_its_key_only_in_the_keyring() {
    let mut person = Person::new("added");

    person.says(Asked::Add);
    person.says(Asked::TypeName("Sea \"and\" sand".to_owned()));
    person.types_the_key(KEY);

    let said = format!("{:?}", Asked::TypeKey("key".to_owned(), Secret::of(KEY)));

    assert!(!said.contains(KEY));

    person.says(Asked::TypeName("Mine".to_owned()));
    person.says(Asked::Save);
    person.hears_until(|services| services.listed.is_some());

    assert_eq!(person.text(), "name = \"Mine\"\nhost = api.example\n");
    assert_eq!(person.known(), Known::Kept);
    assert_eq!(person.keyring.kept.lock().len(), 1);
    assert_eq!(person.desk.said(), Some("Saved"));

    let opened = person.services.opened.as_ref().unwrap();

    assert!(!opened.is_changed());
    assert!(opened.keys["key"].typed.is_none());
}

#[test]
fn a_file_with_an_error_tells_its_line_and_is_not_saved() {
    let mut person = Person::new("flawed");

    person.adds();
    person.writes("nothing");

    let opened = person.services.opened.as_ref().unwrap();

    assert_eq!(opened.line_of_the_flaw(), Some(0));
    assert_eq!(opened.last_good.name, "Mine");
    assert!(!opened.can_be_saved());

    person.says(Asked::Save);
    person.says(Asked::Back);

    assert!(person.desk.is_asking());
    assert!(person.services.opened.is_some());

    person.says(Asked::BackWithout);

    assert!(person.services.opened.is_none());
    assert!(person.text().contains("api.example"));
}

#[test]
fn a_key_that_is_kept_is_not_handed_to_another_server() {
    let mut person = Person::new("rebound");

    person.adds();
    person.says(Asked::ShowKey("key".to_owned()));
    person.hears_until(|services| {
        services
            .opened
            .as_ref()
            .is_some_and(|opened| opened.keys["key"].typed.is_some())
    });

    let opened = person.services.opened.as_ref().unwrap();

    assert!(!opened.is_changed() && !opened.would_lose_something());

    person.writes("name = \"Mine\"\nhost = elsewhere.example\n");

    let key = &person.services.opened.as_ref().unwrap().keys["key"];

    assert_eq!(key.known, Known::Missing);
    assert!(key.typed.is_none());

    person.says(Asked::SaveAndLeave);
    person.hears_until(|services| services.opened.is_none());

    let elsewhere = ["elsewhere.example".to_owned()];

    assert_eq!(
        person.trade.keys.known("mine", "key", &elsewhere),
        Known::Missing
    );
    assert!(listed(&person.trade)[0].lacks_a_key());
}

#[test]
fn a_test_uses_the_key_that_is_typed_and_otherwise_the_kept_one() {
    let mut person = Person::new("tried");
    let tried = |person: &mut Person| {
        person.says(Asked::Try);
        person.hears_until(|services| {
            services
                .opened
                .as_ref()
                .is_some_and(|opened| opened.tried != Tried::Working)
        });
        person.services.opened.as_ref().unwrap().tried.clone()
    };

    person.says(Asked::Add);

    assert!(matches!(tried(&mut person), Tried::Failed(why) if why.contains("API key")));

    person.says(Asked::BackWithout);
    person.adds();

    assert_eq!(tried(&mut person), Tried::Well);

    person.types_the_key("gull");

    assert_eq!(tried(&mut person), Tried::Failed("refused".to_owned()));
}

#[test]
fn what_is_turned_off_stays_and_what_is_removed_takes_its_key_along() {
    let mut person = Person::new("removed");

    person.adds();
    person.says(Asked::Turn("mine".to_owned(), false));

    assert_eq!(person.services.usable().count(), 0);

    person.hears_until(|services| services.usable().count() == 0);

    while person.trade.shelf.one("mine").unwrap().is_on {
        std::thread::yield_now();
    }

    person.says(Asked::Remove);

    assert!(person.desk.is_asking());

    person.says(Asked::RemoveNow("mine".to_owned()));
    person.hears_until(|services| services.listed.as_ref().is_some_and(|all| all.is_empty()));

    assert!(person.trade.shelf.one("mine").is_none());
    assert_eq!(person.keyring.kept.lock().len(), 0);
}

#[test]
fn without_a_keyring_the_key_is_only_known_until_the_app_closes() {
    let mut person = Person::with(
        "without",
        InMemory {
            is_missing: true,
            ..InMemory::default()
        },
    );

    person.adds();

    let opened = person.services.opened.as_ref().unwrap();

    assert_eq!(opened.keys["key"].known, Known::UntilTheAppCloses);
    assert!(!person.text().contains(KEY));
}

#[test]
fn what_is_imported_is_shown_before_it_is_kept_and_asks_before_it_is_lost() {
    let mut person = Person::new("imported");
    let path = env::temp_dir().join("vde-services-imported.toml");

    fs::write(&path, person.trade.example).unwrap();

    let imported = imported(&person.trade, &path).unwrap();

    fs::remove_file(&path).unwrap();
    person.says(Asked::Imported(Ok(Box::new(imported))));

    let opened = person.services.opened.as_ref().unwrap();

    assert!(opened.can_be_saved() && opened.id.is_none());
    assert!(person.trade.shelf.all().is_empty());

    person.says(Asked::Back);

    assert!(person.desk.is_asking());

    person.says(Asked::SaveAndLeave);
    person.hears_until(|services| services.opened.is_none());

    assert_eq!(person.known(), Known::Kept);
}
