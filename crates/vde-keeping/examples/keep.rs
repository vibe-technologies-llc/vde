use std::{
    env, fs,
    os::unix::fs::symlink,
    path::Path,
    process::{self, ExitCode},
};

use vde_core::Secret;
use vde_keeping::{
    BackupOptions, CheckOptions, Clock, ContentCheck, Exclusions, LocalStore, PruneOptions,
    Repository, RestoreOptions, Result,
};

const USAGE: &str = "usage: VDE_KEEP_PASSWORD=… keep init STORE
       keep backup STORE FOLDER
       keep check STORE
       keep thin STORE
       keep restore STORE INTO
       keep make-fixture STORE RECOVERY_KEY_FILE WORK_FOLDER";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let done = match args.as_slice() {
        ["init", store] => makes(store),
        ["backup", store, folder] => keeps(store, folder),
        ["check", store] => checks(store),
        ["thin", store] => thins(store),
        ["restore", store, into] => brings_back(store, into),

        ["make-fixture", store, recovery, work] => {
            makes_the_fixture(Path::new(store), Path::new(recovery), Path::new(work))
        }

        _ => {
            eprintln!("{USAGE}");
            process::exit(2);
        }
    };

    match done {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn password() -> Secret {
    Secret::of(&env::var("VDE_KEEP_PASSWORD").unwrap_or_else(|_| "only to try it out".to_owned()))
}

fn opened(store: &str) -> Result<Repository<LocalStore>> {
    Repository::open_with_password(LocalStore::open(store)?, &password())
}

fn everything() -> BackupOptions {
    BackupOptions {
        exclusions: Exclusions::none(),
        use_btrfs_snapshot: false,
        ..BackupOptions::default()
    }
}

fn makes(store: &str) -> Result<()> {
    let (_, recovery) = Repository::init(LocalStore::create(store)?, &password())?;

    println!("{}", recovery.printable().as_str());
    Ok(())
}

fn keeps(store: &str, folder: &str) -> Result<()> {
    let report = opened(store)?.backup(Path::new(folder), &everything())?;

    println!(
        "{}: {} files, {} unchanged, {} bytes added, {} skipped",
        report.snapshot_id,
        report.files_count,
        report.unchanged_files_count,
        report.new_stored_bytes,
        report.skipped.len()
    );
    Ok(())
}

fn checks(store: &str) -> Result<()> {
    let report = opened(store)?.check(&CheckOptions {
        content: ContentCheck::All,
        ..CheckOptions::default()
    })?;

    if report.is_ok() {
        println!("whole, {} pieces read", report.pieces_verified);
        return Ok(());
    }

    eprintln!("{report:#?}");
    process::exit(1);
}

fn thins(store: &str) -> Result<()> {
    let report = opened(store)?.prune(&PruneOptions::default())?;

    println!(
        "{} packs marked, {} packs deleted",
        report.retire.retired_packs.len(),
        report.sweep.deleted_packs.len()
    );
    Ok(())
}

fn brings_back(store: &str, into: &str) -> Result<()> {
    let repository = opened(store)?;
    let snapshots = repository.list_snapshots()?;

    let Some((newest, _)) = snapshots.first() else {
        println!("nothing was kept yet");
        return Ok(());
    };

    let report = repository.restore_tree(*newest, Path::new(into), &RestoreOptions::default())?;

    println!(
        "{} files back, {} not",
        report.files_restored,
        report.failed.len()
    );
    Ok(())
}

fn makes_the_fixture(store: &Path, recovery_file: &Path, work: &Path) -> Result<()> {
    const PASSWORD: &str = "vde-keeping-v1-fixture";
    const NEW_YEAR_OF_2025: i64 = 1_735_689_600_000_000_000;

    fs::create_dir_all(work.join("nested")).expect("the work folder is new");
    fs::write(
        work.join("readme.txt"),
        "VDE keeping v1 format compatibility fixture.\n",
    )
    .expect("the work folder can be written to");
    fs::write(
        work.join("nested/data.bin"),
        [0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0xff],
    )
    .expect("the work folder can be written to");
    symlink("readme.txt", work.join("link.txt")).expect("the work folder can be written to");

    let (repository, recovery) =
        Repository::init(LocalStore::create(store)?, &Secret::of(PASSWORD))?;

    repository.backup(
        work,
        &BackupOptions {
            hostname: Some(b"fixture-host".to_vec()),
            recorded_root: Some(b"/fixture".to_vec()),
            clock: Clock::standing_at(NEW_YEAR_OF_2025),
            threads: 1,
            ..everything()
        },
    )?;
    fs::write(
        recovery_file,
        format!("{}\n", recovery.printable().as_str()),
    )
    .expect("the recovery key can be written");
    Ok(())
}
