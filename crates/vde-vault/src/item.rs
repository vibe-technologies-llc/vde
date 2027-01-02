use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{bytes::Bytes, content::Outcome};

pub type Attributes = BTreeMap<String, String>;

#[derive(
    Clone, Copy, Debug, Default, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize,
)]
#[serde(transparent)]
pub struct Id(pub u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Day(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "(Day, u32, u32)", into = "(Day, u32, u32)")]
pub struct OnADay {
    pub day: Day,
    pub reads: u32,
    pub refusals: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Item {
    pub id: Id,
    pub label: String,
    pub schema: String,
    pub attributes: Attributes,
    pub value: Bytes,
    pub content: String,
    pub by: String,
    pub readers: BTreeMap<String, u64>,
    pub made: u64,
    pub changed: u64,
    pub read: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub by_day: Vec<OnADay>,
}

impl Day {
    pub const KEPT: u32 = 30;

    pub const fn first_kept(self) -> Self {
        Self(self.0.saturating_sub(Self::KEPT - 1))
    }
}

impl From<(Day, u32, u32)> for OnADay {
    fn from((day, reads, refusals): (Day, u32, u32)) -> Self {
        Self {
            day,
            reads,
            refusals,
        }
    }
}

impl From<OnADay> for (Day, u32, u32) {
    fn from(on: OnADay) -> Self {
        (on.day, on.reads, on.refusals)
    }
}

impl Item {
    pub fn length(&self) -> usize {
        let attributes: usize = self
            .attributes
            .iter()
            .map(|(name, value)| name.len() + value.len())
            .sum();

        self.label.len()
            + self.schema.len()
            + self.content.len()
            + self.value.reveal().len()
            + attributes
    }

    pub fn counts(&mut self, came_of_it: Outcome, day: Day) {
        self.by_day.retain(|on| on.day >= day.first_kept());

        let at = match self.by_day.iter().position(|on| on.day == day) {
            Some(at) => at,

            None => {
                self.by_day.push(OnADay {
                    day,
                    ..OnADay::default()
                });
                self.by_day.len() - 1
            }
        };
        let on = &mut self.by_day[at];

        match came_of_it {
            Outcome::Read => on.reads = on.reads.saturating_add(1),

            Outcome::PersonSaidNo | Outcome::IsSetToNever => {
                on.refusals = on.refusals.saturating_add(1);
            }
        }
    }

    pub fn has_all(&self, wanted: &Attributes) -> bool {
        wanted
            .iter()
            .all(|(name, value)| self.attributes.get(name) == Some(value))
    }
}
