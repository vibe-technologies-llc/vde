use std::{fs::File, os::unix::fs::FileExt};

use vde_core::{DmaBuf, Size};
use vde_render::{Sheet, Studio};
use vde_wayland::{Cast, Depth, Sheet as Written};

use crate::error::{Error, Result};

const COUNT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    ByTheCard,
    InMemory,
}

#[derive(Clone, Copy, Debug)]
struct Able {
    shares_a_layout: bool,
    was_refused: bool,
    is_written_in_memory: bool,
}

enum Laid {
    OnTheCard(Vec<(Written, Sheet)>),
    InMemory {
        written: Written,
        memory: File,
        seen: Sheet,
    },
}

pub struct Sheets {
    laid: Laid,
    pub size: Size,
    lent_to: Option<u64>,
}

pub struct Lending {
    pub studio: Studio,
    refused_by: Vec<Option<u64>>,
}

impl Able {
    const fn way(self) -> Option<Way> {
        match self {
            Self {
                shares_a_layout: true,
                was_refused: false,
                ..
            }
            | Self {
                shares_a_layout: true,
                is_written_in_memory: false,
                ..
            } => Some(Way::ByTheCard),

            Self {
                is_written_in_memory: true,
                ..
            } => Some(Way::InMemory),

            _ => None,
        }
    }
}

impl Sheets {
    pub fn free_beside(&self, last: Option<usize>) -> Option<usize> {
        match &self.laid {
            Laid::OnTheCard(sheets) if sheets.len() > 1 => {
                (0..sheets.len()).find(|at| Some(*at) != last)
            }

            Laid::OnTheCard(_) | Laid::InMemory { .. } => Some(0),
        }
    }

    pub fn written(&self, at: usize) -> &Written {
        match &self.laid {
            Laid::OnTheCard(sheets) => &sheets[at].0,
            Laid::InMemory { written, .. } => written,
        }
    }

    pub fn seen(&self, at: usize) -> &Sheet {
        match &self.laid {
            Laid::OnTheCard(sheets) => &sheets[at].1,
            Laid::InMemory { seen, .. } => seen,
        }
    }

    pub fn was_taken(&mut self) -> Result<()> {
        if let Laid::InMemory { memory, seen, .. } = &mut self.laid {
            seen.fill(|bytes| memory.read_exact_at(bytes, 0))
                .map_err(vde_render::Error::from)?;
        }

        Ok(())
    }
}

impl Lending {
    pub const fn of(studio: Studio) -> Self {
        Self {
            studio,
            refused_by: Vec::new(),
        }
    }

    pub fn was_refused(&mut self, sheets: &Sheets) {
        if matches!(sheets.laid, Laid::OnTheCard(_)) && !self.refused_by.contains(&sheets.lent_to) {
            eprintln!("vde-film: the graphics card that draws refuses the memory it is lent");
            self.refused_by.push(sheets.lent_to);
        }
    }

    pub fn lays(
        &mut self,
        cast: &Cast,
        is_laid_together: bool,
        sees: impl Fn(&DmaBuf) -> Result<Sheet>,
    ) -> Result<Sheets> {
        let size = cast.size().ok_or(Error::NotThere)?;
        let able = Able {
            shares_a_layout: self
                .studio
                .shares_a_layout(size, cast.modifiers(Depth::Eight)),
            was_refused: self.refused_by.contains(&cast.device()),
            is_written_in_memory: cast.is_written_in_memory(Depth::Eight),
        };

        let laid = match able.way().ok_or(Error::NoSheet)? {
            Way::InMemory => self.in_memory(cast, size)?,

            Way::ByTheCard => {
                let count = if is_laid_together { 1 } else { COUNT };

                match self.on_the_card(cast, size, count, sees) {
                    Ok(laid) => laid,

                    Err(error) if able.is_written_in_memory => {
                        eprintln!(
                            "vde-film: no memory is lent to the graphics card that draws: {error}"
                        );
                        self.refused_by.push(cast.device());
                        self.in_memory(cast, size)?
                    }

                    Err(error) => return Err(error),
                }
            }
        };

        Ok(Sheets {
            laid,
            size,
            lent_to: cast.device(),
        })
    }

    fn on_the_card(
        &self,
        cast: &Cast,
        size: Size,
        count: usize,
        sees: impl Fn(&DmaBuf) -> Result<Sheet>,
    ) -> Result<Laid> {
        (0..count)
            .map(|_| {
                let memory = self.studio.lend(size, cast.modifiers(Depth::Eight))?;
                let written = cast.sheet_of_the_gpu(&memory).ok_or(Error::NoSheet)?;

                Ok((written, sees(&memory)?))
            })
            .collect::<Result<_>>()
            .map(Laid::OnTheCard)
    }

    fn in_memory(&self, cast: &Cast, size: Size) -> Result<Laid> {
        let (written, memory) = cast.sheet_in_memory(size, Depth::Eight)?;
        let seen = self.studio.sheet_to_fill(size)?;

        Ok(Laid::InMemory {
            written,
            memory,
            seen,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Able, Way};

    const ON_ITS_OWN_CARD: Able = Able {
        shares_a_layout: true,
        was_refused: false,
        is_written_in_memory: true,
    };

    #[test]
    fn memory_of_the_card_is_lent_wherever_it_is_taken_and_shared_memory_elsewhere() {
        let on_a_card_that_shares_none = Able {
            shares_a_layout: false,
            ..ON_ITS_OWN_CARD
        };
        let on_a_card_that_refused = Able {
            was_refused: true,
            ..ON_ITS_OWN_CARD
        };

        assert_eq!(ON_ITS_OWN_CARD.way(), Some(Way::ByTheCard));
        assert_eq!(on_a_card_that_shares_none.way(), Some(Way::InMemory));
        assert_eq!(on_a_card_that_refused.way(), Some(Way::InMemory));
    }

    #[test]
    fn where_no_shared_memory_is_written_the_card_is_asked_again_and_nothing_else_is_left() {
        let refused = Able {
            was_refused: true,
            is_written_in_memory: false,
            ..ON_ITS_OWN_CARD
        };
        let without_any = Able {
            shares_a_layout: false,
            ..refused
        };

        assert_eq!(refused.way(), Some(Way::ByTheCard));
        assert_eq!(without_any.way(), None);
    }
}
