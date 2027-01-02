use std::{collections::HashSet, rc::Rc, time::Duration};

use vde_core::Edge;
use vde_toolkit::{
    Act, Caption, Cut, Element, Level, Lift, News, Reply, Typing, Weight,
    widgets::{Entry, Icon, named},
};
use vde_words::common;

use crate::{
    Message, Rested,
    board::Seen,
    notice::{DEFAULT, Notice, REPLY, Urgency},
    words,
};

const BETWEEN_ROWS: f32 = 8.0;

pub enum Card<'a> {
    Alone(&'a Seen),
    Stack(Vec<&'a Seen>),
}

pub struct Draft {
    pub id: u32,
    pub text: String,
    pub is_typed_into: bool,
}

pub struct Looked<'a> {
    pub at_most: usize,
    pub newest_is_first: bool,
    pub opened: Option<&'a str>,
    pub unfolded: &'a HashSet<u32>,
    pub draft: Option<&'a Draft>,
    pub bell: Option<Edge>,
}

impl<'a> Card<'a> {
    pub fn members(&self) -> &[&'a Seen] {
        match self {
            Self::Alone(seen) => std::slice::from_ref(seen),
            Self::Stack(all) => all,
        }
    }

    fn is_urgent(&self) -> bool {
        self.members()
            .iter()
            .any(|seen| seen.notice.urgency == Urgency::Critical)
    }
}

fn can_be_stacked(notice: &Notice) -> bool {
    !notice.program.is_empty() && notice.urgency != Urgency::Critical
}

fn key_of_a_stack(program: &str) -> u64 {
    named(("stack", program))
}

pub fn laid_out(seen: &[Seen]) -> Vec<Card<'_>> {
    let mut cards: Vec<Card<'_>> = Vec::new();

    for one in seen {
        let notice = &one.notice;

        let place = can_be_stacked(notice)
            .then(|| {
                cards.iter().position(|card| {
                    !card.is_urgent() && card.members()[0].notice.program == notice.program
                })
            })
            .flatten();

        let Some(place) = place else {
            cards.push(Card::Alone(one));
            continue;
        };

        let mut all = cards.remove(place).members().to_vec();

        all.push(one);
        cards.push(Card::Stack(all));
    }

    cards
}

pub fn shown(mut cards: Vec<Card<'_>>, at_most: usize) -> (Vec<Card<'_>>, Vec<u32>) {
    let mut places: Vec<usize> = (0..cards.len()).collect();

    places.sort_by_key(|&place| {
        let card = &cards[place];
        let came_first = card.members().iter().map(|seen| seen.age).max();

        (!card.is_urgent(), std::cmp::Reverse(came_first))
    });

    let over = places.split_off(at_most.min(places.len()));
    let waiting = over
        .iter()
        .flat_map(|&place| cards[place].members())
        .map(|seen| seen.notice.id)
        .collect();
    let mut place = 0;

    cards.retain(|_| {
        let is_shown = places.contains(&place);

        place += 1;
        is_shown
    });

    (cards, waiting)
}

pub fn waiting(seen: &[Seen], at_most: usize) -> Vec<u32> {
    shown(laid_out(seen), at_most).1
}

pub fn elements(seen: &[Seen], looked: &Looked<'_>) -> Vec<Element<Message>> {
    let (cards, waiting) = shown(laid_out(seen), looked.at_most);
    let waits = (!waiting.is_empty())
        .then(|| Element::Waiting(named("waiting"), words::more_waiting(waiting.len())));
    let drawn = cards.iter().map(|card| drawn(card, seen, looked));

    let mut all: Vec<Element<Message>> = waits.into_iter().chain(drawn).collect();

    if looked.newest_is_first {
        all.reverse();
    }

    all
}

fn drawn(card: &Card<'_>, seen: &[Seen], looked: &Looked<'_>) -> Element<Message> {
    match card {
        Card::Alone(one) => {
            let news = news_of(one, seen, looked);
            let key = if can_be_stacked(&one.notice) {
                key_of_a_stack(&one.notice.program)
            } else {
                news.key
            };

            Element::News(Box::new(News { key, ..news }))
        }

        Card::Stack(all) => {
            let Some((newest, older)) = all.split_last() else {
                return Element::Spread;
            };
            let program = newest.notice.program.as_str();

            if looked.opened == Some(program) {
                opened(all, seen, looked)
            } else {
                let rested = Rested::Stack(program.to_owned());

                Element::News(Box::new(News {
                    key: key_of_a_stack(program),
                    under: older.len().min(2),
                    more: Some(words::more_from(older.len(), program)),
                    pressed: Some(Message::Open(program.to_owned())),
                    reply: None,
                    hovered: Some(Rc::new(move |is_there| {
                        Message::Rests(rested.clone(), is_there)
                    })),
                    ..news_of(newest, seen, looked)
                }))
            }
        }
    }
}

fn opened(all: &[&Seen], seen: &[Seen], looked: &Looked<'_>) -> Element<Message> {
    let program = all[0].notice.program.clone();
    let ids = all.iter().map(|one| one.notice.id).collect();
    let rested = Rested::Stack(program.clone());

    let header = Element::Caption(Box::new(Caption {
        key: named(("opened", &program)),
        is_a_card: true,
        icon: all.iter().rev().find_map(|one| one.notice.badge.clone()),
        name: program.clone(),
        count: all.len(),
        turn: Some((words::show_less().to_owned(), None, Message::Fold)),
        is_silenced: false,
        cleared: Message::Clear(ids),
        told: words::clear_all_from(&program),
        hovered: Some(Rc::new(move |is_there| {
            Message::Rests(rested.clone(), is_there)
        })),
    }));
    let mut rows: Vec<Element<Message>> = all
        .iter()
        .enumerate()
        .skip(all.len().saturating_sub(looked.at_most))
        .map(|(place, one)| {
            let is_the_newest = place + 1 == all.len();
            let news = news_of(one, seen, looked);
            let rested = Rested::Stack(program.clone());

            Element::News(Box::new(News {
                cut: Cut::Row,
                reply: news.reply.clone().filter(|_| is_the_newest),
                acts: if is_the_newest {
                    news.acts.clone()
                } else {
                    Vec::new()
                },
                art: news.art.clone().filter(|art| !art.is_wide),
                unfolds: None,
                hovered: Some(Rc::new(move |is_there| {
                    Message::Rests(rested.clone(), is_there)
                })),
                ..news
            }))
        })
        .collect();

    if looked.newest_is_first {
        rows.reverse();
    }

    let spaced = rows
        .into_iter()
        .flat_map(|row| [Element::gap(BETWEEN_ROWS), row]);

    Element::stacked(std::iter::once(header).chain(spaced).collect())
}

fn news_of(one: &Seen, seen: &[Seen], looked: &Looked<'_>) -> News<Message> {
    let notice = &one.notice;
    let id = notice.id;
    let is_untitled = notice.summary.is_empty();
    let opens_something = notice.has_a_default_action() || !notice.window_of.is_empty();

    let title = if is_untitled {
        &notice.program
    } else {
        &notice.summary
    };
    let rested = Rested::One(id);

    News {
        from: notice.program.clone(),
        icon: notice.badge.clone(),
        symbol: (notice.urgency == Urgency::Critical).then(|| symbol_of(&notice.icon)),
        is_urgent: notice.urgency == Urgency::Critical,
        age: if notice.share.is_some() {
            String::new()
        } else {
            told_age(one.age)
        },
        body: if notice.share.is_some() {
            notice.body.replace('\n', " · ")
        } else {
            notice.body.clone()
        },
        is_whole: looked.unfolded.contains(&id),
        art: notice.picture.clone(),
        share: notice.share.map(|share| share.part()),
        acts: acts_of(notice),
        reply: reply_of(notice, looked.draft),
        pressed: opens_something.then(|| Message::Choose(id, DEFAULT.to_owned())),
        unfolds: Some(Message::Unfold(id)),
        hovered: Some(Rc::new(move |is_there| {
            Message::Rests(rested.clone(), is_there)
        })),
        menu: Some(menu_of(notice, seen)),
        lift: lift_of(notice, title, looked.bell),
        ..News::of(named(("notice", id)), title.as_str(), Message::Dismiss(id))
    }
}

fn lift_of(notice: &Notice, title: &str, bell: Option<Edge>) -> Option<Lift<Message>> {
    let id = notice.id;
    let toward = bell.filter(|_| !notice.is_passing)?;

    Some(Lift {
        toward,
        told: title.to_owned(),
        said: Rc::new(move |how| Message::Lifted(id, how)),
    })
}

fn acts_of(notice: &Notice) -> Vec<Act<Message>> {
    const MOST_BUTTONS: usize = 4;

    let buttons: Vec<_> = notice
        .actions
        .iter()
        .filter(|action| action.key != DEFAULT && action.key != REPLY)
        .take(MOST_BUTTONS)
        .map(|action| {
            let sign = notice
                .has_action_icons
                .then(|| sign_of(&action.key))
                .flatten();

            (action, sign)
        })
        .collect();
    buttons
        .into_iter()
        .enumerate()
        .map(|(place, (action, sign))| {
            let is_the_icon_alone = sign.is_some_and(is_known_by_its_sign);
            let weight = match sign {
                Some(Icon::Play | Icon::Pause) => Weight::Plain,
                _ if is_the_icon_alone => Weight::Bare,
                _ if place > 0 && notice.share.is_some() => Weight::Bare,
                _ => Weight::Plain,
            };

            Act {
                text: action.name.clone(),
                icon: sign,
                is_the_icon_alone,
                weight,
                means: Message::Choose(notice.id, action.key.clone()),
            }
        })
        .collect()
}

fn sign_of(key: &str) -> Option<Icon> {
    Some(match key {
        "media-skip-backward" => Icon::Previous,
        "media-playback-start" => Icon::Play,
        "media-playback-pause" => Icon::Pause,
        "media-skip-forward" => Icon::Next,
        "document-edit" => Icon::Pencil,
        "document-open" | "folder-open" => Icon::FolderOpen,
        "document-save" => Icon::Save,
        "document-send" => Icon::Upload,
        "edit-copy" => Icon::Copy,
        "edit-delete" | "user-trash" => Icon::Trash,
        _ => return None,
    })
}

const fn is_known_by_its_sign(sign: Icon) -> bool {
    matches!(
        sign,
        Icon::Previous | Icon::Play | Icon::Pause | Icon::Next | Icon::Trash
    )
}

fn reply_of(notice: &Notice, draft: Option<&Draft>) -> Option<Reply<Message>> {
    let id = notice.id;
    let placeholder = notice.reply.clone()?;
    let written = draft.filter(|draft| draft.id == id);
    let text = written.map_or_else(String::new, |draft| draft.text.clone());

    let sent = (!text.trim().is_empty()).then_some(Message::Send(id));

    Some(Reply {
        typing: Typing {
            key: format!("reply {id}"),
            text,
            unless_typed: placeholder,
            icon: None,
            takes_the_keys: false,
            is_wide: true,
            selects: None,
            typed: Rc::new(move |text| Message::Write(id, text)),
            entered: Some(Message::Send(id)),
        },
        sent,
        began: Message::Begin(id),
    })
}

fn menu_of(notice: &Notice, seen: &[Seen]) -> vde_toolkit::Menus<Message> {
    let id = notice.id;
    let program = notice.program.clone();
    let said = [&notice.body, &notice.summary]
        .into_iter()
        .find(|text| !text.is_empty())
        .cloned();
    let of_the_program: Vec<u32> = seen
        .iter()
        .filter(|one| !program.is_empty() && one.notice.program == program)
        .map(|one| one.notice.id)
        .collect();

    Rc::new(move || {
        let entry = |icon, text: String, means| Entry {
            means,
            icon,
            text,
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };
        let all = (of_the_program.len() > 1).then(|| {
            entry(
                Icon::Broom,
                words::clear_all_from(&program),
                Message::Clear(of_the_program.clone()),
            )
        });
        let silence = (!program.is_empty()).then(|| {
            entry(
                Icon::Hushed,
                common::silence(&program),
                Message::Silence(program.clone()),
            )
        });

        let clears = std::iter::once(entry(
            Icon::Close,
            common::clear().to_owned(),
            Message::Dismiss(id),
        ))
        .chain(all)
        .collect();
        let copy = said
            .clone()
            .map(|said| entry(Icon::Copy, common::copy().to_owned(), Message::Copy(said)));
        let settings = entry(
            Icon::Settings,
            common::notification_settings().to_owned(),
            Message::ShowTheSettings,
        );

        vec![
            copy.into_iter().collect(),
            clears,
            silence.into_iter().chain([settings]).collect(),
        ]
    })
}

pub fn level_of(notice: &Notice) -> Level<Message> {
    let icon = match notice.icon.as_str() {
        "audio-volume-muted" => Icon::Silent,
        "audio-volume-low" => Icon::Quiet,
        "audio-volume-high" => Icon::Loud,
        "microphone-sensitivity-muted" => Icon::MicrophoneOff,
        "microphone-sensitivity-high" => Icon::Microphone,
        "display-brightness" => Icon::Sun,
        "camera-photo" => Icon::Camera,
        _ => Icon::Bell,
    };
    let share = notice.share.map_or(0.0, |share| share.part());
    let is_off = matches!(icon, Icon::Silent | Icon::MicrophoneOff);
    let percent = (share * 100.0).round() as u8;
    let is_of_a_silent_microphone = icon == Icon::MicrophoneOff;

    Level {
        key: named(("level", notice.id)),
        icon,
        name: if is_of_a_silent_microphone {
            words::microphone_muted().to_owned()
        } else {
            notice.summary.clone()
        },
        percent: (notice.share.is_some() && !is_of_a_silent_microphone).then_some(percent),
        is_off,
        told: match icon {
            Icon::MicrophoneOff => String::new(),
            Icon::Silent => words::muted().to_owned(),
            Icon::Camera => notice.body.clone(),
            _ => words::level_share(percent),
        },
        stops: notice
            .has_a_default_action()
            .then(|| Message::Choose(notice.id, DEFAULT.to_owned())),
    }
}

fn symbol_of(icon: &str) -> Icon {
    if icon.contains("battery") {
        Icon::BatteryWarning
    } else {
        Icon::Warning
    }
}

pub fn told_age(age: Duration) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;

    let seconds = age.as_secs();

    match seconds {
        ..MINUTE => words::age_now().to_owned(),
        MINUTE..HOUR => words::age_minutes(seconds / MINUTE),
        HOUR..DAY => words::age_hours(seconds / HOUR),
        _ => words::age_days(seconds / DAY),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Card, acts_of, laid_out, shown, told_age};
    use crate::{
        board::Seen,
        notice::{Notice, Urgency},
    };

    fn seen(id: u32, program: &str, age: u64) -> Seen {
        Seen {
            notice: Notice {
                id,
                ..Notice::new(program, "Title", "", &[])
            },
            age: Duration::from_secs(age),
        }
    }

    fn ids(cards: &[Card<'_>]) -> Vec<Vec<u32>> {
        cards
            .iter()
            .map(|card| card.members().iter().map(|seen| seen.notice.id).collect())
            .collect()
    }

    #[test]
    fn several_from_one_program_lie_together_where_the_newest_of_them_is() {
        let mut urgent = seen(4, "Chat", 1);

        urgent.notice.urgency = Urgency::Critical;

        let all = [
            seen(1, "Chat", 30),
            seen(2, "Mail", 20),
            seen(3, "Chat", 10),
            urgent,
            seen(5, "", 0),
            seen(6, "", 0),
        ];

        assert_eq!(
            ids(&laid_out(&all)),
            [vec![2], vec![1, 3], vec![4], vec![5], vec![6]]
        );
    }

    #[test]
    fn past_the_most_the_later_ones_wait_and_an_urgent_one_never_does() {
        let mut urgent = seen(4, "Power", 1);

        urgent.notice.urgency = Urgency::Critical;

        let all = [
            seen(1, "One", 30),
            seen(2, "Two", 20),
            seen(3, "Three", 10),
            urgent,
        ];
        let (cards, waiting) = shown(laid_out(&all), 2);

        assert_eq!(ids(&cards), [vec![1], vec![4]]);
        assert_eq!(waiting, [2, 3]);
    }

    #[test]
    fn the_answers_of_a_notification_weigh_the_same() {
        use vde_toolkit::Weight;

        let asked = ["now", "Update now", "later", "Tonight"].map(str::to_owned);
        let notice = Notice::new("Updates", "Ready", "", &asked);
        let weights: Vec<Weight> = acts_of(&notice).iter().map(|act| act.weight).collect();

        assert_eq!(weights, [Weight::Plain, Weight::Plain]);
    }

    #[test]
    fn an_age_is_told_in_the_largest_whole_unit() {
        for (seconds, told) in [(5, "now"), (200, "3 min"), (7300, "2 h"), (200_000, "2 d")] {
            assert_eq!(told_age(Duration::from_secs(seconds)), told);
        }
    }
}
