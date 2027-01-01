use std::sync::LazyLock;

use vde_status::{Heeded, Notifier, Progress, Tidings};

use crate::words;

const PROGRAM: &str = "vde-terminal";

pub struct Notice {
    pub key: String,
    pub title: String,
    pub body: String,
    pub is_urgent: bool,
    pub heeds: Box<dyn FnOnce(Heeded) + Send>,
}

pub trait Outside {
    fn shows(&self, notice: Notice);
    fn closes(&self, key: String);
    fn is_at(&mut self, percent: Option<u8>);
}

pub struct Nobody;

#[derive(Default)]
pub struct Session {
    progress: Progress,
}

impl Outside for Nobody {
    fn shows(&self, _: Notice) {}

    fn closes(&self, _: String) {}

    fn is_at(&mut self, _: Option<u8>) {}
}

impl Session {
    fn notifier() -> &'static Notifier {
        static NOTIFIER: LazyLock<Notifier> = LazyLock::new(|| Notifier::of(PROGRAM));

        &NOTIFIER
    }
}

impl Outside for Session {
    fn shows(&self, notice: Notice) {
        let tidings = Tidings {
            program: words::terminal().to_owned(),
            icon: PROGRAM.to_owned(),
            title: notice.title,
            body: without_markup(&notice.body),
            does: words::show().to_owned(),
            is_urgent: notice.is_urgent,
        };

        Self::notifier().shows(notice.key, tidings, notice.heeds);
    }

    fn closes(&self, key: String) {
        Self::notifier().closes(key);
    }

    fn is_at(&mut self, percent: Option<u8>) {
        self.progress.is_at(PROGRAM, percent);
    }
}

fn without_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::without_markup;

    #[test]
    fn what_a_program_says_is_shown_as_it_was_written() {
        assert_eq!(
            without_markup("<b>1 & 2</b>"),
            "&lt;b&gt;1 &amp; 2&lt;/b&gt;"
        );
    }
}
