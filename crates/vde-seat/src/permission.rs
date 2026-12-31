use rustix::{
    process::{DumpableBehavior, set_dumpable_behavior, setpriority_process},
    thread::{CapabilitySet, CapabilitySets, capabilities, set_capabilities},
};

use crate::{
    error::{Permitting, Result},
    priority::NICEST_ASKED,
};

const TO_GO_FIRST: CapabilitySet = CapabilitySet::SYS_NICE;

#[derive(Debug)]
pub struct Permission {
    held: CapabilitySets,
}

impl Permission {
    pub fn taken_up() -> Result<Option<Self>> {
        let given = capabilities(None).map_err(Permitting::Reading.failed())?;

        let Some(held) = in_effect(given) else {
            return Ok(None);
        };

        set_capabilities(None, held).map_err(Permitting::TakingUp.failed())?;
        Ok(Some(Self { held }))
    }

    pub fn goes_first(&self) -> Result<i32> {
        setpriority_process(None, NICEST_ASKED).map_err(Permitting::GoingFirst.failed())?;
        Ok(NICEST_ASKED)
    }

    pub fn is_given_back(self) -> Result<()> {
        set_capabilities(None, as_the_login_gave(self.held))
            .map_err(Permitting::GivingBack.failed())?;
        set_dumpable_behavior(DumpableBehavior::Dumpable)
            .map_err(Permitting::BeingSeenAgain.failed())
    }
}

fn in_effect(given: CapabilitySets) -> Option<CapabilitySets> {
    given
        .permitted
        .contains(TO_GO_FIRST)
        .then_some(CapabilitySets {
            effective: given.effective | TO_GO_FIRST,
            ..given
        })
}

fn as_the_login_gave(held: CapabilitySets) -> CapabilitySets {
    let from_the_file = TO_GO_FIRST - held.inheritable;
    let kept = held.permitted - from_the_file;

    CapabilitySets {
        effective: kept,
        permitted: kept,
        inheritable: held.inheritable,
    }
}

#[cfg(test)]
mod tests {
    use rustix::thread::{CapabilitySet, CapabilitySets};

    use super::{as_the_login_gave, in_effect};

    fn sets(permitted: CapabilitySet) -> CapabilitySets {
        CapabilitySets {
            effective: CapabilitySet::empty(),
            permitted,
            inheritable: CapabilitySet::empty(),
        }
    }

    #[test]
    fn a_permission_comes_into_effect_only_where_it_was_given() {
        let given = sets(CapabilitySet::SYS_NICE);

        assert_eq!(in_effect(sets(CapabilitySet::empty())), None);
        assert_eq!(in_effect(sets(CapabilitySet::CHOWN)), None);
        assert_eq!(
            in_effect(given),
            Some(CapabilitySets {
                effective: CapabilitySet::SYS_NICE,
                ..given
            })
        );
    }

    #[test]
    fn what_the_login_gave_is_in_effect_once_the_rest_is_given_back() {
        let login = CapabilitySet::WAKE_ALARM;
        let held = CapabilitySets {
            effective: CapabilitySet::SYS_NICE,
            permitted: CapabilitySet::SYS_NICE | login,
            inheritable: login,
        };

        assert_eq!(
            as_the_login_gave(held),
            CapabilitySets {
                effective: login,
                permitted: login,
                inheritable: login,
            }
        );
    }

    #[test]
    fn a_permission_the_login_itself_gave_stays() {
        let login = CapabilitySet::SYS_NICE;
        let held = CapabilitySets {
            effective: login,
            permitted: login,
            inheritable: login,
        };

        assert_eq!(as_the_login_gave(held), held);
    }
}
