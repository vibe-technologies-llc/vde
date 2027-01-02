use std::{
    fs::{self, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    rc::Rc,
};

use vde_protocol::server::vde_locker_v1::{self, VdeLockerV1};
use wayland_protocols::ext::session_lock::v1::server::{
    ext_session_lock_manager_v1::{self, ExtSessionLockManagerV1},
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self, ExtSessionLockV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{
    Shell,
    parts::{Raw, Station},
    screens::Repeating,
    surface::SurfaceId,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Holder {
    Ours(VdeLockerV1),
    Another(ExtSessionLockV1),
}

#[derive(Debug)]
pub struct Told(Holder);

#[derive(Debug, Default)]
pub struct Locking {
    is_locked: bool,
    locker: Option<VdeLockerV1>,
    unable: Option<VdeLockerV1>,
    holder: Option<Holder>,
    untold: Vec<(String, Rc<Told>)>,
    open_while_at: Option<PathBuf>,
    has_ours: bool,
    was_anothers: bool,
    is_wished: bool,
    is_wished_when_left: bool,
}

impl Drop for Told {
    fn drop(&mut self) {
        match &self.0 {
            Holder::Ours(locker) => locker.locked(),
            Holder::Another(lock) => lock.locked(),
        }
    }
}

impl Locking {
    fn keep(&self) {
        const ONLY_THE_OWNER: u32 = 0o600;

        let Some(path) = &self.open_while_at else {
            return;
        };
        let kept = if self.is_locked {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        } else {
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(ONLY_THE_OWNER)
                .open(path)
                .map(drop)
        };

        if let Err(error) = kept {
            tracing::warn!(
                path = %path.display(),
                error = &error as &dyn std::error::Error,
                "another compositor will not know whether the session is locked"
            );
        }
    }

    fn may_be_locked_by_another(&self) -> bool {
        let was_left_by_another = self.was_anothers && !self.has_ours;

        self.holder.is_none() && (!self.is_locked || was_left_by_another)
    }
}

impl Shell {
    pub fn is_locked(&self) -> bool {
        self.locking.is_locked
    }

    pub fn is_open_while_there_is(&mut self, path: PathBuf) {
        self.locking.is_locked = !path.try_exists().unwrap_or(false);
        self.locking.open_while_at = Some(path);
    }

    pub fn repeats_on(&mut self, screens: Vec<Repeating>) {
        self.repeating = screens;

        let is_here = |name: &String| {
            self.repeating.iter().any(|one| one.name == *name)
                || self.screens.iter().any(|screen| screen.shown.name == *name)
        };
        let (kept, gone) = std::mem::take(&mut self.locking.untold)
            .into_iter()
            .partition(|(name, _)| is_here(name));

        self.locking.untold = kept;
        drop::<Vec<_>>(gone);
    }

    pub fn ask_to_lock(&mut self) {
        let Some(locker) = self.locking.locker.clone() else {
            tracing::warn!("the session is locked as soon as something here can unlock it");
            self.locking.is_wished = true;

            if let Some(unable) = &self.locking.unable {
                unable.asked();
            }

            return;
        };

        if !self.locking.is_locked {
            locker.asked();
            self.lock(Holder::Ours(locker));
        }
    }

    pub fn ask_to_lock_for_another(&mut self) {
        self.ask_to_lock();

        if let Some(Holder::Ours(locker)) = &self.locking.holder {
            locker.another_is_wanted();
        }
    }

    pub fn locks_when_left(&mut self, locks: bool) {
        self.locking.is_wished_when_left = locks;
    }

    pub fn is_left_for_another_console(&mut self) {
        if self.locking.is_wished_when_left {
            self.lock_once();
        }
    }

    pub fn lock_once(&mut self) {
        if !self.locking.is_locked && !self.locking.is_wished {
            self.ask_to_lock();
        }
    }

    pub fn nothing_is_seen(&mut self) {
        self.locking.untold.clear();
    }

    pub(super) fn let_lock(&mut self, locker: VdeLockerV1) {
        self.locking.locker = Some(locker);
        self.locking.has_ours = true;

        if self.locking.is_locked && self.locking.holder.is_none() {
            self.give_the_lock_to_ours();
        } else if self.locking.is_wished {
            self.ask_to_lock();
        }
    }

    pub(super) fn let_say_why_not(&mut self, unable: VdeLockerV1) {
        if self.locking.is_wished {
            unable.asked();
        }

        self.locking.unable = Some(unable);
    }

    pub(super) fn told_on(&mut self, screen: &str) -> Option<Rc<Told>> {
        let at = self
            .locking
            .untold
            .iter()
            .position(|(name, _)| name == screen)?;

        Some(self.locking.untold.swap_remove(at).1)
    }

    fn give_the_lock_to_ours(&mut self) {
        if let Some(locker) = self.locking.locker.clone() {
            locker.asked();
            self.lock(Holder::Ours(locker));
        }
    }

    fn lock(&mut self, holder: Holder) {
        self.stop_macros_and_clear_triggers();
        self.let_go_of_what_remotes_hold();

        let told = Rc::new(Told(holder.clone()));

        self.locking.untold = self
            .screens
            .iter()
            .map(|screen| &screen.shown.name)
            .chain(self.repeating.iter().map(|one| &one.name))
            .map(|name| (name.clone(), Rc::clone(&told)))
            .collect();
        self.locking.was_anothers = matches!(holder, Holder::Another(_));
        self.locking.holder = Some(holder);
        self.locking.is_locked = true;
        self.locking.is_wished = false;
        self.locking.keep();

        self.overview = None;
        self.let_go_of_keys();
        self.stop_dragging();
        self.let_go_of_the_pointer();
        self.clear_virtual_pointers();
        self.close_the_overlay();
        self.is_stale = true;
        self.focus();
        self.tell_the_watchers();
        self.look_below_the_pointer(0);
        self.look_who_is_seen();
    }

    fn cover_with(
        &mut self,
        lock: &ExtSessionLockV1,
        made: ExtSessionLockSurfaceV1,
        surface: &WlSurface,
        screen: String,
    ) {
        let holds = self.locking.holder == Some(Holder::Another(lock.clone()));

        if !holds || !made.is_alive() || !surface.is_alive() {
            return;
        }

        if self.is_locked_on(&screen, lock) {
            lock.post_error(
                ext_session_lock_v1::Error::DuplicateOutput,
                "the screen has its lock already",
            );
        } else if !self.take_a_part(
            Raw::Locking(made, lock.clone()),
            surface,
            Some(screen),
            Station::Lock,
        ) {
            lock.post_error(
                ext_session_lock_v1::Error::Role,
                "the surface is something else already",
            );
        } else if let Some(&id) = surface.data::<SurfaceId>() {
            self.tell_a_part(id);
        }
    }

    fn unlock(&mut self) {
        self.locking.is_locked = false;
        self.locking.holder = None;
        self.locking.untold.clear();
        self.locking.keep();
        self.close_the_locks();
        self.the_questions_appear_anew();
        self.is_stale = true;
        self.focus();
        self.tell_the_controllers();
        self.tell_the_watchers();
        self.look_below_the_pointer(0);
        self.look_who_is_seen();
    }

    fn lose_the_holder(&mut self, holder: &Holder) {
        if self.locking.holder.as_ref() != Some(holder) {
            return;
        }

        self.locking.holder = None;
        self.locking.untold.clear();
        self.close_the_locks();
        self.is_stale = true;
        self.focus();
        self.look_below_the_pointer(0);
        self.give_the_lock_to_ours();
    }
}

impl Dispatch<VdeLockerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeLockerV1,
        request: vde_locker_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, vde_locker_v1::Request::Unlock)
            && shell.locking.holder == Some(Holder::Ours(raw.clone()))
        {
            shell.unlock();
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeLockerV1, (): &()) {
        shell.locking.locker.take_if(|locker| locker == raw);
        shell.locking.unable.take_if(|unable| unable == raw);
        shell.lose_the_holder(&Holder::Ours(raw.clone()));
    }
}

impl Dispatch<ExtSessionLockManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ExtSessionLockManagerV1,
        request: ext_session_lock_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let ext_session_lock_manager_v1::Request::Lock { id } = request {
            let lock = data.init(id, ());

            if !shell.locking.may_be_locked_by_another() {
                shell.gives::<ExtSessionLockManagerV1>(client);
                lock.finished();
                return;
            }

            shell.gives_or_asks::<ExtSessionLockManagerV1>(client, move |shell, may| {
                if !lock.is_alive() {
                    return;
                }

                if may && shell.locking.may_be_locked_by_another() {
                    shell.lock(Holder::Another(lock));
                } else {
                    lock.finished();
                }
            });
        }
    }
}

impl Dispatch<ExtSessionLockV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ExtSessionLockV1,
        request: ext_session_lock_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let holds = shell.locking.holder == Some(Holder::Another(raw.clone()));
        let is_told = !shell
            .locking
            .untold
            .iter()
            .any(|(_, told)| told.0 == Holder::Another(raw.clone()));

        match request {
            ext_session_lock_v1::Request::GetLockSurface {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());
                let screen = output.data::<String>().cloned().unwrap_or_default();
                let lock = raw.clone();

                shell.after_the_question::<ExtSessionLockManagerV1>(client, move |shell, _| {
                    shell.cover_with(&lock, made, &surface, screen);
                });
            }

            ext_session_lock_v1::Request::UnlockAndDestroy if holds && is_told => shell.unlock(),

            ext_session_lock_v1::Request::UnlockAndDestroy => raw.post_error(
                ext_session_lock_v1::Error::InvalidUnlock,
                "the session was not said to be locked",
            ),

            ext_session_lock_v1::Request::Destroy if holds && is_told => raw.post_error(
                ext_session_lock_v1::Error::InvalidDestroy,
                "the session is locked",
            ),

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ExtSessionLockV1, (): &()) {
        shell.lose_the_holder(&Holder::Another(raw.clone()));
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, Option<SurfaceId>> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ExtSessionLockSurfaceV1,
        request: ext_session_lock_surface_v1::Request,
        id: &Option<SurfaceId>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let (ext_session_lock_surface_v1::Request::AckConfigure { serial }, Some(id)) =
            (request, *id)
        {
            shell.heed_a_part(id, serial);
        }
    }

    fn destroyed(
        shell: &mut Self,
        _: ClientId,
        raw: &ExtSessionLockSurfaceV1,
        id: &Option<SurfaceId>,
    ) {
        if let Some(id) = *id {
            shell.leave_a_part_of(id, &raw.id());
        }
    }
}
