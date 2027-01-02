use std::{
    collections::BTreeMap,
    env,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
};

use parking_lot::Mutex;
use vde_config::{Gamepad, Macro};
#[cfg(test)]
use vde_pads::HotplugSource;
use vde_pads::{
    AbsSetter, FactoryAbsCache, GamepadInfo, LinuxAbsSetter, SessionEnvironment, Watcher,
    apply_all, write_session_env_file,
};
use zbus::{Connection, block_on};

use crate::{macro_pads::MacroPadListener, surroundings};

type Publish = Arc<dyn Fn(&SessionEnvironment) + Send + Sync>;
type OpenSetter = Arc<dyn Fn(&GamepadInfo) -> vde_pads::Result<Box<dyn AbsSetter>> + Send + Sync>;

struct Inner {
    settings: BTreeMap<String, Gamepad>,
    macros: Vec<Macro>,
    macro_pads: MacroPadListener,
    pads: Vec<GamepadInfo>,
    cache: FactoryAbsCache,
    last_env: SessionEnvironment,
    published_once: bool,
    runtime_dir: Option<PathBuf>,
    open_setter: OpenSetter,
}

pub struct Pads {
    inner: Arc<Mutex<Inner>>,
    watcher: Option<Watcher>,
    publish_tx: Option<Sender<SessionEnvironment>>,
    publisher: Option<JoinHandle<()>>,
}

impl Pads {
    pub fn watch(bus: Connection, initial: &BTreeMap<String, Gamepad>, macros: &[Macro]) -> Self {
        let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let publish: Publish = Arc::new(move |env| {
            if let Err(error) = block_on(surroundings::update_gamepad_environment(&bus, env)) {
                eprintln!("vde-portal: gamepad environment was not updated on the bus: {error}");
            }
        });
        let open_setter: OpenSetter =
            Arc::new(|pad| Ok(Box::new(LinuxAbsSetter::open(&pad.node)?)));

        let (publish_tx, publisher) = spawn_publisher(publish);
        let cache = runtime_dir
            .as_deref()
            .map(FactoryAbsCache::load)
            .unwrap_or_default();
        let inner = Arc::new(Mutex::new(Inner {
            settings: initial.clone(),
            macros: macros.to_vec(),
            macro_pads: MacroPadListener::new(),
            pads: Vec::new(),
            cache,
            last_env: SessionEnvironment::default(),
            published_once: false,
            runtime_dir,
            open_setter,
        }));

        let watcher_inner = Arc::clone(&inner);
        let watcher_tx = publish_tx.clone();

        let watcher = match Watcher::start(move |pads| {
            let pending = {
                let mut guard = watcher_inner.lock();

                guard.pads = pads;
                guard.sync()
            };

            if let Some(env) = pending {
                let _ = watcher_tx.send(env);
            }
        }) {
            Ok(watcher) => Some(watcher),

            Err(error) => {
                eprintln!("vde-portal: gamepads coming and going are not watched: {error}");

                let pending = {
                    let mut guard = inner.lock();

                    guard.pads = vde_pads::discover();
                    guard.sync()
                };

                if let Some(env) = pending {
                    let _ = publish_tx.send(env);
                }

                None
            }
        };

        Self {
            inner,
            watcher,
            publish_tx: Some(publish_tx),
            publisher: Some(publisher),
        }
    }

    #[cfg(test)]
    fn watch_with(
        source: impl HotplugSource,
        initial: &BTreeMap<String, Gamepad>,
        runtime_dir: Option<PathBuf>,
        open_setter: OpenSetter,
        publish: Publish,
    ) -> Self {
        let (publish_tx, publisher) = spawn_publisher(publish);
        let cache = runtime_dir
            .as_deref()
            .map(FactoryAbsCache::load)
            .unwrap_or_default();
        let inner = Arc::new(Mutex::new(Inner {
            settings: initial.clone(),
            macros: Vec::new(),
            macro_pads: MacroPadListener::new(),
            pads: Vec::new(),
            cache,
            last_env: SessionEnvironment::default(),
            published_once: false,
            runtime_dir,
            open_setter,
        }));

        let watcher_inner = Arc::clone(&inner);
        let watcher_tx = publish_tx.clone();

        let watcher = Watcher::with_source(source, move |pads| {
            let pending = {
                let mut guard = watcher_inner.lock();

                guard.pads = pads;
                guard.sync()
            };

            if let Some(env) = pending {
                let _ = watcher_tx.send(env);
            }
        });

        Self {
            inner,
            watcher: Some(watcher),
            publish_tx: Some(publish_tx),
            publisher: Some(publisher),
        }
    }

    pub fn settled(&self, settings: &BTreeMap<String, Gamepad>, macros: &[Macro]) {
        let pending = {
            let mut guard = self.inner.lock();

            if guard.settings == *settings && guard.macros == macros {
                return;
            }

            guard.settings = settings.clone();
            guard.macros = macros.to_vec();
            guard.sync()
        };

        if let Some(env) = pending
            && let Some(tx) = &self.publish_tx
        {
            let _ = tx.send(env);
        }
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        drop(self.watcher.take());

        {
            let mut guard = self.inner.lock();

            guard.macro_pads.close_all();

            let pads = guard.pads.clone();
            let open_setter = Arc::clone(&guard.open_setter);

            guard.cache.restore_all(&pads, |pad| open_setter(pad));

            if let Some(runtime_dir) = &guard.runtime_dir {
                let _ = guard.cache.save(runtime_dir);
                let _ = write_session_env_file(runtime_dir, &SessionEnvironment::default());
            }
        }

        drop(self.publish_tx.take());

        if let Some(publisher) = self.publisher.take() {
            let _ = publisher.join();
        }
    }
}

impl Inner {
    fn sync(&mut self) -> Option<SessionEnvironment> {
        let open_setter = Arc::clone(&self.open_setter);

        let has_learned = self
            .cache
            .remember_before_a_change(&self.pads, &self.settings, |pad| open_setter(pad));

        if has_learned {
            self.keep_the_factory_ranges();
        }

        let env = apply_all(&self.pads, &self.settings, &mut self.cache, |pad| {
            open_setter(pad)
        });

        self.macro_pads
            .sync(&self.pads, &self.settings, &self.macros);

        self.keep_the_factory_ranges();

        if let Some(runtime_dir) = &self.runtime_dir
            && let Err(error) = write_session_env_file(runtime_dir, &env)
        {
            eprintln!("vde-portal: gamepad environment file was not written: {error}");
        }

        if self.published_once && env == self.last_env {
            return None;
        }

        self.published_once = true;
        self.last_env = env.clone();
        Some(env)
    }

    fn keep_the_factory_ranges(&self) {
        if let Some(runtime_dir) = &self.runtime_dir
            && let Err(error) = self.cache.save(runtime_dir)
        {
            eprintln!("vde-portal: gamepad factory range cache was not written: {error}");
        }
    }
}

fn spawn_publisher(publish: Publish) -> (Sender<SessionEnvironment>, JoinHandle<()>) {
    let (tx, rx) = channel::<SessionEnvironment>();
    let handle = thread::spawn(move || {
        while let Ok(env) = rx.recv() {
            publish(&env);
        }
    });

    (tx, handle)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeMap,
        env, fs,
        path::PathBuf,
        process,
        sync::{
            Arc,
            atomic::{AtomicU32, Ordering},
            mpsc::channel,
        },
        thread,
        time::{Duration, Instant},
    };

    use evdev::{AbsoluteAxisCode, KeyCode};
    use parking_lot::Mutex;
    use vde_config::{Gamepad, GamepadButton, StickSettings};
    use vde_pads::{
        AbsSetter, Access, Bits, Bus, DriverConvention, FactoryAbsCache, GamepadId, GamepadInfo,
        HardwareId, Kind, MemoryAbsSetter, RawAbsInfo, SessionEnvironment, StandInHotplug,
        VENDOR_MICROSOFT, read_session_env_file,
    };

    use super::{OpenSetter, Pads};

    struct SharedSetter(Arc<MemoryAbsSetter>);

    impl AbsSetter for SharedSetter {
        fn get_abs(&self, axis: AbsoluteAxisCode) -> vde_pads::Result<RawAbsInfo> {
            self.0.get_abs(axis)
        }

        fn set_abs(&self, axis: AbsoluteAxisCode, info: RawAbsInfo) -> vde_pads::Result<()> {
            self.0.set_abs(axis, info)
        }
    }

    struct ChangedOnlyOnceKept {
        device: Arc<MemoryAbsSetter>,
        kept: PathBuf,
    }

    impl AbsSetter for ChangedOnlyOnceKept {
        fn get_abs(&self, axis: AbsoluteAxisCode) -> vde_pads::Result<RawAbsInfo> {
            self.device.get_abs(axis)
        }

        fn set_abs(&self, axis: AbsoluteAxisCode, info: RawAbsInfo) -> vde_pads::Result<()> {
            assert!(self.kept.exists(), "the factory range is not kept yet");

            self.device.set_abs(axis, info)
        }
    }

    fn temp_runtime(label: &str) -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);

        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let runtime =
            env::temp_dir().join(format!("vde-portal-pads-{label}-{}-{id}", process::id()));

        let _ = fs::remove_dir_all(&runtime);

        fs::create_dir_all(&runtime).unwrap();
        runtime
    }

    fn sample_pad(node: &str, connection_key: &str) -> GamepadInfo {
        let hw = HardwareId {
            bus: 0x0003,
            vendor: VENDOR_MICROSOFT,
            product: 0x0b12,
            version: 0x050f,
        };

        GamepadInfo {
            id: GamepadId::from_hardware(Some("aa:bb:cc:dd:ee:ff"), hw),
            connection_key: connection_key.to_owned(),
            name: "Xbox Series Controller".to_owned(),
            node: PathBuf::from(node),
            sysfs_path: PathBuf::from("/sys/class/input/event10/device"),
            hardware: hw,
            bus: Bus::Usb,
            driver: Some("xpad".to_owned()),
            kind: Kind::Xbox,
            convention: DriverConvention::XboxLabel,
            face_labels: Kind::Xbox.face_labels(),
            battery: None,
            companions: Vec::new(),
            access: Access::ReadWrite,
            supported_keys: [KeyCode::BTN_SOUTH.0, KeyCode::BTN_EAST.0]
                .into_iter()
                .collect::<Bits>(),
            supported_abs: [AbsoluteAxisCode::ABS_X.0, AbsoluteAxisCode::ABS_Y.0]
                .into_iter()
                .collect::<Bits>(),
            supported_ff: Bits::default(),
        }
    }

    #[test]
    fn settings_are_applied_on_start_reapplied_on_replug_and_cleared_on_reset() {
        let runtime = temp_runtime("replug");
        let pad_a = sample_pad("/dev/input/event10", "input10");
        let pad_b = sample_pad("/dev/input/event14", "input14");
        let base_abs = RawAbsInfo {
            value: 0,
            min: -32768,
            max: 32767,
            fuzz: 16,
            flat: 128,
            resolution: 0,
        };
        let setter_a = Arc::new(MemoryAbsSetter::new([
            (AbsoluteAxisCode::ABS_X, base_abs),
            (AbsoluteAxisCode::ABS_Y, base_abs),
        ]));
        let setter_b = Arc::new(MemoryAbsSetter::new([
            (AbsoluteAxisCode::ABS_X, base_abs),
            (AbsoluteAxisCode::ABS_Y, base_abs),
        ]));
        let a_ref = Arc::clone(&setter_a);
        let b_ref = Arc::clone(&setter_b);

        let open_setter: OpenSetter = Arc::new(move |pad: &GamepadInfo| {
            if pad.connection_key == "input10" {
                Ok(Box::new(SharedSetter(Arc::clone(&a_ref))))
            } else {
                Ok(Box::new(SharedSetter(Arc::clone(&b_ref))))
            }
        });

        let published = Arc::new(Mutex::new(Vec::<SessionEnvironment>::new()));
        let pub_cb = Arc::clone(&published);
        let tuned = Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.25,
                ..StickSettings::default()
            },
            buttons: BTreeMap::from([(GamepadButton::South, GamepadButton::East)]),
            ..Gamepad::default()
        };
        let initial_settings = BTreeMap::from([(pad_a.id.as_str().to_owned(), tuned)]);
        let (source, control) = StandInHotplug::pair(vec![pad_a]);

        let pads = Pads::watch_with(
            source,
            &initial_settings,
            Some(runtime.clone()),
            open_setter,
            Arc::new(move |env| pub_cb.lock().push(env.clone())),
        );

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline && published.lock().is_empty() {
            thread::sleep(Duration::from_millis(5));
        }

        assert!(setter_a.current(AbsoluteAxisCode::ABS_X).unwrap().flat > 8000);
        assert_eq!(read_session_env_file(&runtime).len(), 2);

        control.update(Vec::new());
        control.update(vec![pad_b]);

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline
            && setter_b.current(AbsoluteAxisCode::ABS_X).unwrap().flat == 128
        {
            thread::sleep(Duration::from_millis(5));
        }

        assert!(setter_b.current(AbsoluteAxisCode::ABS_X).unwrap().flat > 8000);

        pads.settled(&BTreeMap::new(), &[]);

        assert_eq!(setter_b.current(AbsoluteAxisCode::ABS_X).unwrap(), base_abs);
        assert!(read_session_env_file(&runtime).is_empty());

        drop(pads);

        let _ = fs::remove_dir_all(&runtime);
    }

    #[test]
    fn restarting_pads_after_clean_drop_or_crash_keeps_factory_range_and_resets_cleanly() {
        let runtime = temp_runtime("restart");
        let pad = sample_pad("/dev/input/event10", "input42");
        let factory = RawAbsInfo {
            value: 0,
            min: -32768,
            max: 32767,
            fuzz: 16,
            flat: 128,
            resolution: 0,
        };
        let kernel_device = Arc::new(MemoryAbsSetter::new([
            (AbsoluteAxisCode::ABS_X, factory),
            (AbsoluteAxisCode::ABS_Y, factory),
        ]));
        let make_setter = |dev: &Arc<MemoryAbsSetter>| -> OpenSetter {
            let dev = Arc::clone(dev);

            let kept = FactoryAbsCache::cache_path(&runtime);

            Arc::new(move |_| {
                Ok(Box::new(ChangedOnlyOnceKept {
                    device: Arc::clone(&dev),
                    kept: kept.clone(),
                }))
            })
        };
        let tuned = Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.2,
                outer_dead_zone: 0.1,
                ..StickSettings::default()
            },
            ..Gamepad::default()
        };

        let settings = BTreeMap::from([(pad.id.as_str().to_owned(), tuned)]);

        let (source1, _c1) = StandInHotplug::pair(vec![pad.clone()]);
        let pads1 = Pads::watch_with(
            source1,
            &settings,
            Some(runtime.clone()),
            make_setter(&kernel_device),
            Arc::new(|_| {}),
        );

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline
            && kernel_device.current(AbsoluteAxisCode::ABS_X).unwrap() == factory
        {
            thread::sleep(Duration::from_millis(5));
        }

        let first_trimmed = kernel_device.current(AbsoluteAxisCode::ABS_X).unwrap();

        assert!(first_trimmed.max < factory.max);
        assert!(FactoryAbsCache::cache_path(&runtime).exists());

        let persisted_before_drop = fs::read(FactoryAbsCache::cache_path(&runtime)).unwrap();

        drop(pads1);

        assert_eq!(
            kernel_device.current(AbsoluteAxisCode::ABS_X).unwrap(),
            factory
        );
        assert!(!FactoryAbsCache::cache_path(&runtime).exists());

        let (source2, _c2) = StandInHotplug::pair(vec![pad.clone()]);
        let pads2 = Pads::watch_with(
            source2,
            &settings,
            Some(runtime.clone()),
            make_setter(&kernel_device),
            Arc::new(|_| {}),
        );

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline
            && kernel_device.current(AbsoluteAxisCode::ABS_X).unwrap() == factory
        {
            thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(
            kernel_device.current(AbsoluteAxisCode::ABS_X).unwrap(),
            first_trimmed
        );

        drop(pads2);

        let crashed_kernel = Arc::new(MemoryAbsSetter::new([
            (AbsoluteAxisCode::ABS_X, first_trimmed),
            (AbsoluteAxisCode::ABS_Y, first_trimmed),
        ]));

        fs::create_dir_all(FactoryAbsCache::cache_path(&runtime).parent().unwrap()).unwrap();
        fs::write(FactoryAbsCache::cache_path(&runtime), persisted_before_drop).unwrap();

        let (source3, _c3) = StandInHotplug::pair(vec![pad]);
        let pads3 = Pads::watch_with(
            source3,
            &settings,
            Some(runtime.clone()),
            make_setter(&crashed_kernel),
            Arc::new(|_| {}),
        );

        thread::sleep(Duration::from_millis(40));

        assert_eq!(
            crashed_kernel.current(AbsoluteAxisCode::ABS_X).unwrap(),
            first_trimmed
        );

        pads3.settled(&BTreeMap::new(), &[]);

        assert_eq!(
            crashed_kernel.current(AbsoluteAxisCode::ABS_X).unwrap(),
            factory
        );

        drop(pads3);

        let _ = fs::remove_dir_all(&runtime);
    }

    #[test]
    fn slow_bus_publish_runs_outside_lock_in_order_without_blocking_settled() {
        let runtime = temp_runtime("slow-bus");
        let pad = sample_pad("/dev/input/event10", "input55");
        let factory = RawAbsInfo {
            value: 0,
            min: -32768,
            max: 32767,
            fuzz: 16,
            flat: 128,
            resolution: 0,
        };
        let setter = Arc::new(MemoryAbsSetter::new([
            (AbsoluteAxisCode::ABS_X, factory),
            (AbsoluteAxisCode::ABS_Y, factory),
        ]));
        let open_setter: OpenSetter =
            Arc::new(move |_| Ok(Box::new(SharedSetter(Arc::clone(&setter)))));

        let (entered_tx, entered_rx) = channel::<()>();
        let (release_tx, release_rx) = channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let entered_tx = Mutex::new(Some(entered_tx));
        let seen = Arc::new(Mutex::new(Vec::<SessionEnvironment>::new()));
        let seen_cb = Arc::clone(&seen);

        let (source, _control) = StandInHotplug::pair(vec![pad.clone()]);
        let pads = Pads::watch_with(
            source,
            &BTreeMap::new(),
            Some(runtime.clone()),
            open_setter,
            Arc::new(move |env| {
                if let Some(tx) = entered_tx.lock().take() {
                    let _ = tx.send(());
                    let _ = release_rx.lock().recv();
                }

                seen_cb.lock().push(env.clone());
            }),
        );

        entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();

        let tuned_one = BTreeMap::from([(
            pad.id.as_str().to_owned(),
            Gamepad {
                left_stick: StickSettings {
                    inner_dead_zone: 0.15,
                    ..StickSettings::default()
                },
                ..Gamepad::default()
            },
        )]);
        let tuned_two = BTreeMap::from([(
            pad.id.as_str().to_owned(),
            Gamepad {
                left_stick: StickSettings {
                    inner_dead_zone: 0.15,
                    ..StickSettings::default()
                },
                buttons: BTreeMap::from([(GamepadButton::South, GamepadButton::East)]),
                ..Gamepad::default()
            },
        )]);

        let started = Instant::now();

        pads.settled(&tuned_one, &[]);
        pads.settled(&tuned_two, &[]);

        assert!(started.elapsed() < Duration::from_millis(100));

        release_tx.send(()).unwrap();
        drop(pads);

        let seen = seen.lock();

        assert_eq!(seen.len(), 3);
        assert!(seen[0].is_empty());
        assert!(seen[1].sdl_linux_deadzones && seen[1].sdl_gamecontrollerconfig.is_none());
        assert!(seen[2].sdl_linux_deadzones && seen[2].sdl_gamecontrollerconfig.is_some());

        let _ = fs::remove_dir_all(&runtime);
    }
}
