use vde_asking::{Asker, Flaw, Proxies, Stop, Trust, Uploader, Values, sharex};
use vde_services::{Asked, Checked, Imported, Named, Services, Trade, Uploaders};
use vde_toolkit::{Desk, Element, Post, widgets::Icon};

use crate::{
    Message, SettingsApp,
    sheet::{Row, Sheet},
    words,
};

#[derive(Default)]
pub struct UploadersPage {
    services: Option<Services>,
}

impl From<Asked> for Message {
    fn from(asked: Asked) -> Self {
        Self::Uploaders(asked)
    }
}

impl UploadersPage {
    pub fn of_the_person() -> Self {
        Uploaders::of_the_person().map_or_else(Self::default, Self::of)
    }

    pub fn of(uploaders: Uploaders) -> Self {
        Self {
            services: Some(Services::of(trade(uploaders))),
        }
    }

    pub fn look(&self, post: &Post<Message>) {
        if let Some(services) = &self.services {
            services.reads(post);
        }
    }

    pub fn leave(&mut self) {
        if let Some(services) = &mut self.services {
            services.leaves();
        }
    }

    pub fn take(&mut self, asked: Asked, desk: &mut Desk<Message>) {
        if let Some(services) = &mut self.services {
            services.take(asked, desk);
        }
    }

    pub fn depth(&self) -> Option<&'static str> {
        self.services
            .as_ref()?
            .opened
            .as_ref()
            .map(|_| "an uploader")
    }

    pub fn goes_back(&self) -> Option<Message> {
        self.services.as_ref()?.goes_back()
    }

    pub fn head(&self) -> Option<Element<Message>> {
        self.services.as_ref()?.head()
    }
}

pub fn fill_the_opened_one(sheet: &mut Sheet, page: &UploadersPage) {
    if let Some(services) = &page.services {
        sheet.groups.extend(services.page());
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let Some(services) = &app.uploaders.services else {
        return;
    };
    let is_on = app.settings.pictures.uploads;

    let mut rows = vec![sheet.switch(
        words::upload_screenshots(),
        words::upload_screenshots_about(),
        |settings| &mut settings.pictures.uploads,
    )];

    if is_on {
        rows.extend(usual(sheet, app, services));
        rows.push(
            sheet.switch(words::upload_copies_the_link(), "", |settings| {
                &mut settings.pictures.copies_the_link
            }),
        );
    }

    sheet.group(words::upload_group(), rows);

    if is_on {
        sheet.groups.extend([services.list(), services.adding()]);
    }
}

fn usual(sheet: &mut Sheet, app: &SettingsApp, services: &Services) -> Option<Row> {
    let chosen = &app.settings.pictures.uploader;
    let is_there = services
        .usable()
        .any(|listed| Some(&listed.id) == chosen.as_ref());

    let all: Vec<(String, Option<String>)> = services
        .usable()
        .enumerate()
        .map(|(place, listed)| {
            let means = if place == 0 && !is_there {
                chosen.clone()
            } else {
                Some(listed.id.clone())
            };

            (listed.name().to_owned(), means)
        })
        .collect();

    (all.len() > 1).then(|| {
        sheet.drops(words::usual_uploader(), "", all, |settings| {
            &mut settings.pictures.uploader
        })
    })
}

fn trade(Uploaders { shelf, keys }: Uploaders) -> Trade {
    Trade {
        shelf,
        keys,
        named: Named {
            icon: Icon::Upload,
            all: words::uploaders,
            add: words::add_uploader,
            none: words::no_uploaders,
            none_about: words::no_uploaders_about,
            imports: words::uploader_files,
        },
        example: include_str!("uploaders/example.toml"),
        endings: &["sxcu", "toml"],
        checks,
        tries,
        imports,
    }
}

fn checks(text: &str) -> Result<Checked, Flaw> {
    let uploader = Uploader::read(text)?;

    Ok(Checked {
        about: words::uploads_to(uploader.host()),
        hosts: uploader.hosts(),
        can_be_tried: uploader.test.is_some(),
        name_at: uploader.name_at,
        name: uploader.name,
        secrets: uploader.secrets,
    })
}

fn tries(text: &str, values: &Values, stop: &Stop) -> Result<(), String> {
    const AGENT: &str = concat!("vde-shot/", env!("CARGO_PKG_VERSION"));

    let uploader = Uploader::read(text).map_err(|flaw| flaw.to_string())?;
    let Some(test) = &uploader.test else {
        return Ok(());
    };

    Asker::new(AGENT, Proxies::FromEnvironment, Trust::System)
        .asks(test, values, stop)
        .map(drop)
        .map_err(|trouble| trouble.told_by(&uploader.name))
}

fn imports(name: &str, bytes: &[u8]) -> Result<Imported, String> {
    let begins = bytes
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(bytes)
        .trim_ascii_start();

    if name.to_lowercase().ends_with(".sxcu") || begins.starts_with(b"{") {
        let sharex::Brought {
            name,
            text,
            secrets,
        } = sharex::brought(name, bytes).map_err(|refused| refused.to_string())?;

        return Ok(Imported {
            name,
            text,
            secrets,
        });
    }

    let text = std::str::from_utf8(bytes)
        .map_err(|_| words::uploader_not_read(name))?
        .to_owned();
    let known = Uploader::read(&text).map_or_else(|_| name.to_owned(), |uploader| uploader.name);

    Ok(Imported {
        name: known,
        text,
        secrets: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, sync::Arc};

    use vde_core::Secret;
    use vde_services::{Asked, InMemory, Keys, Shelf, Uploaders};
    use vde_toolkit::{App, Desk};

    use super::{UploadersPage, checks, imports};
    use crate::{
        Message, SettingsApp,
        pages::parts::Part,
        sheet::{Body, Sheet},
    };

    const SHAREX: &str = r#"{"Version": "17.0.0", "Name": "Beach", "RequestURL": "https://up.beach.example/new",
        "Headers": {"Authorization": "tern-4711"}, "Body": "MultipartFormData",
        "FileFormName": "file", "URL": "{json:link}"}"#;

    fn names_of(app: &SettingsApp) -> Vec<String> {
        let mut sheet = Sheet::of(&app.settings);

        crate::pages::fill(
            &mut sheet,
            app,
            vde_config::Page::Pictures,
            Some(Part::Screenshots),
        );
        sheet
            .groups
            .iter()
            .filter_map(|group| match &group.body {
                Body::Rows(rows) => Some(rows.iter().map(|row| row.name.clone())),
                Body::Free(_) => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn the_example_can_be_read_and_a_sharex_file_is_known_by_what_is_in_it() {
        let example = checks(include_str!("uploaders/example.toml")).unwrap();

        assert_eq!(example.hosts, ["api.example.com"]);
        assert!(example.can_be_tried);

        for name in ["beach.sxcu", "beach.json"] {
            let imported = imports(name, SHAREX.as_bytes()).unwrap();

            assert_eq!(imported.name, "Beach");
            assert_eq!(imported.secrets.len(), 1);
            assert!(checks(&imported.text).is_ok());
        }

        let refused = imports("a.sxcu", SHAREX.replace("{json:", "{xml:").as_bytes());

        assert!(refused.unwrap_err().contains("xml"));
    }

    #[test]
    fn only_the_switch_is_there_until_uploading_is_turned_on() {
        let folder = env::temp_dir().join("vde-settings-uploaders");
        let _ = fs::remove_dir_all(&folder);
        let uploaders = Uploaders {
            shelf: Shelf::at(folder.clone()),
            keys: Keys::in_a("vde-test", Arc::new(InMemory::default())),
        };
        let mut app = SettingsApp {
            page: vde_config::Page::Pictures,
            uploaders: UploadersPage::of(uploaders.clone()),
            ..SettingsApp::default()
        };
        let mut desk = Desk::<Message>::default();

        assert!(!app.settings.pictures.uploads);
        assert!(names_of(&app).contains(&"Upload screenshots".to_owned()));
        assert!(!names_of(&app).contains(&"No uploaders".to_owned()));

        app.settings.pictures.uploads = true;

        let imported = imports("beach.sxcu", SHAREX.as_bytes()).unwrap();

        app.update(
            Message::Uploaders(Asked::Imported(Ok(Box::new(imported)))),
            &mut desk,
        );

        assert!(app.uploaders.depth().is_some() && app.uploaders.head().is_some());

        app.update(Message::Uploaders(Asked::SaveAndLeave), &mut desk);

        while app.uploaders.depth().is_some() || !names_of(&app).contains(&"Beach".to_owned()) {
            let posted = desk
                .next_posted(std::time::Duration::from_secs(10))
                .unwrap();

            app.update(posted, &mut desk);
        }

        assert_eq!(
            uploaders
                .keys
                .value("beach", "key", &["up.beach.example".to_owned()])
                .unwrap(),
            Some(Secret::of("tern-4711"))
        );
        assert!(!uploaders.shelf.one("beach").unwrap().text.contains("tern"));

        fs::remove_dir_all(folder).unwrap();
    }
}
