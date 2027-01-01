use std::rc::Rc;

use vde_toolkit::{Element, Tool, Tools, widgets::Icon};
use vde_words::common;

use super::menus;
use crate::{
    app::{Archive, ArchiveApp, Hindrance, Message, Where, commands},
    words,
};

pub(super) fn view(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    const AROUND: (f32, f32) = (10.0, 8.0);

    let no_way_out = archive.why_nothing_comes_out();
    let no_change = archive.why_it_cannot_be_changed();
    let only = archive.only_chosen();
    let is_one_file = archive.only_chosen_file().is_some();
    let chosen = archive.chosen.count() as u64;

    let with_chord = |text: &str, chord: vde_core::Chord| format!("{text}\t{chord}");
    let tool = |icon, text: &str, told: Option<String>, hindrance: Option<Hindrance>, means| {
        let tool = Tool::of(icon, text, hindrance.is_none().then_some(means));

        tool.told(hindrance.map_or_else(|| told.unwrap_or_default(), Hindrance::told))
    };
    let of_one = |icon, text: &str, needs: &str, is_there: bool, hindrance, means| match hindrance {
        None if !is_there => Tool::of(icon, text, None).told(needs),
        hindrance => tool(icon, text, None, hindrance, means),
    };

    let text = if chosen == 0 {
        words::unpack_all().to_owned()
    } else {
        words::unpack_chosen(chosen)
    };
    let of_the_extract = menus::of_the_extract(app);
    let of_more = menus::of_more(archive);

    let main = tool(
        Icon::Upload,
        &text,
        Some(with_chord(&app.extract_to_downloads(), commands::EXTRACT)),
        no_way_out,
        Message::Extract(Where::Downloads, false),
    )
    .opening(Rc::new(move || of_the_extract.clone()));

    let locked = archive.locked.is_some().then_some(Hindrance::Locked);
    let (one_item, one_file) = (words::needs_one_item(), words::needs_one_file());

    let tools = Tools {
        main: Some(main),
        groups: vec![
            vec![
                tool(
                    Icon::Plus,
                    words::tool_add_files(),
                    None,
                    no_change,
                    Message::AddFiles,
                ),
                tool(
                    Icon::Folder,
                    words::dialog_new_folder(),
                    None,
                    no_change,
                    Message::StartNewFolder,
                ),
            ],
            vec![
                of_one(
                    Icon::Eye,
                    words::menu_preview(),
                    one_file,
                    is_one_file,
                    locked,
                    Message::ShowPreview,
                ),
                of_one(
                    Icon::Pencil,
                    common::rename(),
                    one_item,
                    only.is_some(),
                    no_change,
                    Message::StartRename,
                ),
                of_one(
                    Icon::Trash,
                    common::delete(),
                    words::needs_an_item(),
                    chosen > 0,
                    no_change,
                    Message::Delete,
                ),
            ],
        ],
        at_the_end: vec![
            Tool::of(
                Icon::Info,
                words::menu_properties(),
                Some(Message::TellAbout),
            )
            .told(with_chord(words::menu_properties(), commands::PROPERTIES)),
            Tool::of(Icon::More, words::more(), None).opening(Rc::new(move || of_more.clone())),
        ],
    };

    Element::around(AROUND.0, AROUND.1, Element::Tools(Box::new(tools)))
}
