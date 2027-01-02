mod autologin;
mod change;
mod checker;
mod directory;
mod error;
mod keys;
mod pam;
mod people;
mod ways;
mod written;

pub const CHECKED_AT_LOGIN: &str = "VDE_PASSWORD_CHECKED_OF";

pub use crate::{
    autologin::{lets_log_in_by_themselves, may_log_in_by_themselves, who_logs_in_by_themselves},
    change::{Changing, Turn},
    checker::{Checker, Standing, waits_after},
    directory::{AdministratorGroups, Directory, Listed, is_a_name, may_hold_others},
    error::{Error, Result},
    keys::{KeyCounts, MOST_KEYS, SecurityKey, SecurityKeys, hex, unhex},
    pam::{FingerForPolkit, KeyForPolkit, Pam},
    people::{
        People, Person, administrator_groups, administrators, clean_called, person_named,
        person_numbered, picture_of,
    },
    ways::{KeptWays, Ways, seed_for_polkit, with_a_seed_for_polkit},
};
