use std::{env, path::PathBuf, sync::Arc};

use vde_programs::{Kinds, Openers};
use vde_toolkit::{
    Desk, Parcel, config,
    widgets::{Tab, TabId, Tabs},
};
use vde_work::Orders;

use crate::{
    beside::Beside,
    files::{Files, Message, tab_of},
    finding::Scope,
    seen::Seen,
};

#[derive(Debug)]
pub struct Moved {
    tab: Tab,
    seen: Seen,
    beside: Option<(Beside, Seen)>,
    scope: Scope,
    by: config::Files,
    in_the_settings: config::Files,
    orders: Orders,
    mimes: Arc<Kinds>,
    openers: Arc<Openers>,
}

impl Seen {
    pub(crate) fn glimpse(&self) -> Vec<String> {
        const NAMES: usize = 10;

        (0..NAMES)
            .filter_map(|place| self.listing.entry(place))
            .map(|entry| entry.shown.clone())
            .collect()
    }
}

impl Files {
    pub fn welcoming(parcel: Parcel) -> Self {
        let Some(Moved {
            tab,
            seen,
            beside,
            scope,
            by,
            in_the_settings,
            orders,
            mimes,
            openers,
        }) = parcel.opened()
        else {
            eprintln!("vde-files: what arrived is not a tab of Files");
            return Self::new(env::home_dir().unwrap_or_else(|| PathBuf::from("/")));
        };

        let mut files = Self::new(seen.path().to_path_buf());

        files.seen = [(tab.id, seen)].into();
        files.sets_beside(tab.id, beside);
        files.tabs = Tabs::with(tab);
        files.scope = scope;
        files.by = by;
        files.in_the_settings = in_the_settings;
        files.orders = orders;
        files.mimes = mimes;
        files.openers = openers;
        files
    }

    fn sets_beside(&mut self, tab: TabId, beside: Option<(Beside, Seen)>) {
        if let Some((beside, seen)) = beside {
            self.seen.insert(beside.side, seen);
            self.beside.insert(tab, beside);
        }
    }

    pub(crate) fn may_move(&self, tab: TabId) -> bool {
        self.chooser.is_none()
            && self.seen.contains_key(&tab)
            && (self.tabs.open().len() > 1 || !self.doing.is_at_work())
    }

    pub(crate) fn gives_away(&mut self, tab: TabId) -> Option<Moved> {
        if !self.may_move(tab) {
            return None;
        }

        let leaving = self.tabs.tab(tab)?.clone();

        if self.tabs.open().len() == 1 {
            let path = self.shown().path().to_path_buf();
            let stays = self.tabs.open_beside_the_focused(tab_of(&path));

            self.seen.insert(stays, Seen::at(path));
        }

        let seen = self.seen.remove(&tab)?;
        let beside = self.beside.remove(&tab).and_then(|beside| {
            let seen = self.seen.remove(&beside.side)?;

            Some((beside, seen))
        });

        self.tabs.close(tab);
        self.watch_what_is_shown();

        Some(Moved {
            tab: leaving,
            seen,
            beside,
            scope: self.scope,
            by: self.by.clone(),
            in_the_settings: self.in_the_settings.clone(),
            orders: self.orders.clone(),
            mimes: Arc::clone(&self.mimes),
            openers: Arc::clone(&self.openers),
        })
    }

    pub(crate) fn takes_in(&mut self, moved: Moved, place: usize, desk: &mut Desk<Message>) {
        let Moved {
            tab,
            seen,
            beside,
            scope,
            ..
        } = moved;
        let id = tab.id;

        self.own.step_back();
        self.typed = None;

        if seen.sought.is_some() {
            self.scope = scope;
        }

        self.tabs.insert(tab, place);
        self.tabs.focus(id);
        self.seen.insert(id, seen);
        self.sets_beside(id, beside);

        for side in self.sides() {
            self.read_anew(side, desk);
        }

        self.watch_what_is_shown();
        self.plugged.measure(desk);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{env, fs, path::PathBuf, process, time::Duration};

    use vde_toolkit::{App, Desk, Parcel, Pick};
    use vde_work::{Choosing, Orders};

    use crate::{
        beside::Siding,
        files::{Files, Message},
        seen::Step,
    };

    const PATIENCE: Duration = Duration::from_secs(10);

    pub(crate) struct Scratch(pub PathBuf);

    pub(crate) struct Window {
        pub files: Files,
        pub desk: Desk<Message>,
    }

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-files-moving-{name}-{}", process::id()));

            fs::create_dir_all(folder.join("inner")).unwrap();
            fs::write(folder.join("a"), "a").unwrap();
            fs::write(folder.join("b"), "b").unwrap();
            fs::write(folder.join("inner/needle"), "n").unwrap();
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Window {
        fn showing(files: Files) -> Self {
            let mut window = Self {
                files,
                desk: Desk::default(),
            };

            window.say(Message::Begun(Orders::default()));
            window.waits();
            window
        }

        pub(crate) fn at(path: PathBuf) -> Self {
            Self::showing(Files::new(path))
        }

        pub(crate) fn say(&mut self, message: Message) {
            self.files.update(message, &mut self.desk);
        }

        pub(crate) fn waits(&mut self) {
            while self.files.seen.values().any(|seen| {
                seen.asked.is_some() || seen.search.as_ref().is_some_and(|search| search.is_going)
            }) {
                let message = self.desk.next_posted(PATIENCE).expect("an answer");

                self.say(message);
            }
        }

        pub(crate) fn goes(&mut self, message: Message) {
            self.say(message);
            self.waits();
        }

        pub(crate) fn names(&self) -> Vec<String> {
            let listing = &self.files.shown().listing;

            (0..listing.order.len())
                .filter_map(|place| listing.entry(place))
                .map(|entry| entry.shown.clone())
                .collect()
        }
    }

    #[test]
    fn a_tab_that_joins_another_window_keeps_its_folder_history_and_selection() {
        let scratch = Scratch::new("join");
        let mut one = Window::at(scratch.0.clone());
        let mut two = Window::at(PathBuf::from("/"));

        one.goes(Message::Go(scratch.0.join("inner")));
        one.goes(Message::Step(Step::Back));
        one.goes(Message::NewTab);
        one.say(Message::Picked(Pick::Only(2)));

        let moving = one.files.tabs.focused().id;
        let chosen = one.files.shown().listing.chosen_paths();
        let moved = one.files.gives_away(moving).expect("the tab may move");

        two.files.takes_in(moved, 0, &mut two.desk);
        two.waits();

        assert_eq!(one.files.tabs.open().len(), 1);
        assert_eq!(one.files.seen.len(), 1);
        assert_eq!(two.files.tabs.focused().id, moving);
        assert_eq!(two.files.tabs.open().len(), 2);
        assert_eq!(two.files.shown().path(), scratch.0);
        assert_eq!(two.files.shown().listing.chosen_paths(), chosen);
    }

    #[test]
    fn a_tab_in_a_window_of_its_own_goes_back_and_forward_as_before() {
        let scratch = Scratch::new("own");
        let mut one = Window::at(scratch.0.clone());

        one.goes(Message::Go(scratch.0.join("inner")));
        one.goes(Message::Step(Step::Back));
        one.say(Message::Picked(Pick::Only(1)));

        let chosen = one.files.shown().listing.chosen_paths();
        let moved = one.files.gives_away(one.files.tabs.focused().id).unwrap();
        let mut two = Window::showing(Files::welcoming(Parcel::of(moved)));

        assert_eq!(two.files.shown().path(), scratch.0);
        assert_eq!(two.files.shown().listing.chosen_paths(), chosen);

        two.goes(Message::Step(Step::Forward));

        assert_eq!(two.files.shown().path(), scratch.0.join("inner"));
    }

    #[test]
    fn a_folder_still_being_read_is_read_by_the_window_the_tab_went_to() {
        let scratch = Scratch::new("reading");
        let mut one = Window::at(PathBuf::from("/"));

        one.say(Message::Go(scratch.0.clone()));

        let moved = one.files.gives_away(one.files.tabs.focused().id).unwrap();
        let two = Window::showing(Files::welcoming(Parcel::of(moved)));

        assert_eq!(two.files.shown().path(), scratch.0);
        assert_eq!(two.names(), ["inner", "a", "b"]);
    }

    #[test]
    fn a_search_that_is_still_going_is_finished_in_the_window_the_tab_went_to() {
        let scratch = Scratch::new("search");
        let mut one = Window::at(scratch.0.clone());

        one.say(Message::Seek("needle".to_owned()));

        let moved = one.files.gives_away(one.files.tabs.focused().id).unwrap();
        let two = Window::showing(Files::welcoming(Parcel::of(moved)));

        assert_eq!(two.files.shown().sought.as_deref(), Some("needle"));
        assert_eq!(two.names(), ["needle"]);
    }

    #[test]
    fn the_picture_of_a_tab_shows_the_first_names_in_its_folder() {
        let scratch = Scratch::new("glimpse");
        let one = Window::at(scratch.0.clone());

        assert_eq!(
            one.files.glimpse_of(one.files.tabs.focused().id),
            ["inner", "a", "b"]
        );
    }

    #[test]
    fn a_window_that_chooses_a_file_gives_no_tab_away() {
        let browsing = Files::new(PathBuf::from("/"));
        let choosing = Files::choosing(Choosing::default());

        assert!(browsing.can_give_away(browsing.tabs.focused().id));
        assert!(!choosing.can_give_away(choosing.tabs.focused().id));
    }

    #[test]
    fn a_tab_that_joins_another_window_takes_the_folder_beside_with_it() {
        let scratch = Scratch::new("both");
        let mut one = Window::at(scratch.0.clone());
        let mut two = Window::at(PathBuf::from("/"));

        one.goes(Message::Side(Siding::Open(scratch.0.join("inner"))));

        let moved = one.files.gives_away(one.files.tabs.focused().id).unwrap();

        two.files.takes_in(moved, 0, &mut two.desk);
        two.waits();

        assert_eq!(one.files.sides().len(), 1);
        assert_eq!(two.files.shown().path(), scratch.0.join("inner"));

        two.say(Message::Side(Siding::TurnToTheOther));

        assert_eq!(two.files.shown().path(), scratch.0);
    }
}
