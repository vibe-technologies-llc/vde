use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    time::Duration,
};

use vde_config::{Kind, Offered, Permitted, Power, Protocol, Strangers};
use vde_core::DeviceNumber;
use vde_protocol::{
    server::{
        vde_asking_v1::VdeAskingV1, vde_film_colours_v1::VdeFilmColoursV1,
        vde_film_frames_v1::VdeFilmFramesV1, vde_hands_v1::VdeHandsV1,
        vde_lookout_v1::VdeLookoutV1, vde_macros_v1::VdeMacrosV1, vde_passes_v1::VdePassesV1,
        vde_regions_v1::VdeRegionsV1,
    },
    x11::server::vde_x11_v1::VdeX11V1,
};
use wayland_protocols::{
    ext::workspace::v1::server::ext_workspace_manager_v1::ExtWorkspaceManagerV1,
    wp::security_context::v1::server::wp_security_context_manager_v1::WpSecurityContextManagerV1,
    xwayland::{
        keyboard_grab::zv1::server::zwp_xwayland_keyboard_grab_manager_v1::ZwpXwaylandKeyboardGrabManagerV1,
        shell::v1::server::xwayland_shell_v1::XwaylandShellV1,
    },
};
use wayland_protocols_wlr::{
    foreign_toplevel::v1::server::zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1,
    output_management::v1::server::zwlr_output_manager_v1::ZwlrOutputManagerV1,
};
use wayland_server::{
    Client, DisplayHandle, GlobalDispatch, Resource,
    backend::{ClientId, GlobalId, ObjectId},
};

use super::{
    Shell,
    sandbox::{Guest, Visitor},
    wanting::Wanting,
};

const UNTIL_ALL_KNOW: Duration = Duration::from_secs(10);
const A_USE_IS_NEWS_AFTER: Duration = Duration::from_secs(60);
const USES_REMEMBERED: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Everybody,
    Trusted,
    Parts,
    Own,
    Programs(Option<Power>),
    X11,
    Sandboxed(Option<Power>),
}

#[derive(Debug)]
pub enum Withdrawn {
    Global(GlobalId),
    Pager(ExtWorkspaceManagerV1),
    Arranger(ZwlrOutputManagerV1),
    WindowManager(ZwlrForeignToplevelManagerV1),
}

type Maker = Box<dyn Fn(&DisplayHandle, Audience) -> GlobalId>;

struct Shelf {
    protocol: &'static Protocol,
    of: Option<DeviceNumber>,
    make: Maker,
    own: GlobalId,
    programs: Option<GlobalId>,
    sandboxed: Option<GlobalId>,
}

#[derive(Debug, Default)]
pub struct Offering {
    permitted: Permitted,
    shelves: Vec<Shelf>,
    withdrawn: Vec<(Duration, Withdrawn)>,
    refused: BTreeSet<(Option<String>, Power)>,
    used: BTreeMap<(String, Power), Duration>,
    pub wanting: Wanting,
}

impl Withdrawn {
    fn is(&self, object: &ObjectId) -> bool {
        match self {
            Self::Global(_) => false,
            Self::Pager(pager) => pager.id() == *object,
            Self::Arranger(manager) => manager.id() == *object,
            Self::WindowManager(manager) => manager.id() == *object,
        }
    }
}

impl Audience {
    pub fn holds(self, client: &Client) -> bool {
        let Some(visitor) = client.get_data::<Visitor>() else {
            return false;
        };
        let guest = visitor.guest;
        let is_kept_from =
            |power: Option<Power>| power.is_some_and(|power| visitor.kept_from.contains(&power));

        match self {
            Self::Everybody => true,
            Self::Trusted => guest != Guest::Sandboxed,
            Self::Parts => guest == Guest::Part,
            Self::Own => matches!(guest, Guest::Part | Guest::Helper),

            Self::Programs(power) => {
                matches!(guest, Guest::Program | Guest::X11) && !is_kept_from(power)
            }

            Self::X11 => guest == Guest::X11,
            Self::Sandboxed(power) => guest == Guest::Sandboxed && !is_kept_from(power),
        }
    }

    fn of_what_is_needed(interface: &str) -> Self {
        if interface == WpSecurityContextManagerV1::interface().name {
            Self::Trusted
        } else if interface == VdeX11V1::interface().name {
            Self::Parts
        } else if interface == XwaylandShellV1::interface().name
            || interface == ZwpXwaylandKeyboardGrabManagerV1::interface().name
        {
            Self::X11
        } else if interface == VdeFilmFramesV1::interface().name
            || interface == VdeAskingV1::interface().name
            || interface == VdeMacrosV1::interface().name
            || interface == VdeHandsV1::interface().name
            || interface == VdeLookoutV1::interface().name
            || interface == VdePassesV1::interface().name
            || interface == VdeRegionsV1::interface().name
            || interface == VdeFilmColoursV1::interface().name
            || Protocol::named(interface).is_none()
        {
            Self::Own
        } else if interface == vde_protocol::server::vde_shell_v1::VdeShellV1::interface().name {
            Self::Parts
        } else {
            Self::Everybody
        }
    }
}

impl fmt::Debug for Shelf {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Shelf")
            .field("interface", &self.protocol.interface)
            .field("programs", &self.programs)
            .field("sandboxed", &self.sandboxed)
            .finish_non_exhaustive()
    }
}

impl Shelf {
    fn follow(
        &mut self,
        handle: &DisplayHandle,
        offered: Offered,
        mut withdraw: impl FnMut(GlobalId),
    ) {
        let power = Power::behind(self.protocol.interface);
        let audiences = [
            (
                &mut self.programs,
                offered != Offered::Nobody,
                Audience::Programs(power),
            ),
            (
                &mut self.sandboxed,
                offered == Offered::Everybody,
                Audience::Sandboxed(power),
            ),
        ];

        for (global, is_wanted, audience) in audiences {
            match global.take() {
                None if is_wanted => *global = Some((self.make)(handle, audience)),

                Some(gone) if !is_wanted => {
                    handle.disable_global::<Shell>(gone.clone());
                    withdraw(gone);
                }

                kept => *global = kept,
            }
        }
    }
}

impl Offering {
    pub fn over(permitted: Permitted) -> Self {
        Self {
            permitted,
            ..Self::default()
        }
    }

    pub fn offer<I>(&mut self, handle: &DisplayHandle, version: u32)
    where
        I: Resource + 'static,
        Shell: GlobalDispatch<I, Audience>,
    {
        self.offer_with::<I, Audience>(handle, version, |audience| audience);
    }

    pub fn offer_with<I, U>(
        &mut self,
        handle: &DisplayHandle,
        version: u32,
        data: impl Fn(Audience) -> U + 'static,
    ) where
        I: Resource + 'static,
        U: Send + Sync + 'static,
        Shell: GlobalDispatch<I, U>,
    {
        self.offer_of::<I, U>(handle, version, None, data);
    }

    pub fn offer_of_a_card<I, U>(
        &mut self,
        handle: &DisplayHandle,
        version: u32,
        card: DeviceNumber,
        data: impl Fn(Audience) -> U + 'static,
    ) where
        I: Resource + 'static,
        U: Send + Sync + 'static,
        Shell: GlobalDispatch<I, U>,
    {
        self.offer_of::<I, U>(handle, version, Some(card), data);
    }

    pub fn offers_no_more_of(&mut self, handle: &DisplayHandle, now: Duration, card: DeviceNumber) {
        for shelf in self.shelves.extract_if(.., |shelf| shelf.of == Some(card)) {
            for global in [Some(shelf.own), shelf.programs, shelf.sandboxed]
                .into_iter()
                .flatten()
            {
                handle.disable_global::<Shell>(global.clone());
                self.withdrawn.push((now, Withdrawn::Global(global)));
            }
        }
    }

    fn offer_of<I, U>(
        &mut self,
        handle: &DisplayHandle,
        version: u32,
        of: Option<DeviceNumber>,
        data: impl Fn(Audience) -> U + 'static,
    ) where
        I: Resource + 'static,
        U: Send + Sync + 'static,
        Shell: GlobalDispatch<I, U>,
    {
        let make = move |handle: &DisplayHandle, audience| {
            handle.create_global::<Shell, I, U>(version, data(audience))
        };
        let interface = I::interface().name;
        let Some(protocol) = Protocol::named(interface).filter(|known| known.kind != Kind::Needed)
        else {
            make(handle, Audience::of_what_is_needed(interface));
            return;
        };

        let mut shelf = Shelf {
            protocol,
            of,
            own: make(handle, Audience::Own),
            make: Box::new(make),
            programs: None,
            sandboxed: None,
        };

        shelf.follow(handle, self.permitted.offered(protocol), drop);
        self.shelves.push(shelf);
    }

    pub fn knows(&self, mut visitor: Visitor) -> Visitor {
        if !visitor.is_ours {
            visitor.kept_from = Power::ALL
                .into_iter()
                .filter(|power| self.is_refused_by_name(&visitor, *power))
                .collect();
        }

        visitor
    }

    fn is_refused_by_name(&self, visitor: &Visitor, power: Power) -> bool {
        let said = |name: &String| self.permitted.powers.said_of(name, power);

        match visitor.program.as_ref().and_then(said) {
            Some(may) => !may,
            None => visitor.other_names.iter().filter_map(said).any(|may| !may),
        }
    }

    fn lets(&self, client: &ClientId, visitor: &Visitor, interface: &str) -> bool {
        self.offers(visitor.guest, interface) && self.lacks(client, visitor, interface).is_none()
    }

    fn offers(&self, guest: Guest, interface: &str) -> bool {
        let Some(protocol) = Protocol::named(interface) else {
            return false;
        };

        match guest {
            Guest::Part | Guest::Helper => true,
            Guest::Program | Guest::X11 => self.permitted.offered(protocol) != Offered::Nobody,
            Guest::Sandboxed => self.permitted.offered(protocol) == Offered::Everybody,
        }
    }

    fn lacks(&self, client: &ClientId, visitor: &Visitor, interface: &str) -> Option<Power> {
        let power = Power::behind(interface).filter(|_| !visitor.is_ours)?;
        let program = visitor.program.as_deref();
        let is_allowed = !self.is_refused_by_name(visitor, power)
            && (self.permitted.powers.allow(program, power)
                || program
                    .and_then(|program| self.permitted.powers.said_of(program, power))
                    .is_none()
                    && self.wanting.has_given(client, power));

        (!is_allowed).then_some(power)
    }

    pub fn would_ask(&self, client: &Client, interface: &str) -> Option<(String, Power)> {
        let visitor = client.get_data::<Visitor>()?;
        let power = Power::behind(interface).filter(|_| !visitor.is_ours)?;
        let program = visitor.program.as_ref()?;

        let is_asked_about = visitor.guest == Guest::Program
            && self.offers(visitor.guest, interface)
            && !self.is_said_without_asking(program, power);

        is_asked_about.then(|| (program.clone(), power))
    }

    pub fn is_said_without_asking(&self, program: &str, power: Power) -> bool {
        power.is_usual()
            || self.permitted.powers.unknown != Strangers::Asked
            || self.permitted.powers.said_of(program, power).is_some()
    }

    pub fn would_allow(&self, program: &str, power: Power) -> bool {
        self.permitted.powers.allow(Some(program), power)
    }

    fn is_news(&mut self, client: &ClientId, visitor: &Visitor, interface: &str) -> Option<Power> {
        let power = self.lacks(client, visitor, interface)?;
        let is_undecided = self.offers(visitor.guest, interface)
            && visitor.guest == Guest::Program
            && visitor
                .program
                .as_deref()
                .is_none_or(|program| self.permitted.powers.said_of(program, power).is_none());

        (is_undecided && self.refused.insert((visitor.program.clone(), power))).then_some(power)
    }

    pub fn refused(&self) -> impl Iterator<Item = (Option<&str>, Power)> {
        self.refused
            .iter()
            .map(|(program, power)| (program.as_deref(), *power))
    }

    fn is_a_new_use(&mut self, program: &str, power: Power, now: Duration) -> bool {
        let key = (program.to_owned(), power);
        let is_new = self
            .used
            .get(&key)
            .is_none_or(|last| now.saturating_sub(*last) >= A_USE_IS_NEWS_AFTER);

        if !is_new {
            return false;
        }

        self.used.insert(key, now);

        if self.used.len() > USES_REMEMBERED {
            let oldest = self
                .used
                .iter()
                .min_by_key(|(_, last)| **last)
                .map(|(key, _)| key.clone());

            oldest.and_then(|key| self.used.remove(&key));
        }

        true
    }

    pub fn used(&self) -> impl Iterator<Item = (&str, Power)> {
        self.used
            .keys()
            .map(|(program, power)| (program.as_str(), *power))
    }

    pub fn withdraw(&mut self, since: Duration, what: Withdrawn) {
        self.withdrawn.push((since, what));
    }

    pub fn keeps_back(&mut self, raw: &impl Resource) {
        self.withdrawn.retain(|(_, what)| !what.is(&raw.id()));
    }

    pub fn forgets_next(&self) -> Option<Duration> {
        self.withdrawn
            .iter()
            .map(|(since, _)| *since + UNTIL_ALL_KNOW)
            .min()
    }
}

impl Shell {
    pub fn offers(&mut self, permitted: Permitted) {
        let Offering {
            permitted: held,
            shelves,
            withdrawn,
            refused,
            ..
        } = &mut self.offering;

        *held = permitted;
        refused.clear();

        for shelf in shelves {
            shelf.follow(&self.handle, held.offered(shelf.protocol), |gone| {
                withdrawn.push((self.now, Withdrawn::Global(gone)));
            });
        }

        self.settles_what_was_wanted();
        self.take_back_the_captures();
        self.take_back_the_lists_of_windows();
        self.take_back_the_clipboard();
        self.take_back_the_layers();
        self.take_back_the_desktops();
        self.take_back_the_arranging();
        self.take_back_the_headsets();
        self.take_back_the_virtual_pointers();
        self.take_back_the_power();
        self.take_back_all_keys();
        self.take_back_the_pointer();
        self.take_back_what_keeps_awake();
        self.take_back_the_tables();
        self.take_back_the_input_methods();
        self.take_back_the_virtual_keyboards();
    }

    pub(super) fn lets<I: Resource>(&self, client: &Client) -> bool {
        client.get_data::<Visitor>().is_some_and(|visitor| {
            self.offering
                .lets(&client.id(), visitor, I::interface().name)
        })
    }

    pub(super) fn gives<I: Resource>(&mut self, client: &Client) -> bool {
        let interface = I::interface().name;

        if let Some((program, power)) = self.offering.would_ask(client, interface) {
            let may = self.asks_the_person_for(client.id(), program, power, None) == Some(true);

            if may {
                self.notes_a_use(client, interface);
            }

            return may;
        }

        let news = client.get_data::<Visitor>().and_then(|visitor| {
            let power = self.offering.is_news(&client.id(), visitor, interface)?;

            Some((visitor.program.as_deref(), power))
        });

        if let Some((program, power)) = news {
            tracing::info!(
                program = program.unwrap_or("?"),
                power = power.key(),
                "a program was refused what nobody allowed it"
            );
            self.leaves.tells_of_a_refusal(program, power);
        }

        let may = self.lets::<I>(client);

        if may {
            self.notes_a_use(client, interface);
        }

        may
    }

    pub(super) fn notes_a_use(&mut self, client: &Client, interface: &str) {
        let Some(visitor) = client.get_data::<Visitor>() else {
            return;
        };
        let power = Power::behind(interface).filter(|power| !visitor.is_ours && !power.is_usual());

        let (Some(program), Some(power)) = (visitor.program.as_deref(), power) else {
            return;
        };

        if self.offering.is_a_new_use(program, power, self.now) {
            self.leaves.tells_of_a_use(program, power);
        }
    }

    pub fn meets(&self, visitor: Visitor) -> Visitor {
        self.offering.knows(visitor)
    }

    pub(super) fn still_lets<I: Resource>(&self, object: &impl Resource) -> bool {
        object
            .client()
            .is_some_and(|client| self.lets::<I>(&client))
    }

    pub(super) fn forget_what_was_withdrawn(&mut self) {
        let now = self.now;

        for (_, what) in self
            .offering
            .withdrawn
            .extract_if(.., |(since, _)| *since + UNTIL_ALL_KNOW <= now)
        {
            match what {
                Withdrawn::Global(global) => self.handle.remove_global::<Self>(global),
                Withdrawn::Pager(pager) => pager.finished(),
                Withdrawn::Arranger(manager) => manager.finished(),
                Withdrawn::WindowManager(manager) => manager.finished(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_config::Power;

    use super::{Offering, USES_REMEMBERED};

    #[test]
    fn a_use_is_news_once_however_many_programs_were_there_before() {
        let mut offering = Offering::default();

        for at in 0..2 * USES_REMEMBERED {
            let program = format!("/usr/bin/{at}");
            let now = Duration::from_millis(at as u64);

            assert!(offering.is_a_new_use(&program, Power::Clipboard, now));
            assert!(!offering.is_a_new_use(&program, Power::Clipboard, now));
        }

        assert_eq!(offering.used().count(), USES_REMEMBERED);
    }
}
