use std::fs;

use zbus::{Connection, OwnedVariant, Variant};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const APPS: &str = "app.slice";
const KILLS: &str = "kill";

pub async fn settled(bus: &Connection, is_wanted: bool) -> zbus::Result<()> {
    const WHEN_SWAP_IS_FULL: &str = "ManagedOOMSwap";
    const WHEN_APPS_STALL: &str = "ManagedOOMMemoryPressure";
    const HOW_MUCH_THEY_STALL: &str = "ManagedOOMMemoryPressureLimit";
    const FOUR_FIFTHS: u32 = (u32::MAX as u64 * 4 / 5) as u32;
    const LEFT_TO_OTHERS: &str = "auto";

    if is_wanted && !can_be_guarded() {
        return Ok(());
    }

    let is_guarded =
        says(bus, WHEN_SWAP_IS_FULL).await? == KILLS && says(bus, WHEN_APPS_STALL).await? == KILLS;

    if is_guarded == is_wanted {
        return Ok(());
    }

    let does = if is_wanted { KILLS } else { LEFT_TO_OTHERS };
    let mut properties: Vec<(&str, Variant<'_>)> = vec![
        (WHEN_SWAP_IS_FULL, does.into()),
        (WHEN_APPS_STALL, does.into()),
    ];

    if is_wanted {
        properties.push((HOW_MUCH_THEY_STALL, FOUR_FIFTHS.into()));
    }

    bus.call_method(
        Some(SYSTEMD),
        "/org/freedesktop/systemd1",
        Some("org.freedesktop.systemd1.Manager"),
        "SetUnitProperties",
        &(APPS, true, properties),
    )
    .await
    .map(drop)
}

async fn says(bus: &Connection, property: &str) -> zbus::Result<String> {
    let said: OwnedVariant = bus
        .call_method(
            Some(SYSTEMD),
            "/org/freedesktop/systemd1/unit/app_2eslice",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.freedesktop.systemd1.Slice", property),
        )
        .await?
        .body()
        .deserialize()?;

    String::try_from(said)
}

fn can_be_guarded() -> bool {
    fs::read("/proc/1/cgroup").is_ok()
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, os::unix::net::UnixStream, sync::Arc};

    use parking_lot::Mutex;
    use zbus::{Guid, OwnedVariant, block_on, connection::Builder, interface};

    use super::settled;

    type Said = Arc<Mutex<HashMap<String, String>>>;

    struct Systemd(Said, Arc<Mutex<u32>>);

    struct Apps(Said);

    #[interface(name = "org.freedesktop.systemd1.Manager")]
    impl Systemd {
        fn set_unit_properties(
            &self,
            name: String,
            only_until_it_restarts: bool,
            properties: Vec<(String, OwnedVariant)>,
        ) {
            assert_eq!((name.as_str(), only_until_it_restarts), ("app.slice", true));

            *self.1.lock() += 1;

            for (name, said) in properties {
                if let Ok(said) = String::try_from(said) {
                    self.0.lock().insert(name, said);
                }
            }
        }
    }

    #[interface(name = "org.freedesktop.systemd1.Slice")]
    impl Apps {
        #[zbus(property, name = "ManagedOOMSwap")]
        fn swap(&self) -> String {
            self.0.lock()["ManagedOOMSwap"].clone()
        }

        #[zbus(property, name = "ManagedOOMMemoryPressure")]
        fn pressure(&self) -> String {
            self.0.lock()["ManagedOOMMemoryPressure"].clone()
        }
    }

    #[test]
    fn apps_are_watched_as_the_person_wants_it_and_asked_for_only_once() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let said = Said::default();
        let times = Arc::<Mutex<u32>>::default();

        for name in ["ManagedOOMSwap", "ManagedOOMMemoryPressure"] {
            said.lock().insert(name.to_owned(), "auto".to_owned());
        }

        let are_all = |wanted: &str| said.lock().values().all(|said| said == wanted);

        block_on(async {
            let served = Builder::unix_stream(ours)
                .server(Guid::generate())
                .p2p()
                .serve_at(
                    "/org/freedesktop/systemd1",
                    Systemd(Arc::clone(&said), Arc::clone(&times)),
                )
                .serve_at(
                    "/org/freedesktop/systemd1/unit/app_2eslice",
                    Apps(Arc::clone(&said)),
                )
                .build();
            let (served, bus) =
                smol::future::zip(served, Builder::unix_stream(theirs).p2p().build()).await;

            let (_served, bus) = (served.unwrap(), bus.unwrap());

            settled(&bus, false).await.unwrap();

            assert_eq!(*times.lock(), 0);

            settled(&bus, true).await.unwrap();
            settled(&bus, true).await.unwrap();

            assert!(are_all("kill"));
            assert_eq!(*times.lock(), 1);

            settled(&bus, false).await.unwrap();

            assert!(are_all("auto"));
        });
    }
}
