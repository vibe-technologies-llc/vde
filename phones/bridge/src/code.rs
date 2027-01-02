use vde_tether::{Code, SCHEME, SERVICE};

use crate::{errors::CodeError, ids::ComputerId};

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CodeAbout {
    pub computer: ComputerId,
    pub name: Option<String>,
}

#[uniffi::export]
pub fn read_code(text: &str) -> Result<CodeAbout, CodeError> {
    let code = Code::read(text)?;

    Ok(CodeAbout {
        computer: code.computer.into(),
        name: code.name.map(|name| name.as_str().to_owned()),
    })
}

#[uniffi::export]
pub fn code_scheme() -> String {
    SCHEME.to_owned()
}

#[uniffi::export]
pub fn service_type() -> String {
    SERVICE.to_owned()
}
