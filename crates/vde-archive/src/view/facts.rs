use std::time::Duration;

use vde_words::sized;

use crate::{
    app::ArchiveApp,
    tree::ArchiveTree,
    words,
    worker::{self, WorkProgress},
};

pub fn format_left(progress: &WorkProgress) -> Option<String> {
    const WAIT_BEFORE_ESTIMATE: Duration = Duration::from_secs(2);

    let elapsed = progress.started.elapsed();

    if elapsed < WAIT_BEFORE_ESTIMATE || progress.done == 0 || progress.whole <= progress.done {
        return None;
    }

    let remaining = elapsed.mul_f64((progress.whole - progress.done) as f64 / progress.done as f64);
    let secs = remaining.as_secs().max(1);

    Some(if secs < 2 {
        words::left_moment().to_owned()
    } else if secs < 90 {
        words::left_seconds(secs)
    } else {
        words::left_minutes(secs.div_ceil(60))
    })
}

pub fn kind_summary_line(tree: &ArchiveTree) -> String {
    let summary = &tree.summary;
    let mut parts = Vec::new();

    if summary.photos > 0 {
        parts.push(words::kind_photos(summary.photos));
    }

    if summary.films > 0 {
        parts.push(words::kind_films(summary.films));
    }

    if summary.music > 0 {
        parts.push(words::kind_music(summary.music));
    }

    if summary.documents > 0 {
        parts.push(words::kind_documents(summary.documents));
    }

    if summary.other > 0 {
        parts.push(words::kind_other(summary.other));
    }

    parts.join(" · ")
}

pub fn card_facts_line(app: &ArchiveApp) -> String {
    if app.scanning {
        return words::facts_reading(app.tree.summary.file_count);
    }

    let kind = app.kind.map_or("ZIP", worker::kind_name);

    if let Some(locked) = &app.locked
        && locked.names_hidden
    {
        return words::facts_locked(kind, sized(app.archive_bytes));
    }

    let files = app.tree.summary.file_count;
    let unpacked = app.tree.summary.unpacked_bytes;

    if app.archive_bytes > 0 {
        words::facts_packed_unpacked(files, sized(app.archive_bytes), sized(unpacked))
    } else {
        words::facts_unpacked(files, sized(unpacked))
    }
}

pub fn inside_facts_line(app: &ArchiveApp) -> String {
    if app.scanning {
        return words::facts_reading(app.tree.summary.file_count);
    }

    let files = app.tree.summary.file_count;
    let packed = app.archive_bytes;
    let unpacked = app.tree.summary.unpacked_bytes;

    if packed > 0 && unpacked > packed {
        let saved = (u128::from(unpacked - packed) * 100 / u128::from(unpacked)) as u64;

        if saved > 0 {
            return words::facts_saved(files, sized(packed), saved, sized(unpacked));
        }
    }

    if packed > 0 {
        words::facts_packed_unpacked(files, sized(packed), sized(unpacked))
    } else {
        words::facts_unpacked(files, sized(unpacked))
    }
}
