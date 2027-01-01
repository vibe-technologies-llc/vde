use vde_programs::{Mimes, Openers};

use crate::error::{Error, Result};

const PAGE: &str = "https://";

pub fn is_a_page(said: &str) -> bool {
    said.strip_prefix(PAGE)
        .is_some_and(|rest| !rest.is_empty() && !said.chars().any(char::is_control))
}

pub fn opens(address: &str) -> Result<()> {
    let openers = Openers::load();
    let mimes = Mimes::load();

    let browser = openers
        .of("x-scheme-handler/https", &mimes)
        .first()
        .copied()
        .ok_or(Error::NoBrowser)?;

    Ok(vde_programs::visit(browser, address, &[])?)
}

#[cfg(test)]
mod tests {
    use super::is_a_page;

    #[test]
    fn a_server_can_have_nothing_opened_but_a_page_of_the_web() {
        assert!(is_a_page("https://login.example.com/sso?id=1"));

        for other in [
            "http://login.example.com/",
            "file:///home/x/.ssh/id_ed25519",
            "https://",
            "https://example.com/\n--flag",
            "--read-secrets",
        ] {
            assert!(!is_a_page(other), "{other:?}");
        }
    }
}
