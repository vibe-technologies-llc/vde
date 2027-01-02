use std::{future::Future, num::NonZeroUsize, sync::Arc, time::Duration};

use smol::{Timer, future, lock::Mutex};
use zbus::{Connection, OwnedVariant, Variant, connection::Builder};

pub const A11Y_BUS: &str = "org.a11y.Bus";
pub const A11Y_AT: &str = "/org/a11y/bus";
pub const A11Y_STATUS: &str = "org.a11y.Status";
pub const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
pub const REGISTRY: &str = "org.a11y.atspi.Registry";
pub const REGISTRY_AT: &str = "/org/a11y/atspi/registry";
pub const ROOT_AT: &str = "/org/a11y/atspi/accessible/root";
pub const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
pub const ACTION: &str = "org.a11y.atspi.Action";
pub const COMPONENT: &str = "org.a11y.atspi.Component";
pub const EVENT_OBJECT: &str = "org.a11y.atspi.Event.Object";
pub const COORD_WINDOW: u32 = 1;

pub const BUS_DEADLINE: Duration = Duration::from_millis(500);
pub const WAITING_MESSAGES: NonZeroUsize = NonZeroUsize::MIN.saturating_add(255);
pub const MOST_EXTENT: i32 = 32_768;
pub const MOST_NAME: usize = 255;
pub const MOST_PATH: usize = 1024;

#[derive(Default)]
struct LeaseState {
    active: usize,
    restore_to: Option<bool>,
}

pub struct A11yHub {
    session: Connection,
    state: Mutex<LeaseState>,
}

pub struct A11yLease {
    hub: Arc<A11yHub>,
    just_enabled: bool,
    released: bool,
}

impl A11yHub {
    pub fn over(session: &Connection) -> Arc<Self> {
        Arc::new(Self {
            session: session.clone(),
            state: Mutex::new(LeaseState::default()),
        })
    }

    pub async fn acquire(self: &Arc<Self>) -> A11yLease {
        let mut state = self.state.lock().await;
        let mut just_enabled = false;

        if state.active == 0 {
            let before = status(&self.session, "IsEnabled").await;

            if before == Some(false) {
                write_is_enabled(&self.session, true).await;
                state.restore_to = Some(false);
                just_enabled = true;
            } else {
                state.restore_to = None;
            }
        }

        state.active += 1;

        A11yLease {
            hub: Arc::clone(self),
            just_enabled,
            released: false,
        }
    }

    pub async fn connect(&self) -> Option<Connection> {
        let address = a11y_address(&self.session).await?;

        with_deadline(
            BUS_DEADLINE,
            Builder::address(address.as_str())
                .max_queued(WAITING_MESSAGES)
                .build(),
        )
        .await?
        .ok()
    }

    async fn release_one(&self) {
        let mut state = self.state.lock().await;

        state.active = state.active.saturating_sub(1);

        if state.active > 0 {
            return;
        }

        let Some(before) = state.restore_to.take() else {
            return;
        };

        let does_a_screen_reader_run =
            status(&self.session, "ScreenReaderEnabled").await == Some(true);

        if !does_a_screen_reader_run {
            write_is_enabled(&self.session, before).await;
        }
    }
}

impl A11yLease {
    pub const fn was_just_enabled(&self) -> bool {
        self.just_enabled
    }

    pub async fn release(mut self) {
        if !self.released {
            self.released = true;
            self.hub.release_one().await;
        }
    }
}

impl Drop for A11yLease {
    fn drop(&mut self) {
        if !self.released {
            self.released = true;
            zbus::block_on(self.hub.release_one());
        }
    }
}

pub async fn with_deadline<T>(deadline: Duration, work: impl Future<Output = T>) -> Option<T> {
    future::or(async { Some(work.await) }, async {
        Timer::after(deadline).await;
        None
    })
    .await
}

pub async fn status(session: &Connection, property: &str) -> Option<bool> {
    let reply = with_deadline(
        BUS_DEADLINE,
        session.call_method(
            Some(A11Y_BUS),
            A11Y_AT,
            Some(PROPERTIES),
            "Get",
            &(A11Y_STATUS, property),
        ),
    )
    .await?
    .ok()?;
    let value: OwnedVariant = reply.body().deserialize().ok()?;

    value.downcast_ref::<bool>().ok()
}

pub async fn write_is_enabled(session: &Connection, enabled: bool) {
    let _ = with_deadline(
        BUS_DEADLINE,
        session.call_method(
            Some(A11Y_BUS),
            A11Y_AT,
            Some(PROPERTIES),
            "Set",
            &(A11Y_STATUS, "IsEnabled", Variant::from(enabled)),
        ),
    )
    .await;
}

pub async fn a11y_address(session: &Connection) -> Option<String> {
    let reply = with_deadline(
        BUS_DEADLINE,
        session.call_method(Some(A11Y_BUS), A11Y_AT, Some(A11Y_BUS), "GetAddress", &()),
    )
    .await?
    .ok()?;
    let address: String = reply.body().deserialize().ok()?;

    (!address.is_empty() && address.len() <= MOST_PATH).then_some(address)
}

pub fn valid_extents((x, y, width, height): (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    let is_valid = width > 0
        && height > 0
        && (-MOST_EXTENT..=MOST_EXTENT).contains(&x)
        && (-MOST_EXTENT..=MOST_EXTENT).contains(&y)
        && width <= MOST_EXTENT
        && height <= MOST_EXTENT
        && x.checked_add(width).is_some()
        && y.checked_add(height).is_some();

    is_valid.then_some((x, y, width, height))
}
