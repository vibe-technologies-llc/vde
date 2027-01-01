use std::collections::HashMap;

use zbus::{Connection, MatchRule, OwnedVariant, Proxy, block_on, message::Type};

use crate::served::{Asks, NotDone, Served, Told, called, served};

const NAME: &str = "org.freedesktop.impl.portal.PermissionStore";
const PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";
const NOT_ASKED_FOR_YET: &str = "org.freedesktop.portal.Error.NotFound";
const NOWHERE: &str = "NONE";
const AS_CLOSE_AS_IT_GOES: &str = "EXACT";
const YES: &str = "yes";
const NO: &str = "no";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    Location,
    Wallpaper,
    Background,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decided {
    pub permission: Permission,
    pub app: String,
    pub is_allowed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub permission: Permission,
    pub app: String,
    pub allowed: Option<bool>,
}

struct Store;

impl Permission {
    pub const ALL: [Self; 5] = [
        Self::Camera,
        Self::Microphone,
        Self::Location,
        Self::Wallpaper,
        Self::Background,
    ];

    const fn table(self) -> &'static str {
        match self {
            Self::Camera | Self::Microphone => "devices",
            Self::Location | Self::Wallpaper | Self::Background => self.key(),
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Wallpaper => "wallpaper",
            Self::Background => "background",
        }
    }

    fn is_allowed_by(self, said: &[String]) -> Option<bool> {
        let first = said.first()?.as_str();

        match self {
            Self::Location => Some(first != NOWHERE),
            _ if first == YES => Some(true),
            _ if first == NO => Some(false),
            _ => None,
        }
    }

    fn written(self, allowed: bool, before: &[String]) -> Vec<String> {
        const NEVER: &str = "0";

        let words = match self {
            Self::Location => {
                let last = before.get(1).map_or(NEVER, String::as_str);
                let closeness = match before.first().map(String::as_str) {
                    _ if !allowed => NOWHERE,
                    Some(known) if known != NOWHERE => known,
                    _ => AS_CLOSE_AS_IT_GOES,
                };

                vec![closeness, last]
            }

            _ => vec![if allowed { YES } else { NO }],
        };

        words.into_iter().map(str::to_owned).collect()
    }
}

impl Served for Store {
    type State = Vec<Decided>;
    type Deed = Decision;

    fn heeds(&self) -> zbus::Result<Vec<MatchRule<'static>>> {
        Ok(vec![
            MatchRule::builder()
                .msg_type(Type::Signal)
                .interface(NAME)
                .path(PATH)
                .member("Changed")
                .build()?,
        ])
    }

    fn read(&self, connection: &Connection) -> zbus::Result<Vec<Decided>> {
        block_on(read_on(connection))
    }

    fn does(&self, connection: &Connection, decision: &Decision) -> Result<(), NotDone> {
        block_on(done_on(connection, decision))
    }
}

pub fn permissions(
    told: impl Fn(Told<Vec<Decided>, Decision>) -> bool + Send + 'static,
) -> Asks<Decision> {
    served(Store, || block_on(Connection::session()), told)
}

async fn looked_up(
    connection: &Connection,
    permission: Permission,
) -> zbus::Result<HashMap<String, Vec<String>>> {
    let store = Proxy::new(connection, NAME, PATH, NAME).await?;
    let found: zbus::Result<(HashMap<String, Vec<String>>, OwnedVariant)> = store
        .call("Lookup", &(permission.table(), permission.key()))
        .await;

    match found {
        Ok((apps, _)) => Ok(apps),

        Err(zbus::Error::MethodError(name, ..)) if name.as_str() == NOT_ASKED_FOR_YET => {
            Ok(HashMap::new())
        }

        Err(error) => Err(error),
    }
}

async fn read_on(connection: &Connection) -> zbus::Result<Vec<Decided>> {
    let mut decided = Vec::new();

    for permission in Permission::ALL {
        let apps = looked_up(connection, permission).await?;
        let mut of_this: Vec<Decided> = apps
            .into_iter()
            .filter_map(|(app, said)| {
                Some(Decided {
                    permission,
                    is_allowed: permission.is_allowed_by(&said)?,
                    app,
                })
            })
            .collect();

        of_this.sort_by(|one, other| one.app.cmp(&other.app));
        decided.extend(of_this);
    }

    Ok(decided)
}

async fn done_on(connection: &Connection, decision: &Decision) -> Result<(), NotDone> {
    const MAKING_THE_TABLE: bool = true;

    let Decision {
        permission,
        app,
        allowed,
    } = decision;
    let service = (NAME, PATH, NAME);
    let (table, id) = (permission.table(), permission.key());

    match allowed {
        Some(allowed) => {
            let before = looked_up(connection, *permission)
                .await?
                .remove(app)
                .unwrap_or_default();
            let words = permission.written(*allowed, &before);

            called(
                connection,
                service,
                "SetPermission",
                &(table, MAKING_THE_TABLE, id, app, words),
            )
            .await
        }

        None => called(connection, service, "DeletePermission", &(table, id, app)).await,
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, sync::Arc};

    use parking_lot::Mutex;
    use zbus::{Variant, block_on, connection::Builder, interface};

    use super::{Decided, Decision, Permission, done_on, read_on};
    use crate::private_bus::Bus;

    type Tables = Arc<Mutex<HashMap<(String, String), HashMap<String, Vec<String>>>>>;

    struct Kept(Tables);

    #[derive(Debug, zbus::DBusError)]
    #[zbus(prefix = "org.freedesktop.portal.Error")]
    enum Missing {
        NotFound(String),
    }

    #[interface(name = "org.freedesktop.impl.portal.PermissionStore")]
    impl Kept {
        fn lookup(
            &self,
            table: String,
            id: String,
        ) -> Result<(HashMap<String, Vec<String>>, Variant<'static>), Missing> {
            let apps = self.0.lock().get(&(table, id)).cloned();

            apps.map(|apps| (apps, Variant::from(0_u8)))
                .ok_or_else(|| Missing::NotFound("no such entry".to_owned()))
        }

        fn set_permission(
            &self,
            table: String,
            _create: bool,
            id: String,
            app: String,
            permissions: Vec<String>,
        ) {
            self.0
                .lock()
                .entry((table, id))
                .or_default()
                .insert(app, permissions);
        }

        fn delete_permission(&self, table: String, id: String, app: String) {
            if let Some(apps) = self.0.lock().get_mut(&(table, id)) {
                apps.remove(&app);
            }
        }
    }

    fn words(said: &[&str]) -> Vec<String> {
        said.iter().map(|word| (*word).to_owned()).collect()
    }

    fn decided(permission: Permission, app: &str, is_allowed: bool) -> Decided {
        Decided {
            permission,
            app: app.to_owned(),
            is_allowed,
        }
    }

    #[test]
    fn what_the_portal_keeps_is_read_changed_and_forgotten() {
        const MAIL: &str = "org.example.Mail";

        let bus = Bus::new("permissions");
        let tables = Tables::default();

        tables.lock().insert(
            ("devices".to_owned(), "camera".to_owned()),
            [
                (MAIL.to_owned(), words(&["yes"])),
                (String::new(), words(&["ask"])),
            ]
            .into(),
        );
        tables.lock().insert(
            ("location".to_owned(), "location".to_owned()),
            [(MAIL.to_owned(), words(&["CITY", "42"]))].into(),
        );

        let served = block_on(
            Builder::address(bus.address.as_str())
                .name(super::NAME)
                .serve_at(super::PATH, Kept(Arc::clone(&tables)))
                .build(),
        )
        .unwrap();
        let ours = bus.joined();
        let read = || block_on(read_on(&ours)).unwrap();
        let decide = |permission, allowed| {
            let decision = Decision {
                permission,
                app: MAIL.to_owned(),
                allowed,
            };

            block_on(done_on(&ours, &decision)).unwrap();
        };
        let kept = |table: &str, id: &str| {
            tables.lock()[&(table.to_owned(), id.to_owned())]
                .get(MAIL)
                .cloned()
        };

        assert_eq!(
            read(),
            [
                decided(Permission::Camera, MAIL, true),
                decided(Permission::Location, MAIL, true),
            ]
        );

        decide(Permission::Camera, Some(false));
        decide(Permission::Location, Some(false));

        assert_eq!(kept("devices", "camera"), Some(words(&["no"])));
        assert_eq!(kept("location", "location"), Some(words(&["NONE", "42"])));

        decide(Permission::Location, Some(true));

        assert_eq!(kept("location", "location"), Some(words(&["EXACT", "42"])));

        decide(Permission::Wallpaper, Some(true));
        decide(Permission::Background, Some(false));

        assert_eq!(kept("wallpaper", "wallpaper"), Some(words(&["yes"])));
        assert_eq!(kept("background", "background"), Some(words(&["no"])));

        decide(Permission::Wallpaper, None);
        decide(Permission::Background, None);
        decide(Permission::Microphone, Some(true));
        decide(Permission::Camera, None);

        assert_eq!(kept("devices", "camera"), None);
        assert_eq!(
            read(),
            [
                decided(Permission::Microphone, MAIL, true),
                decided(Permission::Location, MAIL, true),
            ]
        );

        drop(served);
    }
}
