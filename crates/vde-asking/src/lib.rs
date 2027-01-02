mod asker;
mod condition;
mod finder;
mod flaw;
mod path;
mod request;
mod template;
mod trouble;
mod values;
mod words;

pub use vde_fetching::{Address, Method, Proxies, Stop, Trust};

pub use crate::{
    asker::{Asker, Found, is_nearby},
    condition::Condition,
    finder::Finder,
    flaw::{Flaw, FlawKind, read},
    path::Path,
    request::{Body, Request, Scope, Written, condition_in, hosts_of},
    template::{Place, Template},
    trouble::{Said, Trouble},
    values::{Attached, Value, Values},
};
