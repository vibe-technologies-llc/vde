mod apart;

use std::{
    os::fd::BorrowedFd,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use vde_config::{Glass, Pane, Settings};
use vde_core::{DeviceNumber, Edge, Modifiers, Pixels, Secret};
use vde_render::{Framed, Renderer, Writing};
use vde_wayland::{
    Carried, Carrier, Clipboard, Configured, Dragged, Event, Files, Hung, Margins, Opening,
    Pointed, PointerButton, Shown, Source, States, Touched, token_to_come_to_the_front,
};
use vde_widgets::Stand;

use self::apart::{Behind, Growth};
use crate::{
    app::{App, Place, own_name, reached},
    card::Growing,
    desk::{Desk, Wish},
    desktop::Desktop,
    error::{Error, Result},
    extent::Extent,
    face::{Departure, Face, Lifted, Views},
    house::{Door, House, Knock, Newcomer, RoomKey},
    listening::Listening,
    mirror::{self, Mirror},
    picking,
    raised::{Follows, Raised},
    sheets::Sheets,
    slip::{Bundle, Slip},
    stage::{Picture, Stage},
    touch::{Surface, Touch},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    ByItself,
    ByTheCompositor,
}

pub struct Window<A: App> {
    face: Face<A>,
    title: String,
    floating: (u32, u32),
    most: Option<(u32, u32)>,
    format: u32,
    ended: Option<Ended>,
    touch: Touch,
    listening: Listening,
    submenus: Vec<Raised>,
    raised: Option<Raised>,
    card: Option<vde_core::Rect>,
    stands: Place,
    mirror: Mirror,
    real_states: States,
    last_at: Option<(f64, f64)>,
    stage: Stage,
    desktop: Rc<Desktop>,
    wire: vde_wayland::Window,
    behind: Option<Behind>,
    growth: Growth,
    renderer: Rc<Renderer>,
    carrier: Option<Carrier>,
    growing: Option<Growing>,
    glass: Glass,
}

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    is_pointed_at: bool,
    is_offered_to: bool,
    is_composing: bool,
    has_the_keys: bool,
}

impl Held {
    fn by(wire: &vde_wayland::Window) -> Self {
        Self {
            is_pointed_at: wire.is_pointed_at(),
            is_offered_to: wire.is_offered_to(),
            is_composing: wire.is_composing(),
            has_the_keys: wire.has_the_keys(),
        }
    }

    const fn or(self, other: Self) -> Self {
        Self {
            is_pointed_at: self.is_pointed_at || other.is_pointed_at,
            is_offered_to: self.is_offered_to || other.is_offered_to,
            is_composing: self.is_composing || other.is_composing,
            has_the_keys: self.has_the_keys || other.has_the_keys,
        }
    }

    fn hands_over(self, event: &Event, others: Self) -> bool {
        match event {
            Event::Pointer(Pointed::Left) => others.is_pointed_at,
            Event::Offered { at: None } => others.is_offered_to,
            Event::Composing { text } => text.is_empty() && others.is_composing,
            Event::Held(_) => others.has_the_keys && !self.has_the_keys,
            _ => false,
        }
    }
}

impl<A: App> Drop for Window<A> {
    fn drop(&mut self) {
        self.lower_the_submenus(0);
    }
}

impl<A: App> Window<A> {
    pub fn new(
        app: A,
        mut wire: vde_wayland::Window,
        renderer: Rc<Renderer>,
        desktop: Rc<Desktop>,
        door: Option<Door>,
    ) -> Result<Self> {
        const LONGEST: Duration = Duration::from_millis(120);

        let stands = app.place();
        let least = app.least_size();

        wire.set_least_size(least.width.unsigned_abs(), least.height.unsigned_abs());

        if let Some(parent) = app.parent() {
            wire.belongs_to(&parent);
        }

        desktop.wakes(wire.waker());

        if matches!(stands, Place::Panel { .. }) {
            wire.takes_cards();
        }

        if app.keeps_what_is_brought() {
            wire.keeps_what_is_brought();
        }

        lies_as_wished(&mut wire, stands);

        if app.is_a_question() {
            wire.asks_the_person();
        }

        if app.waits_for_an_answer() {
            wire.waits_for_an_answer();
        }

        if let Some(window) = app.hangs_at() {
            wire.hangs_at(&window);
        }

        let format = Sheets::format_for(&wire)?;
        let adapter = renderer.adapter();
        let desk = Desk::woken_by(Some(wire.waker()))
            .with_adapter(adapter.name.clone(), adapter.driver.clone())
            .with_nameplate(wire.nameplate())
            .with_door(door);

        renderer
            .letters()
            .write_with(&writing_of(&desktop.settings()));

        let mut face = Face::new(
            app,
            &desktop.settings(),
            desk,
            renderer.letters().measure(1.0),
        );
        let is_see_through = format == vde_core::DmaBuf::ARGB8888;

        let extent = Extent {
            is_see_through,
            ..face.extent
        };

        if !face.is_worked_by_screen_readers() {
            wire.hides_its_keys();
        }

        face.fits(extent, None);
        face.awaits_its_size = true;
        face.raises_menus = true;
        face.stands_its_dialogs_apart();
        face.shows_live_windows = wire.can_show_windows();

        let is_leftward = mirror::is_leftward_now();
        let mut window = Self {
            title: face.title(),
            floating: (extent.width, extent.height),
            most: None,
            mirror: Mirror::for_window(is_leftward, extent.window().width),
            real_states: extent.states,
            last_at: None,
            face,
            format,
            ended: None,
            touch: Touch::default(),
            listening: Listening::woken_by(wire.waker()),
            submenus: Vec::new(),
            raised: None,
            card: None,
            stands,
            stage: Stage::on(wire.canvas(), format),
            desktop,
            wire,
            behind: None,
            growth: Growth::default(),
            renderer,
            carrier: None,
            growing: None,
            glass: Glass::default(),
        };

        window.desktop.hear_all(LONGEST);
        window.do_as_the_desktop();
        Ok(window)
    }

    pub(crate) fn lodged(
        mut self,
        house: &House,
        size: Option<(u32, u32)>,
        views: Option<Views>,
    ) -> Self {
        self.face.lodger = Some(house.lodges(&self.title, Some(self.wire.waker())));
        self.face.carries_windows = self.wire.can_carry_windows();

        if let Some((width, height)) = size {
            self.floating = (width, height);
            self.face.fits(
                Extent {
                    width,
                    height,
                    ..self.face.extent
                },
                None,
            );
        }

        if let Some(views) = views {
            self.face.takes_the_views(views);
        }

        self
    }

    fn do_as_the_desktop(&mut self) {
        let writing = writing_of(&self.desktop.settings());

        if self.renderer.letters().write_with(&writing) {
            let extent = self.face.extent;
            let measure = self.renderer.letters().measure(extent.factor());

            self.face.fits(extent, Some(measure));
            self.turned_around(|window| {
                let extent = window.face.extent;
                let measure = window.renderer.letters().measure(extent.factor());

                window.face.fits(extent, Some(measure));
            });
        }

        self.face
            .is_settled(&self.desktop.settings(), Instant::now());
        self.face.looks(self.desktop.looks(), Instant::now());
        self.face.is_still = self.desktop.is_still() || !self.desktop.settings().motion.is_on;
        self.face.moves_as(&self.desktop.settings().motion);
        self.stand_as_wished();

        let glass = self.desktop.settings().glass;

        if std::mem::replace(&mut self.glass, glass) != glass {
            self.face.needs_a_frame();
            self.face.what_is_raised_needs_a_frame();
        }
    }

    fn seen_through(&self, pane: Option<Pane>) -> Option<f32> {
        let settings = self.desktop.settings();

        pane.filter(|pane| {
            settings.glass.is_behind(*pane)
                && self.wire.can_blur()
                && self.format == vde_core::DmaBuf::ARGB8888
                && !settings.ease.is_in_high_contrast
        })
        .map(|_| settings.glass.seen_through())
    }

    fn stand_as_wished(&mut self) {
        let now = self.face.place();

        if let Place::Panel {
            thickness, bearing, ..
        } = now
            && now != self.stands
        {
            self.wire.bears_itself(thickness, bearing);
        }

        if now != self.stands {
            lies_as_wished(&mut self.wire, now);
        }

        self.stands = now;
    }

    pub fn run(mut self) -> Result<Ended> {
        loop {
            if let Some(ended) = self.ended {
                return Ok(ended);
            }

            match self.goes_on() {
                Ok(()) => {}

                Err(error) if error.is_of_a_lost_connection() && self.face.is_a_window() => {
                    self.comes_back(error)?;
                }

                Err(error) if error.is_of_a_lost_device() => self.draws_anew_if_it_can()?,

                Err(error) => return Err(error),
            }
        }
    }

    fn sync_mirror(&mut self) {
        let is_leftward = mirror::is_leftward_now();
        let was_leftward = self.mirror.is_leftward;

        let desired_states = self.face.stands_in(if is_leftward {
            mirror::states(self.real_states)
        } else {
            self.real_states
        });

        if desired_states != self.face.extent.states {
            self.face.fits(
                Extent {
                    states: desired_states,
                    ..self.face.extent
                },
                None,
            );
        }

        self.mirror
            .set(is_leftward, 0.0, self.face.extent.window().width);

        if is_leftward != was_leftward {
            self.card = None;
            self.face.is_stale = true;
            self.face.what_is_raised_needs_a_frame();
        }
    }

    fn real_margins(&self) -> Margins {
        let margins = self.face.extent.margins();

        if self.mirror.is_leftward {
            mirror::margins(margins)
        } else {
            margins
        }
    }

    fn pointer_shape(&self) -> vde_wayland::PointerShape {
        pointer_shape_of(&self.face, &self.mirror)
    }

    fn press_at(&mut self, (x, y): (f64, f64)) {
        let real = self.real_margins();
        let factor = f64::from(self.face.extent.factor());

        let x = ((x - f64::from(real.left)) * factor) as f32;
        let y = ((y - f64::from(real.top)) * factor) as f32;

        self.mirror.press_at(x, y);
    }

    fn to_face_surface(&self, x: f64, y: f64) -> (f64, f64) {
        to_face_surface(&self.mirror, self.face.extent, x, y)
    }

    fn goes_on(&mut self) -> Result<()> {
        let now = Instant::now();

        for stage in self.stages() {
            stage.may_try_again(now);
        }

        self.sync_mirror();
        self.turned_around(Self::sync_mirror);
        self.listening.hears(&mut self.face, now);
        self.face.go_on(now);

        if self.stage.can_draw() {
            self.face.lets_the_app_catch_up(now);
        }

        self.do_what_is_wished();
        self.heed_the_dialog()?;
        self.fit_the_page();
        self.face.settle(now);
        self.grow_the_dialog(now);

        if self.face.is_pulled_by_what_hangs() {
            self.wire.take_what_hangs(self.face.takes_what_hangs());
        }

        self.raise_what_is_open(now)?;
        self.sync_pointer(now);
        self.draw(now)?;
        self.tell_the_screen_reader(now);
        self.place_the_composing();
        self.stage.show();

        for raised in self.raised.iter_mut().chain(&mut self.submenus) {
            raised.stage.show();
        }

        self.draw_what_is_behind(now)?;
        self.grow_the_card(now);
        self.wait(now)?;

        let now = Instant::now();

        self.face.is_crowded(self.wire.is_crowded());
        self.rest_the_finger(now);

        if self.desktop.has_news() {
            self.do_as_the_desktop();
        }

        if self.wire.is_told_of_its_card_anew() {
            self.draws_anew_if_it_can()?;
        }

        self.face.take_what_is_posted(now);
        self.face.hears_the_house(now);
        self.do_what_is_wished();
        self.open_what_departs();
        Ok(())
    }

    fn tell_the_screen_reader(&mut self, now: Instant) {
        let has_the_keys = self.has_the_keys();

        self.listening.tells(&mut self.face, has_the_keys, now);
    }

    fn has_the_keys(&self) -> bool {
        let of_the_others = [
            self.raised.as_ref().map(|raised| &raised.wire),
            self.behind.as_ref().map(|behind| &behind.wire),
        ];

        of_the_others
            .into_iter()
            .flatten()
            .chain(self.submenus.iter().map(|submenu| &submenu.wire))
            .chain([&self.wire])
            .any(vde_wayland::Window::has_the_keys)
    }

    fn draws_anew_if_it_can(&mut self) -> Result<()> {
        match self.draws_anew() {
            Err(error) if error.may_pass() => {
                let now = Instant::now();

                for stage in self.stages() {
                    stage.goes_without_a_frame(&error, now);
                }

                Ok(())
            }

            drawn => drawn,
        }
    }

    fn stages(&mut self) -> impl Iterator<Item = &mut Stage> {
        [&mut self.stage]
            .into_iter()
            .chain(self.behind.as_mut().map(|behind| &mut behind.stage))
            .chain(
                self.raised
                    .iter_mut()
                    .chain(&mut self.submenus)
                    .map(|raised| &mut raised.stage),
            )
    }

    fn draws_anew(&mut self) -> Result<()> {
        let card = self.wire.main_device().map(DeviceNumber::of);

        self.renderer = Rc::new(self.renderer.opened_anew(card)?);
        self.stage.forget_what_is_drawn();
        self.turned_around(|window| {
            window.stage.forget_what_is_drawn();
            window.face.needs_a_frame();
        });

        if let Some(raised) = &mut self.raised {
            raised.stage.forget_what_is_drawn();
            self.face.what_is_raised_needs_a_frame();
        }

        for (above, submenu) in self.submenus.iter_mut().enumerate() {
            submenu.stage.forget_what_is_drawn();
            self.face.submenu_needs_a_frame(above);
        }

        self.face.needs_a_frame();
        Ok(())
    }

    fn comes_back(&mut self, mut lost: Error) -> Result<()> {
        const BETWEEN_TRIES: Duration = Duration::from_millis(100);
        const TRIES: u32 = 10;

        self.close_the_dialog();

        for _ in 0..TRIES {
            match self.opened_anew() {
                Ok(wire) => {
                    self.is_shown_by(wire);
                    return Ok(());
                }

                Err(error) => lost = error,
            }

            thread::sleep(BETWEEN_TRIES);
        }

        Err(lost)
    }

    fn opened_anew(&self) -> Result<vde_wayland::Window> {
        let opening = Opening {
            app_id: &own_name(),
            title: &self.title,
            token: None,
            hung: None,
        };

        Ok(self.wire.opened_again(&reached()?, opening)?)
    }

    fn is_shown_by(&mut self, wire: vde_wayland::Window) {
        let now = Instant::now();
        let States {
            is_maximized,
            is_full_screen,
            ..
        } = self.face.extent.states;
        let least = self.face.app.least_size();

        self.lower_the_submenus(0);
        self.raised = None;
        self.touch = Touch::default();
        self.face.point(Pointed::Left, now);
        self.face.holds(Modifiers::NONE);
        self.stage = Stage::on(wire.canvas(), self.format);
        self.carrier = None;
        self.wire = wire;
        self.face.carries_windows = self.wire.can_carry_windows();
        self.wire
            .set_least_size(least.width.unsigned_abs(), least.height.unsigned_abs());

        if is_maximized {
            self.wire.maximize(true);
        }

        if is_full_screen {
            self.wire.fill_the_screen(true);
        }
    }

    fn wait(&mut self, now: Instant) -> Result<()> {
        let until = self.until(now);
        let mut ready: Vec<BorrowedFd<'_>> = self.stage.done().into_iter().collect();
        let mut others: Vec<&mut vde_wayland::Window> = Vec::new();

        for Raised { wire, stage, .. } in self.raised.iter_mut().chain(&mut self.submenus) {
            ready.extend(stage.done());
            others.push(wire);
        }

        if let Some(Behind { wire, stage, .. }) = &mut self.behind {
            ready.extend(stage.done());
            others.push(wire);
        }

        let below = self.wire.wait_among(&mut others, until, &ready)?;
        let of_the_window = match &mut self.behind {
            Some(behind) => behind.wire.hears_what_came()?,
            None => Vec::new(),
        };

        self.hear_what_came(below)?;

        for event in of_the_window {
            self.hear_behind(event, Instant::now());
        }

        Ok(())
    }

    fn hear_what_came(&mut self, below: Vec<Event>) -> Result<()> {
        let now = Instant::now();
        let held = Held::by(&self.wire);

        let risen: Vec<Held> = self
            .raised
            .iter()
            .chain(&self.submenus)
            .map(|raised| Held::by(&raised.wire))
            .collect();

        for (place, raised) in self.raised.iter_mut().chain(&mut self.submenus).enumerate() {
            let others = risen
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != place)
                .map(|(_, held)| *held)
                .fold(held, Held::or);

            for event in raised.wire.hears_what_came()? {
                if risen[place].hands_over(&event, others) {
                    continue;
                }

                let is_pointer = matches!(event, Event::Pointer(_));
                let is_taken_with_the_keys =
                    place == 0 && matches!(event, Event::CloseAsked) && !held.has_the_keys;

                raised.hear(
                    event,
                    &mut self.face,
                    &mut self.touch,
                    |factor| self.renderer.letters().measure(factor),
                    now,
                );

                if is_taken_with_the_keys {
                    self.face.left_the_keys(now);
                }

                if is_pointer && raised.wire.is_pointed_at() {
                    self.face.settle(now);
                    raised
                        .wire
                        .point_with(pointer_shape_of(&self.face, &self.mirror));
                }
            }

            if raised.wire.is_pointed_at() {
                self.face.settle(now);
                raised
                    .wire
                    .point_with(pointer_shape_of(&self.face, &self.mirror));
            }
        }

        if !risen.is_empty() {
            self.do_what_is_wished();
        }

        let above = risen.into_iter().fold(Held::default(), Held::or);

        for event in below {
            let is_still_typed_with =
                above.has_the_keys && !held.has_the_keys && matches!(event, Event::Focused(false));

            if !is_still_typed_with && !held.hands_over(&event, above) {
                self.hear(event, now);
            }
        }

        Ok(())
    }

    fn raise_what_is_open(&mut self, now: Instant) -> Result<()> {
        let rise = self.face.to_raise();
        let goes_on = self
            .raised
            .as_ref()
            .zip(rise)
            .is_some_and(|(raised, rise)| raised.is_of(rise.number));

        if !goes_on {
            self.lower_the_submenus(0);
        }

        let was_closed = self
            .raised
            .take_if(|raised| rise.is_none_or(|rise| !raised.is_of(rise.number)))
            .is_some();

        if was_closed && let Some(finger) = self.touch.cancel(Surface::Popup) {
            self.touch
                .feel(&mut self.face, finger, |x, y| (x, y), 1.0, now);
        }

        match (&mut self.raised, rise) {
            (Some(raised), Some(rise)) => {
                raised.follow(
                    rise,
                    self.face.extent.factor(),
                    self.face.risen_factor(),
                    &self.mirror,
                    Follows {
                        now,
                        shows_windows: self.face.shows_windows_on_what_is_raised(),
                        glides: self.face.glides_as_it_is_raised(),
                        has_news: self.face.has_news_of_what_is_raised(),
                    },
                );
            }

            (None, Some(rise)) => {
                self.raised = Some(Raised::over(
                    &mut self.face,
                    rise,
                    &self.wire,
                    self.format,
                    &self.mirror,
                )?);
            }

            _ => {}
        }

        self.raise_the_submenus()
    }

    fn raise_the_submenus(&mut self) -> Result<()> {
        let rises = self.face.submenus_to_raise();

        let kept = self
            .submenus
            .iter()
            .zip(&rises)
            .take_while(|(submenu, rise)| submenu.is_of(rise.number))
            .count();

        self.lower_the_submenus(kept);

        for (above, rise) in rises.into_iter().enumerate() {
            let (lower, upper) = self.submenus.split_at_mut(above);
            let Some(below) = lower.last().or(self.raised.as_ref()) else {
                break;
            };

            if let Some(submenu) = upper.first_mut() {
                submenu.follows_its_row(&mut self.face, (above, rise), below);
                continue;
            }

            if !below.is_drawn() {
                break;
            }

            let submenu = Raised::beside_a_row(&mut self.face, (above, rise), below, self.format)?;

            self.submenus.push(submenu);
        }

        Ok(())
    }

    fn lower_the_submenus(&mut self, kept: usize) {
        while self.submenus.len() > kept {
            self.submenus.pop();
        }
    }

    fn sync_pointer(&mut self, now: Instant) {
        self.face.settle(now);

        let pointed = self
            .raised
            .iter_mut()
            .chain(&mut self.submenus)
            .find(|raised| raised.wire.is_pointed_at());

        if let Some(raised) = pointed {
            raised
                .wire
                .point_with(pointer_shape_of(&self.face, &self.mirror));
        } else if self.wire.is_pointed_at() {
            self.wire.point_with(self.pointer_shape());
        }
    }

    fn until(&self, now: Instant) -> Option<Instant> {
        let can_draw = self.stage.can_draw();
        let of_the_menus = self
            .raised
            .iter()
            .chain(&self.submenus)
            .filter_map(|raised| raised.stage.goes_on_at(now));
        let of_the_frame = self
            .face
            .until(now)
            .into_iter()
            .chain(self.is_to_be_lower().then_some(now))
            .chain(self.is_to_grow().then_some(now))
            .filter(|until| *until > now || can_draw);

        let of_the_windows = self
            .raised
            .as_ref()
            .filter(|raised| self.face.is_arranging_the_windows() && raised.can_go_on())
            .map(|_| now);

        of_the_frame
            .chain(of_the_windows)
            .chain(self.stage.goes_on_at(now))
            .chain(of_the_menus)
            .chain(self.behind.as_ref().and_then(|behind| behind.moves_at(now)))
            .chain(self.touch.until())
            .chain(self.listening.tells_again_at(&self.face))
            .chain(self.growing.as_ref().and_then(|growing| {
                growing.goes_on_at(!self.wire.is_what_is_carried_wanted(), now)
            }))
            .min()
    }

    fn draw(&mut self, now: Instant) -> Result<()> {
        self.fit_the_page();

        let seen_through_when_raised = self.seen_through(self.face.pane_of_what_is_raised());

        if let Some(raised) = &mut self.raised
            && raised.stage.can_draw()
            && (self.face.has_news_of_what_is_raised() || raised.stage.moves_by(now))
        {
            self.face.settle(now);

            if raised.draw(
                &self.face,
                &self.renderer,
                now,
                (self.mirror.is_leftward, seen_through_when_raised),
            )? {
                self.face.what_is_raised_is_seen();
            }
        }

        self.draw_the_submenus(now)?;
        self.draw_the_window(now)
    }

    fn draw_the_submenus(&mut self, now: Instant) -> Result<()> {
        let seen_through = self.seen_through(Some(Pane::Menu));

        for (above, submenu) in self.submenus.iter_mut().enumerate() {
            let is_due = self.face.submenu_has_news(above) || submenu.stage.moves_by(now);

            if !is_due || !submenu.stage.can_draw() {
                continue;
            }

            self.face.settle(now);

            if submenu.draw(
                &self.face,
                &self.renderer,
                now,
                (self.mirror.is_leftward, seen_through),
            )? {
                self.face.submenu_is_seen(above);
            }
        }

        Ok(())
    }

    fn draw_the_window(&mut self, now: Instant) -> Result<()> {
        let is_due = self.face.has_news() || self.stage.moves_by(now);

        if !is_due || !self.stage.can_draw() {
            return Ok(());
        }

        self.face.settle(now);

        if !self.face.has_news() && !self.stage.moves_by(now) {
            return Ok(());
        }

        let extent = self.face.extent;
        let face_margins = extent.margins();
        let real_margins = self.real_margins();

        let card = self.face.card().map(|card| {
            self.mirror
                .surface_rect(card, face_margins.left, real_margins.left, extent.width)
        });

        if card != self.card {
            self.card = card;

            if let Some(card) = card {
                self.wire.has_its_card_at(card);
            }
        }

        let takes: Option<Vec<vde_core::Rect>> = self.face.takes_input_at().map(|rects| {
            rects
                .iter()
                .map(|rect| {
                    self.mirror.surface_rect(
                        *rect,
                        face_margins.left,
                        real_margins.left,
                        extent.width,
                    )
                })
                .collect()
        });

        self.stage.takes_input_at(takes.as_deref());

        let face_window = extent.window();
        let window = vde_widgets::Rect::new(
            extent.pixels(real_margins.left) as f32,
            face_window.y,
            face_window.width,
            face_window.height,
        );

        self.mirror.set(self.mirror.is_leftward, 0.0, window.width);

        let turned_shapes = self
            .mirror
            .is_leftward
            .then(|| self.mirror.shapes(&self.face.shapes, &self.face.measure));
        let shapes = turned_shapes.as_deref().unwrap_or(&self.face.shapes);

        let seen_through = self.seen_through(self.face.pane());
        let picture = Picture {
            shapes,
            cells: &self.face.cells,
            tiles: &self.face.tiles(),
            from: (window.x, window.y),
            framed: extent.is_see_through.then_some(Framed {
                window,
                corner: extent.radius(),
                shadow: extent.shadow(),
            }),
            size: extent.whole(),
            stand: Stand {
                size: (window.width as u32, window.height as u32),
                scale: extent.factor(),
            },
            grows_from: if self.is_the_dialog() {
                Some(vde_widgets::GrowsFrom::Above)
            } else {
                self.face.grows_from()
            },
            is_still: self.face.is_still,
            only_fades: self.face.only_fades,
            pace: self.face.pace,
            shown: Shown {
                serial: None,
                width: extent.width,
                height: extent.height,
                margins: real_margins,
                grip: if self.is_the_dialog() {
                    0
                } else {
                    extent.grip()
                },
                scale: extent.scale,
                is_opaque: real_margins == Margins::default()
                    && extent.logical_radius() == 0
                    && !self.face.is_see_through()
                    && seen_through.is_none(),
                blur_radius: None,
            },
            seen_through,
        };

        if self
            .stage
            .draw(&picture, &self.renderer, &mut self.wire, now)?
        {
            self.face.is_seen();
            self.place_the_composing();
        }

        Ok(())
    }

    fn fit_the_page(&mut self) {
        let (Some((_, most)), Some(height)) = (self.most, self.face.height_of_the_page()) else {
            return;
        };

        let height = height.clamp(1, most.max(1));

        if height < self.face.extent.height && self.waits_to_be_lower() {
            return;
        }

        if height != self.face.extent.height {
            self.face.fits(
                Extent {
                    height,
                    ..self.face.extent
                },
                None,
            );
        }
    }

    fn waits_to_be_lower(&self) -> bool {
        let keeps_its_foot = self.face.app.place() != Place::Level;

        keeps_its_foot
            && self.face.grows_from().is_some()
            && (self.face.has_news() || self.stage.moves_at.is_some())
    }

    fn is_to_be_lower(&self) -> bool {
        self.face.grows_from().is_some()
            && !self.waits_to_be_lower()
            && self
                .face
                .height_of_the_page()
                .is_some_and(|height| height.max(1) < self.face.extent.height)
    }

    fn place_the_composing(&self) {
        if let (Some(raised), Some(at)) = (&self.raised, self.face.risen_typed_at) {
            let (x, y, width, height) = raised.composing_rect(at, self.face.extent);

            self.compose_on(&raised.wire, (x, y, width, height));
            self.compose_on(
                &self.wire,
                raised.composing_rect_on_window(at, self.face.extent),
            );
            return;
        }

        let real_margins = self.real_margins();
        let factor = self.face.extent.factor();

        let Some(at) = self.face.typed_at else {
            self.wire.compose_nowhere();
            return;
        };
        let at = self.mirror.seen(at).moved(
            self.face.extent.pixels(real_margins.left) as f32,
            self.face.extent.pixels(real_margins.top) as f32,
        );

        self.compose_on(
            &self.wire,
            (
                (at.x / factor) as i32,
                (at.y / factor) as i32,
                (at.width / factor).ceil() as i32,
                (at.height / factor).ceil() as i32,
            ),
        );
    }

    fn compose_on(&self, wire: &vde_wayland::Window, (x, y, width, height): (i32, i32, i32, i32)) {
        if self.face.is_typing_a_secret() {
            wire.compose_a_secret_at(x, y, width, height);
        } else {
            wire.compose_at(x, y, width, height);
        }
    }

    fn hear(&mut self, event: Event, now: Instant) {
        match event {
            Event::CloseAsked if self.is_the_dialog() => {
                self.face.close_the_dialog(now);
            }

            Event::Configured(configured) if self.is_the_dialog() => {
                self.fit_the_dialog(&configured);
            }

            Event::Recoloured if self.is_the_dialog() => self.face.needs_a_frame(),
            Event::Focused(false) if self.behind.is_some() && self.has_the_keys() => {}

            Event::CloseAsked if self.face.is_a_window() => self.face.asks_to_close(now),
            Event::CloseAsked => self.ended = Some(Ended::ByTheCompositor),
            Event::Seen => self.stage.is_seen(),
            Event::Configured(configured) => self.fit(configured),

            Event::Scaled(scale) => {
                let extent = Extent {
                    scale,
                    ..self.face.extent
                };
                let measure = self.renderer.letters().measure(extent.factor());

                self.face.fits(extent, Some(measure));
            }

            Event::Freed { buffer } => self.stage.was_freed(buffer),

            Event::Pointer(Pointed::Moved { x, y }) => {
                self.last_at = Some((x, y));

                let (x, y) = self.to_face_surface(x, y);

                self.face.point(Pointed::Moved { x, y }, now);
                self.face.settle(now);
                self.wire.point_with(self.pointer_shape());
            }

            Event::Pointer(Pointed::Pressed { button, at }) => {
                if button == PointerButton::Left
                    && let Some(at) = self.last_at
                {
                    self.press_at(at);
                }

                self.face.point(Pointed::Pressed { button, at }, now);
                self.face.settle(now);
                self.wire.point_with(self.pointer_shape());
            }

            Event::Pointer(Pointed::Released { button }) => {
                if button == PointerButton::Left {
                    self.mirror.release();
                }

                self.face.point(Pointed::Released { button }, now);
                self.face.settle(now);
                self.wire.point_with(self.pointer_shape());
            }

            Event::Pointer(pointed) => {
                if pointed == Pointed::Left {
                    self.mirror.release();
                }

                self.face.point(pointed, now);
                self.face.settle(now);
                self.wire.point_with(self.pointer_shape());
            }

            Event::Touch(touched) => {
                if let Touched::Down { x, y, .. } = touched
                    && self.touch.on().is_none()
                {
                    self.press_at((x, y));
                }

                let extent = self.face.extent;
                let factor = extent.factor();
                let mirror = &self.mirror;

                self.touch.hear(
                    Surface::Window,
                    touched,
                    &mut self.face,
                    |x, y| to_face_surface(mirror, extent, x, y),
                    factor,
                    now,
                );

                if self.touch.on().is_none() {
                    self.mirror.release();
                }
            }

            Event::Key(event) => {
                let turns = self.mirror.is_leftward && self.face.turns_its_arrows(event.modifiers);
                let event = mirror::key_event(event, turns);

                self.face.typed(&event, now);
                drop(Secret::new(event.text));
            }

            Event::Held(held) => self.face.is_told_what_is_held(held, now),
            Event::Composing { text } => self.face.compose(text, now),

            Event::Committed { text } => {
                let text = Secret::new(text);

                self.face.insert(text.reveal(), now);
            }

            Event::Arrived(arrived) if matches!(arrived.from, Source::Pasted(_)) => {
                if arrived.files.is_empty() {
                    let text = Secret::new(arrived.text);

                    self.face.paste(text.reveal(), now);
                } else {
                    let files = Files {
                        paths: arrived.files,
                        are_cut: arrived.are_cut,
                    };

                    self.face.pasted(files, arrived.text, now);
                }
            }

            Event::Arrived(mut arrived) => {
                if let vde_wayland::Source::Dropped { x, y } = arrived.from {
                    let (x, y) = self.to_face_surface(f64::from(x), f64::from(y));

                    arrived.from = vde_wayland::Source::Dropped {
                        x: x.round() as i32,
                        y: y.round() as i32,
                    };
                }

                self.face.is_given(self.wire.what_was_brought());
                self.face.dropped(arrived, now);
            }

            Event::Offered { at } => {
                let at = at.map(|(x, y)| self.to_face_surface(x, y));

                if at.is_some() {
                    self.face.is_brought_files(self.wire.is_brought_files());
                    self.face
                        .is_brought_something_to_keep(self.wire.is_brought_something_to_keep());

                    if !self.wire.is_brought_what_it_gave() {
                        self.face.forget_what_it_carried();
                    }
                }

                let takes = self.face.hangs(at, now);

                if at.is_none() {
                    self.face.carrying_ends(self.wire.took_a_drop(), now);
                }

                self.wire.take_what_hangs(takes);
                self.wire.move_what_hangs(self.face.moves_what_hangs());
            }

            Event::Focused(false) => self.face.left_the_keys(now),

            Event::Dragged(Dragged::Over { x, y }) => {
                let at = self.to_face_surface(x, y);
                let takes = if self.wire.is_brought_a_card() {
                    self.face.card_hangs(Some(at), now)
                } else {
                    self.face.tab_hangs(Some(at), now)
                };

                self.wire.accept_the_drag(takes);
            }

            Event::Dragged(Dragged::Left) => {
                self.face.card_hangs(None, now);
                self.face.tab_hangs(None, now);
            }

            Event::Dragged(Dragged::Dropped) => self.face.tab_dropped(now),

            Event::Carried(how) if self.face.lifted().is_some() => {
                self.face.card_was_put_down(how == Carried::Taken, now);
            }

            Event::Carried(Carried::Taken) => self.face.tab_was_taken(),

            Event::Carried(Carried::Over) => {
                self.growing = None;
                self.face.tab_carried_over(self.wire.was_let_go(), now);
            }

            Event::Recoloured => {
                self.face.app.is_lit(self.wire.light_shown().times_white());
                self.face.needs_a_frame();
            }

            Event::Focused(true) => self.face.took_the_keys(now),
            Event::Presented { .. } => {}
        }

        self.do_what_is_wished();
    }

    fn fit(&mut self, configured: Configured) {
        let Configured {
            serial,
            width,
            height,
            at_most,
            states,
            can,
        } = configured;

        if let Some((widest, tallest)) = at_most
            && self.stage.serial.is_none()
        {
            let whole = self.face.app.size();
            let is_as_wished =
                self.floating == (whole.width.unsigned_abs(), whole.height.unsigned_abs());
            let (width, height) = self.floating;

            self.floating = if is_as_wished {
                let fitted = self.face.app.size_within(vde_core::Size {
                    width: widest.cast_signed(),
                    height: tallest.cast_signed(),
                });

                (fitted.width.unsigned_abs(), fitted.height.unsigned_abs())
            } else {
                (width.min(widest), height.min(tallest))
            };
        }

        self.most = width.zip(height);

        let fills_its_edge = matches!(
            self.face.app.place(),
            Place::Keyboard { kept_free: 1.., .. }
        );
        let is_as_large_as_its_page = !fills_its_edge && self.face.height_of_the_page().is_some();
        let extent = Extent {
            width: match width {
                Some(most) if is_as_large_as_its_page => most.min(self.floating.0),
                Some(width) => width,
                None => self.floating.0,
            },
            height: height.unwrap_or(self.floating.1),
            states,
            can,
            ..self.face.extent
        };

        if extent.is_floating() {
            self.floating = (extent.width, extent.height);
        }

        self.real_states = states;
        self.stage.serial = Some(serial);
        self.face.awaits_its_size = false;
        self.face.fits(
            Extent {
                states: if self.mirror.is_leftward {
                    mirror::states(states)
                } else {
                    states
                },
                ..extent
            },
            None,
        );
    }

    fn rest_the_finger(&mut self, now: Instant) {
        let Some((on, finger)) = self.touch.rested(now) else {
            return;
        };

        match on {
            Surface::Window => {
                let extent = self.face.extent;
                let factor = extent.factor();
                let mirror = &self.mirror;

                self.touch.feel(
                    &mut self.face,
                    finger,
                    |x, y| to_face_surface(mirror, extent, x, y),
                    factor,
                    now,
                );
            }

            Surface::Popup => {
                if let Some(raised) = &self.raised {
                    let extent = self.face.extent;
                    let factor = raised.factor(extent);

                    self.touch.feel(
                        &mut self.face,
                        finger,
                        |x, y| raised.on_window(extent, x, y),
                        factor,
                        now,
                    );
                }
            }
        }
    }

    fn do_what_is_wished(&mut self) {
        for wish in self.face.wishes() {
            match wish {
                Wish::Copy(text) => self.wire.copy(Clipboard::Clipboard, &text),
                Wish::CopySecret(secret) => self.wire.copy_a_secret(&secret),
                Wish::CopyAPicture(png) => self.wire.copy_a_picture(png),
                Wish::TakeBackTheSecret => self.wire.takes_back_the_secret(),
                Wish::Close => self.ended = Some(Ended::ByItself),
                Wish::Move => self.wire.start_moving(),
                Wish::Resize(sides) => self.wire.start_resizing(if self.mirror.is_leftward {
                    mirror::sides(sides)
                } else {
                    sides
                }),
                Wish::Minimize => self.wire_of_the_window().minimize(),
                Wish::SendBehind => self.wire_of_the_window().send_behind(),
                Wish::StayOnTop => self.wire_of_the_window().toggle_on_top(),
                Wish::ComeForward(token) => self.wire_of_the_window().come_forward(token),
                Wish::CarryATab(lifted) => self.carry_a_tab(lifted),
                Wish::CarryACard(told, toward) => self.carry_a_card(&told, toward),
                Wish::RaiseAnother(window) => self.raise_another(window),
                Wish::Maximize => self
                    .wire_of_the_window()
                    .maximize(!self.face.states_of_the_window().is_maximized),
                Wish::FillTheScreen(on) => self.wire_of_the_window().fill_the_screen(on),
                Wish::TakeTheKeys(wanted) => self.wire.asks_for_the_keys(wanted),
                Wish::Stay(wanted) => self.wire.stays(wanted),
                Wish::CarryTheKeyboard => self.wire.is_carried_as_a_keyboard(),

                Wish::CopyFiles(files) => self.wire.copy_files(&files),
                Wish::Announce(words) => self.listening.says(words),
                Wish::ForgetTheCut => self.wire.forget_the_cut(),
                Wish::LeaveCut(paths) => self.wire.leave_cut(paths),

                Wish::CarryLater(deferred) => {
                    let seen = deferred.seen.map(|seen| seen.copied());
                    let make = deferred.make;
                    let producer = std::sync::Arc::new(move || Files {
                        paths: make(),
                        are_cut: false,
                    });

                    if let Some(raised) = &mut self.raised
                        && (raised.wire.is_pointed_at() || self.touch.on() == Some(Surface::Popup))
                    {
                        raised.wire.carry_lazy_files(producer, seen.as_ref());
                    } else {
                        self.wire.carry_lazy_files(producer, seen.as_ref());
                    }
                }

                Wish::Carry(picking::Carried { paths, seen }) => {
                    let bundle = seen
                        .as_ref()
                        .filter(|_| paths.len() > 1)
                        .and_then(|first| self.bundled(first, paths.len()));
                    let seen = bundle.or_else(|| seen.map(|seen| seen.copied()));
                    let files = Files {
                        paths,
                        are_cut: false,
                    };

                    if let Some(raised) = &mut self.raised
                        && (raised.wire.is_pointed_at() || self.touch.on() == Some(Surface::Popup))
                    {
                        raised.wire.carry_files(&files, seen.as_ref());
                    } else {
                        self.wire.carry_files(&files, seen.as_ref());
                    }
                }

                Wish::CarryText(text) => {
                    let seen = Slip::of(&text)
                        .pictured(&self.renderer, &self.face.wears(), self.mirror.is_leftward)
                        .inspect_err(|error| {
                            eprintln!("{}: the text is carried unseen: {error}", own_name());
                        })
                        .ok();
                    let seen = seen.as_ref().map(|(pixels, from)| (pixels, *from));

                    if let Some(raised) = &mut self.raised
                        && raised.wire.is_pointed_at()
                    {
                        raised.wire.carry_text(&text, seen);
                    } else {
                        self.wire.carry_text(&text, seen);
                    }
                }

                Wish::PasteFiles => {
                    if let Some(files) = self.wire.paste_files() {
                        self.face.pasted(files, String::new(), Instant::now());
                    }
                }

                Wish::Paste => {
                    if let Some(text) = self.wire.paste(Clipboard::Clipboard) {
                        let text = Secret::new(text);

                        self.face.paste(text.reveal(), Instant::now());
                    }
                }

                Wish::CopyPrimary(text) => self.wire.copy(Clipboard::Primary, &text),

                Wish::PastePrimary => {
                    if let Some(text) = self.wire.paste(Clipboard::Primary) {
                        self.face.paste(&text, Instant::now());
                    }
                }

                Wish::ShowTheMenu => {
                    if let Some((x, y)) = self.face.pointed_in_the_window() {
                        let x = if self.mirror.is_leftward {
                            self.face.extent.width as i32 - x
                        } else {
                            x
                        };

                        self.wire.show_menu(x, y);
                    }
                }
            }
        }

        self.wire.takes_all_keys(self.face.takes_all_keys());

        let title = self.face.title();

        if title != self.title {
            self.wire_of_the_window().set_title(&title);
            self.title = title;

            if let Some(lodger) = &self.face.lodger {
                lodger.is_titled(&self.title);
            }
        }
    }

    fn bundled(&self, first: &vde_core::Picture, count: usize) -> Option<Pixels> {
        Bundle { first, count }
            .pictured(&self.renderer, &self.face.wears())
            .inspect_err(|error| {
                eprintln!("{}: only the first file is seen: {error}", own_name());
            })
            .ok()
    }

    fn carry_a_card(&mut self, told: &str, toward: Edge) {
        let pictured = Slip::of(told)
            .pictured_before(
                toward,
                &self.renderer,
                &self.face.wears(),
                self.mirror.is_leftward,
            )
            .inspect_err(|error| {
                eprintln!("{}: the card is carried unseen: {error}", own_name());
            })
            .ok();
        let seen = pictured.as_ref().map(|(pixels, from)| (pixels, *from));

        if !self.wire.carry_a_card(seen) {
            self.face.card_was_put_down(false, Instant::now());
        }
    }

    fn carry_a_tab(&mut self, lifted: Lifted) {
        if !self.wire.can_start_a_drag() {
            self.face.tab_carried_over(false, Instant::now());
            return;
        }

        let carrier = match lifted {
            Lifted::Window { at } => {
                let at = self.as_it_lies(at);

                self.wire.carry_a_tab_seen(Some(at), None)
            }

            Lifted::Card(card) => {
                let growing = Growing::from_a_tab(
                    card,
                    Instant::now(),
                    (!self.face.is_still && !self.face.only_fades).then_some(self.face.pace),
                );
                let pictured = growing
                    .card()
                    .pictured(
                        growing.share(),
                        &self.renderer,
                        &self.face.wears(),
                        self.mirror.is_leftward,
                    )
                    .inspect_err(|error| {
                        eprintln!("{}: the tab is carried unseen: {error}", own_name());
                    })
                    .ok();

                self.growing = Some(growing);
                self.wire.carry_a_tab_seen(
                    None,
                    pictured.as_ref().map(|(pixels, from)| (pixels, *from)),
                )
            }
        };

        self.carrier = Some(carrier);
    }

    fn grow_the_card(&mut self, now: Instant) {
        let is_a_window = !self.wire.is_what_is_carried_wanted();
        let Some(growing) = &mut self.growing else {
            return;
        };

        if !growing.goes_toward(is_a_window, now) {
            return;
        }

        let pictured = growing.card().pictured(
            growing.share(),
            &self.renderer,
            &self.face.wears(),
            self.mirror.is_leftward,
        );

        match pictured {
            Ok((pixels, _)) if self.wire.changes_what_is_carried(&pixels) => {}
            Ok(_) => self.growing = None,

            Err(error) => {
                eprintln!(
                    "{}: the card of the tab stays as it is: {error}",
                    own_name()
                );
                self.growing = None;
            }
        }
    }

    fn as_it_lies(&self, at: (i32, i32)) -> (i32, i32) {
        self.face
            .extent
            .once_floating(self.floating)
            .hangs_at(at, self.mirror.is_leftward)
    }

    fn raise_another(&self, window: RoomKey) {
        let Some(house) = self
            .face
            .lodger
            .as_ref()
            .map(|lodger| lodger.house().clone())
        else {
            return;
        };

        thread::spawn(move || {
            if let Some(token) = token_to_come_to_the_front()
                && house.knocks_on(window, Knock::ComeForward(token)).is_err()
            {
                eprintln!("{}: the other window was closed", own_name());
            }
        });
    }

    fn open_what_departs(&mut self) {
        let departures = self.face.departures();
        let Some((house, from)) = self
            .face
            .lodger
            .as_ref()
            .map(|lodger| (lodger.house().clone(), lodger.key()))
        else {
            return;
        };

        for Departure {
            travelling,
            hangs_at,
        } in departures
        {
            let hung = hangs_at.and_then(|at| {
                Some(Hung {
                    from: self.carrier.clone()?,
                    at: self.as_it_lies(at),
                })
            });

            house.open(Newcomer {
                travelling: Some(travelling),
                hung,
                size: Some(self.floating),
                wire: Some(self.wire.wire()),
                from: Some(from),
                ..Newcomer::default()
            });
        }
    }
}

fn lies_as_wished(wire: &mut vde_wayland::Window, place: Place) {
    if let Place::Keyboard {
        name,
        kept_free,
        lies,
    } = place
    {
        wire.is_typed_with(name, kept_free, lies);
    }
}

fn pointer_shape_of<A: App>(face: &Face<A>, mirror: &Mirror) -> vde_wayland::PointerShape {
    let shape = face.shape();

    if mirror.is_leftward && !mirror.is_on_an_island(face.pointed_at()) {
        mirror::pointer_shape(shape)
    } else {
        shape
    }
}

fn to_face_surface(mirror: &Mirror, extent: Extent, x: f64, y: f64) -> (f64, f64) {
    if !mirror.is_leftward {
        return (x, y);
    }

    let face = extent.margins();
    let real = mirror::margins(face);
    let wx = x - f64::from(real.left);
    let wy = y - f64::from(real.top);

    let turned_x = mirror.x_in(wx, wy, f64::from(extent.width), extent.factor());

    (turned_x + f64::from(face.left), wy + f64::from(face.top))
}

pub(crate) fn writing_of(settings: &Settings) -> Writing {
    let text = settings.text_of(&own_name());

    Writing {
        share: text.share() as f32,
        fixed_share: text.fixed_share() as f32,
        font: text.font,
        fixed_font: text.fixed_font,
        letter_spacing: text.letter_spacing.em(),
        line_spacing: text.line_spacing.times(),
    }
}
