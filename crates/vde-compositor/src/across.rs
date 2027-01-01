mod from_others;
mod parcels;

use std::{
    any::Any,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use vde_render::Parcel;

#[cfg(test)]
pub use self::parcels::{Kind, Ships};
pub use self::{
    from_others::{FromOthers, Lacking},
    parcels::{Copied, Parcels, Sent, Turn},
};
use crate::{
    error::{Error, Result},
    shell::{Attached, Drawn, Fence, Shell, SurfaceId},
};

pub type Copy = Copied<Parcel>;

pub trait Party {
    type Parcel: 'static;

    fn of_others(&self) -> &FromOthers<Self::Parcel>;

    fn of_others_mut(&mut self) -> &mut FromOthers<Self::Parcel>;

    fn reads(&mut self, drawn: &Drawn) -> bool;

    fn carries(
        &mut self,
        surface: SurfaceId,
        drawn: &Arc<Drawn>,
        turn: Turn<'_>,
    ) -> Result<Option<Sent<Self::Parcel>>>;

    fn carries_by_hand(&mut self);

    fn takes(&mut self, copy: &Rc<Copied<Self::Parcel>>) -> bool;

    fn has_any_from_others(&self) -> bool;

    fn looks_across(&mut self, shell: &Shell) -> Vec<(SurfaceId, Rc<Attached>)>;

    fn keeps_parcels_only_of(&mut self, surfaces: &HashSet<SurfaceId>);

    fn takes_what_came_over(&mut self) -> bool;

    fn goes_without(&mut self, surface: SurfaceId, copying: Option<&Error>);
}

struct Wanted {
    attached: Rc<Attached>,
    readers: Vec<usize>,
}

pub fn copy_of(attached: &mut Attached) -> Option<Rc<Copy>> {
    attached.copy.take()?.downcast().ok()
}

pub fn carry_over<Of: Party>(graphics: &mut [Of], shell: &mut Shell) {
    loop {
        let asks = shell.asks_to_carry();

        if asks.is_empty() {
            return;
        }

        for asked in asks {
            let readers: Vec<usize> = (0..graphics.len())
                .filter(|at| {
                    graphics[*at].of_others().wants(asked.surface)
                        && !graphics[*at].reads(&asked.drawn)
                })
                .collect();
            let source = source_of(graphics, &asked.drawn).filter(|_| !readers.is_empty());

            let carried = source.and_then(|source| {
                let turn = Turn::InOrder(&asked.rows);

                carried(
                    graphics,
                    (source, &readers),
                    asked.surface,
                    &asked.drawn,
                    turn,
                )
                .ok()
                .flatten()
            });
            let (copy, done) = carried.map(|sent| (sent.copy, sent.done)).unzip();

            shell.was_carried(
                &asked,
                copy.map(|copy| copy as Rc<dyn Any>),
                done.flatten().map(Fence),
            );
        }
    }
}

pub fn look_across<Of: Party>(graphics: &mut [Of], shell: &mut Shell) {
    let mut has_come = false;

    for graphics in &mut *graphics {
        has_come |= graphics.takes_what_came_over();
    }

    if has_come {
        shell.has_another_picture_to_capture();
    }

    let may_have_to = graphics.iter().any(Of::has_any_from_others) || !shell.carries_nothing_over();

    if !may_have_to {
        return;
    }

    if shell.is_captured_otherwise() {
        for graphics in &mut *graphics {
            graphics.of_others_mut().looks_again();
        }
    }

    if !graphics
        .iter()
        .any(|graphics| graphics.of_others().has_to_look())
    {
        return;
    }

    let mut kept = HashSet::new();
    let mut wanted: HashMap<SurfaceId, Wanted> = HashMap::new();

    for (at, graphics) in graphics.iter_mut().enumerate() {
        for (surface, attached) in graphics.looks_across(shell) {
            wanted
                .entry(surface)
                .or_insert_with(|| Wanted {
                    attached,
                    readers: Vec::new(),
                })
                .readers
                .push(at);
        }

        kept.extend(graphics.of_others().all_wanted());
    }

    for (surface, wanted) in wanted {
        if !brought_over(graphics, surface, &wanted) {
            kept.remove(&surface);
        }
    }

    for graphics in graphics {
        graphics.keeps_parcels_only_of(&kept);
    }

    shell.carries_over(kept);
}

fn brought_over<Of: Party>(graphics: &mut [Of], surface: SurfaceId, wanted: &Wanted) -> bool {
    let Wanted { attached, readers } = wanted;

    let source = attached
        .drawn()
        .and_then(|drawn| Some((source_of(graphics, drawn)?, drawn)));

    let carried = source.map(|(source, drawn)| {
        carried(graphics, (source, readers), surface, drawn, Turn::ByItself)
    });

    match carried {
        Some(Ok(Some(Sent { copy, done: fence }))) => {
            let is_told = fence.is_some();

            for reader in readers {
                let fence = fence.as_ref().and_then(|fence| fence.try_clone().ok());

                if is_told && fence.is_none() {
                    graphics[*reader].of_others_mut().looks_again();
                } else {
                    graphics[*reader]
                        .of_others_mut()
                        .awaits(surface, attached, &copy, fence);
                }
            }

            true
        }

        Some(Ok(None)) => {
            look_again(graphics, readers);
            true
        }

        Some(Err(error)) if error.is_of_a_lost_device() => {
            look_again(graphics, readers);
            true
        }

        failed => {
            let error = failed.and_then(std::result::Result::err);

            for reader in readers {
                graphics[*reader].goes_without(surface, error.as_ref());
            }

            false
        }
    }
}

fn look_again<Of: Party>(graphics: &mut [Of], readers: &[usize]) {
    for reader in readers {
        graphics[*reader].of_others_mut().looks_again();
    }
}

fn source_of<Of: Party>(graphics: &mut [Of], drawn: &Drawn) -> Option<usize> {
    graphics
        .iter_mut()
        .position(|graphics| graphics.reads(drawn))
}

fn carried<Of: Party>(
    graphics: &mut [Of],
    (source, readers): (usize, &[usize]),
    surface: SurfaceId,
    drawn: &Arc<Drawn>,
    turn: Turn<'_>,
) -> Result<Option<Sent<Of::Parcel>>> {
    let Some(sent) = graphics[source].carries(surface, drawn, turn)? else {
        return Ok(None);
    };
    let all_take_it = readers
        .iter()
        .all(|reader| graphics[*reader].takes(&sent.copy));

    if all_take_it {
        return Ok(Some(sent));
    }

    drop(sent);
    graphics[source].carries_by_hand();
    graphics[source].carries(surface, drawn, turn)
}
