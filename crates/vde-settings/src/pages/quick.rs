use std::rc::Rc;

use vde_config::{Page, QuickMenu, QuickPart, QuickTile, TileSize};
use vde_taskbar::{
    icon_of_a_part, icon_of_a_tile, name_of_a_part, name_of_a_tile, place_of_a_tile,
};
use vde_toolkit::{
    Area, Drops, Element, Quick, Setting, Switch, Wide,
    widgets::{Entry, Icon},
};

use crate::{
    Message, SettingsApp,
    pages::{below_a_head, panel::plain_button, title_of},
    sheet::{Change, Sheet, laid},
    words,
};

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let menu = &app.settings.quick_menu;
    let tiles = sheet.in_order_with_controls(
        &QuickTile::ALL.map(|tile| (tile, name_of_a_tile(tile))),
        |tile| Some(icon_of_a_tile(*tile)),
        |tile| Some(size_of(*tile, menu.size_of(*tile))),
        |settings| &mut settings.quick_menu.tiles,
    );
    let parts = sheet.in_order_with_signs(
        &QuickPart::ALL.map(|part| (part, name_of_a_part(part))),
        |part| Some(icon_of_a_part(*part)),
        |settings| &mut settings.quick_menu.parts,
    );

    sheet.card(name_of_a_part(QuickPart::Tiles), None, tiles);
    sheet.card(words::quick_parts(), None, parts);
}

pub fn page(app: &SettingsApp, marked: Option<(&str, &str)>) -> Element<Message> {
    const BELOW_THE_PREVIEW: f32 = 16.0;

    let mut sheet = Sheet::of(&app.settings);

    fill(&mut sheet, app);

    let is_as_at_first = app.settings.quick_menu == QuickMenu::default();
    let resets = (!is_as_at_first)
        .then(|| Change::by(|settings| settings.quick_menu = QuickMenu::default()).into());
    let reset = plain_button(None, words::taskbar_as_at_first(), resets);

    let groups = sheet
        .groups
        .into_iter()
        .map(|group| match marked {
            Some((of, name)) if of == group.name => group.with_one_marked(name),
            _ => group,
        })
        .collect();

    below_a_head(
        "head of quick settings",
        title_of(Page::Quick.name(), Some(reset)),
        Element::stacked(vec![
            preview(&app.settings.quick_menu, marked),
            Element::gap(BELOW_THE_PREVIEW),
            laid(groups),
        ]),
    )
}

fn preview(menu: &QuickMenu, marked: Option<(&str, &str)>) -> Element<Message> {
    const AS_WIDE_AS_THE_PANEL: f32 = 352.0;

    let marked = marked
        .filter(|(of, _)| *of == name_of_a_part(QuickPart::Tiles))
        .map(|(_, name)| name);
    let tiles = menu
        .tiles
        .iter()
        .map(|tile| {
            Quick::Switch(Switch {
                size: menu.size_of(*tile),
                icon: icon_of_a_tile(*tile),
                name: name_of_a_tile(*tile).to_owned(),
                about: String::new(),
                is_on: marked == Some(name_of_a_tile(*tile)),
                is_working: false,
                failed: None,
                means: Some(Message::ShowOnPage(Page::Quick, place_of_a_tile(*tile))),
                deeper: None,
                menu: None,
            })
            .into()
        })
        .collect();
    let tiles = Area {
        wide: Wide::Fixed(AS_WIDE_AS_THE_PANEL),
        ..Area::of("preview of quick settings", Quick::Pairs(tiles).into())
    };

    Element::middle(tiles.into())
}

fn size_of(tile: QuickTile, size: TileSize) -> Element<Message> {
    let named = [
        (TileSize::Small, words::size_small()),
        (TileSize::Medium, words::quick_medium()),
        (TileSize::Large, words::size_large()),
    ];
    let text = named
        .iter()
        .find(|(one, _)| *one == size)
        .map_or("", |(_, name)| name)
        .to_owned();
    let menu = move || {
        let entries = named.map(|(one, name)| Entry {
            means: Change::by(move |settings| settings.quick_menu.size(tile, one)).into(),
            icon: if one == size {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: name.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        });

        vec![entries.into()]
    };

    let drops = Setting::Drops {
        text,
        drops: Drops::Menu(Rc::new(menu)),
    };

    Element::setting("", "", drops, None).called(format!(
        "{}, {}",
        name_of_a_tile(tile),
        words::size()
    ))
}

#[cfg(test)]
mod tests {
    use std::{fs, fs::File, path::Path, time::Duration};

    use vde_config::{QuickTile, Settings, TileSize};
    use vde_picture::write_a_png;
    use vde_theme::Appearance;
    use vde_toolkit::{Element, Offscreen, Quick, Shuffle, render::Renderer};

    use super::{Page, fill, preview};
    use crate::{
        Message, SettingsApp,
        sheet::{Body, Sheet},
    };

    fn app_with(settings: &Settings) -> SettingsApp {
        SettingsApp {
            page: Page::Quick,
            settings: settings.clone(),
            ..SettingsApp::default()
        }
    }

    #[test]
    fn a_tile_that_is_dragged_takes_the_place_it_is_let_go_at() {
        let mut settings = Settings::default();

        settings.quick_menu.tiles =
            vec![QuickTile::Network, QuickTile::Bluetooth, QuickTile::Quiet];

        let mut sheet = Sheet::of(&settings);

        fill(&mut sheet, &app_with(&settings));

        let Body::Rows(rows) = &sheet.groups[0].body else {
            panic!("the tiles are no rows");
        };
        let dragged = rows
            .iter()
            .find_map(|row| match &row.element {
                Element::Shuffled(_, said, _) if row.name == "Do not disturb" => {
                    Some(said(Shuffle::To(0)))
                }

                _ => None,
            })
            .expect("the tile cannot be dragged");
        let Message::Change(change) = dragged else {
            panic!("dragging changes nothing");
        };

        change.make(&mut settings);

        assert_eq!(
            settings.quick_menu.tiles,
            [QuickTile::Quiet, QuickTile::Network, QuickTile::Bluetooth]
        );
    }

    #[test]
    #[ignore = "draws the page of quick settings, to be looked at"]
    fn the_page_of_quick_settings_is_drawn() {
        const INTO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/h/scenes");

        fs::create_dir_all(INTO).unwrap();

        let renderer = Renderer::open_to_draw().unwrap();

        for (look, appearance, (width, height), scale, text) in [
            ("dark", Appearance::Dark, (1060, 1000), 1.5, 1.0),
            ("light", Appearance::Light, (1060, 1000), 1.5, 1.0),
            ("narrow", Appearance::Dark, (640, 760), 1.0, 1.0),
            ("large", Appearance::Dark, (1060, 1000), 1.0, 1.5),
        ] {
            let mut settings = Settings {
                appearance,
                ..Settings::default()
            };

            settings.text.size = text;
            settings
                .quick_menu
                .size(QuickTile::Network, TileSize::Large);
            settings
                .quick_menu
                .size(QuickTile::NightLight, TileSize::Small);

            let scale = scale * text as f32;
            let measure = Offscreen::<SettingsApp>::measure_at(&renderer, &settings, scale);
            let mut window = Offscreen::of(app_with(&settings), &settings, measure);

            window.is_sized(width, height);
            window.says(Message::ShowOnPage(
                Page::Quick,
                "Tiles\tBluetooth".to_owned(),
            ));
            window.waits(Duration::from_secs(2));

            let pixels = window.pictured(&renderer).unwrap();
            let path = Path::new(INTO).join(format!("settings-quick-{look}.png"));

            write_a_png(&pixels, File::create(path).unwrap()).unwrap();
        }
    }

    fn tiles_in(element: &Element<Message>) -> Vec<(String, TileSize, bool)> {
        match element {
            Element::Middle(inner) => tiles_in(inner),
            Element::Area(area) => tiles_in(&area.inner),
            Element::Quick(quick) => match &**quick {
                Quick::Pairs(all) => all.iter().flat_map(tiles_in).collect(),
                Quick::Switch(tile) => vec![(tile.name.clone(), tile.size, tile.is_on)],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_preview_shows_each_tile_at_its_size_and_marks_the_one_that_was_opened() {
        let mut settings = Settings::default();

        settings.quick_menu.tiles = vec![QuickTile::Dark, QuickTile::Bluetooth];
        settings
            .quick_menu
            .size(QuickTile::Bluetooth, TileSize::Large);

        assert_eq!(
            tiles_in(&preview(&settings.quick_menu, Some(("Tiles", "Bluetooth")))),
            [
                ("Dark mode".to_owned(), TileSize::Medium, false),
                ("Bluetooth".to_owned(), TileSize::Large, true),
            ]
        );
    }
}
