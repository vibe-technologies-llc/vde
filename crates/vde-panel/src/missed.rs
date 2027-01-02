use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use jiff::{Timestamp, ZonedDateTime};
use vde_core::{Picture, Pixels, Size};
use vde_dates::Dates;
use vde_status::{Image, Missed, Notice, Notices};
use vde_toolkit::{
    Act, Area, Art, BarButton, Caption, Cut, Element, Leads, Leaf, Menus, News, Post, Quick, Reply,
    Room, Row, RowEnd, Sign, Text, Told, Tone, Typing, Weight,
    config::{self, Notifications},
    in_a_card,
    widgets::{Icon, named},
};
use vde_words::common;

use crate::{Message, menus::entry, words};

pub const NAME: &str = "missed";

#[derive(Clone, Debug)]
pub enum Asked {
    Heard(Option<Missed>),
    Clear(Vec<u32>),
    Choose(u32, String),
    Turn(String),
    Unfold(u32),
    Begin(u32),
    Write(u32, String),
    Send(u32),
}

#[derive(Debug, Default)]
pub struct Basket {
    notices: Option<Notices>,
    count: Option<usize>,
    kept: Vec<Kept>,
    opened: HashSet<String>,
    unfolded: HashSet<u32>,
    drafts: HashMap<u32, String>,
    is_open: bool,
}

#[derive(Debug)]
struct Kept {
    notice: Notice,
    picture: Option<Picture>,
    badge: Option<Picture>,
}

impl Drop for Basket {
    fn drop(&mut self) {
        if self.is_open {
            self.turned(false);
        }
    }
}

impl From<Notice> for Kept {
    fn from(mut notice: Notice) -> Self {
        let picture = notice.image.take().and_then(picture_of);
        let badge = notice.badge.take().and_then(picture_of);

        Self {
            notice,
            picture,
            badge,
        }
    }
}

impl Basket {
    pub fn watch(&mut self, post: &Post<Message>) {
        let post = post.clone();

        self.notices = Some(Notices::watched(move |missed| {
            post.send(Message::Missed(Asked::Heard(missed)))
        }));
    }

    pub fn says(&self) -> Option<Notices> {
        self.notices.clone()
    }

    pub const fn is_there(&self) -> bool {
        self.count.is_some()
    }

    pub fn turned(&mut self, is_open: bool) {
        self.is_open = is_open;

        if let Some(notices) = &self.notices {
            notices.look(is_open);
        }

        if !is_open {
            self.kept.clear();
            self.opened.clear();
            self.unfolded.clear();
        }
    }

    pub fn take(&mut self, asked: Asked) {
        match asked {
            Asked::Heard(missed) => self.hear(missed),

            Asked::Turn(program) => {
                if !self.opened.remove(&program) {
                    self.opened.insert(program);
                }
            }

            Asked::Unfold(id) => {
                if !self.unfolded.remove(&id) {
                    self.unfolded.insert(id);
                }
            }

            Asked::Clear(ids) => self.clear(ids),

            Asked::Choose(id, action) => {
                if let Some(notices) = &self.notices {
                    notices.choose(id, action);
                }
            }

            Asked::Begin(id) => {
                self.drafts.entry(id).or_default();
            }

            Asked::Write(id, text) => {
                self.drafts.insert(id, text);
            }

            Asked::Send(id) => self.answer(id),
        }
    }

    fn hear(&mut self, missed: Option<Missed>) {
        let is_known = missed.is_some();

        self.count = missed.as_ref().map(|missed| missed.count);
        self.kept = missed
            .into_iter()
            .flat_map(|missed| missed.notices)
            .map(Kept::from)
            .collect();

        if self.is_open || !is_known {
            let kept = &self.kept;

            self.drafts.retain(|id, _| {
                kept.iter()
                    .any(|kept| kept.notice.id == *id && kept.notice.reply.is_some())
            });
        }
    }

    fn clear(&mut self, ids: Vec<u32>) {
        let was = self.kept.len();

        self.kept.retain(|kept| !ids.contains(&kept.notice.id));

        let gone = was - self.kept.len();

        self.count = self.count.map(|count| count.saturating_sub(gone));
        self.drafts.retain(|id, _| !ids.contains(id));

        if let Some(notices) = &self.notices {
            notices.clear(ids);
        }
    }

    fn answer(&mut self, id: u32) {
        let is_written = self
            .drafts
            .get(&id)
            .is_some_and(|text| !text.trim().is_empty());

        if !is_written {
            return;
        }

        if let (Some(text), Some(notices)) = (self.drafts.remove(&id), &self.notices) {
            notices.reply(id, text.trim().to_owned());
        }
    }

    pub fn signs(&self, is_quiet: bool) -> Vec<Told<Message>> {
        let Some(count) = self.count else {
            return Vec::new();
        };
        let told = match (count, is_quiet) {
            (0, false) => common::notifications().to_owned(),
            (0, true) => words::notifications_quiet().to_owned(),
            (count, false) => words::missed(count),
            (count, true) => words::missed_quietly(count),
        };

        let sign = is_quiet.then(|| {
            let sign = Sign {
                tone: Tone::Faint,
                ..Sign::of(Icon::Hushed)
            };

            Told::Sign(sign, told.clone())
        });
        let count = (count > 0).then(|| Told::Count {
            text: shortly(count),
            told,
            is_quiet,
        });

        sign.into_iter().chain(count).collect()
    }

    pub fn leaf(
        &self,
        wanted: &Notifications,
        quiet: Option<&str>,
        now: &ZonedDateTime,
        dates: &Dates,
        calendar: Element<Message>,
        text: &config::Text,
    ) -> Leaf<Message> {
        const GROWS_TO: f32 = 1.3;
        const WIDE: f32 = 372.0;
        const TALLEST: f32 = 900.0;
        const TALLEST_LIST: f32 = 356.0;
        const AROUND: f32 = 10.0;
        const ABOVE_NOTHING: f32 = 20.0;
        const AROUND_THE_SWITCH: f32 = 4.0;
        const AROUND_THE_CALENDAR: Room = Room {
            before: AROUND,
            after: AROUND,
            above: 2.0,
            below: AROUND,
        };

        let is_kept = self.count.is_some();
        let listed = if self.kept.is_empty() {
            Element::gliding(
                "nothing missed",
                Element::around(
                    AROUND,
                    ABOVE_NOTHING,
                    Element::Hollow(
                        Icon::Bell,
                        words::nothing_new().to_owned(),
                        words::what_you_miss().to_owned(),
                    ),
                ),
            )
        } else {
            let groups = self
                .by_program()
                .into_iter()
                .map(|(program, kept)| self.group_of(program, &kept, wanted, now, dates))
                .collect();

            Element::gliding(
                "what was missed",
                Element::no_taller_than(
                    TALLEST_LIST,
                    "missed",
                    Element::around(AROUND, 0.0, Element::stacked(groups)),
                ),
            )
        };

        let never_shown = self
            .kept
            .iter()
            .filter(|kept| kept.notice.was_never_shown)
            .count();
        let is_quiet = quiet.is_some();
        let about = match quiet {
            Some(_) if never_shown > 0 => words::waiting(never_shown),
            Some(about) => about.to_owned(),
            None => String::new(),
        };

        let quiet = Quick::Row(Row {
            about,
            end: RowEnd::Switch(is_quiet, Message::Quiet(!is_quiet)),
            ..Row::of(Icon::Hushed, common::do_not_disturb())
        });

        let of_notices = is_kept
            .then(|| {
                [
                    self.head(),
                    listed,
                    in_a_card::hairline(),
                    Element::around(AROUND, AROUND_THE_SWITCH, quiet.into()),
                    in_a_card::hairline(),
                ]
            })
            .into_iter()
            .flatten();
        let calendar = Element::with_room(AROUND_THE_CALENDAR, calendar);

        Leaf {
            view: Element::stacked(of_notices.chain([calendar]).collect()),
            wide: WIDE * (text.share() as f32).clamp(1.0, GROWS_TO),
            tallest: TALLEST,
        }
    }

    fn head(&self) -> Element<Message> {
        const AROUND: Room = Room {
            before: 20.0,
            after: 10.0,
            above: 10.0,
            below: 5.0,
        };

        let title = Element::Text(Text {
            text: common::notifications().to_owned(),
            is_bold: true,
            ..Text::default()
        });
        let clear = (!self.kept.is_empty()).then(|| {
            let all = self.kept.iter().map(|kept| kept.notice.id).collect();

            Element::BarButton(BarButton {
                icon: None,
                swatch: None,
                text: words::clear_all().to_owned(),
                is_chosen: false,
                is_main: false,
                is_small: true,
                leads: Leads::Nowhere,
                means: Some(Message::Missed(Asked::Clear(all))),
                menu: None,
            })
        });

        let row = [title, Element::Spread].into_iter().chain(clear).collect();

        Element::with_room(
            AROUND,
            Area {
                least: 28.0,
                ..Area::of("head of what was missed", Element::row(row))
            }
            .into(),
        )
    }

    fn group_of(
        &self,
        program: &str,
        kept: &[&Kept],
        wanted: &Notifications,
        now: &ZonedDateTime,
        dates: &Dates,
    ) -> Element<Message> {
        const BELOW: f32 = 6.0;
        const AT_MOST: usize = 3;

        let name = name_of(program);
        let is_open = self.opened.contains(program);
        let hidden = kept.len().saturating_sub(AT_MOST);

        let turn = (hidden > 0).then(|| {
            let (text, icon) = if is_open {
                (words::show_less().to_owned(), Icon::Up)
            } else {
                (words::more_notices(hidden), Icon::Down)
            };

            (
                text,
                Some(icon),
                Message::Missed(Asked::Turn(program.to_owned())),
            )
        });
        let ids = kept.iter().map(|kept| kept.notice.id).collect();

        let caption = Element::Caption(Box::new(Caption {
            key: named(("missed", program)),
            is_a_card: false,
            icon: kept.iter().find_map(|kept| kept.badge.clone()),
            name: name.to_owned(),
            count: 0,
            turn,
            is_silenced: wanted.is_silenced(program),
            cleared: Message::Missed(Asked::Clear(ids)),
            told: words::clear_all_of(name),
            hovered: None,
        }));
        let shown = if is_open { kept.len() } else { AT_MOST };
        let rows = kept.iter().take(shown).map(|kept| {
            let id = kept.notice.id;
            let draft = self.drafts.get(&id).map(String::as_str);
            let is_unfolded =
                self.unfolded.contains(&id) || draft.is_some_and(|draft| !draft.is_empty());

            row_of(
                kept,
                (is_unfolded, wanted.is_silenced(program)),
                draft,
                now,
                dates,
            )
        });

        Element::stacked(
            std::iter::once(caption)
                .chain(rows)
                .chain([Element::gap(BELOW)])
                .collect(),
        )
    }

    fn by_program(&self) -> Vec<(&str, Vec<&Kept>)> {
        let mut programs: Vec<(&str, Vec<&Kept>)> = Vec::new();

        for kept in self.kept.iter().rev() {
            let program = kept.notice.program.as_str();

            match programs.iter_mut().find(|(known, _)| *known == program) {
                Some((_, of_the_program)) => of_the_program.push(kept),
                None => programs.push((program, vec![kept])),
            }
        }

        for (_, of_the_program) in &mut programs {
            of_the_program.sort_by_key(|kept| !kept.notice.is_urgent);
        }

        programs.sort_by_key(|(_, of_the_program)| {
            !of_the_program.iter().any(|kept| kept.notice.is_urgent)
        });
        programs
    }
}

fn shortly(count: usize) -> String {
    const MOST: usize = 99;

    if count > MOST {
        format!("{MOST}+")
    } else {
        count.to_string()
    }
}

fn name_of(program: &str) -> &str {
    if program.is_empty() {
        words::others()
    } else {
        program
    }
}

fn row_of(
    kept: &Kept,
    (is_unfolded, is_silenced): (bool, bool),
    draft: Option<&str>,
    now: &ZonedDateTime,
    dates: &Dates,
) -> Element<Message> {
    const DEFAULT: &str = "default";
    const REPLY: &str = "inline-reply";
    const MOST_BUTTONS: usize = 4;

    let notice = &kept.notice;
    let id = notice.id;
    let is_untitled = notice.summary.is_empty();

    let title = if is_untitled {
        &notice.program
    } else {
        &notice.summary
    };
    let chosen = |key: &str| Message::Missed(Asked::Choose(id, key.to_owned()));
    let acts: Vec<Act<Message>> = notice
        .actions
        .iter()
        .filter(|(key, _)| key != DEFAULT && key != REPLY)
        .take(MOST_BUTTONS)
        .map(|(key, name)| Act {
            text: name.clone(),
            icon: None,
            is_the_icon_alone: false,
            weight: Weight::Plain,
            means: chosen(key),
        })
        .collect();
    let reply = reply_of(notice, draft);
    let pressed = notice
        .actions
        .iter()
        .any(|(key, _)| key == DEFAULT)
        .then(|| chosen(DEFAULT));
    let unfold = Message::Missed(Asked::Unfold(id));

    let holds_more = !acts.is_empty() || reply.is_some();

    Element::News(Box::new(News {
        cut: Cut::Kept,
        symbol: notice.is_urgent.then(|| sign_of_what_is_urgent(title)),
        is_urgent: notice.is_urgent,
        age: told_when(notice.came, now, dates),
        body: notice.body.clone(),
        is_whole: is_unfolded,
        holds_more,
        art: kept.picture.clone().map(|picture| Art {
            picture,
            is_wide: false,
        }),
        acts: if is_unfolded { acts } else { Vec::new() },
        pressed: Some(pressed.unwrap_or_else(|| unfold.clone())),
        unfolds: Some(unfold),
        reply: reply.filter(|_| is_unfolded),
        menu: Some(menu_of(notice, is_silenced)),
        ..News::of(
            named(("kept", id)),
            title.as_str(),
            Message::Missed(Asked::Clear(vec![id])),
        )
    }))
}

fn sign_of_what_is_urgent(title: &str) -> Icon {
    if title.to_lowercase().contains("battery") {
        Icon::BatteryWarning
    } else {
        Icon::Warning
    }
}

fn menu_of(notice: &Notice, is_silenced: bool) -> Menus<Message> {
    let (id, program) = (notice.id, notice.program.clone());
    let said = [&notice.body, &notice.summary]
        .into_iter()
        .find(|text| !text.is_empty())
        .cloned();

    Rc::new(move || {
        let copy = said
            .clone()
            .map(|said| entry(Icon::Copy, common::copy().to_owned(), Message::Copy(said)));
        let clear = entry(
            Icon::Close,
            common::clear().to_owned(),
            Message::Missed(Asked::Clear(vec![id])),
        );
        let silence = (!program.is_empty()).then(|| {
            entry(
                if is_silenced {
                    Icon::Check
                } else {
                    Icon::Hushed
                },
                common::silence(&program),
                Message::Silence(program.clone(), !is_silenced),
            )
        });
        let settings = entry(
            Icon::Settings,
            common::notification_settings().to_owned(),
            Message::OpenTheSettings("Notifications"),
        );

        vec![
            copy.into_iter().collect(),
            vec![clear],
            silence.into_iter().chain([settings]).collect(),
        ]
    })
}

fn reply_of(notice: &Notice, draft: Option<&str>) -> Option<Reply<Message>> {
    let id = notice.id;
    let placeholder = notice.reply.clone()?;
    let text = draft.unwrap_or_default().to_owned();
    let send = Message::Missed(Asked::Send(id));

    Some(Reply {
        sent: (!text.trim().is_empty()).then(|| send.clone()),
        typing: Typing {
            key: format!("answer {id}"),
            text,
            unless_typed: placeholder,
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| Message::Missed(Asked::Write(id, text))),
            entered: Some(send),
        },
        began: Message::Missed(Asked::Begin(id)),
    })
}

fn told_when(came: u64, now: &ZonedDateTime, dates: &Dates) -> String {
    let came = i64::try_from(came)
        .ok()
        .and_then(|came| Timestamp::from_second(came).ok())
        .map(|came| came.to_zoned_datetime(now.time_zone().clone()));
    let Some(came) = came else {
        return String::new();
    };

    let (day, time) = (came.date(), dates.time(came.time()));

    if day == now.date() {
        time
    } else if Some(day) == now.date().yesterday().ok() {
        words::yesterday_at(time)
    } else {
        format!("{} {time}", dates.day_and_month_in_short(day))
    }
}

pub fn picture_of(image: Image) -> Option<Picture> {
    let pixels = Pixels {
        size: Size {
            width: image.width,
            height: image.height,
        },
        bytes: image.bytes,
    };
    let needed = Pixels::clear(pixels.size).bytes.len();

    (needed > 0 && needed == pixels.bytes.len()).then(|| pixels.into())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use vde_dates::Dates;
    use vde_status::{Missed, Notice};
    use vde_toolkit::{
        Element, Told,
        config::{Notifications, Text},
        widgets::Icon,
    };

    use super::{Asked, Basket, menu_of, told_when};
    use crate::Message;

    fn notice(id: u32, program: &str) -> Notice {
        Notice {
            id,
            program: program.to_owned(),
            ..Notice::default()
        }
    }

    #[test]
    fn what_was_missed_is_put_together_by_program_with_the_last_first() {
        let mut basket = Basket::default();

        assert!(basket.signs(false).is_empty());

        basket.take(Asked::Heard(Some(Missed {
            count: 4,
            notices: vec![
                notice(1, "Mail"),
                notice(2, "Chat"),
                notice(3, "Mail"),
                notice(4, "Chat"),
            ],
            quiet_suppressed_until: 0,
        })));

        let programs: Vec<(&str, Vec<u32>)> = basket
            .by_program()
            .into_iter()
            .map(|(program, kept)| (program, kept.iter().map(|kept| kept.notice.id).collect()))
            .collect();
        let counted = |count| {
            let mut basket = Basket::default();

            basket.take(Asked::Heard(Some(Missed {
                count,
                notices: Vec::new(),
                quiet_suppressed_until: 0,
            })));

            basket.signs(false).into_iter().find_map(|told| match told {
                Told::Count { text, .. } => Some(text),
                _ => None,
            })
        };

        assert_eq!(counted(0), None);
        assert_eq!(counted(99).as_deref(), Some("99"));
        assert_eq!(counted(1204).as_deref(), Some("99+"));

        let signs = basket.signs(true);
        let Some((Told::Sign(sign, told), Told::Count { text, is_quiet, .. })) =
            signs.first().zip(signs.get(1))
        else {
            panic!("the bell and how many wait are not both there");
        };

        assert_eq!(programs, [("Chat", vec![4, 2]), ("Mail", vec![3, 1])]);
        assert_eq!(sign.icon, Icon::Hushed);
        assert_eq!((text.as_str(), *is_quiet), ("4", true));
        assert_eq!(told, "4 missed notifications, do not disturb is on");
    }

    #[test]
    fn an_app_shows_its_last_three_until_it_is_opened_and_then_every_one() {
        let mut basket = Basket::default();
        let of_the_chat = (1..=5).map(|id| notice(id, "Chat"));

        basket.take(Asked::Heard(Some(Missed {
            count: 6,
            notices: of_the_chat.chain([notice(6, "Mail")]).collect(),
            quiet_suppressed_until: 0,
        })));

        assert_eq!(cards_in(&view_of(&basket)), 4);

        basket.take(Asked::Turn("Chat".to_owned()));

        assert_eq!(cards_in(&view_of(&basket)), 6);
    }

    #[test]
    fn a_right_click_on_what_was_missed_offers_to_copy_clear_and_silence_it() {
        let told = Notice {
            summary: "Two new messages".to_owned(),
            body: "Shall we meet?".to_owned(),
            ..notice(7, "Chat")
        };
        let means = |is_silenced| -> Vec<Message> {
            menu_of(&told, is_silenced)()
                .into_iter()
                .flatten()
                .map(|entry| entry.means)
                .collect()
        };

        assert!(matches!(
            means(false).as_slice(),
            [
                Message::Copy(said),
                Message::Missed(Asked::Clear(ids)),
                Message::Silence(program, true),
                Message::OpenTheSettings("Notifications"),
            ] if said == "Shall we meet?" && *ids == [7] && program == "Chat"
        ));
        assert!(matches!(means(true)[2], Message::Silence(_, false)));
        assert_eq!(menu_of(&notice(1, ""), false)().concat().len(), 2);
    }

    fn holding(notices: Vec<Notice>) -> Basket {
        let mut basket = Basket::default();

        basket.turned(true);
        basket.take(Asked::Heard(Some(Missed {
            count: notices.len(),
            notices,
            quiet_suppressed_until: 0,
        })));
        basket
    }

    fn answers(element: &Element<Message>) -> Vec<Option<(String, String, bool)>> {
        match element {
            Element::Several(_, all) => all.iter().flat_map(answers).collect(),

            Element::Low(_, _, inner) | Element::Gliding(_, inner) | Element::Around(_, inner) => {
                answers(inner)
            }

            Element::News(news) => vec![news.reply.as_ref().map(|reply| {
                (
                    reply.typing.unless_typed.clone(),
                    reply.typing.text.clone(),
                    reply.sent.is_some(),
                )
            })],
            _ => Vec::new(),
        }
    }

    fn view_of(basket: &Basket) -> Element<Message> {
        let now = date(2026, 3, 5).at(12, 0, 0, 0).in_tz("UTC").unwrap();

        basket
            .leaf(
                &Notifications::default(),
                None,
                &now,
                &Dates::default(),
                Element::Spread,
                &Text::default(),
            )
            .view
    }

    #[test]
    fn a_field_to_answer_in_is_there_where_one_is_asked_for_and_keeps_what_was_typed() {
        let asking = Notice {
            reply: Some("Reply to Mira".to_owned()),
            ..notice(1, "Chat")
        };
        let mut basket = holding(vec![asking.clone(), notice(2, "Mail")]);
        let written =
            |text: &str, is_sent| Some(("Reply to Mira".to_owned(), text.to_owned(), is_sent));

        assert_eq!(answers(&view_of(&basket)), [None, None]);

        basket.take(Asked::Unfold(1));

        assert_eq!(answers(&view_of(&basket)), [None, written("", false)]);

        basket.take(Asked::Write(1, "On my way".to_owned()));
        basket.turned(false);
        basket.take(Asked::Heard(Some(Missed {
            count: 2,
            notices: Vec::new(),
            quiet_suppressed_until: 0,
        })));
        basket.turned(true);
        basket.take(Asked::Heard(Some(Missed {
            count: 2,
            notices: vec![asking.clone(), notice(2, "Mail")],
            quiet_suppressed_until: 0,
        })));

        assert_eq!(
            answers(&view_of(&basket)),
            [None, written("On my way", true)]
        );

        basket.take(Asked::Send(1));
        basket.take(Asked::Unfold(1));

        assert_eq!(answers(&view_of(&basket)), [None, written("", false)]);

        basket.take(Asked::Write(1, "Later".to_owned()));
        basket.take(Asked::Heard(Some(Missed {
            count: 1,
            notices: vec![Notice {
                reply: None,
                ..asking
            }],
            quiet_suppressed_until: 0,
        })));

        assert_eq!(answers(&view_of(&basket)), [None]);
        assert!(basket.drafts.is_empty());
    }

    #[test]
    fn what_is_cleared_is_gone_at_once_and_counted_no_more() {
        let mut basket = holding(vec![notice(1, "Chat"), notice(2, "Mail")]);

        basket.take(Asked::Clear(vec![1]));

        assert_eq!(answers(&view_of(&basket)).len(), 1);
        assert_eq!(basket.count, Some(1));
    }

    #[test]
    fn what_is_urgent_lies_first_however_long_ago_it_came() {
        let urgent = Notice {
            is_urgent: true,
            ..notice(1, "Power")
        };
        let basket = holding(vec![
            notice(2, "Chat"),
            urgent,
            notice(3, "Power"),
            notice(4, "Chat"),
        ]);

        let programs: Vec<(&str, Vec<u32>)> = basket
            .by_program()
            .into_iter()
            .map(|(program, kept)| (program, kept.iter().map(|kept| kept.notice.id).collect()))
            .collect();

        assert_eq!(programs, [("Power", vec![1, 3]), ("Chat", vec![4, 2])]);
    }

    fn cards_in(element: &Element<Message>) -> usize {
        match element {
            Element::Several(_, all) => all.iter().map(cards_in).sum(),

            Element::Low(_, _, inner) | Element::Gliding(_, inner) | Element::Around(_, inner) => {
                cards_in(inner)
            }

            Element::News(_) => 1,
            _ => 0,
        }
    }

    #[test]
    fn a_notice_of_today_is_told_by_its_time_alone() {
        let at = |day, hour| date(2026, 3, day).at(hour, 4, 0, 0).in_tz("UTC").unwrap();
        let now = at(5, 12);

        let told = |day, hour| {
            told_when(
                at(day, hour).timestamp().as_second() as u64,
                &now,
                &Dates::default(),
            )
        };

        assert_eq!(told(5, 7), "07:04");
        assert_eq!(told(4, 23), "Yesterday 23:04");
        assert_eq!(told(1, 9), "1 Mar 09:04");
    }

    #[test]
    fn calendar_do_not_disturb_switch_follows_quiet_hours_and_turns_them_off() {
        use vde_toolkit::{Quick, RowEnd};

        fn quiet_row(element: &Element<Message>) -> Option<(bool, String, Message)> {
            match element {
                Element::Several(_, all) => all.iter().find_map(quiet_row),
                Element::Around(_, inner)
                | Element::Low(_, _, inner)
                | Element::Gliding(_, inner) => quiet_row(inner),
                Element::Quick(quick) => match quick.as_ref() {
                    Quick::Row(row) => match &row.end {
                        RowEnd::Switch(is_on, means) => {
                            Some((*is_on, row.about.clone(), means.clone()))
                        }

                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            }
        }

        let basket = holding(Vec::new());
        let now = date(2026, 3, 5).at(23, 0, 0, 0).in_tz("UTC").unwrap();

        let leaf = basket.leaf(
            &Notifications::default(),
            Some("Until 07:00"),
            &now,
            &Dates::default(),
            Element::Spread,
            &Text::default(),
        );

        assert!(matches!(
            quiet_row(&leaf.view),
            Some((true, ref about, Message::Quiet(false))) if about == "Until 07:00"
        ));
    }
}
