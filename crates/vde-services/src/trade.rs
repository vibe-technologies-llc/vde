use std::ops::Range;

use vde_asking::{Flaw, Stop, Values};
use vde_core::Secret;
use vde_toolkit::widgets::Icon;

use crate::{Keys, Shelf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    pub name: String,
    pub name_at: Range<usize>,
    pub about: String,
    pub secrets: Vec<(String, String)>,
    pub hosts: Vec<String>,
    pub can_be_tried: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub name: String,
    pub text: String,
    pub secrets: Vec<(String, Secret)>,
}

#[derive(Clone, Copy)]
pub struct Named {
    pub icon: Icon,
    pub all: fn() -> &'static str,
    pub add: fn() -> &'static str,
    pub none: fn() -> &'static str,
    pub none_about: fn() -> &'static str,
    pub imports: fn() -> &'static str,
}

#[derive(Clone)]
pub struct Trade {
    pub shelf: Shelf,
    pub keys: Keys,
    pub named: Named,
    pub example: &'static str,
    pub endings: &'static [&'static str],
    pub checks: fn(&str) -> Result<Checked, Flaw>,
    pub tries: fn(&str, &Values, &Stop) -> Result<(), String>,
    pub imports: fn(&str, &[u8]) -> Result<Imported, String>,
}
