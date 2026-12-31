use std::time::Duration;

use vde_core::Picture;
use vde_toolkit::Art;
use vde_words::common;

use crate::{fetching::Files, words};

const LONGEST_SUMMARY: usize = 160;
const LONGEST_BODY: usize = 480;
pub const LONGEST_PROGRAM: usize = 64;
const LONGEST_PLACEHOLDER: usize = 80;

pub const DEFAULT: &str = "default";
pub const REPLY: &str = "inline-reply";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Share(u8);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    pub id: u32,
    pub program: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<Action>,
    pub urgency: Urgency,
    pub stays_after_an_action: bool,
    pub picture: Option<Art>,
    pub badge: Option<Picture>,
    pub reply: Option<String>,
    pub has_action_icons: bool,
    pub was_never_shown: bool,
    pub came: u64,
    pub is_passing: bool,
    pub share: Option<Share>,
    pub icon: String,
    pub from: Option<String>,
    pub sandbox: Option<String>,
    pub window_of: String,
    pub files: Files,
    pub awaits: Option<u64>,
}

impl Share {
    pub fn of(percent: i32) -> Self {
        Self(percent.clamp(0, 100) as u8)
    }

    pub fn part(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    pub fn told(self) -> String {
        format!("{}%", self.0)
    }
}

impl Urgency {
    pub const fn of(level: u8) -> Self {
        match level {
            0 => Self::Low,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }

    pub fn lasts(self, asked: i32, usual: Option<Duration>) -> Option<Duration> {
        match (u64::try_from(asked), self) {
            (Ok(0), _) | (Err(_), Self::Critical) => None,
            (Ok(asked), _) => Some(Duration::from_millis(asked)),
            (Err(_), Self::Low) => usual.map(|usual| usual / 2),
            (Err(_), Self::Normal) => usual,
        }
    }
}

impl Notice {
    pub fn new(program: &str, summary: &str, body: &str, actions: &[String]) -> Self {
        const MOST_ACTIONS: usize = 8;
        const LONGEST_NAME: usize = 40;
        const LONGEST_KEY: usize = 256;
        const LONGEST_WITH_MARKUP: usize = 8192;

        Self {
            program: shortened(program.trim(), LONGEST_PROGRAM),
            summary: shortened(summary.trim(), LONGEST_SUMMARY),
            body: shortened(
                plain(&shortened(body, LONGEST_WITH_MARKUP)).trim(),
                LONGEST_BODY,
            ),
            actions: actions
                .as_chunks()
                .0
                .iter()
                .filter(|[key, _]| key.len() <= LONGEST_KEY)
                .take(MOST_ACTIONS)
                .map(|[key, name]| Action {
                    key: key.clone(),
                    name: if name.trim().is_empty() {
                        common::open().to_owned()
                    } else {
                        shortened(name.trim(), LONGEST_NAME)
                    },
                })
                .collect(),
            ..Self::default()
        }
    }

    pub fn keeps_the_pictures_of(&mut self, before: &Self) {
        if self.files.picture.is_some() && self.files.picture == before.files.picture {
            self.picture.clone_from(&before.picture);
        }

        if self.files.badge.is_some() && self.files.badge == before.files.badge {
            self.badge.clone_from(&before.badge);
        }
    }

    pub const fn is_a_level(&self) -> bool {
        self.is_passing && self.share.is_some()
    }

    pub fn has_a_default_action(&self) -> bool {
        self.actions.iter().any(|action| action.key == DEFAULT)
    }

    pub fn answered_by(&self, placeholder: Option<&str>) -> Option<String> {
        let asks = self.actions.iter().any(|action| action.key == REPLY);
        let named = placeholder.map(str::trim).filter(|text| !text.is_empty());

        asks.then(|| {
            let usual = || words::reply_to(&self.summary);

            shortened(
                &named.map_or_else(usual, str::to_owned),
                LONGEST_PLACEHOLDER,
            )
        })
    }
}

pub fn shortened(text: &str, longest: usize) -> String {
    match text.char_indices().nth(longest) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

fn plain(body: &str) -> String {
    const ENTITIES: [(&str, &str); 5] = [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ];

    let mut text = String::with_capacity(body.len());
    let mut left = body;

    while let Some(start) = left.find('<') {
        let (before, tag) = left.split_at(start);

        text.push_str(before);
        left = if let Some(end) = length_of_a_tag(tag) {
            &tag[end..]
        } else {
            text.push('<');
            &tag[1..]
        };
    }

    text.push_str(left);

    ENTITIES
        .into_iter()
        .fold(text, |text, (entity, letter)| text.replace(entity, letter))
}

fn length_of_a_tag(text: &str) -> Option<usize> {
    const TAGS: [&str; 5] = ["b", "i", "u", "a", "img"];

    let end = text.find('>')?;
    let inner = text[1..end].trim_start_matches('/').trim_end_matches('/');
    let name = inner.split(char::is_whitespace).next()?;

    TAGS.contains(&name.to_lowercase().as_str())
        .then_some(end + 1)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Notice, Urgency, plain};

    #[test]
    fn a_body_loses_its_markup_and_keeps_its_words() {
        for (body, words) in [
            ("<b>Two</b> new <i>mails</i>", "Two new mails"),
            (r#"see <a href="x">this</a><img src="y"/>"#, "see this"),
            ("1 &lt; 2 &amp;&amp; 3 > 2", "1 < 2 && 3 > 2"),
            ("a < b and <none> <", "a < b and <none> <"),
            ("&amp;lt;", "&lt;"),
        ] {
            assert_eq!(plain(body), words, "{body}");
        }
    }

    #[test]
    fn what_is_too_long_is_cut_between_letters() {
        let notice = Notice::new("", &"ä".repeat(500), &"b ".repeat(5000), &[]);

        assert_eq!(notice.summary.chars().count(), 161);
        assert!(notice.summary.ends_with('…'));
        assert!(notice.body.chars().count() <= 481);
    }

    #[test]
    fn a_body_of_nothing_but_opened_tags_is_read_at_once() {
        let body = "<".repeat(500_000);
        let started = Instant::now();

        let notice = Notice::new("", "", &body, &[]);

        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(notice.body.chars().count(), 481);
    }

    #[test]
    fn words_behind_a_long_address_are_still_read() {
        let body = format!(r#"<a href="{}">this</a> is it"#, "x".repeat(4000));

        assert_eq!(Notice::new("", "", &body, &[]).body, "this is it");
    }

    #[test]
    fn actions_come_in_pairs_and_one_without_a_name_opens() {
        let said = ["default", "", "reply", "Reply", "left over"].map(str::to_owned);
        let notice = Notice::new("", "", "", &said);
        let named: Vec<(&str, &str)> = notice
            .actions
            .iter()
            .map(|action| (action.key.as_str(), action.name.as_str()))
            .collect();

        assert_eq!(named, [("default", "Open"), ("reply", "Reply")]);
    }

    #[test]
    fn a_program_cannot_hang_more_on_a_notice_than_fits() {
        let many: Vec<String> = (0..100).map(|at| format!("action {at}")).collect();
        let notice = Notice::new(&"p".repeat(500), "", "", &many);

        assert_eq!(notice.actions.len(), 8);
        assert_eq!(notice.program.chars().count(), 65);
    }

    #[test]
    fn a_field_to_answer_in_is_there_only_for_who_asked_for_one() {
        let asks = ["inline-reply", "Reply"].map(str::to_owned);
        let notice = Notice::new("Chat", "Mira", "", &asks);

        assert_eq!(notice.answered_by(None).as_deref(), Some("Reply to Mira"));
        assert_eq!(notice.answered_by(Some("Write")).as_deref(), Some("Write"));
        assert_eq!(Notice::new("Chat", "Mira", "", &[]).answered_by(None), None);
    }

    #[test]
    fn a_notice_lasts_as_long_as_it_is_asked_to_and_a_critical_one_until_it_is_seen() {
        const USUAL: Option<Duration> = Some(Duration::from_secs(7));

        assert_eq!(
            Urgency::Normal.lasts(1500, USUAL),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(Urgency::Normal.lasts(0, USUAL), None);
        assert_eq!(Urgency::Critical.lasts(-1, USUAL), None);
        assert!(Urgency::Low.lasts(-1, USUAL) < Urgency::Normal.lasts(-1, USUAL));
        assert_eq!(Urgency::of(9), Urgency::Normal);
    }
}
