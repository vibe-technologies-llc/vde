use std::{
    collections::{BTreeMap, HashMap, HashSet},
    env, io,
    os::fd::{AsFd, OwnedFd},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
    time::Duration,
};

use jiff::ZonedDateTime;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    net::sockopt::socket_acceptconn,
    process::{Resource, Rlimit, getrlimit, setrlimit},
    time::{ClockId, clock_gettime},
};
use vde_color::{Filter, Measured, Sight};
use vde_config::{
    Bindings, Clicks, Colours, Console, Does, DrawingTablet, Keyboard, NightLight, Numbered, Opens,
    Pace, PenButton, Pointer, Settings, Stands, SuperAlone, SuperScroll, THE_COLOR_PICKER,
    THE_SCREEN_KEYBOARD, THE_SECOND_SCREEN, THE_TASK_MANAGER, Text, TitleBars, TitleButtons, Trial,
    Varies, Watch, When, WishedMode, X11Scale, repeated_by,
};
use vde_core::{Edge, Scale};
use vde_dates::{Place, ZoneWatch, warmth_changes_after};
use vde_input::{
    Chords, Command, Gesture, Input, Keys, Knob, Lights, Manner, Manners, PenManner, Shortcuts,
    Steady, Steer, Steering, Struck, TabletDevice, Touch, TouchManner, Ways, is_held_with_others,
};
use vde_protocol::server::vde_shell_v1::Way;
use vde_render::Writing;
use vde_seat::Permission;
use vde_theme::Wear;
use vde_widgets::Thickness;
use vde_wm::Placement;

use crate::{
    across,
    dusk::{Alarm, Dusk},
    error::{Error, Result},
    graphics::{DrawnAnew, Graphics},
    headsets::lend_the_headsets,
    lens::Lens,
    measured::Profiles,
    measures::Measures,
    monitor::{Monitor, Wishes},
    outside::{
        Device,
        kms::{Found, cards},
        nodes,
        seat::{Control, DeviceId, Event, Plugs, Seat},
    },
    rules::Rules,
    shapes::Pointers,
    shell::{Bars, LensStep, Order, Repeating, Stale, Stride, Unread, is_the_computer_busy},
    speaking::Speaking,
    stage::Stage,
    titles::Letterhead,
    trouble,
    wayland::Wayland,
};

const UNTIL_SCREENS_WOKE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Seat,
    Door,
    Leaving,
    Clients,
    Settings,
    Zone,
    Rules,
    Alarm,
    Profiles,
    Fence,
    Plugs,
    Speaking,
    Card { device: DeviceId },
    Drawing { card: DeviceId, monitor: usize },
    Input { device: DeviceId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Course {
    Stay,
    Leave,
}

struct Server {
    graphics: Vec<Graphics>,
    offers: Option<DeviceId>,
    inputs: HashMap<DeviceId, Device>,
    shortcuts: Shortcuts,
    lit: Lights,
    is_pointer_held: bool,
    wayland: Wayland,
    control: Control,
    settings: Settings,
    watch: Option<Watch>,
    zone: Option<ZoneWatch>,
    rules: Rules,
    plugs: Option<Plugs>,
    seen: HashSet<DeviceId>,
    looks_at: Option<Duration>,
    dusk: Dusk,
    lens: Lens,
    scrolled_by: f64,
    steady: Steady,
    steering: Steering,
    alarm: Option<Alarm>,
    measures: Option<Measures>,
    profiles: Profiles,
    speaking: Option<Speaking>,
}

pub fn served() -> Result<()> {
    if !matches!(socket_acceptconn(io::stdin()), Ok(true)) {
        return Err(Error::NoSocket);
    }

    allow_many_files();

    let door = io::stdin()
        .as_fd()
        .try_clone_to_owned()
        .map_err(|source| Error::Clients { source })?;
    let mut server = Server::over(Seat::current()?.controlled()?, door)?;

    while server.turn()? == Course::Stay {}

    server.wayland.shell.keep_the_sessions_now();
    Ok(())
}

fn permission_to_go_first() -> Option<Permission> {
    if cfg!(feature = "nested") {
        return None;
    }

    Permission::taken_up().unwrap_or_else(|error| {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "the compositor makes no use of its permission to go first"
        );
        None
    })
}

fn go_before_other_programs(permission: Option<Permission>) {
    if cfg!(feature = "nested") {
        return;
    }

    let Some(permission) = permission else {
        return ask_to_go_before_other_programs();
    };

    let went = permission.goes_first();

    if let Err(error) = permission.is_given_back() {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "the compositor keeps its permission to go first"
        );
    }

    match went {
        Ok(nice) => tracing::info!(nice, "the compositor goes before other programs"),

        Err(error) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "the compositor asks another to let it go first"
            );
            ask_to_go_before_other_programs();
        }
    }
}

fn ask_to_go_before_other_programs() {
    let asking = thread::Builder::new()
        .name("priority".to_owned())
        .spawn(|| match vde_seat::go_first() {
            Ok(nice) => tracing::info!(nice, "the compositor goes before other programs"),
            Err(error) => tracing::info!(
                error = &error as &dyn std::error::Error,
                "the compositor takes its turn with other programs"
            ),
        });

    if let Err(error) = asking {
        tracing::info!(
            error = &error as &dyn std::error::Error,
            "the compositor takes its turn with other programs"
        );
    }
}

impl Source {
    fn awaits(self) -> PollFlags {
        if self == Self::Leaving {
            PollFlags::empty()
        } else {
            PollFlags::IN
        }
    }
}

impl Server {
    fn over(control: Control, door: OwnedFd) -> Result<Self> {
        let taken_back = Trial::here().and_then(|trial| trial.take_back());

        if let Err(error) = taken_back {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "screens nobody said yes to stay as they are"
            );
        }

        let watch = Watch::new()
            .inspect_err(|error| {
                tracing::warn!(
                    error = error as &dyn std::error::Error,
                    "changed settings are used from the next session on"
                );
            })
            .ok();
        let settings = understood_settings().unwrap_or_else(|error| {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "the settings are left aside"
            );
            Settings::default()
        });

        settings.speak();

        let mut profiles = Profiles::of_the_person();

        let wishes = wishes_of(&settings, profiles.measured(&settings.screens));
        let mut graphics = Vec::new();

        let permission = permission_to_go_first();

        for path in cards()? {
            graphics.extend(graphics_on(&control, &path, &wishes));
        }

        go_before_other_programs(permission);

        let mut rules = Rules::of_this_machine();

        let permitted = rules.permit(&settings.protocols, &settings.powers);
        let place = place_for(&settings.night_light);
        let dusk = Dusk::over(settings.night_light, place.as_ref(), &ZonedDateTime::now());

        let mut server = Self {
            graphics,
            offers: None,
            inputs: HashMap::new(),
            shortcuts: Shortcuts::default(),
            lit: Lights::default(),
            is_pointer_held: false,
            wayland: Wayland::over(door, keys_of(&settings), permitted)?,
            control,
            settings,
            watch,
            zone: ZoneWatch::new()
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "the night light hears of another time zone minutes later"
                    );
                })
                .ok(),
            rules,
            plugs: Plugs::watched()
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "what is plugged in later is not noticed"
                    );
                })
                .ok(),
            seen: HashSet::new(),
            looks_at: None,
            dusk,
            lens: Lens::default(),
            scrolled_by: 0.0,
            steady: Steady::default(),
            steering: Steering::default(),
            alarm: Alarm::new()
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "the night light does not begin or end by itself"
                    );
                })
                .ok(),
            measures: Measures::asked_for(env::var_os("VDE_MEASURES"), now()),
            profiles,
            speaking: Speaking::on_the_session_bus()
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "a screen reader is not told of title bars and window lists"
                    );
                })
                .ok(),
        };

        server.set_the_alarm(place.as_ref());

        if let Some(path) = env::var_os("VDE_WINDOWS_KEPT_AT") {
            server
                .wayland
                .shell
                .keeps_the_windows_at(path.into(), now());
        }

        if let Some(path) = vde_config::state_file("vde/window-places") {
            server.wayland.shell.keeps_the_places_at(path);
        }

        if let Some(path) = vde_config::state_file("vde/window-sessions") {
            server.wayland.shell.keeps_the_sessions_at(path);
        }

        if let Some(path) = env::var_os("VDE_OPEN_WHILE_THERE_IS") {
            server.wayland.shell.is_open_while_there_is(path.into());
        }

        server
            .wayland
            .shell
            .learns_how_busy_the_computer_is(is_the_computer_busy);
        server.tell_the_shell();
        server.steady_the_keys();
        server.needs_a_card()?;
        server.tell_screens();
        server.offer_the_gpu()?;
        server.find_inputs()?;
        Ok(server)
    }

    fn turn(&mut self) -> Result<Course> {
        const BETWEEN_GLIDES: Duration = Duration::from_millis(4);

        let now = now();

        self.wayland.shell.was_busy_until(now);

        let start = self
            .graphics
            .iter_mut()
            .filter_map(|graphics| graphics.next_start(now))
            .min();

        let looks = self.wayland.shell.has_to_look_at();
        let next = start
            .into_iter()
            .chain(looks)
            .chain(self.inputs.values().filter_map(Device::due))
            .chain(self.looks_at.filter(|_| self.may_look()))
            .chain(self.dusk.due())
            .chain(self.wayland.lets_in_again_at(now))
            .chain(self.steady.due())
            .chain(self.steering.due())
            .chain(self.lens.is_gliding(now).then(|| now + BETWEEN_GLIDES))
            .min();
        let sources = self.wait(next.map(|next| next.saturating_sub(now)))?;

        self.tell_the_time();

        if self.heed_what_was_struck_on_the_screen() == Course::Leave {
            return Ok(Course::Leave);
        }

        for source in sources {
            if self.hear(source)? == Course::Leave {
                return Ok(Course::Leave);
            }
        }

        if self.heed_what_was_struck_on_the_screen() == Course::Leave {
            return Ok(Course::Leave);
        }

        if self.hear_what_is_due() == Course::Leave {
            return Ok(Course::Leave);
        }

        if self.wayland.shell.is_left || self.is_closed() {
            return Ok(Course::Leave);
        }

        self.wayland.shell.tell_what_sticks(self.steady.stuck());
        self.wayland.shell.let_through_what_is_drawn();
        across::carry_over(&mut self.graphics, &mut self.wayland.shell);
        self.rest_or_wake();
        self.heed_the_wished_heads()?;
        self.look_at_the_screens();
        lend_the_headsets(&mut self.graphics, &mut self.wayland.shell);
        self.hold_the_real_pointer();
        self.take_pictures();
        self.warm_the_screens();
        self.apply_macro_lens_steps(now);
        self.keep_the_wished_desks();
        self.look_through_the_lens();
        self.darken_what_was_never_shown(now);
        self.tell_the_screen_reader();
        self.draw()?;
        self.wayland.answer();
        Ok(Course::Stay)
    }

    fn tell_the_screen_reader(&mut self) {
        if let Some(speaking) = &mut self.speaking {
            speaking.tells(&mut self.wayland.shell);
        }
    }

    fn keep_the_wished_desks(&mut self) {
        let Some(count) = self.wayland.shell.take_the_wished_desks() else {
            return;
        };

        self.settings.desks.count = count;

        let kept = thread::Builder::new()
            .name("keeps the desktops".to_owned())
            .spawn(move || {
                if let Err(error) = Settings::change(|settings| settings.desks.count = count) {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "how many desktops there are was not kept"
                    );
                }
            });

        if let Err(error) = kept {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "how many desktops there are was not kept"
            );
        }
    }

    fn apply_macro_lens_steps(&mut self, now: Duration) {
        const A_STEP: f64 = 1.5;

        for step in self.wayland.shell.take_lens_steps() {
            match step {
                LensStep::Enlarge => self.lens.enlarges_by(A_STEP, now),
                LensStep::Reduce => self.lens.enlarges_by(A_STEP.recip(), now),
                LensStep::UsualSize => self.lens.shows_the_usual_size(now),
            }
        }
    }

    #[cfg(feature = "nested")]
    fn is_closed(&self) -> bool {
        self.control.was_closed()
    }

    #[cfg(not(feature = "nested"))]
    const fn is_closed(&self) -> bool {
        false
    }

    fn tell_the_time(&mut self) {
        let now = now();
        let shell = &mut self.wayland.shell;

        shell.time_is(now);

        for (screen, beat) in self
            .graphics
            .iter()
            .flat_map(|graphics| graphics.beats(now))
        {
            shell.beats_on(screen, beat);
        }
    }

    fn rest_or_wake(&mut self) {
        let rests = self.wayland.shell.is_at_rest();

        if self.wayland.shell.is_idle_at_rest() && self.settings.rest.locks {
            self.wayland.shell.lock_once();
        }

        for graphics in &mut self.graphics {
            graphics.rest(|screen| self.wayland.shell.is_screen_at_rest(screen));
        }

        if let Some(at) = self.looks_at.filter(|_| rests) {
            self.looks_at = Some(at.max(now() + UNTIL_SCREENS_WOKE));
        }

        if self.wayland.shell.are_all_screens_at_rest() {
            self.wayland.shell.nothing_is_seen();
        }
    }

    fn warm_the_screens(&mut self) {
        self.dusk.step(now());

        let filter = Filter {
            warmth: self.dusk.warmth(),
            sight: sight_of(self.settings.ease.colours),
        };

        for graphics in &mut self.graphics {
            graphics.filter(filter, &mut self.wayland.shell);
            graphics.lend_the_tables(&mut self.wayland.shell);
        }
    }

    fn look_through_the_lens(&mut self) {
        let now = now();
        let shell = &mut self.wayland.shell;
        let is_needed = self.lens.is_needed(now);

        shell.wants_the_focus(is_needed && self.settings.ease.magnifier.follows_the_focus);

        let pointer = shell.pointer().map(|pointer| pointer.exactly_at.into());
        let caret = is_needed.then(|| shell.caret()).flatten();
        let focus = is_needed
            .then(|| shell.reported_focus())
            .flatten()
            .map(|reported| (reported.area, reported.serial));

        let looked = self
            .lens
            .looks(pointer, caret, focus, |at| shell.area_at(at), now);

        for graphics in &mut self.graphics {
            graphics.look_through(looked, shell);
        }
    }

    fn heed_the_night_light(&mut self) {
        let wished = self.settings.night_light;
        let place = place_for(&wished);

        self.dusk
            .heed(wished, place.as_ref(), &ZonedDateTime::now(), now());
        self.set_the_alarm(place.as_ref());
    }

    fn strike_the_hour(&mut self) {
        if let Some(Err(error)) = self.alarm.as_ref().map(Alarm::has_rung) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "the alarm of the night light was not heard"
            );
        }

        let place = place_for(&self.settings.night_light);

        self.dusk
            .strikes(place.as_ref(), &ZonedDateTime::now(), now());
        self.set_the_alarm(place.as_ref());
    }

    fn set_the_alarm(&self, place: Option<&Place>) {
        let rings = warmth_changes_after(&self.settings.night_light, place, &ZonedDateTime::now());

        if let Some(Err(error)) = self.alarm.as_ref().map(|alarm| alarm.set(rings)) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "the night light does not begin or end by itself"
            );
        }
    }

    fn hear_what_is_plugged_in(&mut self) -> Result<()> {
        const UNTIL_THE_LAST_OF_THEM: Duration = Duration::from_millis(150);

        let Some(plugged) = self.plugs.as_ref().map(Plugs::news) else {
            return Ok(());
        };

        if plugged.inputs {
            self.find_inputs()?;
        }

        if plugged.leases {
            for graphics in &mut self.graphics {
                graphics.may_a_lease_be_over = true;
            }
        }

        if plugged.screens {
            let soon = now() + UNTIL_THE_LAST_OF_THEM;

            self.looks_at = Some(self.looks_at.map_or(soon, |at| at.max(soon)));
        }

        Ok(())
    }

    fn heed_the_wished_heads(&mut self) -> Result<()> {
        const MILLIHERTZ: f64 = 1000.0;

        for wished in self.wayland.shell.wished_heads() {
            let mut settings = self.settings.clone();
            let mut is_understood = true;

            for (name, wish) in &wished.heads {
                let screen = settings.screens.entry(name.clone()).or_default();

                screen.is_on = wish.is_on;
                screen.turned = wish.turned.unwrap_or(screen.turned);
                screen.scale = wish.scale.or(screen.scale);
                screen.stands = wish.at.map(Stands::At).or(screen.stands.take());

                if let Some(varies) = wish.varies {
                    screen.varies = if varies {
                        Varies::WhenFilled
                    } else {
                        Varies::Never
                    };
                }

                if let Some(mode) = wish.mode {
                    let (width, height) = (
                        u16::try_from(mode.size.width),
                        u16::try_from(mode.size.height),
                    );

                    is_understood &= width.is_ok() && height.is_ok();
                    screen.mode = width
                        .ok()
                        .zip(height.ok())
                        .map(|(width, height)| WishedMode {
                            width,
                            height,
                            hertz: (mode.millihertz > 0)
                                .then(|| f64::from(mode.millihertz) / MILLIHERTZ),
                        });
                }
            }

            if is_understood {
                self.settle_on(settings);
            }

            wished.was_done(is_understood);
        }

        Ok(())
    }

    fn may_look(&self) -> bool {
        !self.wayland.shell.is_at_rest() && self.graphics.iter().all(Graphics::is_ours)
    }

    fn look_at_the_screens(&mut self) {
        let is_due = self.looks_at.is_some_and(|at| at <= now());

        if !is_due || !self.may_look() {
            return;
        }

        self.looks_at = None;

        let measured = self.profiles.measured(&self.settings.screens);
        let mut wishes = wishes_of(&self.settings, measured);

        let mut has_changed = self.take_new_cards(&wishes);

        let mut found = self.find_the_screens(&wishes);

        if found.iter().flatten().all(|found| found.outputs.is_empty()) {
            wishes.lights_all = true;
            found = self.find_the_screens(&wishes);
        }

        for (graphics, found) in self.graphics.iter_mut().zip(found) {
            if let Some(found) = found {
                has_changed |= graphics.take_up(found, &wishes);
            }
        }

        if has_changed {
            self.tell_screens();
        }

        self.offer_the_gpu_that_is_left();
    }

    fn find_the_screens(&self, wishes: &Wishes) -> Vec<Option<Found>> {
        self.graphics
            .iter()
            .map(|graphics| {
                graphics
                    .find_the_screens(wishes)
                    .inspect_err(|error| {
                        tracing::warn!(
                            error = error as &dyn std::error::Error,
                            "the screens stay as they were"
                        );
                    })
                    .ok()
            })
            .collect()
    }

    fn take_a_card_anew(&mut self, device: DeviceId) {
        self.graphics.retain(|graphics| graphics.id != device);
        self.offers.take_if(|offers| *offers == device);
        self.seen.remove(&device);

        if let Err(error) = self.control.let_go(device) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "a graphics card was not let go"
            );
        }

        self.looks_at = Some(now() + UNTIL_SCREENS_WOKE);
        self.tell_screens();
    }

    fn take_new_cards(&mut self, wishes: &Wishes) -> bool {
        let paths = match cards() {
            Ok(paths) => paths,

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "new graphics cards are not looked for"
                );
                return false;
            }
        };
        let new: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| {
                DeviceId::of(path).is_ok_and(|id| {
                    self.graphics.iter().all(|graphics| graphics.id != id)
                        && !self.seen.contains(&id)
                })
            })
            .collect();
        let before = self.graphics.len();

        for path in new {
            self.seen.extend(DeviceId::of(&path));
            self.graphics
                .extend(graphics_on(&self.control, &path, wishes));
        }

        self.graphics.len() > before
    }

    fn take_pictures(&mut self) {
        let shell = &mut self.wayland.shell;

        for surface in shell.forgotten() {
            for graphics in &mut self.graphics {
                graphics.forget(surface);
            }
        }

        let at = now();

        for (surface, Unread { mut attached, rows }) in shell.unread() {
            let copy = across::copy_of(&mut attached);
            let attached = Rc::new(attached);

            for graphics in &mut self.graphics {
                let given = (&attached, copy.as_ref());

                graphics.keep_a_new_one(surface, given, &rows, at);
            }
        }

        for graphics in &mut self.graphics {
            graphics.tries_what_it_had_no_room_for(at);
        }

        for drawn in shell.discarded() {
            for graphics in &mut self.graphics {
                graphics.discard(drawn);
            }
        }

        let stale = shell.was_stale(now());

        for graphics in &mut self.graphics {
            graphics.has_changed(&stale);
            graphics.forget_what_was_before(shell);

            if stale != Stale::Nowhere {
                graphics.look_at_what_fills(shell);
            }
        }

        if shell.has_the_pointer_moved() {
            let drawn_by = shell.draws_the_pointer();

            for graphics in &mut self.graphics {
                graphics.pointer_has_moved(drawn_by);
            }
        }

        across::look_across(&mut self.graphics, shell);
    }

    fn darken_what_was_never_shown(&mut self, before_all_was_heard: Duration) {
        let screens = self.screens();
        let darkened: Vec<DeviceId> = self
            .graphics
            .iter_mut()
            .filter_map(|graphics| {
                graphics
                    .darkens_what_was_never_shown(before_all_was_heard)
                    .then_some(graphics.id)
            })
            .collect();

        for device in darkened {
            self.hear_a_card(device);
        }

        if self.screens() < screens {
            self.tell_screens();
        }
    }

    fn draw_the_lost_anew(&mut self, now: Duration) -> Result<bool> {
        let is_alone = self.graphics.len() == 1;
        let mut given_up = Vec::new();
        let mut drawn_anew = Vec::new();

        for graphics in &mut self.graphics {
            if !graphics.has_to_draw_anew(now) {
                continue;
            }

            match graphics.draw_anew(is_alone, now) {
                Ok(DrawnAnew::Done) => {
                    tracing::warn!("the graphics card was reset, and all is drawn anew");
                    drawn_anew.push(graphics.id);
                }

                Ok(DrawnAnew::NotYet) => {}
                Err(error) if is_alone => return Err(error),

                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "a graphics card is let go, and the others go on"
                    );
                    given_up.push(graphics.id);
                }
            }
        }

        for device in &given_up {
            self.take_a_card_anew(*device);
        }

        if !given_up.is_empty() {
            self.needs_a_card()?;
        }

        for graphics in &mut self.graphics {
            let is_told_by_another = drawn_anew
                .iter()
                .chain(&given_up)
                .any(|device| *device != graphics.id);

            if is_told_by_another {
                graphics.asks_anew();
            }
        }

        Ok(!drawn_anew.is_empty())
    }

    fn draw(&mut self) -> Result<()> {
        let now = now();
        let before = self.screens();
        let mut was_lost = false;

        for graphics in &mut self.graphics {
            graphics.draw(&mut self.wayland.shell, now);
            graphics.hand_over_pictures();
            was_lost |= graphics.has_to_draw_anew(now);
        }

        if was_lost {
            was_lost = self.draw_the_lost_anew(now)?;
        }

        let is_out_of_room = self.graphics.iter().any(Graphics::is_out_of_room);

        self.wayland
            .shell
            .tells_whether_graphics_memory_is_full(is_out_of_room);

        let screens = self.graphics.iter().flat_map(Graphics::troubles);

        if trouble::are_all_hopeless(screens, now)
            && let Some(error) = self
                .graphics
                .iter_mut()
                .find_map(Graphics::takes_the_failure)
        {
            return Err(error);
        }

        if was_lost {
            self.wayland.shell.advise_all_anew();
        }

        if self.screens() < before {
            self.tell_screens();
        }

        let look_again = self
            .graphics
            .iter_mut()
            .filter_map(|graphics| graphics.looks_again().then_some(()))
            .count();

        if look_again > 0 {
            self.looks_at = Some(now);
        }

        Ok(())
    }

    fn offer_the_gpu(&mut self) -> Result<()> {
        let chosen = self.card_of_programs();

        let Some(graphics) = self
            .graphics
            .iter()
            .find(|graphics| Some(graphics.id) == chosen && self.offers != chosen)
        else {
            return Ok(());
        };
        let offers = graphics.id;
        let timelines = graphics.card.timelines().unwrap_or_else(|error| {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "programs do not say when their pictures are drawn"
            );
            None
        });

        if let Some(gpu) = graphics.offered()? {
            self.wayland.shell.draws_with(gpu, timelines);
        }

        self.offers = Some(offers);
        self.tell_the_cards();

        Ok(())
    }

    fn card_of_programs(&self) -> Option<DeviceId> {
        let cards = self
            .graphics
            .iter()
            .map(|graphics| (graphics.id, graphics.monitors.len()));

        card_to_draw_with(cards, self.offers)
    }

    fn tell_the_cards(&mut self) {
        let of_programs = self.card_of_programs();
        let cards = self
            .graphics
            .iter()
            .map(|graphics| graphics.as_a_card(Some(graphics.id) == of_programs))
            .collect();

        self.wayland.shell.knows_the_cards(cards);
    }

    fn offer_the_gpu_that_is_left(&mut self) {
        if let Err(error) = self.offer_the_gpu() {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "programs draw with the graphics card there was"
            );
        }
    }

    fn screens(&self) -> usize {
        self.graphics
            .iter()
            .map(|graphics| graphics.monitors.len())
            .sum()
    }

    fn set_the_stages(&mut self) {
        let stages: Vec<Stage> = self
            .graphics
            .iter()
            .flat_map(|graphics| &graphics.monitors)
            .map(Monitor::own_stage)
            .collect();
        let stage_of = |name: &str| stages.iter().find(|stage| stage.of == name);

        for monitor in self
            .graphics
            .iter_mut()
            .flat_map(|graphics| &mut graphics.monitors)
        {
            let repeated = repeated_by(&self.settings.screens, monitor.name(), |name| {
                stage_of(name).is_some()
            })
            .and_then(stage_of)
            .and_then(|stage| stage.repeated(monitor.size()));

            monitor.shows(repeated.unwrap_or_else(|| monitor.own_stage()));
        }
    }

    fn tell_screens(&mut self) {
        self.set_the_stages();
        self.tell_the_cards();

        let (repeating, on_their_own): (Vec<_>, Vec<_>) = self
            .graphics
            .iter()
            .flat_map(|graphics| &graphics.monitors)
            .partition(|monitor| monitor.is_repeating());
        let repeating = repeating
            .into_iter()
            .map(|monitor| Repeating {
                name: monitor.name().to_owned(),
                turned: monitor.head().turned,
                size: monitor.size(),
                stage: monitor.stage.clone(),
            })
            .collect();
        let shown: Vec<_> = on_their_own.into_iter().map(Monitor::shown).collect();

        self.wayland
            .shell
            .knows_the_heads(self.graphics.iter().flat_map(Graphics::heads).collect());

        if shown.is_empty() {
            return;
        }

        self.wayland.shell.show_on(shown);
        self.wayland.shell.repeats_on(repeating);

        for graphics in &self.graphics {
            graphics.tell_what_is_shown_as_it_is(&mut self.wayland.shell);
        }
    }

    fn wait(&self, patience: Option<Duration>) -> Result<Vec<Source>> {
        const UNTIL_THERE_IS_MEMORY: Duration = Duration::from_millis(50);

        let mut sources = vec![(Source::Seat, self.control.as_fd())];

        if self.wayland.lets_in_again_at(now()).is_none() {
            sources.push((Source::Door, self.wayland.door()));

            for gate in self.wayland.shell.gates() {
                sources.push((Source::Door, gate.listener().as_fd()));
            }
        }

        for leaves in self.wayland.shell.gates_shut_by() {
            sources.push((Source::Leaving, leaves));
        }

        if let Some(watch) = &self.watch {
            sources.push((Source::Settings, watch.as_fd()));
        }

        if let Some(zone) = &self.zone {
            sources.push((Source::Zone, zone.as_fd()));
        }

        if let Some(watch) = self.rules.watch() {
            sources.push((Source::Rules, watch.as_fd()));
        }

        if let Some(alarm) = &self.alarm {
            sources.push((Source::Alarm, alarm.as_fd()));
        }

        if let Some(speaking) = &self.speaking {
            sources.push((Source::Speaking, speaking.bell()));
        }

        if let Some(plugs) = &self.plugs {
            sources.push((Source::Plugs, plugs.as_fd()));
        }

        for graphics in &self.graphics {
            let card = graphics.id;

            sources.push((Source::Card { device: card }, graphics.card.as_fd()));

            for (monitor, drawing) in graphics.monitors.iter().enumerate() {
                if let Some(drawing) = drawing.drawing() {
                    sources.push((Source::Drawing { card, monitor }, drawing));
                }
            }
        }

        if let Some(profiles) = self.wayland.shell.profiles_ready() {
            sources.push((Source::Profiles, profiles));
        }

        for fence in self.graphics.iter().flat_map(Graphics::taking) {
            sources.push((Source::Fence, fence));
        }

        for fence in self.wayland.shell.fences() {
            sources.push((Source::Fence, fence));
        }

        for (device, input) in &self.inputs {
            sources.push((Source::Input { device: *device }, input.as_fd()));
        }

        sources.push((Source::Clients, self.wayland.clients()));

        let mut polled: Vec<_> = sources
            .iter()
            .map(|(source, fd)| PollFd::from_borrowed_fd(*fd, source.awaits()))
            .collect();
        let patience = patience.and_then(|patience| Timespec::try_from(patience).ok());

        match poll(&mut polled, patience.as_ref()) {
            Ok(_) => {}
            Err(Errno::INTR) => return Ok(Vec::new()),

            Err(Errno::NOMEM) => {
                thread::sleep(UNTIL_THERE_IS_MEMORY);
                return Ok(Vec::new());
            }

            Err(errno) => {
                return Err(Error::Waiting {
                    source: errno.into(),
                });
            }
        }

        Ok(sources
            .iter()
            .zip(&polled)
            .filter(|(_, polled)| !polled.revents().is_empty())
            .map(|((source, _), _)| *source)
            .collect())
    }

    fn hear(&mut self, source: Source) -> Result<Course> {
        match source {
            Source::Seat => {
                for event in self.control.events()? {
                    self.hear_the_seat(event);
                }
            }

            Source::Door => self.wayland.let_in(now()),
            Source::Leaving => self.wayland.shell.shut_the_gates(),
            Source::Clients => self.wayland.hear()?,
            Source::Settings => self.heed_the_settings(),
            Source::Zone => self.heed_the_time_zone(),
            Source::Rules => self.heed_the_rules(),
            Source::Alarm => self.strike_the_hour(),
            Source::Profiles => self.wayland.shell.answers_what_was_asked_of_colours(),
            Source::Plugs => self.hear_what_is_plugged_in()?,

            Source::Speaking => {
                if let Some(speaking) = &self.speaking {
                    speaking.is_woken();
                }
            }

            Source::Fence => {}

            Source::Card { device } => self.hear_a_card(device),

            Source::Drawing { card, monitor } => {
                let drawn = self
                    .graphics
                    .iter_mut()
                    .find(|graphics| graphics.id == card)
                    .and_then(|graphics| graphics.monitors.get_mut(monitor));

                if let Some(monitor) = drawn
                    && let Some(cost) = monitor.was_drawn(now())
                    && let Some(measures) = &mut self.measures
                {
                    measures.was_drawn(monitor.name(), cost);
                }
            }

            Source::Input { device } => return Ok(self.hear_an_input(device)),
        }

        Ok(Course::Stay)
    }

    fn hear_a_card(&mut self, device: DeviceId) {
        let measures = self.measures.as_mut();
        let failed = self
            .graphics
            .iter_mut()
            .find(|graphics| graphics.id == device)
            .is_some_and(|graphics| match graphics.hear_flips(measures) {
                Ok(()) => false,

                Err(Error::Kms(error)) if error.was_interrupted() => false,

                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "a graphics card stopped saying what it has shown"
                    );
                    true
                }
            });

        if failed {
            self.take_a_card_anew(device);
        }
    }

    fn heed_the_settings(&mut self) {
        let changed = match self.watch.as_ref().map(Watch::look) {
            Some(Ok(changed)) => changed,
            None => true,

            Some(Err(error)) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "the settings stay as they were"
                );
                return;
            }
        };

        if !changed {
            return;
        }

        let settings = match understood_settings() {
            Ok(settings) => settings,

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "the settings stay as they were"
                );
                return;
            }
        };

        self.settle_on(settings);
    }

    fn heed_the_time_zone(&mut self) {
        match self.zone.as_mut().map(ZoneWatch::is_another_now) {
            Some(Ok(true)) => self.heed_the_night_light(),
            Some(Ok(false)) | None => {}

            Some(Err(error)) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "the time zone is no longer watched"
                );
                self.zone = None;
            }
        }
    }

    fn heed_the_rules(&mut self) {
        if self.rules.may_have_changed() {
            self.offer_what_holds();
        }
    }

    fn offer_what_holds(&mut self) {
        let permitted = self
            .rules
            .permit(&self.settings.protocols, &self.settings.powers);

        self.wayland.shell.offers(permitted);
    }

    fn settle_on(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }

        let wishes = wishes_of(&settings, self.profiles.measured(&settings.screens));

        for graphics in &mut self.graphics {
            graphics.heed(&wishes);
        }

        if types_otherwise(&settings.keyboard, &self.settings.keyboard)
            && let Err(error) = self.wayland.shell.type_with(keys_of(&settings))
        {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "the keys stay as they were"
            );
        }

        let are_others = settings.screens != self.settings.screens;
        let are_offered_otherwise = settings.protocols != self.settings.protocols
            || settings.powers != self.settings.powers;

        let is_the_night_otherwise = settings.night_light != self.settings.night_light;

        let is_spoken_otherwise = settings.language != self.settings.language;

        self.settings = settings;
        self.settings.speak();

        if is_spoken_otherwise {
            self.wayland.shell.speaks_anew();
        }

        if is_the_night_otherwise {
            self.heed_the_night_light();
        }

        if are_offered_otherwise {
            self.offer_what_holds();
        }

        if are_others {
            for graphics in &mut self.graphics {
                graphics.forgets_what_was_refused();
            }

            self.looks_at = Some(now());
            self.tell_screens();
        }

        self.tell_the_shell();
        self.light_the_locks();

        let manners = manners_of(&self.settings);

        for input in self.inputs.values_mut() {
            input.behaves(&manners);
            draws_as_wished(input, &self.settings.tablets);
        }

        self.steady_the_keys();
    }

    fn let_go_of_the_shortcuts(&mut self) {
        self.shortcuts.let_go();
        self.steady.let_go();

        let let_go = self.steering.let_go();

        self.heed_the_inputs(at_this_time(let_go));
    }

    fn heed_what_was_struck_on_the_screen(&mut self) -> Course {
        let struck = self.wayland.shell.what_was_struck();

        if struck.is_empty() {
            return Course::Stay;
        }

        let mut heard = Vec::with_capacity(struck.len());

        for (at, input) in at_this_time(struck) {
            heard.push((at, input));

            if let Input::Button { code, is_pressed } = input {
                let let_go = self.steady.clicked(Struck { code, is_pressed });

                heard.extend(let_go.into_iter().map(|struck| (at, typed(struck))));
            }
        }

        let course = self.heed_the_inputs(heard);

        self.wayland.shell.what_was_struck_is_heard();
        course
    }

    fn steady_the_keys(&mut self) {
        let ease = &self.settings.ease;
        let let_go = self.steady.behaves(Ways {
            do_keys_stick: ease.do_keys_stick,
            held_for: ease.held_for(),
            rests_for: ease.rests_for(),
        });

        let steered = self
            .steering
            .behaves(ease.steers_by_the_number_pad, ease.steers_at());

        self.heed_the_inputs(at_this_time(
            let_go.into_iter().map(typed).chain(steered).collect(),
        ));
    }

    fn tell_the_shell(&mut self) {
        self.shortcuts
            .bound(chords_of(&self.settings.keys), &keys_of(&self.settings));

        let shell = &mut self.wayland.shell;

        shell.has_tablets(&self.settings.tablets);
        shell.has_touchscreens(&self.settings.touchscreens);
        shell.rests_after(self.settings.rest.darkens());
        shell.locks_when_left(self.settings.rest.locks_when_left);
        shell.repeats(self.settings.keyboard.repeats());
        shell.is_typed_into_by(
            self.settings.windows.typing,
            self.settings.windows.rests_before_typing(),
            self.settings.windows.comes_forward,
        );
        shell.darkens_the_unused(self.settings.windows.darkens_unused);
        shell.enlarges_a_shaken_pointer(self.settings.ease.enlarges_a_shaken_pointer);
        shell.clicks_by_resting(self.settings.ease.clicks_once_rested_for());
        shell.has_corners_that_do(self.settings.corners);
        shell.has_desks(
            self.settings.desks.there_are(),
            self.settings.desks.are_apart,
        );
        shell.names_the_desks(&self.settings.desks.names);
        shell.goes_along_with_a_window(self.settings.desks.follows_the_window);
        shell.switches_by(self.settings.windows.switcher);
        shell.dresses_the_arranged(self.settings.side_by_side);
        shell.arranges_windows(self.settings.windows.are_arranged);
        shell.asks_before_a_capture(self.settings.captures.asks);
        shell.sharpens_x11(self.settings.windows.x11_scale == X11Scale::Sharp);
        shell.put_notices_in(self.settings.notifications.corner);
        shell.moves_as(self.settings.motion);
        shell.flashes_as(self.settings.ease.hearing.flash);
        shell.is_of_glass(self.settings.glass);
        shell.is_ruled_by(&self.settings.rules);
        shell.has_macros(&self.settings.macros);
        shell.has_stop_macros_chords(&self.settings.keys.of(Does::StopMacros));

        let line = Wear::of(self.settings.theme()).faint;

        self.lens.moves_at_once(self.settings.motion.is_reduced());
        self.lens.is_made_as(
            self.settings.ease.magnifier,
            [line.red, line.green, line.blue].map(|part| f32::from(part) / 255.0),
        );

        if let Some(graphics) = self.graphics.first() {
            shell.has_bars(Bars {
                measure: graphics.measure(),
                thickness: match self.settings.windows.title_bars {
                    TitleBars::Small => Thickness::Small,
                    TitleBars::Usual => Thickness::Usual,
                    TitleBars::Large => Thickness::Large,
                },
                shows_icons: self.settings.windows.shows_icons,
                order: order_of(&self.settings),
            });
        }

        shell.choose_programs_by(match self.settings.start.opens {
            Opens::Menu => Way::Menu,
            Opens::Search => Way::Search,
        });
    }

    fn hear_the_seat(&mut self, event: Event) {
        match event {
            Event::NotGivenBack { device, error } => tracing::warn!(
                ?device,
                error = &error as &dyn std::error::Error,
                "a device counts as given back though logind did not take it"
            ),

            Event::GivenUp { device } => {
                self.forget_an_input(device);
                self.let_go_of_the_shortcuts();
                self.wayland.shell.sleep();

                if let Some(graphics) = self.graphics_of(device) {
                    graphics.was_given_up();
                    self.wayland.shell.is_left_for_another_console();
                }
            }

            Event::Gone { device } => {
                self.forget_an_input(device);
                self.seen.remove(&device);
                self.let_go_of_the_shortcuts();
                self.wayland.shell.let_go_of_keys();

                if self.graphics_of(device).is_some() {
                    self.graphics.retain(|graphics| graphics.id != device);
                    self.offers.take_if(|offers| *offers == device);
                    self.tell_screens();
                    self.offer_the_gpu_that_is_left();
                }
            }

            Event::Back { device, fd } => {
                self.wayland.shell.wake();
                self.wayland.shell.someone_is_here(now());

                match self.graphics_of(device) {
                    Some(graphics) => {
                        graphics.came_back();
                        self.looks_at = self.looks_at.map(|_| now() + UNTIL_SCREENS_WOKE);
                    }

                    None => match Device::over(fd) {
                        Ok(Some(input)) => self.use_an_input(device, input),

                        Ok(None) => {}
                        Err(error) => tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "an input device did not come back"
                        ),
                    },
                }
            }
        }
    }

    fn hear_an_input(&mut self, device: DeviceId) -> Course {
        let Some(input) = self.inputs.get_mut(&device) else {
            return Course::Stay;
        };

        if input.is_a_touchscreen() {
            self.wayland.shell.is_touched_through(input.name());
        }

        let heard = input.inputs(now()).unwrap_or_else(|error| {
            tracing::debug!(
                error = &error as &dyn std::error::Error,
                "an input device is no longer read"
            );
            self.forget_an_input(device);
            self.let_go_of_the_shortcuts();
            self.wayland.shell.let_go_of_keys();
            Vec::new()
        });

        let steadied = self.steadied(heard);

        self.heed_the_inputs(steadied)
    }

    fn steadied(&mut self, heard: Vec<(Duration, Input)>) -> Vec<(Duration, Input)> {
        let is_steady = heard
            .iter()
            .all(|(_, input)| !matches!(input, Input::Key { .. } | Input::Button { .. }));

        if is_steady {
            return heard;
        }

        let now = now();
        let mut steadied = Vec::with_capacity(heard.len());

        for (at, input) in heard {
            let at_the_same_time = |struck| (at, typed(struck));

            match input {
                Input::Key { code, is_pressed } => {
                    let struck = self.steady.heard(Struck { code, is_pressed }, now);

                    steadied.extend(
                        struck
                            .into_iter()
                            .flat_map(|struck| self.steered(struck, now))
                            .map(|input| (at, input)),
                    );
                }

                Input::Button { code, is_pressed } => {
                    let let_go = self.steady.clicked(Struck { code, is_pressed });

                    steadied.push((at, input));
                    steadied.extend(let_go.into_iter().map(at_the_same_time));
                }

                _ => steadied.push((at, input)),
            }
        }

        steadied
    }

    fn steered(&mut self, struck: Struck, now: Duration) -> Vec<Input> {
        let are_numbers_typed = self.wayland.shell.lights().numbers;

        self.steering
            .heard(struck, are_numbers_typed, now)
            .unwrap_or_else(|| vec![typed(struck)])
    }

    fn hear_what_is_due(&mut self) -> Course {
        let now = now();
        let due: Vec<(Duration, Input)> = self
            .inputs
            .values_mut()
            .filter(|input| input.due().is_some_and(|due| due <= now))
            .flat_map(|input| input.inputs_due(now))
            .map(|input| (now, input))
            .collect();

        let mut due = self.steadied(due);
        let struck = self.steady.strikes(now);

        for struck in struck {
            due.extend(
                self.steered(struck, now)
                    .into_iter()
                    .map(|input| (now, input)),
            );
        }

        due.extend(
            self.steering
                .moves(now)
                .into_iter()
                .map(|input| (now, input)),
        );
        self.heed_the_inputs(due)
    }

    fn use_an_input(&mut self, device: DeviceId, mut input: Device) {
        input.behaves(&manners_of(&self.settings));
        draws_as_wished(&mut input, &self.settings.tablets);
        input.lights_up(self.wayland.shell.lights());

        if let Some(tablet) = input.tablet_device() {
            self.wayland.shell.a_tablet_comes(tablet.clone());
        }

        self.inputs.insert(device, input);
        self.tell_whether_it_can_be_touched();
    }

    fn forget_an_input(&mut self, device: DeviceId) {
        if let Some(input) = self.inputs.remove(&device)
            && let Some(tablet) = input.tablet_device()
        {
            self.wayland.shell.a_tablet_goes(tablet.about().id);
        }

        self.tell_whether_it_can_be_touched();
    }

    fn tell_whether_it_can_be_touched(&mut self) {
        self.wayland
            .shell
            .can_be_touched(self.inputs.values().any(Device::is_a_touchscreen));
    }

    fn light_the_locks(&mut self) {
        let lights = self.wayland.shell.lights();

        if lights != self.lit {
            self.lit = lights;

            for input in self.inputs.values_mut() {
                input.lights_up(lights);
            }
        }
    }

    fn hold_the_real_pointer(&mut self) {
        let is_held = self.wayland.shell.is_the_pointer_held();

        if is_held == self.is_pointer_held {
            return;
        }

        self.is_pointer_held = is_held;

        let places = self.wayland.shell.windows_pointed_at();

        for input in self.inputs.values_mut() {
            if is_held {
                input.holds_the_pointer();
            } else {
                input.lets_go_of_the_pointer(&places);
            }
        }
    }

    fn rest_the_touchpads(&mut self) {
        let now = now();

        for input in self.inputs.values_mut() {
            input.a_key_was_pressed(now);
        }
    }

    fn heed_the_inputs(&mut self, heard: Vec<(Duration, Input)>) -> Course {
        const A_STEP: f64 = 1.5;

        let has_heard_something = !heard.is_empty();

        if has_heard_something {
            self.wayland.shell.someone_touches_something(now());
        }

        for (at, input) in heard {
            let typed_on = self.screen_typed_on(input);
            let is_sent_elsewhere = self.wayland.shell.is_sent_elsewhere();

            self.wayland.shell.the_person_acts();

            if let Input::Key {
                code,
                is_pressed: true,
            } = input
                && !is_held_with_others(code)
            {
                self.rest_the_touchpads();
            }

            let command = match input {
                Input::Key { code, is_pressed } => self.shortcuts.heard(code, is_pressed),

                Input::Gesture(Gesture::HoldBegins { .. } | Gesture::HoldEnds { .. }) => None,

                Input::Button { .. }
                | Input::Scrolled { .. }
                | Input::Glided { .. }
                | Input::Gesture(_)
                | Input::Touch(_)
                | Input::Pad(_) => {
                    self.shortcuts.interrupted();
                    None
                }

                Input::Pen(pen) if pen.is_down || !pen.buttons.is_empty() => {
                    self.shortcuts.interrupted();
                    None
                }

                Input::Moved { .. }
                | Input::PointedAt { .. }
                | Input::PointedInAWindow(_)
                | Input::MovedInAWindow(_)
                | Input::GlideEnds(_)
                | Input::Pen(_) => None,
            };

            if command == Some(Command::HearThemAgain) {
                self.wayland.shell.end_the_remotes();
                self.wayland.shell.stop_macros();
                self.wayland.shell.stop_macro_recording();
            }

            if command == Some(Command::StopMacros) {
                let stops_something = self.wayland.shell.has_running_macros()
                    || self.wayland.shell.is_recording_macro();

                if stops_something || !self.wayland.shell.takes_all_keys() {
                    self.wayland.shell.stop_macros();
                    self.wayland.shell.stop_macro_recording();
                    self.measure_an_input(at, input, typed_on);
                    continue;
                }
            }

            if let Input::Key { code, is_pressed } = input
                && !is_sent_elsewhere
                && !is_always_the_desktops(command)
                && self
                    .wayland
                    .shell
                    .is_kept_for_the_screen_reader(code, is_pressed)
            {
                continue;
            }

            let is_barred = self.wayland.shell.is_locked()
                && !matches!(
                    command,
                    Some(
                        Command::SwitchTo { .. }
                            | Command::Turn { .. }
                            | Command::Enlarge
                            | Command::Reduce
                            | Command::ShowTheUsualSize
                            | Command::TurnTheScreenReader
                            | Command::SteerThePointer { .. }
                    )
                );

            let is_learned = self.wayland.shell.learns_a_key()
                || self.wayland.shell.is_recording_macro_unsensitively();
            let is_the_programs = is_passed_by(
                command,
                self.wayland.shell.takes_all_keys()
                    || self.wayland.shell.is_recording_macro_unsensitively(),
                is_learned,
                is_sent_elsewhere,
            );

            if self.has_turned_the_lens(input) {
                self.measure_an_input(at, input, typed_on);
                continue;
            }

            match command.filter(|_| !is_barred && !is_the_programs) {
                None => self.wayland.shell.hear(input, now()),

                Some(Command::Turn { knob, is_pressed }) => {
                    if !self.wayland.shell.is_turned(knob, is_pressed) {
                        self.wayland.shell.hear(input, now());
                    }
                }

                Some(Command::Leave) => {
                    self.wayland.shell.stop_macros();
                    return Course::Leave;
                }

                Some(Command::OpenTheLauncher) => {
                    self.wayland.shell.hear(input, now());
                    self.wayland.shell.open_the_launcher();
                }

                Some(Command::ShowWhatWasCopied) => {
                    if self.wayland.shell.walks_what_was_copied() {
                        self.wayland.shell.hear(input, now());
                    } else {
                        self.wayland.shell.show_what_was_copied();
                    }
                }

                Some(Command::PickAnEmoji) => self.wayland.shell.pick_an_emoji(),

                Some(Command::Lock) => {
                    self.let_go_of_the_shortcuts();
                    self.wayland.shell.ask_to_lock();
                }

                Some(Command::StepTheWindow { toward }) => {
                    self.wayland.shell.step_the_focused(toward);
                }

                Some(Command::SendTheWindow { toward }) => {
                    self.wayland.shell.send_the_focused(toward);
                }

                Some(Command::StepTheDesk {
                    is_backwards,
                    takes_the_window,
                }) => self
                    .wayland
                    .shell
                    .step_the_desk(is_backwards, takes_the_window),

                Some(Command::HearThemAgain) => {
                    self.wayland.shell.hear_the_shortcuts_again();
                }

                Some(Command::StopMacros) => {
                    self.wayland.shell.stop_macros();
                    self.wayland.shell.stop_macro_recording();
                }

                Some(Command::Enlarge) => self.lens.enlarges_by(A_STEP, now()),
                Some(Command::Reduce) => self.lens.enlarges_by(A_STEP.recip(), now()),
                Some(Command::ShowTheUsualSize) => self.lens.shows_the_usual_size(now()),

                Some(Command::TurnTheScreenReader) => {
                    self.wayland.shell.asks_for_the_screen_reader();
                }

                Some(Command::TurnTheScreenKeyboard) => {
                    self.wayland.shell.begin_a_program(THE_SCREEN_KEYBOARD);
                }

                Some(Command::SteerThePointer { steer, is_pressed }) => {
                    for input in self.steering.steered(steer, is_pressed, now()) {
                        self.wayland.shell.hear(input, now());
                    }
                }

                Some(Command::Search) => self.wayland.shell.search(),
                Some(Command::SendTheWindowBehind) => self.wayland.shell.send_the_focused_behind(),
                Some(Command::MinimizeTheWindow) => self.wayland.shell.minimize_the_focused(),

                Some(Command::MaximizeTheWindow) => {
                    self.wayland.shell.turn_the_focused(Placement::Maximized);
                }

                Some(Command::FillTheScreen) => {
                    self.wayland.shell.turn_the_focused(Placement::Fullscreen);
                }

                Some(Command::StayOnTop) => self.wayland.shell.keep_the_focused_on_top_or_not(),
                Some(Command::FloatTheWindow) => self.wayland.shell.float_the_focused_or_not(),
                Some(Command::TurnTheSplit) => self.wayland.shell.turn_the_focused_around(),
                Some(Command::ArrangeTheDesk) => self.wayland.shell.arrange_the_desk_or_not(),
                Some(Command::ShowTheDesk) => self.wayland.shell.show_the_desk_or_the_windows(),

                Some(Command::ShowAllWindows) => {
                    if is_let_go_of(input) {
                        self.wayland.shell.hear(input, now());
                    }

                    self.wayland.shell.show_all_windows_or_not();
                }

                Some(Command::OpenTheFiles) => self.wayland.shell.begin_a_program("vde-files"),
                Some(Command::OpenATerminal) => self.wayland.shell.begin_a_program(""),

                Some(Command::OpenTheTaskManager) => {
                    self.wayland.shell.begin_a_program(THE_TASK_MANAGER);
                }

                Some(Command::ChooseWhatTheScreensShow) => {
                    self.wayland.shell.begin_a_program(THE_SECOND_SCREEN);
                }

                Some(Command::PickAColor) => {
                    self.wayland.shell.begin_a_program(THE_COLOR_PICKER);
                }

                Some(Command::OpenTheSettings) => {
                    self.wayland.shell.begin_a_program("vde-settings");
                }

                Some(Command::BeginAProgram { place }) => {
                    if let Some(command) = self.settings.keys.programs.values().nth(place) {
                        self.wayland.shell.begin_a_program(command);
                    }
                }

                Some(Command::StrikeForAProgram { place, is_pressed }) => {
                    let is_heard = self.settings.keys.all_asked_for().nth(place).is_some_and(
                        |(program, id, _)| self.wayland.shell.strikes_for(program, id, is_pressed),
                    );

                    if !is_heard {
                        self.wayland.shell.hear(input, now());
                    }
                }

                Some(Command::StrikeAButton { place }) => {
                    self.wayland.shell.strike_a_button(place);
                }

                Some(Command::GoToTheDesk {
                    place,
                    takes_the_window,
                }) => {
                    self.wayland.shell.go_straight_to(place, takes_the_window);
                }

                Some(Command::CloseTheWindow) => self.wayland.shell.close_the_focused(),
                Some(Command::KeepTheWindow) => self.wayland.shell.stop_switching(false),

                Some(Command::SwitchWindows { is_backwards }) => {
                    let stride = Stride::Along { is_backwards };

                    self.wayland.shell.switch_windows(is_backwards);
                    self.wayland.shell.strides_on_while_held(stride);
                }

                Some(Command::SwitchWindowsOfTheProgram { is_backwards }) => {
                    let stride = Stride::Along { is_backwards };

                    self.wayland
                        .shell
                        .switch_windows_of_the_program(is_backwards);
                    self.wayland.shell.strides_on_while_held(stride);
                }

                Some(Command::StrideToward { edge }) => {
                    let stride = Stride::Toward(edge);

                    self.wayland.shell.stride(stride);
                    self.wayland.shell.strides_on_while_held(stride);
                }

                Some(Command::CloseTheChosen) => self.wayland.shell.close_the_switched(),

                Some(Command::TakeTheWindow) => {
                    if is_let_go_of(input) {
                        self.wayland.shell.hear(input, now());
                    }

                    self.wayland.shell.stop_switching(true);
                }

                Some(Command::SwitchTo { console }) => {
                    self.wayland.shell.stop_macros();

                    if let Err(error) = self.control.switch_to(console) {
                        tracing::warn!(
                            console,
                            error = &error as &dyn std::error::Error,
                            "the console was not switched"
                        );
                    }
                }
            }

            self.measure_an_input(at, input, typed_on);
        }

        if has_heard_something {
            self.wayland.answer();
        }

        self.light_the_locks();
        Course::Stay
    }

    fn screen_typed_on(&self, input: Input) -> Option<String> {
        (self.measures.is_some() && matches!(input, Input::Key { .. }))
            .then(|| self.wayland.shell.screen_answering(input))
            .flatten()
    }

    fn measure_an_input(&mut self, at: Duration, input: Input, typed_on: Option<String>) {
        let Some(measures) = &mut self.measures else {
            return;
        };

        if matches!(input, Input::Touch(Touch::AllTold)) {
            return;
        }

        if let Some(screen) = typed_on.or_else(|| self.wayland.shell.screen_answering(input)) {
            measures.heard(&screen, at, now());
        }
    }

    fn has_turned_the_lens(&mut self, input: Input) -> bool {
        const BY_A_NOTCH: f64 = 1.25;
        const A_NOTCH: f64 = 120.0;
        const AS_FAR_AS_A_NOTCH: f64 = 40.0;

        if !self.shortcuts.holds_super_alone()
            || self.wayland.shell.takes_all_keys()
            || self.wayland.shell.is_sent_elsewhere()
            || self.wayland.shell.is_switching()
        {
            self.scrolled_by = 0.0;
            return false;
        }

        if self.settings.keys.super_scroll == SuperScroll::Desktops {
            return self.has_scrolled_to_a_desk(input);
        }

        match input {
            Input::Scrolled { down, .. } if down != 0 => {
                self.lens
                    .enlarges_by(BY_A_NOTCH.powf(-f64::from(down) / A_NOTCH), now());
                true
            }

            Input::Glided { down, .. } if down != 0.0 => {
                self.lens
                    .follows_a_finger(BY_A_NOTCH.powf(-down / AS_FAR_AS_A_NOTCH), now());
                true
            }

            _ => false,
        }
    }

    fn has_scrolled_to_a_desk(&mut self, input: Input) -> bool {
        const A_NOTCH: f64 = 120.0;
        const AS_FAR_AS_A_DESK: f64 = 80.0;

        let by = match input {
            Input::Scrolled { down, .. } if down != 0 => f64::from(down) / A_NOTCH,
            Input::Glided { down, .. } if down != 0.0 => down / AS_FAR_AS_A_DESK,
            _ => return false,
        };

        if by.signum() != self.scrolled_by.signum() {
            self.scrolled_by = 0.0;
        }

        self.scrolled_by += by;

        if self.scrolled_by.abs() >= 1.0 {
            if !self.wayland.shell.is_locked() {
                self.wayland.shell.step_the_desk(by < 0.0, false);
            }

            self.scrolled_by = 0.0;
        }

        true
    }

    fn find_inputs(&mut self) -> Result<()> {
        let nodes: Vec<(PathBuf, DeviceId)> = nodes()?
            .into_iter()
            .filter_map(|path| {
                let id = DeviceId::of(&path).ok()?;

                Some((path, id))
            })
            .collect();
        let graphics = self.graphics.iter().map(|graphics| graphics.id);

        self.seen = nodes
            .iter()
            .map(|(_, id)| *id)
            .chain(graphics)
            .filter(|id| self.seen.contains(id))
            .collect();

        for (path, id) in nodes {
            if !self.seen.insert(id) {
                continue;
            }

            let taken = match self.control.take(&path) {
                Ok(taken) => taken,

                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "an input device is not used"
                    );
                    continue;
                }
            };

            match Device::over(taken.fd) {
                Ok(Some(input)) => {
                    tracing::info!(
                        device = %path.display(),
                        name = input.name(),
                        "an input device is found"
                    );
                    self.use_an_input(taken.id, input);
                }

                Err(_) if !taken.is_active => {}
                Ok(None) | Err(_) => self.control.let_go(taken.id)?,
            }
        }

        Ok(())
    }

    fn graphics_of(&mut self, device: DeviceId) -> Option<&mut Graphics> {
        self.graphics
            .iter_mut()
            .find(|graphics| graphics.id == device)
    }

    fn needs_a_card(&mut self) -> Result<()> {
        if self.graphics.is_empty() {
            return Err(Error::NoCard);
        }

        if self.screens() == 0 {
            tracing::info!("no screen is lit yet");
            self.looks_at = Some(now());
        }

        Ok(())
    }
}

fn understood_settings() -> vde_config::Result<Settings> {
    let (settings, skipped) = Settings::load_as_far_as_understood()?;

    for setting in &skipped {
        tracing::warn!(%setting, "a setting says nothing that is known, and the usual one is used");
    }

    Ok(settings)
}

fn graphics_on(control: &Control, path: &Path, wishes: &Wishes) -> Option<Graphics> {
    match Graphics::open(control, path, wishes) {
        Ok(opened) => Some(opened),

        Err(error) => {
            tracing::warn!(
                card = %path.display(),
                error = &error as &dyn std::error::Error,
                "a graphics card is not used"
            );
            None
        }
    }
}

fn allow_many_files() {
    let most = getrlimit(Resource::Nofile).maximum;
    let raised = setrlimit(
        Resource::Nofile,
        Rlimit {
            current: most,
            maximum: most,
        },
    );

    if let Err(errno) = raised {
        tracing::warn!(%errno, "programs share few open files");
    }
}

fn wishes_of(settings: &Settings, measured: BTreeMap<String, Arc<Measured>>) -> Wishes {
    for (name, screen) in &settings.screens {
        if let Some(factor) = screen.scale
            && Scale::nearest(factor).is_none()
        {
            tracing::warn!(screen = name, factor, "no screen is scaled by that");
        }
    }

    let wear = Wear::of(settings.theme());

    Wishes {
        head: Letterhead {
            wear,
            writing: writing_of(settings),
            order: order_of(settings),
        },
        ground: wear.floor.into(),
        accent: wear.accent.into(),
        pointer: Pointers::wished_for(settings.pointer.worn(), settings.pointer.size),
        screens: settings.screens.clone(),
        measured,
        lights_all: false,
    }
}

fn card_to_draw_with<Id: Copy + PartialEq>(
    cards: impl IntoIterator<Item = (Id, usize)>,
    offered: Option<Id>,
) -> Option<Id> {
    cards
        .into_iter()
        .min_by_key(|(id, screens)| (*screens == 0, offered != Some(*id)))
        .map(|(id, _)| id)
}

fn order_of(settings: &Settings) -> Order {
    Order {
        are_buttons_first: settings.windows.buttons == TitleButtons::Left,
        is_leftward: vde_words::spoken().is_leftward(),
    }
}

fn writing_of(settings: &Settings) -> Writing {
    let Text {
        font,
        fixed_font,
        letter_spacing,
        line_spacing,
        ..
    } = &settings.text;

    Writing {
        font: font.clone(),
        fixed_font: fixed_font.clone(),
        share: settings.text.share() as f32,
        fixed_share: settings.text.fixed_share() as f32,
        letter_spacing: letter_spacing.em(),
        line_spacing: line_spacing.times(),
    }
}

fn chords_of(keys: &Bindings) -> Chords {
    let own = keys
        .programs
        .keys()
        .enumerate()
        .map(|(place, chord)| (*chord, Command::BeginAProgram { place }));
    let ours = Does::ALL.into_iter().flat_map(|does| {
        let command = command_of(does);

        keys.of(does).into_iter().map(move |chord| (chord, command))
    });

    let asked = keys
        .all_asked_for()
        .enumerate()
        .filter_map(|(place, (.., asked))| {
            Some((
                asked.keys?,
                Command::StrikeForAProgram {
                    place,
                    is_pressed: true,
                },
            ))
        });

    Chords {
        struck: own.chain(asked).chain(ours).collect(),
        numbered: Numbered::ALL
            .into_iter()
            .map(|numbered| {
                let does = match numbered {
                    Numbered::Button => vde_input::Numbered::Button,

                    Numbered::Desktop => vde_input::Numbered::Desk {
                        takes_the_window: false,
                    },

                    Numbered::TakeToTheDesktop => vde_input::Numbered::Desk {
                        takes_the_window: true,
                    },
                };

                (keys.numbers.of(numbered).0, does)
            })
            .collect(),
        super_alone: match keys.super_alone {
            SuperAlone::Menu => Some(Command::OpenTheLauncher),
            SuperAlone::AllWindows => Some(Command::ShowAllWindows),
            SuperAlone::Nothing => None,
        },
    }
}

const fn turned(knob: Knob) -> Command {
    Command::Turn {
        knob,
        is_pressed: true,
    }
}

const fn steered(steer: Steer) -> Command {
    Command::SteerThePointer {
        steer,
        is_pressed: true,
    }
}

const fn command_of(does: Does) -> Command {
    match does {
        Does::Close => Command::CloseTheWindow,
        Does::Minimize => Command::MinimizeTheWindow,
        Does::Maximize => Command::MaximizeTheWindow,
        Does::FillTheScreen => Command::FillTheScreen,
        Does::StayOnTop => Command::StayOnTop,
        Does::Float => Command::FloatTheWindow,
        Does::TurnTheSplit => Command::TurnTheSplit,
        Does::ArrangeTheDesktop => Command::ArrangeTheDesk,
        Does::StepLeft => Command::StepTheWindow { toward: Edge::Left },
        Does::StepRight => Command::StepTheWindow {
            toward: Edge::Right,
        },
        Does::StepUp => Command::StepTheWindow { toward: Edge::Top },
        Does::StepDown => Command::StepTheWindow {
            toward: Edge::Bottom,
        },
        Does::SendLeft => Command::SendTheWindow { toward: Edge::Left },
        Does::SendRight => Command::SendTheWindow {
            toward: Edge::Right,
        },
        Does::SendUp => Command::SendTheWindow { toward: Edge::Top },
        Does::SendDown => Command::SendTheWindow {
            toward: Edge::Bottom,
        },
        Does::DesktopBefore => Command::StepTheDesk {
            is_backwards: true,
            takes_the_window: false,
        },
        Does::DesktopAfter => Command::StepTheDesk {
            is_backwards: false,
            takes_the_window: false,
        },
        Does::TakeToTheDesktopBefore => Command::StepTheDesk {
            is_backwards: true,
            takes_the_window: true,
        },
        Does::TakeToTheDesktopAfter => Command::StepTheDesk {
            is_backwards: false,
            takes_the_window: true,
        },
        Does::ShowTheDesktop => Command::ShowTheDesk,
        Does::ShowAllWindows => Command::ShowAllWindows,
        Does::Search => Command::Search,
        Does::Clipboard => Command::ShowWhatWasCopied,
        Does::Emoji => Command::PickAnEmoji,
        Does::Lock => Command::Lock,
        Does::Files => Command::OpenTheFiles,
        Does::Settings => Command::OpenTheSettings,
        Does::Terminal => Command::OpenATerminal,
        Does::TaskManager => Command::OpenTheTaskManager,
        Does::SecondScreen => Command::ChooseWhatTheScreensShow,
        Does::PickAColor => Command::PickAColor,
        Does::SwitchWindows => Command::SwitchWindows {
            is_backwards: false,
        },
        Does::SwitchWindowsBack => Command::SwitchWindows { is_backwards: true },
        Does::SwitchWindowsOfTheProgram => Command::SwitchWindowsOfTheProgram {
            is_backwards: false,
        },

        Does::SwitchWindowsOfTheProgramBack => {
            Command::SwitchWindowsOfTheProgram { is_backwards: true }
        }

        Does::SendBehind => Command::SendTheWindowBehind,
        Does::Louder => turned(Knob::Louder),
        Does::Quieter => turned(Knob::Quieter),
        Does::Silent => turned(Knob::Silent),
        Does::Microphone => turned(Knob::Microphone),
        Does::Brighter => turned(Knob::Brighter),
        Does::Darker => turned(Knob::Darker),
        Does::PlayOrPause => turned(Knob::PlayOrPause),
        Does::Stop => turned(Knob::Stop),
        Does::Next => turned(Knob::Next),
        Does::Previous => turned(Knob::Previous),
        Does::Picture => turned(Knob::Picture),
        Does::PictureOfTheScreen => turned(Knob::PictureOfTheScreen),
        Does::PictureOfTheWindow => turned(Knob::PictureOfTheWindow),
        Does::Film => turned(Knob::Film),
        Does::Enlarge => Command::Enlarge,
        Does::Reduce => Command::Reduce,
        Does::UsualSize => Command::ShowTheUsualSize,
        Does::ScreenReader => Command::TurnTheScreenReader,
        Does::StopMacros => Command::StopMacros,
        Does::ScreenKeyboard => Command::TurnTheScreenKeyboard,
        Does::PointerLeft => steered(Steer::Goes { right: -1, down: 0 }),
        Does::PointerRight => steered(Steer::Goes { right: 1, down: 0 }),
        Does::PointerUp => steered(Steer::Goes { right: 0, down: -1 }),
        Does::PointerDown => steered(Steer::Goes { right: 0, down: 1 }),
        Does::PointerClick => steered(Steer::Presses),
        Does::PointerRightClick => steered(Steer::PressesRight),
    }
}

const fn is_let_go_of(input: Input) -> bool {
    matches!(
        input,
        Input::Key {
            is_pressed: false,
            ..
        }
    )
}

const fn is_always_the_desktops(command: Option<Command>) -> bool {
    matches!(
        command,
        Some(Command::SwitchTo { .. } | Command::Leave | Command::TurnTheScreenReader)
    )
}

const fn is_passed_by(
    command: Option<Command>,
    takes_all_keys: bool,
    is_learned: bool,
    is_sent_elsewhere: bool,
) -> bool {
    let is_never_passed_by = matches!(
        command,
        Some(
            Command::SwitchTo { .. }
                | Command::Leave
                | Command::HearThemAgain
                | Command::TurnTheScreenReader
        )
    );
    let is_turned_anyway = !is_learned && matches!(command, Some(Command::Turn { .. }));

    is_sent_elsewhere && !is_never_passed_by
        || takes_all_keys && !is_never_passed_by && !is_turned_anyway
}

const fn sight_of(colours: Colours) -> Sight {
    match colours {
        Colours::AsTheyAre => Sight::Full,
        Colours::Grey => Sight::Grey,
        Colours::ForWeakRed => Sight::WeakInRed,
        Colours::ForWeakGreen => Sight::WeakInGreen,
        Colours::ForWeakBlue => Sight::WeakInBlue,
    }
}

fn place_for(night_light: &NightLight) -> Option<Place> {
    let asks_for_one = night_light.is_on && night_light.when == When::Sunset;

    asks_for_one.then(Place::of_the_time_zone).flatten()
}

fn keys_of(settings: &Settings) -> Keys {
    let keyboard = &settings.keyboard;
    let options: Vec<&str> = keyboard.options.iter().map(String::as_str).collect();

    let is_told = keyboard.layout.is_some() || env::var_os("XKB_DEFAULT_LAYOUT").is_some();
    let keys = if is_told {
        Keys::of(keyboard.layout.as_deref(), &keyboard.variant, &options)
    } else {
        let console = Console::here();
        let of_the_console = console
            .options
            .split(',')
            .filter(|option| !option.is_empty());
        let options: Vec<&str> = if options.is_empty() {
            of_the_console.collect()
        } else {
            options
        };

        Keys::of(console.layout.as_deref(), &console.variant, &options)
    };

    if keyboard.locks_numbers {
        keys.with_numbers()
    } else {
        keys
    }
}

fn types_otherwise(wished: &Keyboard, before: &Keyboard) -> bool {
    wished.layout != before.layout
        || wished.variant != before.variant
        || wished.options != before.options
        || wished.locks_numbers != before.locks_numbers
}

fn manners_of(settings: &Settings) -> Manners {
    const SLOWEST_SCROLL: f64 = 0.1;
    const FASTEST_SCROLL: f64 = 10.0;

    let Pointer {
        speed,
        pace,
        scroll_speed,
        scrolls_naturally,
        is_left_handed,
        scrolls_with_the_middle_held,
        ..
    } = settings.pointer;
    let speed_of = |speed: f64| if speed.is_finite() { speed } else { 0.0 };
    let scrolls_by = |speed: f64| {
        if speed.is_finite() {
            speed.clamp(SLOWEST_SCROLL, FASTEST_SCROLL)
        } else {
            1.0
        }
    };
    let touchpad = &settings.touchpad;
    let pace_of = |pace: Pace| match pace {
        Pace::Even => vde_input::Pace::Even,
        Pace::Grows => vde_input::Pace::Grows,
    };

    Manners {
        pointer: Manner {
            speed: speed_of(speed),
            pace: pace_of(pace),
            scrolls_naturally,
            scroll_speed: scrolls_by(scroll_speed),
            is_left_handed,
            scrolls_with_the_middle_held,
        },
        touchpad: TouchManner {
            is_on: touchpad.is_on,
            moves: Manner {
                speed: speed_of(touchpad.speed),
                pace: pace_of(touchpad.pace),
                scrolls_naturally: touchpad.scrolls_naturally,
                scroll_speed: scrolls_by(touchpad.scroll_speed),
                is_left_handed: false,
                scrolls_with_the_middle_held: false,
            },
            taps: touchpad.taps,
            drags_after_a_tap: touchpad.drags_after_a_tap,
            clicks: match touchpad.clicks {
                Clicks::ByFingers => vde_input::Clicks::ByFingers,
                Clicks::ByPlace => vde_input::Clicks::ByPlace,
            },
            rests_while_typing: touchpad.rests_while_typing,
        },
    }
}

fn draws_as_wished(input: &mut Device, wished: &BTreeMap<String, DrawingTablet>) {
    if let Some(TabletDevice::Tablet(tablet)) = input.tablet_device() {
        let wished = wished.get(&tablet.about.name).cloned().unwrap_or_default();

        input.draws_by(pen_manner_of(&wished));
    }
}

fn pen_manner_of(wished: &DrawingTablet) -> PenManner {
    const RIGHT: u16 = 0x14b;
    const MIDDLE: u16 = 0x14c;
    const BACK: u16 = 0x113;
    const FORWARD: u16 = 0x114;

    let buttons = [
        wished.lower_button,
        wished.upper_button,
        wished.third_button,
    ];
    let mut sends = PenManner::BUTTONS.map(Some);

    for (sent, button) in sends.iter_mut().zip(buttons) {
        *sent = match button {
            PenButton::Default => *sent,
            PenButton::RightClick => Some(RIGHT),
            PenButton::MiddleClick => Some(MIDDLE),
            PenButton::Back => Some(BACK),
            PenButton::Forward => Some(FORWARD),
            PenButton::Nothing => None,
        };
    }

    PenManner {
        counts_from: wished.presses_from(),
        bend: wished.tip_feel.bend(),
        sends,
    }
}

const fn typed(Struck { code, is_pressed }: Struck) -> Input {
    Input::Key { code, is_pressed }
}

fn at_this_time(inputs: Vec<Input>) -> Vec<(Duration, Input)> {
    let at = now();

    inputs.into_iter().map(|input| (at, input)).collect()
}

pub fn now() -> Duration {
    Duration::try_from(clock_gettime(ClockId::Monotonic)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use vde_input::{Command, Knob};

    use super::{card_to_draw_with, is_passed_by};

    #[test]
    fn programs_draw_with_a_card_that_has_screens_and_stay_with_it_while_it_has() {
        const WITHOUT: (u8, usize) = (0, 0);
        const BESIDE_IT: (u8, usize) = (1, 3);

        assert_eq!(card_to_draw_with([WITHOUT, BESIDE_IT], None), Some(1));
        assert_eq!(card_to_draw_with([WITHOUT, BESIDE_IT], Some(0)), Some(1));
        assert_eq!(card_to_draw_with([(0, 1), BESIDE_IT], None), Some(0));
        assert_eq!(card_to_draw_with([(0, 1), BESIDE_IT], Some(1)), Some(1));
    }

    #[test]
    fn programs_stay_with_their_card_while_no_card_has_a_screen() {
        assert_eq!(card_to_draw_with([(0, 0), (1, 0)], Some(1)), Some(1));
        assert_eq!(card_to_draw_with([(0, 0), (1, 0)], None), Some(0));
        assert_eq!(card_to_draw_with([(0, 0)], Some(1)), Some(0));
        assert_eq!(card_to_draw_with::<u8>([], None), None);
    }

    #[test]
    fn super_and_escape_stay_with_the_desktop_wherever_the_keys_go_and_the_rest_follow_them() {
        let louder = Some(Command::Turn {
            knob: Knob::Louder,
            is_pressed: true,
        });

        for takes_all_keys in [false, true] {
            assert!(!is_passed_by(
                Some(Command::HearThemAgain),
                takes_all_keys,
                false,
                true
            ));
        }

        assert!(is_passed_by(
            Some(Command::OpenTheLauncher),
            false,
            false,
            true
        ));
        assert!(is_passed_by(Some(Command::Lock), false, false, true));
        assert!(is_passed_by(louder, false, false, true));
        assert!(!is_passed_by(louder, true, false, false));
        assert!(is_passed_by(louder, true, true, false));
        assert!(!is_passed_by(Some(Command::Lock), false, false, false));
    }
}
