use std::{any::Any, collections::HashSet, mem, rc::Rc, sync::Arc};

use vde_core::{Point, Rect};

use super::{
    Shell,
    buffer::{Buffer, Fence},
    capture::Subject,
    drawn::Drawn,
    frames::Piece,
    overview::Laid,
    seat::{Look, Pointer},
    surface::{Change, Rows, Surface, SurfaceId},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Crossing {
    #[default]
    NotAsked,
    Asked,
    Answered,
}

#[derive(Debug)]
pub struct ToCarry {
    pub surface: SurfaceId,
    pub commit: u64,
    pub drawn: Arc<Drawn>,
    pub rows: Rows,
}

#[derive(Debug, Default)]
pub struct Across {
    carried: HashSet<SurfaceId>,
    asked: Vec<ToCarry>,
    captured: HashSet<(Subject, String)>,
}

impl Surface {
    fn rows_changed_by(&self, change: &Change) -> Rows {
        if !self.was_carried_over {
            return Rows::ALL;
        }

        let lies_as_before = self.lies_as_before(&self.waiting) && self.lies_as_before(change);

        if lies_as_before || change.damage.in_lengths == Rows::default() {
            self.damaged(&change.damage)
        } else {
            Rows::ALL
        }
    }
}

impl Shell {
    pub fn carries_over(&mut self, surfaces: HashSet<SurfaceId>) {
        self.across.carried = surfaces;
    }

    pub fn carries_nothing_over(&self) -> bool {
        self.across.carried.is_empty()
    }

    pub fn asks_to_carry(&mut self) -> Vec<ToCarry> {
        mem::take(&mut self.across.asked)
    }

    pub fn was_carried(
        &mut self,
        asked: &ToCarry,
        copy: Option<Rc<dyn Any>>,
        drawn: Option<Fence>,
    ) {
        let first = self
            .surfaces
            .get_mut(&asked.surface)
            .and_then(|surface| surface.queued.front_mut())
            .filter(|first| first.number == asked.commit);
        let Some(first) = first else {
            return;
        };

        first.crossing = Crossing::Answered;
        first.fences.extend(drawn);

        if let Some(Some(attached)) = &mut first.change.attached {
            attached.copy = copy;
        }

        self.let_through(asked.surface);
    }

    pub(super) fn waits_to_be_carried(&mut self, id: SurfaceId) -> bool {
        let Some(surface) = self.surfaces.get_mut(&id) else {
            return false;
        };
        let Some(first) = surface.queued.front() else {
            return false;
        };

        match first.crossing {
            Crossing::Asked => return true,
            Crossing::Answered => return false,
            Crossing::NotAsked => {}
        }

        let drawn = match &first.change.attached {
            Some(Some(attached)) => match &attached.buffer {
                Buffer::Drawn(drawn) => drawn,
                Buffer::Written(_) => return false,
            },
            _ => return false,
        };

        if !first.fences.is_empty() || !self.across.carried.contains(&id) {
            return false;
        }

        self.across.asked.push(ToCarry {
            surface: id,
            commit: first.number,
            drawn: Arc::clone(drawn),
            rows: surface.rows_changed_by(&first.change),
        });

        if let Some(first) = surface.queued.front_mut() {
            first.crossing = Crossing::Asked;
        }

        true
    }

    pub fn shown_on<'a>(&self, screens: impl Iterator<Item = &'a str>) -> HashSet<SurfaceId> {
        let areas: Vec<Rect> = screens.filter_map(|screen| self.area_of(screen)).collect();

        if areas.is_empty() {
            return HashSet::new();
        }

        let is_shown = |area: &Rect| areas.iter().any(|screen| screen.meets(area));

        self.pictures_where(Subject::AllAsItMoves, is_shown)
            .into_iter()
            .chain(
                self.pointed_with()
                    .filter(|(_, area)| is_shown(area))
                    .map(|(surface, _)| surface),
            )
            .collect()
    }

    pub fn is_captured_otherwise(&mut self) -> bool {
        let captured = self.captured_beside_the_screens();
        let before = mem::replace(&mut self.across.captured, captured);

        before != self.across.captured
    }

    pub fn captured_on<'a>(&self, screens: impl Iterator<Item = &'a str>) -> HashSet<SurfaceId> {
        let captured = &self.across.captured;

        screens
            .flat_map(|screen| captured.iter().filter(move |(_, taken)| taken == screen))
            .flat_map(|(subject, screen)| self.pictures_in(*subject, screen))
            .collect()
    }

    pub(super) fn pictures_in(&self, subject: Subject, screen: &str) -> Vec<SurfaceId> {
        if matches!(subject, Subject::Window(_)) {
            return self.pictures_where(subject, |_| true);
        }

        self.area_of(screen).map_or_else(Vec::new, |screen| {
            self.pictures_where(subject, |area| screen.meets(area))
        })
    }

    fn pictures_where(&self, subject: Subject, is_shown: impl Fn(&Rect) -> bool) -> Vec<SurfaceId> {
        let laid = self.laid(subject);
        let pictures = laid.iter().filter_map(|laid| match laid {
            Laid::Picture(placed) if placed.piece == Piece::Picture => {
                is_shown(&placed.area).then_some(placed.surface)
            }

            _ => None,
        });

        pictures.collect()
    }

    pub fn draws_the_pointer(&self) -> Option<SurfaceId> {
        match self.pointer()?.look {
            Look::Surface { surface, .. } => Some(surface),
            _ => None,
        }
    }

    fn pointed_with(&self) -> Option<(SurfaceId, Rect)> {
        let Pointer {
            at,
            look: Look::Surface { surface, tip },
            ..
        } = self.pointer()?
        else {
            return None;
        };

        let area = Rect {
            origin: Point {
                x: at.x.saturating_sub(tip.x),
                y: at.y.saturating_sub(tip.y),
            },
            size: self.size_of(surface)?,
        };

        Some((surface, area))
    }
}
