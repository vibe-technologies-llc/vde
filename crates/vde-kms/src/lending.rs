use std::{
    cmp::Reverse,
    io,
    os::fd::{AsFd, OwnedFd},
};

use drm::control::{
    AtomicCommitFlags, Device as ControlDevice, LeaseId, PlaneType, RawResourceHandle,
    ResourceHandles, atomic::AtomicModeReq, connector, crtc, plane,
};
use rustix::fs::{OFlags, fstat};

use crate::{
    card::{Card, Connector, opened, reached_by},
    error::{Error, Result},
    node::{NOTHING, Properties},
    output::{Output, Route, take_off},
    pairing::paired,
    stacking::Stacked,
};

pub const LENDS_HEADSETS: bool = true;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headset {
    pub number: u32,
    pub connector: Connector,
}

#[derive(Debug)]
pub struct Lent {
    pub id: LeaseId,
    pub file: OwnedFd,
}

pub(crate) struct LentRoute {
    pub route: Route,
    pub pointer: Option<plane::Handle>,
}

pub(crate) struct Lease {
    pub id: LeaseId,
    pub routes: Vec<LentRoute>,
}

#[derive(Debug, Default)]
struct Taken {
    crtcs: Vec<usize>,
    planes: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spared {
    crtc: usize,
    primary: usize,
    pointer: Option<usize>,
}

impl LentRoute {
    pub fn planes(&self) -> impl Iterator<Item = plane::Handle> {
        [Some(self.route.plane), self.pointer].into_iter().flatten()
    }

    fn objects(&self) -> impl Iterator<Item = RawResourceHandle> {
        [self.route.connector.into(), self.route.crtc.into()]
            .into_iter()
            .chain(self.planes().map(Into::into))
    }
}

impl Lease {
    pub fn lights(&self, connector: connector::Handle, crtc: crtc::Handle) -> bool {
        let has =
            |is_it: &dyn Fn(&Route) -> bool| self.routes.iter().any(|lent| is_it(&lent.route));

        has(&|route| route.connector == connector) && has(&|route| route.crtc == crtc)
    }

    pub fn planes(&self) -> impl Iterator<Item = plane::Handle> {
        self.routes.iter().flat_map(LentRoute::planes)
    }
}

impl Card {
    pub fn file_to_look_through(&self) -> Result<OwnedFd> {
        let path = || self.node.path.clone();
        let failed = |source| Error::Open {
            path: path(),
            source,
        };

        let card_behind = |file: &OwnedFd| {
            fstat(file)
                .map(|told| told.st_rdev)
                .map_err(|errno| failed(errno.into()))
        };

        let file = opened(&self.node.path)?;
        let is_this_card = card_behind(&file)? == card_behind(&self.node.fd)?;
        let may_steer = drm_ffi::get_client(file.as_fd(), 0).map_err(failed)?.auth != 0;

        if !is_this_card {
            return Err(Error::AnotherCard { path: path() });
        }

        if may_steer {
            return Err(Error::WouldSteer { path: path() });
        }

        Ok(file)
    }

    pub fn lend(&self, headsets: &[u32], outputs: &[&Output]) -> Result<Lent> {
        let routes = self
            .routes_to_lend(headsets, outputs)
            .map_err(self.node.connectors_failed())?
            .ok_or_else(|| Error::NothingToSpare {
                path: self.node.path.clone(),
            })?;
        let objects: Vec<RawResourceHandle> = routes.iter().flat_map(LentRoute::objects).collect();

        let (id, file) = self
            .node
            .create_lease(&objects, OFlags::CLOEXEC.bits())
            .map_err(|source| Error::Lending {
                path: self.node.path.clone(),
                source,
            })?;

        self.lent.borrow_mut().push(Lease { id, routes });
        Ok(Lent { id, file })
    }

    pub fn leases_that_go_on(&self) -> Result<Vec<LeaseId>> {
        let lent = self.lent.borrow();

        if lent.is_empty() {
            return Ok(Vec::new());
        }

        let held = self.node.list_lessees().map_err(|source| Error::Lending {
            path: self.node.path.clone(),
            source,
        })?;

        Ok(lent
            .iter()
            .map(|lease| lease.id)
            .filter(|id| held.contains(id))
            .collect())
    }

    pub fn take_back(&self, id: LeaseId) -> Result<()> {
        match self.node.revoke_lease(id) {
            Ok(()) => {}
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}

            Err(source) => {
                return Err(Error::TakingBack {
                    path: self.node.path.clone(),
                    source,
                });
            }
        }

        let over = self
            .lent
            .borrow_mut()
            .extract_if(.., |lease| lease.id == id)
            .next();

        over.map_or(Ok(()), |lease| self.put_out(&lease))
    }

    fn put_out(&self, lease: &Lease) -> Result<()> {
        const COLOURS_AND_PACE: [&str; 4] = ["GAMMA_LUT", "DEGAMMA_LUT", "CTM", "VRR_ENABLED"];

        let failed = self.node.connectors_failed();
        let mut request = AtomicModeReq::new();
        let mut is_dark = true;

        for LentRoute { route, .. } in &lease.routes {
            let connector = Properties::of(&self.node, route.connector).map_err(&failed)?;
            let crtc = Properties::of(&self.node, route.crtc).map_err(&failed)?;

            if connector.value("CRTC_ID") != NOTHING {
                connector.set(&mut request, &[("CRTC_ID", NOTHING)])?;
                is_dark = false;
            }

            for name in ["ACTIVE", "MODE_ID"].into_iter().chain(COLOURS_AND_PACE) {
                if crtc.value(name) != NOTHING {
                    crtc.set(&mut request, &[(name, NOTHING)])?;
                    is_dark = false;
                }
            }
        }

        for plane in lease.planes() {
            let plane = Properties::of(&self.node, plane).map_err(&failed)?;

            if plane.value("FB_ID") != NOTHING {
                take_off(&plane, &mut request)?;
                is_dark = false;
            }
        }

        if is_dark {
            return Ok(());
        }

        self.node.commit(AtomicCommitFlags::ALLOW_MODESET, request)
    }

    fn routes_to_lend(
        &self,
        headsets: &[u32],
        outputs: &[&Output],
    ) -> io::Result<Option<Vec<LentRoute>>> {
        const PROBES_THE_CABLE: bool = false;

        let handles = self.node.resource_handles()?;
        let stack = self.stack(&handles)?;
        let mut wanted = Vec::new();
        let mut screens = Vec::new();

        for handle in handles.connectors() {
            let info = self.node.get_connector(*handle, PROBES_THE_CABLE)?;
            let reached = reached_by(&self.node, &info, &handles)?;

            if headsets.contains(&u32::from(*handle)) {
                wanted.push((*handle, reached));
            } else if Properties::of(&self.node, *handle)?.value("non-desktop") == NOTHING {
                screens.push(reached);
            }
        }

        if wanted.len() != headsets.len() {
            return Ok(None);
        }

        let (connectors, reached): (Vec<_>, Vec<_>) = wanted.into_iter().unzip();
        let taken = self.taken_by(&handles, &stack.planes, outputs);

        let spared = spared_for(&reached, &screens, &taken, &stack.stacked);

        Ok(spared.map(|spared| {
            connectors
                .into_iter()
                .zip(spared)
                .map(|(connector, spared)| LentRoute {
                    route: Route {
                        connector,
                        crtc: handles.crtcs()[spared.crtc],
                        plane: stack.planes[spared.primary],
                    },
                    pointer: spared.pointer.map(|at| stack.planes[at]),
                })
                .collect()
        }))
    }

    fn taken_by(
        &self,
        handles: &ResourceHandles,
        planes: &[plane::Handle],
        outputs: &[&Output],
    ) -> Taken {
        let lent = self.lent.borrow();
        let routes = || lent.iter().flat_map(|lease| &lease.routes);
        let crtcs: Vec<crtc::Handle> = outputs
            .iter()
            .map(|output| output.crtc())
            .chain(routes().map(|lent| lent.route.crtc))
            .collect();
        let used: Vec<plane::Handle> = outputs
            .iter()
            .flat_map(|output| output.planes())
            .chain(routes().flat_map(LentRoute::planes))
            .collect();

        Taken {
            crtcs: places_of(handles.crtcs(), &crtcs),
            planes: places_of(planes, &used),
        }
    }
}

fn places_of<T: PartialEq>(all: &[T], wanted: &[T]) -> Vec<usize> {
    (0..all.len())
        .filter(|place| wanted.contains(&all[*place]))
        .collect()
}

fn spared_for(
    headsets: &[Vec<usize>],
    screens: &[Vec<usize>],
    taken: &Taken,
    planes: &[Stacked],
) -> Option<Vec<Spared>> {
    let free_on = |kind: PlaneType, crtc: usize, spared: &[Spared]| {
        planes
            .iter()
            .enumerate()
            .filter(|(at, plane)| {
                plane.kind == kind
                    && plane.lies_on.contains(&crtc)
                    && !taken.planes.contains(at)
                    && spared.iter().all(|spared| spared.primary != *at)
            })
            .min_by_key(|(at, plane)| (plane.lies_on.len(), Reverse(*at)))
            .map(|(at, _)| at)
    };
    let screens_that_reach = |crtc: usize| {
        screens
            .iter()
            .filter(|reached| reached.contains(&crtc))
            .count()
    };

    let possible: Vec<Vec<usize>> = headsets
        .iter()
        .map(|reached| {
            let mut free: Vec<usize> = reached
                .iter()
                .copied()
                .filter(|crtc| !taken.crtcs.contains(crtc))
                .filter(|crtc| free_on(PlaneType::Primary, *crtc, &[]).is_some())
                .collect();

            free.sort_by_key(|crtc| (screens_that_reach(*crtc), Reverse(*crtc)));
            free
        })
        .collect();

    let mut spared = Vec::new();

    for crtc in paired(&possible) {
        let crtc = crtc?;
        let primary = free_on(PlaneType::Primary, crtc, &spared)?;
        let pointer =
            free_on(PlaneType::Cursor, crtc, &spared).filter(|at| planes[*at].lies_on == [crtc]);

        spared.push(Spared {
            crtc,
            primary,
            pointer,
        });
    }

    Some(spared)
}

#[cfg(test)]
mod tests {
    use drm::control::PlaneType::{self, Cursor, Overlay, Primary};

    use super::{Spared, Taken, spared_for};
    use crate::stacking::Stacked;

    fn plane(kind: PlaneType, lies_on: &[usize]) -> Stacked {
        Stacked {
            kind,
            height: None,
            lies_on: lies_on.to_vec(),
        }
    }

    fn with_planes_of_their_own(crtcs: usize) -> Vec<Stacked> {
        (0..crtcs)
            .flat_map(|crtc| [Primary, Overlay, Cursor].map(|kind| plane(kind, &[crtc])))
            .collect()
    }

    const fn whole(crtc: usize) -> Spared {
        Spared {
            crtc,
            primary: crtc * 3,
            pointer: Some(crtc * 3 + 2),
        }
    }

    fn lit_on(crtcs: &[usize]) -> Taken {
        Taken {
            crtcs: crtcs.to_vec(),
            planes: crtcs
                .iter()
                .flat_map(|crtc| [crtc * 3, crtc * 3 + 1, crtc * 3 + 2])
                .collect(),
        }
    }

    #[test]
    fn a_headset_gets_what_no_lit_screen_uses_and_never_a_plane_above_the_rest() {
        let planes = with_planes_of_their_own(4);
        let all = vec![0, 1, 2, 3];

        let spared = |lit: &[usize]| {
            spared_for(
                std::slice::from_ref(&all),
                &[all.clone(), all.clone()],
                &lit_on(lit),
                &planes,
            )
        };

        assert_eq!(spared(&[0, 1]), Some(vec![whole(3)]));
        assert_eq!(spared(&[0, 3]), Some(vec![whole(2)]));
        assert_eq!(spared(&[1, 2, 3]), Some(vec![whole(0)]));
    }

    #[test]
    fn a_headset_is_refused_where_only_a_lit_screens_way_is_left() {
        let planes = with_planes_of_their_own(2);

        assert_eq!(
            spared_for(&[vec![0, 1]], &[], &lit_on(&[0, 1]), &planes),
            None
        );
        assert_eq!(spared_for(&[vec![0]], &[], &lit_on(&[0]), &planes), None);
        assert_eq!(spared_for(&[vec![]], &[], &lit_on(&[]), &planes), None);
    }

    #[test]
    fn a_headset_takes_the_way_that_fewest_screens_could_go_later() {
        let planes = with_planes_of_their_own(3);
        let screens = [vec![1, 2], vec![2], vec![0, 1]];

        assert_eq!(
            spared_for(&[vec![0, 1, 2]], &screens, &Taken::default(), &planes),
            Some(vec![whole(0)])
        );
    }

    #[test]
    fn two_headsets_get_a_way_each_or_neither_does() {
        let planes = with_planes_of_their_own(3);
        let both = [vec![1, 2], vec![2]];

        assert_eq!(
            spared_for(&both, &[], &lit_on(&[0]), &planes),
            Some(vec![whole(1), whole(2)])
        );
        assert_eq!(spared_for(&both, &[], &lit_on(&[1]), &planes), None);
    }

    #[test]
    fn a_pointers_plane_that_another_screen_could_need_is_kept_back() {
        let planes = [
            plane(Primary, &[0]),
            plane(Primary, &[1]),
            plane(Cursor, &[0, 1]),
        ];

        assert_eq!(
            spared_for(&[vec![1]], &[vec![0]], &Taken::default(), &planes),
            Some(vec![Spared {
                crtc: 1,
                primary: 1,
                pointer: None,
            }])
        );
    }

    #[test]
    fn where_primaries_are_shared_the_last_goes_and_one_in_use_never_does() {
        let planes = [
            plane(Primary, &[0, 1]),
            plane(Primary, &[0, 1]),
            plane(Primary, &[0, 1]),
        ];
        let spared = |used: &[usize]| {
            spared_for(
                &[vec![1]],
                &[],
                &Taken {
                    crtcs: vec![0],
                    planes: used.to_vec(),
                },
                &planes,
            )
            .map(|spared| spared[0].primary)
        };

        assert_eq!(spared(&[0]), Some(2));
        assert_eq!(spared(&[0, 2]), Some(1));
        assert_eq!(spared(&[0, 1, 2]), None);
    }
}
