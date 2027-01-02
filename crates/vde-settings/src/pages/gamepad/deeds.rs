use std::{fmt, sync::Arc};

use parking_lot::Mutex;
use vde_config::Gamepad;
use vde_pads::{GamepadInfo, LiveOptions, LivePad, MotorGuard, PadState, Result, Watcher};

pub type WatchPads =
    Arc<dyn Fn(Box<dyn FnMut(Vec<GamepadInfo>) + Send>) -> Result<Watcher> + Send + Sync>;

pub type OpenPad = Arc<
    dyn Fn(&GamepadInfo, Gamepad, LiveOptions, Box<dyn FnMut(PadState) + Send>) -> Result<LivePad>
        + Send
        + Sync,
>;

#[derive(Clone)]
pub struct Door {
    watch: WatchPads,
    open: OpenPad,
}

impl Door {
    pub fn of_this_computer() -> Self {
        Self {
            watch: Arc::new(Watcher::start),
            open: Arc::new(LivePad::open),
        }
    }

    #[cfg(test)]
    pub fn through(
        watch: impl Fn(Box<dyn FnMut(Vec<GamepadInfo>) + Send>) -> Result<Watcher>
        + Send
        + Sync
        + 'static,
        open: impl Fn(
            &GamepadInfo,
            Gamepad,
            LiveOptions,
            Box<dyn FnMut(PadState) + Send>,
        ) -> Result<LivePad>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            watch: Arc::new(watch),
            open: Arc::new(open),
        }
    }

    pub fn watch(
        &self,
        on_change: impl FnMut(Vec<GamepadInfo>) + Send + 'static,
    ) -> Option<Watcher> {
        match (self.watch)(Box::new(on_change)) {
            Ok(watcher) => Some(watcher),

            Err(error) => {
                eprintln!("vde-settings: gamepad watcher could not start: {error}");
                None
            }
        }
    }

    pub fn open(
        &self,
        info: &GamepadInfo,
        settings: Gamepad,
        options: LiveOptions,
        on_change: impl FnMut(PadState) + Send + 'static,
    ) -> Result<LivePad> {
        (self.open)(info, settings, options, Box::new(on_change))
    }
}

pub struct OneShot<T>(Arc<Mutex<Option<T>>>);

impl<T> Clone for OneShot<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> OneShot<T> {
    pub fn of(value: T) -> Self {
        Self(Arc::new(Mutex::new(Some(value))))
    }

    pub fn take(&self) -> Option<T> {
        self.0.lock().take()
    }
}

impl<T> fmt::Debug for OneShot<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OneShot")
    }
}

pub type OpenedPad = OneShot<Arc<LivePad>>;
pub type ActiveMotor = OneShot<MotorGuard>;
