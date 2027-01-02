use std::{
    collections::{HashMap, HashSet},
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
};

use super::Copied;
use crate::{
    error::Error,
    shell::{Attached, Fence, Rows, SurfaceId},
};

pub struct Lacking {
    pub attached: Rc<Attached>,
    pub rows: Rows,
    pub why: Option<Error>,
}

pub struct Coming<Of> {
    pub attached: Rc<Attached>,
    pub copy: Rc<Copied<Of>>,
    fence: Option<Fence>,
}

pub struct FromOthers<Of> {
    lacking: HashMap<SurfaceId, Lacking>,
    coming: HashMap<SurfaceId, Coming<Of>>,
    wanted: HashSet<SurfaceId>,
    warned_of: HashSet<SurfaceId>,
    has_to_look: bool,
}

impl<Of> Default for FromOthers<Of> {
    fn default() -> Self {
        Self {
            lacking: HashMap::new(),
            coming: HashMap::new(),
            wanted: HashSet::new(),
            warned_of: HashSet::new(),
            has_to_look: false,
        }
    }
}

impl<Of> FromOthers<Of> {
    pub const fn has_to_look(&self) -> bool {
        self.has_to_look
    }

    pub const fn looks_again(&mut self) {
        self.has_to_look = true;
    }

    pub fn wants(&self, surface: SurfaceId) -> bool {
        self.wanted.contains(&surface)
    }

    pub fn all_wanted(&self) -> impl Iterator<Item = SurfaceId> {
        self.wanted.iter().copied()
    }

    pub fn lacks_it(&self, surface: SurfaceId) -> bool {
        self.lacking.contains_key(&surface)
    }

    pub fn on_their_way(&self, is_kept: impl Fn(SurfaceId) -> bool) -> HashSet<SurfaceId> {
        self.lacking
            .keys()
            .copied()
            .filter(|surface| self.wanted.contains(surface) && !is_kept(*surface))
            .collect()
    }

    pub fn lacks_any(&self) -> bool {
        !self.lacking.is_empty()
    }

    pub fn lacks(&mut self, surface: SurfaceId, lacking: Lacking) {
        self.has_to_look = true;
        self.lacking.insert(surface, lacking);
    }

    pub fn has_another(&mut self, surface: SurfaceId) -> Option<Lacking> {
        self.coming.remove(&surface);
        self.lacking.remove(&surface)
    }

    pub fn was_shown(&mut self, surface: SurfaceId) {
        self.warned_of.remove(&surface);
    }

    pub fn all_lacking(&mut self) -> HashMap<SurfaceId, Lacking> {
        self.coming.clear();
        self.has_to_look = true;
        std::mem::take(&mut self.lacking)
    }

    pub fn lacks_all_of<'a>(
        &mut self,
        carried: impl Iterator<Item = (SurfaceId, &'a Rc<Attached>)>,
    ) {
        for (surface, attached) in carried {
            self.lacking.entry(surface).or_insert_with(|| Lacking {
                attached: Rc::clone(attached),
                rows: Rows::ALL,
                why: None,
            });
        }
    }

    pub fn asks_anew<'a>(&mut self, carried: impl Iterator<Item = (SurfaceId, &'a Rc<Attached>)>) {
        self.coming.clear();
        self.has_to_look = true;
        self.lacks_all_of(carried);
    }

    pub fn looks<'a>(
        &mut self,
        carried: impl Iterator<Item = (SurfaceId, &'a Rc<Attached>)>,
        shown: &HashSet<SurfaceId>,
    ) -> Vec<(SurfaceId, Rc<Attached>)> {
        let (seen, unseen): (Vec<_>, Vec<_>) =
            carried.partition(|(surface, _)| shown.contains(surface));

        self.has_to_look = false;
        self.lacks_all_of(unseen.into_iter());
        self.coming.retain(|surface, _| shown.contains(surface));
        self.wanted = seen
            .into_iter()
            .map(|(surface, _)| surface)
            .chain(self.lacking.keys().copied())
            .filter(|surface| shown.contains(surface))
            .collect();

        self.lacking
            .iter()
            .filter(|(surface, _)| shown.contains(surface) && !self.coming.contains_key(surface))
            .map(|(surface, lacking)| (*surface, Rc::clone(&lacking.attached)))
            .collect()
    }

    pub fn still_shows(&self, surface: SurfaceId, shown: &HashSet<SurfaceId>) -> bool {
        shown.contains(&surface) || !self.lacking.contains_key(&surface)
    }

    pub fn awaits(
        &mut self,
        surface: SurfaceId,
        attached: &Rc<Attached>,
        copy: &Rc<Copied<Of>>,
        fence: Option<OwnedFd>,
    ) {
        self.coming.insert(
            surface,
            Coming {
                attached: Rc::clone(attached),
                copy: Rc::clone(copy),
                fence: fence.map(Fence),
            },
        );
    }

    pub fn arrived(&mut self) -> Vec<(SurfaceId, Coming<Of>)> {
        self.coming
            .extract_if(|_, coming| coming.fence.as_ref().is_none_or(Fence::is_reached))
            .collect()
    }

    pub fn fences(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.coming
            .values()
            .filter_map(|coming| coming.fence.as_ref())
            .map(|fence| fence.0.as_fd())
    }

    pub fn goes_without(&mut self, surface: SurfaceId, copying: Option<&Error>) -> Option<Lacking> {
        let lacked = self.lacking.remove(&surface);
        let why = lacked.as_ref().and_then(|lacked| lacked.why.as_ref());

        if let Some(error) = copying.or(why)
            && self.warned_of.insert(surface)
        {
            tracing::warn!(
                error = error as &dyn std::error::Error,
                "a program's picture is not shown"
            );
        }

        lacked
    }

    pub fn lets_go_of(&mut self, surface: SurfaceId) {
        self.lacking.remove(&surface);
        self.coming.remove(&surface);
        self.has_to_look |= self.wanted.remove(&surface);
    }
}
