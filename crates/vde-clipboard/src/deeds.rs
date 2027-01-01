use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use vde_programs::{Mimes, Openers};
use vde_toolkit::{Post, wayland::Copied};

use crate::{
    error::{Error, Result},
    history::Message,
    kind, words,
};

pub fn opens(address: String, environment: Vec<(&'static str, String)>) {
    thread::spawn(move || {
        if let Err(error) = opened(&address, &environment) {
            eprintln!("vde-clipboard: the link is not opened: {error}");
        }
    });
}

pub fn saves(copied: Arc<Copied>, post: Post<Message>) {
    thread::spawn(move || {
        let done = saved(&copied);

        if let Err(error) = &done {
            eprintln!("vde-clipboard: {error}");
        }

        post.send(Message::Saved(done.is_ok()));
    });
}

fn opened(address: &str, environment: &[(&str, String)]) -> Result<()> {
    let scheme = address
        .split_once(':')
        .map_or("https", |(scheme, _)| scheme);
    let openers = Openers::load();
    let mimes = Mimes::load();

    let program = openers
        .of(&format!("x-scheme-handler/{scheme}"), &mimes)
        .first()
        .copied()
        .ok_or(Error::NothingOpensLinks)?;

    Ok(vde_programs::visit(program, address, environment)?)
}

fn saved(copied: &Copied) -> Result<()> {
    let folder = vde_programs::own_folder("XDG_PICTURES_DIR", "Pictures")
        .ok_or(Error::NoFolderForPictures)?;

    let (kind, bytes) = kind::picture_bytes(copied).ok_or(Error::NoPicture)?;

    write_beside_the_others(&folder, ending_of(kind), bytes)
        .map_err(|source| Error::NotSaved {
            folder: folder.clone(),
            source,
        })
        .map(drop)
}

fn ending_of(kind: &str) -> &'static str {
    match kind {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        _ => "picture",
    }
}

fn write_beside_the_others(folder: &Path, ending: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;

    let mut count = 1_u32;

    loop {
        let name = if count == 1 {
            format!("{}.{ending}", words::copied_picture())
        } else {
            format!("{}.{ending}", words::copied_picture_numbered(count))
        };
        let path = folder.join(name);

        match fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(path);
            }

            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => count += 1,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::write_beside_the_others;

    #[test]
    fn a_saved_picture_never_takes_the_place_of_another() {
        let folder = env::temp_dir().join(format!("vde-saved-{}", process::id()));

        let first = write_beside_the_others(&folder, "png", b"one").unwrap();
        let second = write_beside_the_others(&folder, "png", b"two").unwrap();

        assert_eq!(fs::read(&first).unwrap(), b"one");
        assert_eq!(second.file_name().unwrap(), "Copied image 2.png");

        fs::remove_dir_all(folder).unwrap();
    }
}
