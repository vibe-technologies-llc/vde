use vde_programs::{Entry, Group};
use vde_toolkit::{
    Element, Item, Leaf, Tone, Typing,
    sheet::{field, heading},
    widgets::Icon,
};

use crate::{Message, faces::Faces, words};

const GROUPS: [Group; 10] = [
    Group::Internet,
    Group::Office,
    Group::Pictures,
    Group::Media,
    Group::Games,
    Group::Building,
    Group::Learning,
    Group::Tools,
    Group::System,
    Group::Other,
];

#[derive(Clone)]
pub struct Pickable<'a> {
    pub app: &'a Entry,
    pub means: Message,
}

pub fn leaf(
    faces: &Faces,
    apps: Vec<Pickable<'_>>,
    instead: Option<(String, Message)>,
    sought: &str,
) -> Leaf<Message> {
    const WIDE: f32 = 300.0;
    const TALLEST: f32 = 440.0;

    let sought = sought.trim().to_lowercase();
    let found = found(apps, &sought);

    let entered = found
        .first()
        .map(|first| first.means.clone())
        .or_else(|| instead.as_ref().map(|(_, means)| means.clone()))
        .filter(|_| !sought.is_empty());

    let search = Element::Typing(Typing {
        icon: Some(Icon::Search),
        takes_the_keys: true,
        entered,
        ..field(
            "sought in the leaf",
            &sought,
            words::app_list_search(),
            Message::SeekInTheLeaf,
        )
    });

    let mut rows: Vec<Element<Message>> = if sought.is_empty() {
        in_groups(faces, &found)
    } else {
        found.iter().map(|one| row(faces, one)).collect()
    };

    rows.extend(instead.map(|(text, means)| item(None, Some(Icon::Terminal), text, means)));

    if rows.is_empty() {
        rows.push(Element::around(
            8.0,
            8.0,
            Element::toned(words::app_list_nothing_found(), Tone::Faint),
        ));
    }

    Leaf {
        view: Element::column(vec![
            search,
            Element::scrolled("options", Element::stacked(rows)),
        ]),
        wide: WIDE,
        tallest: TALLEST,
    }
}

fn found<'a>(mut apps: Vec<Pickable<'a>>, sought: &str) -> Vec<Pickable<'a>> {
    let rank = |one: &Pickable<'_>| {
        let name = one.app.name.to_lowercase();

        if name.starts_with(sought) {
            Some(0)
        } else if name.contains(sought) {
            Some(1)
        } else {
            let says_so = one.app.about.to_lowercase().contains(sought)
                || one.app.id.to_lowercase().contains(sought);

            says_so.then_some(2)
        }
    };

    apps.retain(|one| rank(one).is_some());
    apps.sort_by_cached_key(|one| (rank(one), one.app.name.to_lowercase()));
    apps
}

fn in_groups(faces: &Faces, apps: &[Pickable<'_>]) -> Vec<Element<Message>> {
    const BESIDE: f32 = 11.0;
    const ABOVE: f32 = 5.0;

    GROUPS
        .into_iter()
        .flat_map(|group| {
            let within: Vec<Element<Message>> = apps
                .iter()
                .filter(|one| one.app.group == group)
                .map(|one| row(faces, one))
                .collect();
            let head = (!within.is_empty())
                .then(|| Element::around(BESIDE, ABOVE, heading(name_of(group))));

            head.into_iter().chain(within)
        })
        .collect()
}

fn row(faces: &Faces, Pickable { app, means }: &Pickable<'_>) -> Element<Message> {
    let picture = faces.of(Some(app));
    let icon = picture.is_none().then_some(Icon::Window);

    item(picture, icon, app.name.clone(), means.clone())
}

fn item(
    picture: Option<vde_core::Picture>,
    icon: Option<Icon>,
    text: String,
    means: Message,
) -> Element<Message> {
    Element::Item(Item {
        icon,
        picture,
        text,
        tone: Tone::Plain,
        about: String::new(),
        is_chosen: false,
        means: Some(means),
        menu: None,
    })
}

fn name_of(group: Group) -> &'static str {
    match group {
        Group::Internet => words::app_list_internet(),
        Group::Office => words::app_list_office(),
        Group::Pictures => words::app_list_graphics(),
        Group::Media => words::app_list_sound_and_video(),
        Group::Games => words::app_list_games(),
        Group::Building => words::app_list_development(),
        Group::Learning => words::app_list_education(),
        Group::Tools => words::app_list_utilities(),
        Group::System => words::app_list_system(),
        Group::Other => words::app_list_other(),
    }
}

#[cfg(test)]
mod tests {
    use vde_programs::{Entry, Group, Kind};

    use super::{GROUPS, Pickable, found, name_of};
    use crate::Message;

    fn app(name: &str) -> Entry {
        Entry {
            id: name.to_lowercase(),
            name: name.to_owned(),
            about: String::new(),
            kind: Kind::Other,
            group: Group::Other,
            icon: None,
            window: None,
            command: String::new(),
            folder: None,
            needs: None,
            is_in_a_terminal: false,
            opens: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn names(apps: &[Entry], sought: &str) -> Vec<String> {
        let one = apps
            .iter()
            .map(|app| Pickable {
                app,
                means: Message::Ready,
            })
            .collect();

        found(one, sought)
            .into_iter()
            .map(|one| one.app.name.clone())
            .collect()
    }

    #[test]
    fn what_begins_with_the_sought_stands_before_what_only_holds_it() {
        let apps = ["Scrapbook", "Kraken", "Atlas", "Rapid"].map(app);

        assert_eq!(names(&apps, "ra"), ["Rapid", "Kraken", "Scrapbook"]);
        assert_eq!(names(&apps, "").first().unwrap(), "Atlas");
        assert_eq!(names(&apps, "zzz"), Vec::<String>::new());
    }

    #[test]
    fn every_group_has_a_name_of_its_own() {
        let mut names = GROUPS.map(name_of).to_vec();

        names.sort_unstable();
        names.dedup();

        assert_eq!(names.len(), GROUPS.len());
    }
}
