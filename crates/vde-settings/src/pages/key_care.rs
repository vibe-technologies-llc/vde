use std::rc::Rc;

use vde_core::Secret;
use vde_status::{
    AboutAKey, CareFault, CareOrder, Caring, KeptOnAKey, KeyCare, KeyPrint, KeySample, Keyholes,
    Passkey,
};
use vde_toolkit::{
    Button, Desk, Element, Post, SecretTyping, Setting, Tone, in_a_card,
    widgets::{Icon, Question},
};
use vde_words::common;

use crate::{
    Message,
    pages::security_keys,
    sheet::{Row, Sheet},
    words,
};

#[derive(Clone, Debug)]
pub enum Asked {
    Deeper(bool),
    Told(u32, Caring),
    TypePin(Secret),
    TypeNewPin(Secret),
    TypeItAgain(Secret),
    Open,
    ChangesThePin(bool),
    SavePin,
    WantsToForget(Passkey),
    Forget(Vec<u8>),
    AddAFinger,
    ForgetAFinger(Vec<u8>),
    WantsToEmpty,
    Empty,
    CallOff,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stands {
    #[default]
    PlugOneIn,
    OnlyOne,
    TooOld,
    There,
    PlugItInAgain,
    AwaitsTheLastTouch,
}

#[derive(Clone, Copy, Debug)]
struct Taking {
    sample: Option<KeySample>,
    done: u32,
    of: u32,
}

#[derive(Default)]
pub struct Care {
    keyholes: Option<Keyholes>,
    open: Option<KeyCare>,
    round: u32,
    stands: Stands,
    about: Option<AboutAKey>,
    kept: Option<KeptOnAKey>,
    taking: Option<Taking>,
    pin: Secret,
    new_pin: Secret,
    again: Secret,
    is_refused: bool,
    is_changing_the_pin: bool,
    is_working: bool,
    done: Option<&'static str>,
    failed: Option<String>,
    worthless: Vec<Vec<u8>>,
}

impl Care {
    pub fn of_the_machine() -> Self {
        Self::through(Keyholes::of_the_machine())
    }

    pub fn through(keyholes: Keyholes) -> Self {
        Self {
            keyholes: Some(keyholes),
            ..Self::default()
        }
    }

    pub const fn is_deeper(&self) -> bool {
        self.open.is_some()
    }

    pub fn depth(&self) -> Option<&'static str> {
        self.is_deeper().then_some("security key")
    }

    pub fn goes_back(&self) -> Option<Message> {
        if self.is_changing_the_pin {
            return Some(Asked::ChangesThePin(false).into());
        }

        self.is_deeper().then(|| Asked::Deeper(false).into())
    }

    pub fn leave(&mut self) {
        *self = Self {
            keyholes: self.keyholes.take(),
            round: self.round.wrapping_add(1),
            ..Self::default()
        };
    }

    pub fn take(&mut self, asked: Asked, kept: Vec<Vec<u8>>, desk: &mut Desk<Message>) {
        match asked {
            Asked::Deeper(false) => self.leave(),
            Asked::Deeper(true) => self.opens(kept, desk.post()),
            Asked::Told(round, told) if round == self.round => self.hear(told),
            Asked::Told(..) => {}
            Asked::TypePin(pin) => self.pin = pin,
            Asked::TypeNewPin(pin) => self.new_pin = pin,
            Asked::TypeItAgain(pin) => self.again = pin,

            Asked::Open => {
                if !self.pin.is_empty() {
                    let pin = std::mem::take(&mut self.pin);

                    self.asks(CareOrder::Open(pin));
                }
            }

            Asked::ChangesThePin(is_so) => {
                self.is_changing_the_pin = is_so;
                self.forgets_what_was_typed();
                self.failed = None;
                self.done = None;
                self.is_refused = false;
            }

            Asked::SavePin => self.saves_the_pin(),
            Asked::WantsToForget(passkey) => desk.ask(removal(&passkey)),
            Asked::Forget(credential) => self.asks(CareOrder::Forget(credential)),

            Asked::AddAFinger => {
                let many = self.kept.as_ref().map_or(0, |kept| kept.prints.len());

                self.asks(CareOrder::AddAFinger(words::care_finger_number(many + 1)));
            }

            Asked::ForgetAFinger(id) => self.asks(CareOrder::ForgetAFinger(id)),
            Asked::WantsToEmpty => desk.ask(emptying()),
            Asked::Empty => self.asks(CareOrder::Empty),

            Asked::CallOff => {
                if let Some(open) = &self.open {
                    open.is_to(CareOrder::CallOff);
                }
            }
        }
    }

    fn opens(&mut self, kept: Vec<Vec<u8>>, post: Post<Message>) {
        self.leave();

        let round = self.round;

        self.open = self.keyholes.as_ref().and_then(|keyholes| {
            keyholes.cared_for(kept, move |told| {
                post.send(Asked::Told(round, told).into());
            })
        });
    }

    fn asks(&mut self, order: CareOrder) {
        if self.is_working {
            return;
        }

        if let Some(open) = &self.open {
            self.is_working = true;
            self.failed = None;
            self.done = None;
            self.is_refused = false;
            open.is_to(order);
        }
    }

    fn may_save_the_pin(&self) -> bool {
        const MOST_BYTES: usize = 63;

        let shortest = self.about.as_ref().map_or(4, |about| about.shortest_pin);
        let has_a_pin = self.about.as_ref().is_some_and(|about| about.has_a_pin);
        let new = self.new_pin.reveal();

        new.chars().count() >= usize::from(shortest)
            && new.len() <= MOST_BYTES
            && new == self.again.reveal()
            && !(has_a_pin && self.pin.is_empty())
            && !self.is_working
    }

    fn saves_the_pin(&mut self) {
        if !self.may_save_the_pin() {
            return;
        }

        let has_a_pin = self.about.as_ref().is_some_and(|about| about.has_a_pin);
        let (former, pin) = (
            std::mem::take(&mut self.pin),
            std::mem::take(&mut self.new_pin),
        );

        self.again.clear();
        self.asks(if has_a_pin {
            CareOrder::ChangePin { former, pin }
        } else {
            CareOrder::SetPin(pin)
        });
    }

    fn forgets_what_was_typed(&mut self) {
        self.pin.clear();
        self.new_pin.clear();
        self.again.clear();
    }

    fn hear(&mut self, told: Caring) {
        match told {
            Caring::PlugOneIn => self.holds_nothing(Stands::PlugOneIn),
            Caring::OnlyOne => self.holds_nothing(Stands::OnlyOne),
            Caring::TooOld => self.holds_nothing(Stands::TooOld),
            Caring::PlugItInAgain => self.holds_nothing(Stands::PlugItInAgain),
            Caring::AwaitsTheLastTouch => self.holds_nothing(Stands::AwaitsTheLastTouch),

            Caring::Found(about) => {
                self.stands = Stands::There;
                self.is_working = false;
                self.taking = None;
                self.about = Some(about);
            }

            Caring::Refused { left } => {
                self.is_working = false;
                self.kept = self.kept.take().filter(|_| self.is_changing_the_pin);
                self.is_refused = true;
                self.failed = Some(left.map_or_else(
                    || words::care_pin_wrong().to_owned(),
                    words::keys_pin_wrong_left,
                ));
            }

            Caring::Opened(kept) => {
                self.is_working = false;
                self.taking = None;
                self.kept = Some(kept);
            }

            Caring::PinIsSet => {
                self.is_changing_the_pin = false;
                self.forgets_what_was_typed();
                self.done = Some(words::care_pin_is_set());

                if let Some(about) = &mut self.about {
                    about.has_a_pin = true;
                }
            }

            Caring::AwaitsAFinger { sample, done, of } => {
                self.taking = Some(Taking { sample, done, of });
            }

            Caring::Emptied { held } => {
                self.is_working = false;
                self.kept = None;
                self.worthless = held;
                self.done = Some(words::care_is_emptied());
            }

            Caring::Failed(fault) => {
                self.is_working = false;
                self.taking = None;
                self.failed = Some(told_of(fault)().to_owned());
            }
        }
    }

    fn why_it_was_refused(&self) -> Option<Element<Message>> {
        self.failed
            .as_ref()
            .filter(|_| self.is_refused)
            .map(|why| Element::prose(why.clone(), Tone::Danger))
    }

    fn holds_nothing(&mut self, stands: Stands) {
        let is_being_emptied = matches!(stands, Stands::PlugItInAgain | Stands::AwaitsTheLastTouch);

        self.stands = stands;
        self.about = None;
        self.kept = None;
        self.taking = None;
        self.is_changing_the_pin = false;
        self.is_working = is_being_emptied;
        self.forgets_what_was_typed();

        if is_being_emptied {
            self.worthless.clear();
        }
    }
}

impl From<Asked> for Message {
    fn from(asked: Asked) -> Self {
        Self::KeyCare(asked)
    }
}

pub fn head() -> Element<Message> {
    in_a_card::back_head(
        Asked::Deeper(false).into(),
        words::network_back(),
        words::care_title(),
        None,
    )
}

pub fn fill(sheet: &mut Sheet, care: &Care) {
    if let Some(failed) = care.failed.as_ref().filter(|_| !care.is_refused) {
        sheet.free("", Element::prose(failed.clone(), Tone::Danger));
    } else if let Some(done) = care.done {
        sheet.free("", Element::prose(done, Tone::Plain));
    }

    if !care.worthless.is_empty() {
        sheet.group(
            "",
            care.worthless.iter().map(|key| worthless(key)).collect(),
        );
    }

    let Some(about) = &care.about else {
        sheet.group("", vec![without_a_key(care.stands)]);
        return;
    };

    sheet.group(&about.name, pin(care, about));

    if let Some(kept) = &care.kept {
        if about.keeps_passkeys {
            sheet.group(words::care_passkeys(), passkeys(kept));
        }

        if about.reads_fingers {
            sheet.group(words::fingers_group(), prints(care, &kept.prints));
        }
    }

    sheet.group(
        words::care_reset_group(),
        vec![row(
            words::care_reset(),
            words::care_reset_about(),
            press(words::care_reset_button(), Asked::WantsToEmpty),
        )],
    );
}

fn without_a_key(stands: Stands) -> Row {
    let (name, about) = match stands {
        Stands::PlugOneIn | Stands::There => (words::keys_plug_one_in(), ""),
        Stands::OnlyOne => (words::care_only_one(), ""),
        Stands::TooOld => (words::keys_too_old(), ""),
        Stands::PlugItInAgain => (words::care_plug_in_again(), words::care_reset_follows()),
        Stands::AwaitsTheLastTouch => (words::care_last_touch(), words::care_last_touch_about()),
    };

    if matches!(stands, Stands::PlugItInAgain | Stands::AwaitsTheLastTouch) {
        row(name, about, press(common::cancel(), Asked::CallOff))
    } else {
        Row::of(name, about, Element::toned(name, Tone::Faint))
    }
}

fn worthless(credential: &[u8]) -> Row {
    row(
        words::care_worthless(),
        words::care_worthless_about(),
        Setting::Press {
            text: words::keys_remove().to_owned(),
            means: Some(Message::SecurityKeys(security_keys::Asked::Remove(
                credential.to_vec(),
            ))),
        },
    )
}

fn pin(care: &Care, about: &AboutAKey) -> Vec<Row> {
    let name = words::care_pin();

    if care.is_changing_the_pin {
        return vec![new_pin(care, about)];
    }

    if !about.has_a_pin {
        return vec![row(
            name,
            words::care_no_pin(),
            press(words::care_set_pin(), Asked::ChangesThePin(true)),
        )];
    }

    let change = row(
        name,
        words::care_has_a_pin(),
        press(words::care_change_pin(), Asked::ChangesThePin(true)),
    );

    if care.kept.is_some() {
        return vec![change];
    }

    let (name, about) = (words::care_manage(), words::care_manage_about());
    let open = Setting::Press {
        text: words::care_continue().to_owned(),
        means: (!care.pin.is_empty() && !care.is_working).then(|| Asked::Open.into()),
    };

    let asks = Element::column(
        [
            Element::setting(name, about, open, None),
            secret(
                "pin of the security key",
                (&care.pin, words::keys_pin()),
                true,
                (Asked::TypePin, Asked::Open),
            ),
        ]
        .into_iter()
        .chain(care.why_it_was_refused())
        .collect(),
    );

    vec![Row::of(name, about, asks), change]
}

fn new_pin(care: &Care, about: &AboutAKey) -> Row {
    let name = if about.has_a_pin {
        words::care_change_pin()
    } else {
        words::care_set_pin()
    };
    let told = words::care_pin_rules(about.shortest_pin);
    let cancel = press(common::cancel(), Asked::ChangesThePin(false));
    let save = Element::Button(Button {
        text: common::save().to_owned(),
        icon: None,
        is_main: true,
        means: care.may_save_the_pin().then(|| Asked::SavePin.into()),
    });
    let former = about.has_a_pin.then(|| {
        secret(
            "former pin of the security key",
            (&care.pin, words::care_former_pin()),
            true,
            (Asked::TypePin, Asked::SavePin),
        )
    });
    let is_another =
        !care.again.is_empty() && !care.new_pin.reveal().starts_with(care.again.reveal());

    let parts = [Element::setting(name, &told, cancel, None)]
        .into_iter()
        .chain(former)
        .chain([
            secret(
                "new pin of the security key",
                (&care.new_pin, words::care_new_pin()),
                !about.has_a_pin,
                (Asked::TypeNewPin, Asked::SavePin),
            ),
            secret(
                "new pin of the security key again",
                (&care.again, words::care_pin_again()),
                false,
                (Asked::TypeItAgain, Asked::SavePin),
            ),
        ])
        .chain(is_another.then(|| Element::prose(words::care_pins_differ(), Tone::Danger)))
        .chain(care.why_it_was_refused())
        .chain([Element::row(vec![Element::Spread, save])])
        .collect();

    Row::of(name, &told, Element::column(parts))
}

fn passkeys(kept: &KeptOnAKey) -> Vec<Row> {
    let more = kept.room.map(|room| {
        let told = words::care_room(room.left);

        Row::of(&told, "", Element::toned(told.clone(), Tone::Faint))
    });
    let none = kept.passkeys.is_empty().then(|| {
        let told = words::care_no_passkeys();

        Row::of(told, "", Element::toned(told, Tone::Faint))
    });

    kept.passkeys
        .iter()
        .map(|passkey| {
            row(
                &passkey.site,
                &passkey.account,
                press(words::keys_remove(), Asked::WantsToForget(passkey.clone())),
            )
        })
        .chain(none)
        .chain(more)
        .collect()
}

fn prints(care: &Care, prints: &[KeyPrint]) -> Vec<Row> {
    let known = prints.iter().map(|print| {
        let name = if print.name.is_empty() {
            words::fingers_group()
        } else {
            &print.name
        };

        row(
            name,
            "",
            press(
                words::fingers_remove(),
                Asked::ForgetAFinger(print.id.clone()),
            ),
        )
    });
    let more = care.taking.map_or_else(
        || {
            row(
                words::fingers_add(),
                "",
                press(words::care_add_a_finger(), Asked::AddAFinger),
            )
        },
        being_taken,
    );

    known.chain([more]).collect()
}

fn being_taken(taking: Taking) -> Row {
    let name = words::fingers_add();
    let about = match taking.sample {
        None | Some(KeySample::Good | KeySample::NobodyThere) => words::care_touch_repeatedly(),
        Some(KeySample::TooFast | KeySample::TooShort) => words::care_finger_too_fast(),
        Some(KeySample::NotCentred) => words::fingers_not_centred(),
        Some(KeySample::Unread) => words::fingers_not_read(),
        Some(KeySample::KnownAlready) => words::care_finger_known(),
    };
    let share = if taking.of == 0 {
        0.0
    } else {
        taking.done as f32 / taking.of as f32
    };

    let element = Element::column(vec![
        Element::setting(name, about, press(common::cancel(), Asked::CallOff), None),
        Element::Progress(share),
    ]);

    Row::of(name, about, element)
}

fn secret(
    key: &str,
    (text, unless_typed): (&Secret, &str),
    takes_the_keys: bool,
    (typed, entered): (fn(Secret) -> Asked, Asked),
) -> Element<Message> {
    Element::Secret(SecretTyping {
        key: key.to_owned(),
        text: text.clone(),
        unless_typed: unless_typed.to_owned(),
        icon: Some(Icon::Lock),
        takes_the_keys,
        is_wide: true,
        is_hidden: true,
        typed: Rc::new(move |text| typed(text).into()),
        entered: Some(entered.into()),
    })
}

fn press(text: &str, means: Asked) -> Setting<Message> {
    Setting::Press {
        text: text.to_owned(),
        means: Some(means.into()),
    }
}

fn row(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(name, about, Element::setting(name, about, control, None))
}

fn removal(passkey: &Passkey) -> Question<Message> {
    Question::new(
        words::care_forget_title(&passkey.site),
        words::care_forget_about(&passkey.account),
        words::keys_remove(),
        Asked::Forget(passkey.credential.clone()).into(),
    )
    .or(common::cancel())
    .deletes()
}

fn emptying() -> Question<Message> {
    Question::new(
        words::care_reset_title().to_owned(),
        words::care_reset_means().to_owned(),
        words::care_reset_button(),
        Asked::Empty.into(),
    )
    .or(common::cancel())
    .deletes()
}

const fn told_of(fault: CareFault) -> fn() -> &'static str {
    match fault {
        CareFault::PinTooShort => words::care_pin_too_short,
        CareFault::PinNotGoodEnough => words::care_pin_not_taken,
        CareFault::PinBlocked => words::care_pin_blocked,
        CareFault::BlockedUntilReplugged => words::keys_plug_in_again,
        CareFault::NotTouched => words::keys_not_touched,
        CareFault::AnotherKey => words::care_another_key,
        CareFault::FingerKnownAlready => words::care_finger_known,
        CareFault::NoRoomForFingers => words::care_no_room_for_fingers,
        CareFault::ResetTooLate => words::care_reset_too_late,
        CareFault::Unplugged => words::keys_unplugged,
        CareFault::Failed => words::care_failed,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vde_config::Settings;
    use vde_core::Secret;
    use vde_status::{KeyRack, SoftKey, SoftKeyMake};
    use vde_toolkit::Desk;

    use super::{Asked, Care, Stands, fill};
    use crate::{
        Message,
        sheet::{Body, Sheet},
        words,
    };

    const SOON: Duration = Duration::from_secs(20);

    struct Page {
        care: Care,
        desk: Desk<Message>,
        rack: KeyRack,
        soft: SoftKey,
    }

    impl Page {
        fn of(make: SoftKeyMake) -> Self {
            let rack = KeyRack::default();
            let soft = SoftKey::new(make);

            rack.plugs_in("Soft Key", &soft);

            let mut page = Self {
                care: Care::through(rack.keyholes()),
                desk: Desk::default(),
                rack,
                soft,
            };

            page.takes(Asked::Deeper(true));
            page.goes_on_until(|care| care.about.is_some());
            page
        }

        fn takes(&mut self, asked: Asked) {
            self.care.take(asked, Vec::new(), &mut self.desk);
        }

        fn goes_on_until(&mut self, is_there: impl Fn(&Care) -> bool) {
            while !is_there(&self.care) {
                match self.desk.next_posted(SOON).expect("something to be told") {
                    Message::KeyCare(asked) => self.takes(asked),
                    _ => panic!("told something else"),
                }
            }
        }

        fn is_opened_with(&mut self, pin: &str) {
            self.takes(Asked::TypePin(Secret::of(pin)));
            self.takes(Asked::Open);
            self.goes_on_until(|care| !care.is_working);
        }

        fn names(&self) -> Vec<String> {
            let mut sheet = Sheet::of(&Settings::default());

            fill(&mut sheet, &self.care);
            sheet
                .groups
                .into_iter()
                .flat_map(|group| match group.body {
                    Body::Rows(rows) => rows,
                    Body::Free(_) => Vec::new(),
                })
                .map(|row| row.name)
                .collect()
        }
    }

    fn with_a_pin() -> SoftKeyMake {
        SoftKeyMake {
            pin: Some("2468"),
            keeps_passkeys: true,
            has_a_reader: true,
            ..SoftKeyMake::default()
        }
    }

    #[test]
    fn passkeys_are_listed_only_once_the_pin_was_right_and_removed_only_after_a_question() {
        let mut page = Page::of(with_a_pin());

        page.soft.keeps("example.org", "ada");
        page.soft.keeps("example.net", "ada");

        assert!(!page.names().contains(&"example.org".to_owned()));

        page.is_opened_with("0000");

        assert!(page.care.kept.is_none() && page.care.is_refused);
        assert_eq!(
            page.care.failed.as_deref(),
            Some(words::keys_pin_wrong_left(7_u8).as_str())
        );

        page.is_opened_with("2468");

        assert!(page.names().contains(&"example.org".to_owned()));

        let passkey = page.care.kept.as_ref().unwrap().passkeys[0].clone();

        page.takes(Asked::WantsToForget(passkey.clone()));

        assert_eq!(page.soft.accounts().len(), 2);

        page.takes(Asked::Forget(passkey.credential));
        page.goes_on_until(|care| !care.is_working);

        assert_eq!(page.soft.accounts().len(), 1);
        assert!(!page.names().contains(&passkey.site));
    }

    #[test]
    fn a_pin_is_saved_only_when_it_is_long_enough_and_typed_the_same_twice() {
        let mut page = Page::of(SoftKeyMake {
            pin: None,
            ..with_a_pin()
        });

        page.takes(Asked::ChangesThePin(true));

        for (new, again, may_save) in [
            ("", "", false),
            ("123", "123", false),
            ("1357", "1358", false),
            ("1357", "1357", true),
        ] {
            page.takes(Asked::TypeNewPin(Secret::of(new)));
            page.takes(Asked::TypeItAgain(Secret::of(again)));

            assert_eq!(page.care.may_save_the_pin(), may_save, "{new} {again}");
        }

        page.takes(Asked::SavePin);

        assert!(page.care.new_pin.is_empty() && page.care.again.is_empty());

        page.goes_on_until(|care| care.kept.is_some());

        assert!(page.soft.is_opened_by("1357"));
        assert_eq!(page.care.done, Some(words::care_pin_is_set()));

        page.takes(Asked::ChangesThePin(true));
        page.takes(Asked::TypeNewPin(Secret::of("8642")));
        page.takes(Asked::TypeItAgain(Secret::of("8642")));

        assert!(!page.care.may_save_the_pin());

        page.takes(Asked::TypePin(Secret::of("1357")));
        page.takes(Asked::SavePin);
        page.goes_on_until(|care| !care.is_working);

        assert!(page.soft.is_opened_by("8642"));
    }

    #[test]
    fn a_finger_is_added_and_removed() {
        let mut page = Page::of(with_a_pin());

        page.is_opened_with("2468");
        page.soft.is_touched_whenever_asked();
        page.takes(Asked::AddAFinger);
        page.goes_on_until(|care| !care.is_working);

        let prints = page.care.kept.as_ref().unwrap().prints.clone();

        assert_eq!(prints.len(), 1);
        assert_eq!(prints[0].name, words::care_finger_number(1_usize));

        page.takes(Asked::ForgetAFinger(prints[0].id.clone()));
        page.goes_on_until(|care| !care.is_working);

        assert!(page.soft.names_of_prints().is_empty());
    }

    #[test]
    fn a_key_is_emptied_only_after_a_question_and_once_it_was_plugged_in_again_and_touched() {
        let mut page = Page::of(with_a_pin());

        page.soft.keeps("example.org", "ada");
        page.takes(Asked::WantsToEmpty);

        assert_eq!(page.care.stands, Stands::There);
        assert!(!page.care.is_working);

        page.takes(Asked::Empty);
        page.goes_on_until(|care| care.stands == Stands::PlugItInAgain);

        assert_eq!(page.soft.accounts().len(), 1);

        page.rack.pulls_out("Soft Key");
        page.rack.is_looked_at_once_more();
        page.soft.is_touched_whenever_asked();
        page.rack.plugs_in("Soft Key", &page.soft);
        page.goes_on_until(|care| care.done == Some(words::care_is_emptied()));

        assert!(page.soft.accounts().is_empty());
        assert!(!page.soft.is_opened_by("2468"));
    }

    #[test]
    fn leaving_the_page_forgets_what_was_typed_and_lets_go_of_the_key() {
        let mut page = Page::of(with_a_pin());

        page.takes(Asked::TypePin(Secret::of("2468")));
        page.care.leave();

        assert!(page.care.pin.is_empty() && !page.care.is_deeper());
        assert!(page.care.goes_back().is_none());
    }
}
