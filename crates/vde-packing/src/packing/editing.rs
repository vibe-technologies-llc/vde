use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use bzip2::write::BzEncoder;
use flate2::write::GzEncoder;
use jiff::Timestamp;
use lzma_rust2::{XzOptions, XzWriter};
use rustix::{
    fs::{Gid, fchown},
    io::Errno,
};
use sevenz_rust2::{ArchiveEntry, ArchiveReader, ArchiveWriter, EntryDecision, Password};
use vde_core::Secret;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::FullFileOptions};

use super::{
    EVERY_PERMISSION, Gathered, Item, Level, configure_seven, free_name, seven_not_written,
    seven_read_fault, without_links_above, write_seven_items, write_tar, write_zip_items,
    zip_not_written,
};
use crate::{
    error::{Error, Result},
    kind::Kind,
    names::{Splits, decoded, placed},
    tar::{TarEntry, TarReader, TarSort, TarWriter},
    tree::{LeftOut, MOST_MEMORY, PIECE},
    unpacking::{Owner, Reading, told, unsqueezed},
    watching::{Followed, Watching},
    zipped::{Zipped, end_of_the_directory, prove_the_password, zip_fault},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Add {
        sources: Vec<PathBuf>,
        into: PathBuf,
    },
    Remove(Vec<PathBuf>),
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    NewFolder(PathBuf),
}

struct Plan {
    removed: Vec<PathBuf>,
    renames: Vec<(PathBuf, PathBuf)>,
    new_folders: Vec<PathBuf>,
    additions: Vec<(Vec<PathBuf>, PathBuf)>,
}

#[derive(Default)]
struct Places(HashSet<Vec<u8>>);

struct Member {
    place: PathBuf,
    target: Option<PathBuf>,
}

#[derive(Default)]
struct HardLinks {
    files: HashMap<PathBuf, PathBuf>,
    heirs: HashMap<PathBuf, Heir>,
}

struct Heir {
    was: PathBuf,
    name: PathBuf,
}

struct EditJob<'a> {
    archive: &'a Path,
    to: &'a Path,
    plan: &'a Plan,
    reading: &'a Reading<'a>,
    level: Level,
}

impl Plan {
    fn of(archive: &Path, changes: &[Change], splits: Splits) -> Result<Self> {
        let mut plan = Self {
            removed: Vec::new(),
            renames: Vec::new(),
            new_folders: Vec::new(),
            additions: Vec::new(),
        };
        let inside = |said: &Path| {
            placed(said.as_os_str().as_bytes(), splits)
                .ok()
                .flatten()
                .ok_or_else(|| Error::UnsafeName {
                    path: archive.to_path_buf(),
                    name: said.to_string_lossy().into_owned(),
                })
        };

        for change in changes {
            match change {
                Change::Remove(paths) => plan.removed.extend(paths.iter().cloned()),
                Change::Rename { from, to } => plan.renames.push((from.clone(), inside(to)?)),
                Change::NewFolder(folder) => plan.new_folders.push(inside(folder)?),

                Change::Add { sources, into } => {
                    let into = if into.as_os_str().is_empty() {
                        PathBuf::new()
                    } else {
                        inside(into)?
                    };

                    plan.additions.push((sources.clone(), into));
                }
            }
        }

        Ok(plan)
    }

    fn is_removed(&self, place: &Path) -> bool {
        self.removed
            .iter()
            .any(|removed| place == removed || place.starts_with(removed))
    }

    fn renamed(&self, place: &Path) -> Option<PathBuf> {
        let mut current = place.to_path_buf();
        let mut changed = false;

        for (from, to) in &self.renames {
            if current == *from {
                current = to.clone();
                changed = true;
            } else if let Ok(rest) = current.strip_prefix(from) {
                current = to.join(rest);
                changed = true;
            }
        }

        changed.then_some(current)
    }

    fn final_place(&self, place: &Path) -> PathBuf {
        self.renamed(place).unwrap_or_else(|| place.to_path_buf())
    }

    fn places_after<'a>(
        &self,
        archive: &Path,
        before: impl Iterator<Item = &'a Path>,
    ) -> Result<Places> {
        let mut staying = Places::default();
        let mut moved = Places::default();

        for place in before.filter(|place| !self.is_removed(place)) {
            match self.renamed(place) {
                Some(renamed) => moved.hold(&renamed),
                None => staying.hold(place),
            }
        }

        let taken = |name: &Path| Error::NameTaken {
            path: archive.to_path_buf(),
            name: name.to_path_buf(),
        };

        if let Some((_, to)) = self.renames.iter().find(|(_, to)| staying.holds(to)) {
            return Err(taken(to));
        }

        staying.0.extend(moved.0);

        if let Some(folder) = self.new_folders.iter().find(|folder| staying.holds(folder)) {
            return Err(taken(folder));
        }

        for folder in &self.new_folders {
            staying.hold(folder);
        }

        for (_, into) in &self.additions {
            staying.hold(into);
        }

        Ok(staying)
    }
}

impl Places {
    fn hold(&mut self, place: &Path) {
        for held in place.ancestors() {
            let held = held.as_os_str().as_bytes();

            if !held.is_empty() {
                self.0.insert(held.to_vec());
            }
        }
    }

    fn holds(&self, place: &Path) -> bool {
        self.0.contains(place.as_os_str().as_bytes())
    }
}

impl HardLinks {
    fn of(members: &[Member], plan: &Plan) -> Self {
        let mut links = Self::default();

        for member in members {
            let Some(target) = &member.target else {
                continue;
            };
            let file = links.files.get(target).unwrap_or(target).clone();

            if plan.is_removed(&file) && !plan.is_removed(&member.place) {
                links.heirs.entry(file.clone()).or_insert_with(|| Heir {
                    was: member.place.clone(),
                    name: plan.final_place(&member.place),
                });
            }

            links.files.insert(member.place.clone(), file);
        }

        links
    }
}

pub fn edit(
    archive: &Path,
    to: &Path,
    changes: &[Change],
    reading: &Reading,
    level: Level,
) -> Result<Vec<LeftOut>> {
    let (file, kind) = told(archive)?;

    if !kind.can_edit() {
        return Err(Error::CannotEdit {
            path: archive.to_path_buf(),
        });
    }

    let splits = match kind {
        Kind::Zip | Kind::SevenZip => Splits::AtBothSlashes,
        _ => Splits::AtSlashes,
    };
    let plan = Plan::of(archive, changes, splits)?;
    let about = file
        .metadata()
        .map_err(|source| Error::read(archive, source))?;

    let written = |source| Error::written(to, source);
    let made = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)
        .map_err(written)?;

    let job = EditJob {
        archive,
        to,
        plan: &plan,
        reading,
        level,
    };
    let edited = made.try_clone().map_err(written).and_then(|kept| {
        let left_out = match kind {
            Kind::Zip => edit_zip(&job, file, made),
            Kind::SevenZip => edit_seven(&job, file, made),

            Kind::Tar | Kind::TarGzip | Kind::TarXz | Kind::TarBzip2 => {
                edit_tar(&job, file, kind, made)
            }

            _ => Err(Error::CannotEdit {
                path: archive.to_path_buf(),
            }),
        }?;

        kept_as_it_was(&kept, &about, reading.owner).map_err(written)?;
        Ok(left_out)
    });

    if edited.is_err() {
        let _ = fs::remove_file(to);
    }

    edited.map_err(|error| {
        if reading.watching.is_stopped() {
            Error::Stopped
        } else {
            error
        }
    })
}

fn kept_as_it_was(made: &File, before: &fs::Metadata, owner: Option<Owner>) -> io::Result<()> {
    match owner.map(Owner::ids) {
        Some((person, group)) => fchown(made, person, group)?,

        None => match fchown(made, None, Some(Gid::from_raw(before.gid()))) {
            Ok(()) | Err(Errno::PERM) => {}
            Err(errno) => return Err(errno.into()),
        },
    }

    made.set_permissions(fs::Permissions::from_mode(before.mode() & EVERY_PERMISSION))?;
    made.sync_all()
}

fn gather_additions(
    made: &File,
    to: &Path,
    plan: &Plan,
    existing: &mut Places,
    watching: &dyn Watching,
) -> Result<(Vec<Item>, Vec<LeftOut>)> {
    let about = made
        .metadata()
        .map_err(|source| Error::written(to, source))?;
    let mut gathered = Gathered {
        items: Vec::new(),
        left_out: Vec::new(),
        made: (about.dev(), about.ino()),
        watching,
    };

    for (sources, into) in &plan.additions {
        for source in sources {
            let (path, name) = without_links_above(source)?;
            let free = free_name(into.join(name).as_os_str(), &mut existing.0);

            gathered.take(path, free)?;
        }
    }

    Ok((gathered.items, gathered.left_out))
}

fn edit_zip(job: &EditJob<'_>, mut file: File, made: File) -> Result<Vec<LeftOut>> {
    const MARKED_AS_UTF8: u16 = 1 << 11;

    let (archive, to, plan, reading) = (job.archive, job.to, job.plan, job.reading);

    let entries = end_of_the_directory(&mut file)
        .and_then(|entries| file.seek(io::SeekFrom::Start(0)).map(|_| entries))
        .map_err(|source| Error::read(archive, source))?;

    if entries.is_some_and(|entries| entries > reading.limits.most_entries) {
        return Err(Error::TooMany {
            path: archive.to_path_buf(),
            most: reading.limits.most_entries,
        });
    }

    let mut src: Zipped =
        ZipArchive::new(BufReader::new(Followed::stoppable(file, reading.watching)))
            .map_err(|source| zip_fault(archive, source))?;
    let mut members = Vec::new();
    let mut is_locked = false;

    for at in 0..src.len() {
        let entry = src
            .by_index_raw(at)
            .map_err(|source| zip_fault(archive, source))?;
        let is_marked = entry.flags().as_u16() & MARKED_AS_UTF8 != 0;

        let name = decoded(entry.name_raw(), is_marked);
        let is_folder = name.ends_with(['/', '\\']);
        let unsafe_name = || Error::UnsafeName {
            path: archive.to_path_buf(),
            name: name.clone(),
        };

        is_locked |= entry.encrypted();

        let Some(place) =
            placed(name.as_bytes(), Splits::AtBothSlashes).map_err(|_| unsafe_name())?
        else {
            if is_folder {
                continue;
            }

            return Err(unsafe_name());
        };

        members.push((at, place, is_folder));
    }

    let before = members.iter().map(|(_, place, _)| place.as_path());
    let mut existing = plan.places_after(archive, before)?;
    let keep: Vec<_> = members
        .into_iter()
        .filter(|(_, place, _)| !plan.is_removed(place))
        .map(|(at, place, is_folder)| (at, plan.renamed(&place), is_folder))
        .collect();
    let (items, left_out) = gather_additions(&made, to, plan, &mut existing, reading.watching)?;
    let password = if is_locked && !items.is_empty() {
        Some(prove_the_password(archive, &mut src, reading)?)
    } else {
        None
    };
    let comment: Box<[u8]> = src.comment().into();

    if password.is_some() {
        let mut writer = ZipWriter::new_stream(BufWriter::new(made));

        writer
            .set_raw_comment(comment)
            .map_err(|source| zip_not_written(to, source))?;
        write_zip_edits(job, &mut src, &mut writer, &keep, &items, password)?;
        writer
            .finish()
            .map_err(|source| zip_not_written(to, source))?
            .into_inner()
            .flush()
            .map_err(|source| Error::written(to, source))?;
    } else {
        let mut writer = ZipWriter::new(BufWriter::new(made));

        writer
            .set_raw_comment(comment)
            .map_err(|source| zip_not_written(to, source))?;
        write_zip_edits(job, &mut src, &mut writer, &keep, &items, None)?;
        writer
            .finish()
            .map_err(|source| zip_not_written(to, source))?
            .flush()
            .map_err(|source| Error::written(to, source))?;
    }

    Ok(left_out)
}

fn write_zip_edits<R: Read + Seek, W: Write + Seek>(
    job: &EditJob<'_>,
    src: &mut ZipArchive<R>,
    writer: &mut ZipWriter<W>,
    keep: &[(usize, Option<PathBuf>, bool)],
    items: &[Item],
    password: Option<&Secret>,
) -> Result<()> {
    let (to, plan, reading) = (job.to, job.plan, job.reading);
    let fault = |source| zip_not_written(to, source);

    for (at, renamed, is_folder) in keep {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let raw = src
            .by_index_raw(*at)
            .map_err(|source| zip_not_written(to, source))?;

        match renamed {
            Some(new_place) => {
                let mut new_name = new_place.to_string_lossy().into_owned();

                if *is_folder && !new_name.ends_with('/') {
                    new_name.push('/');
                }

                writer.raw_copy_file_rename(raw, new_name).map_err(fault)?;
            }

            None => writer.raw_copy_file(raw).map_err(fault)?,
        }
    }

    for folder in &plan.new_folders {
        let mut name = folder.to_string_lossy().into_owned();

        if !name.ends_with('/') {
            name.push('/');
        }

        let options = FullFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o755);

        writer.add_directory(name, options).map_err(fault)?;
    }

    write_zip_items(writer, items, to, job.level, password, reading.watching)
}

fn members_of_a_tar(job: &EditJob<'_>, kind: Kind) -> Result<Vec<Member>> {
    let (archive, reading) = (job.archive, job.reading);
    let damaged = |source| Error::damaged(archive, source);
    let (file, _) = told(archive)?;

    let mut tar = TarReader::new(unsqueezed(archive, file, kind, reading.watching)?);
    let mut members = Vec::new();

    while let Some(entry) = tar.next_entry().map_err(damaged)? {
        if members.len() as u64 >= reading.limits.most_entries {
            return Err(Error::TooMany {
                path: archive.to_path_buf(),
                most: reading.limits.most_entries,
            });
        }

        let Ok(Some(place)) = placed(&entry.name, Splits::AtSlashes) else {
            continue;
        };
        let target = (entry.sort == TarSort::HardLink)
            .then(|| placed(&entry.link, Splits::AtSlashes).ok().flatten())
            .flatten();

        members.push(Member { place, target });
    }

    Ok(members)
}

fn edit_tar(job: &EditJob<'_>, file: File, kind: Kind, made: File) -> Result<Vec<LeftOut>> {
    let (archive, to, plan, reading, level) =
        (job.archive, job.to, job.plan, job.reading, job.level);
    let written = |source| Error::written(to, source);
    let members = members_of_a_tar(job, kind)?;
    let before = members.iter().map(|member| member.place.as_path());

    let mut existing = plan.places_after(archive, before)?;
    let links = HardLinks::of(&members, plan);
    let (items, left_out) = gather_additions(&made, to, plan, &mut existing, reading.watching)?;

    let run = |writer: &mut dyn Write| -> Result<()> {
        let mut tar_out = TarWriter::new(writer);
        let damaged = |source| Error::damaged(archive, source);
        let mut tar_in = TarReader::new(unsqueezed(archive, file, kind, reading.watching)?);
        let mut piece = vec![0; PIECE];

        while let Some(entry) = tar_in.next_entry().map_err(damaged)? {
            if reading.watching.is_stopped() {
                return Err(Error::Stopped);
            }

            let unsafe_name = || Error::UnsafeName {
                path: archive.to_path_buf(),
                name: String::from_utf8_lossy(&entry.name).into_owned(),
            };
            let Some(place) = placed(&entry.name, Splits::AtSlashes).map_err(|_| unsafe_name())?
            else {
                if entry.sort == TarSort::Folder {
                    continue;
                }

                return Err(unsafe_name());
            };

            let final_place = if plan.is_removed(&place) {
                match links.heirs.get(&place) {
                    Some(heir) => heir.name.clone(),
                    None => continue,
                }
            } else {
                plan.final_place(&place)
            };
            let mut link = entry.link.clone();

            if let Some(target) = links.files.get(&place) {
                let target = if plan.is_removed(target) {
                    match links.heirs.get(target) {
                        Some(heir) if heir.was == place => continue,
                        Some(heir) => heir.name.clone(),
                        None => target.clone(),
                    }
                } else {
                    plan.final_place(target)
                };

                link = target.into_os_string().into_vec();
            }

            let mut out_name = final_place.into_os_string().into_vec();

            if entry.sort == TarSort::Folder {
                out_name.push(b'/');
            }

            let size = if entry.sort == TarSort::File {
                entry.size
            } else {
                0
            };
            let out_entry = TarEntry {
                name: out_name,
                sort: entry.sort,
                link,
                size,
                stored_size: size,
                mode: entry.mode,
                changed: entry.changed,
                sparse: None,
            };

            let stored = match &entry.sparse {
                Some(sparse) => {
                    tar_out.begin_sparse(&out_entry, sparse).map_err(written)?;
                    sparse.extents.iter().map(|extent| extent.length).sum()
                }

                None => {
                    tar_out.begin(&out_entry).map_err(written)?;
                    size
                }
            };

            if entry.sort == TarSort::File {
                copy_checked(
                    &mut tar_in,
                    &mut tar_out,
                    &mut piece,
                    archive,
                    to,
                    reading.watching,
                )?;
                tar_out.pad(stored).map_err(written)?;
            }
        }

        tar_in.drain().map_err(damaged)?;

        let now = Timestamp::now().as_second();

        for folder in &plan.new_folders {
            let mut name = folder.as_os_str().as_bytes().to_vec();

            name.push(b'/');
            tar_out
                .begin(&TarEntry {
                    name,
                    sort: TarSort::Folder,
                    link: Vec::new(),
                    size: 0,
                    stored_size: 0,
                    mode: 0o755,
                    changed: now,
                    sparse: None,
                })
                .map_err(written)?;
        }

        write_tar(&items, tar_out, to, reading.watching)?;
        Ok(())
    };

    match kind {
        Kind::Tar => {
            let mut writer = BufWriter::new(made);

            run(&mut writer)?;
            writer.flush().map_err(written)?;
        }

        Kind::TarGzip => {
            let mut writer = GzEncoder::new(BufWriter::new(made), level.gzip());

            run(&mut writer)?;
            writer
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        Kind::TarXz => {
            let mut writer = XzWriter::new(
                BufWriter::new(made),
                XzOptions::with_preset(level.xz_preset()),
            )
            .map_err(written)?;

            run(&mut writer)?;
            writer
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        Kind::TarBzip2 => {
            let mut writer = BzEncoder::new(BufWriter::new(made), level.bzip2());

            run(&mut writer)?;
            writer
                .finish()
                .and_then(|mut file| file.flush())
                .map_err(written)?;
        }

        _ => {
            return Err(Error::CannotEdit {
                path: archive.to_path_buf(),
            });
        }
    }

    Ok(left_out)
}

fn edit_seven(job: &EditJob<'_>, file: File, made: File) -> Result<Vec<LeftOut>> {
    let (archive, to, plan, reading, level) =
        (job.archive, job.to, job.plan, job.reading, job.level);
    let password = reading
        .password
        .map_or_else(Password::empty, |secret| Password::new(secret.reveal()));
    let memory = usize::try_from(MOST_MEMORY / 1024).unwrap_or(usize::MAX);

    let mut reader = ArchiveReader::new_with_memory_limit(
        Followed::stoppable(file, reading.watching),
        password,
        memory,
    )
    .map_err(|source| seven_read_fault(archive, reading.password.is_some(), source))?;

    let is_locked =
        (0..reader.archive().files.len()).any(|at| reader.archive().is_file_encrypted(at));

    if is_locked && reading.password.is_none() {
        return Err(Error::NeedsPassword {
            path: archive.to_path_buf(),
        });
    }

    let members: Vec<PathBuf> = reader
        .archive()
        .files
        .iter()
        .filter(|entry| !entry.is_anti_item)
        .filter_map(|entry| {
            placed(entry.name.as_bytes(), Splits::AtBothSlashes)
                .ok()
                .flatten()
        })
        .collect();
    let mut existing = plan.places_after(archive, members.iter().map(PathBuf::as_path))?;

    let (items, left_out) = gather_additions(&made, to, plan, &mut existing, reading.watching)?;
    let fault = |source| seven_not_written(to, source);
    let mut writer = ArchiveWriter::new(made).map_err(fault)?;

    configure_seven(&mut writer, level, reading.password.filter(|_| is_locked));

    let mut failed = None;

    reader
        .for_each_entries_with_decision(|entry, data| {
            if reading.watching.is_stopped() {
                failed = Some(Error::Stopped);
                return Ok(EntryDecision::Stop);
            }

            if entry.is_anti_item {
                return Ok(EntryDecision::Continue);
            }

            let unsafe_name = || Error::UnsafeName {
                path: archive.to_path_buf(),
                name: entry.name.clone(),
            };
            let place = match placed(entry.name.as_bytes(), Splits::AtBothSlashes) {
                Ok(Some(place)) => place,
                Ok(None) if entry.is_directory => return Ok(EntryDecision::Continue),

                Ok(None) | Err(_) => {
                    failed = Some(unsafe_name());
                    return Ok(EntryDecision::Stop);
                }
            };

            if plan.is_removed(&place) {
                return Ok(EntryDecision::Continue);
            }

            let mut out = entry.clone();

            if let Some(renamed) = plan.renamed(&place) {
                out.name = renamed.to_string_lossy().into_owned();
            }

            let pushed = if out.is_directory || !out.has_stream {
                writer.push_archive_entry(out, None::<&[u8]>)
            } else {
                writer.push_archive_entry(out, Some(data))
            };

            if let Err(error) = pushed {
                failed = Some(fault(error));
                return Ok(EntryDecision::Stop);
            }

            Ok(EntryDecision::Continue)
        })
        .map_err(|source| seven_read_fault(archive, is_locked, source))?;

    if let Some(error) = failed {
        return Err(error);
    }

    for folder in &plan.new_folders {
        let name = folder.to_string_lossy();
        let entry = ArchiveEntry::new_directory(&name);

        writer
            .push_archive_entry(entry, None::<&[u8]>)
            .map_err(fault)?;
    }

    write_seven_items(&mut writer, &items, to, reading.watching)?;
    writer
        .finish()
        .map_err(|source| Error::written(to, source))?;
    Ok(left_out)
}

fn copy_checked(
    from: &mut dyn Read,
    to_writer: &mut dyn Write,
    piece: &mut [u8],
    archive: &Path,
    to: &Path,
    watching: &dyn Watching,
) -> Result<()> {
    loop {
        if watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let read = match from.read(piece) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Error::damaged(archive, error)),
        };

        to_writer
            .write_all(&piece[..read])
            .map_err(|source| Error::written(to, source))?;
    }
}
