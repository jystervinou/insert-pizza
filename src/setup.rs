//! "My setup": everything Insert Pizza and MAME remember, in one file.
//!
//! A setup file (`.insertpizza`, a gzip tar) holds the settings and their
//! history, favorites, play history, high scores, game saves and controls
//! remapped in MAME's menu. ROMs are not included: they are the only other
//! thing a cabinet needs. Loading a setup first saves the current one
//! automatically, so it can always be undone. Automatic setups are also kept
//! daily and before risky changes, in `backups/`.

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, MAIN_DB, OpenFlags};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const EXTENSION: &str = "insertpizza";
/// Setup files from before the program was called Insert Pizza: they still
/// open, and their automatic copies are still listed.
pub const OLD_EXTENSION: &str = "lastcoin";
/// For the file picker: both kinds of setup file.
pub const OPEN_PATTERN: &str = "insertpizza;lastcoin";
/// The settings database, in the data folder and in setup files. It keeps
/// the program's first name, so that older versions, setup files and their
/// automatic copies all keep finding it.
pub const DATABASE: &str = "lastcoin.sqlite3";
/// Inside setup files, kept the same way.
const MANIFEST: &str = "lastcoin-setup.json";
/// MAME state folders: controls remapped in MAME's menu, saved RAM and high
/// scores, save states, hard disk diffs, hiscore plugin data.
const STATE: &[&str] = &["cfg", "nvram", "states", "diff", "mame-home", "artwork"];
const KEEP_AUTOMATIC: usize = 20;

pub struct Backup {
    pub name: String,
    pub path: PathBuf,
    pub created: u64,
    pub automatic: bool,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn local_stamp() -> String {
    Connection::open_in_memory()
        .and_then(|db| {
            db.query_row("SELECT strftime('%Y-%m-%d_%H%M%S', 'now', 'localtime')", [], |row| {
                row.get(0)
            })
        })
        .unwrap_or_else(|_| now().to_string())
}

pub fn backups_folder(data: &Path) -> PathBuf {
    data.join("backups")
}

fn is_setup(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == EXTENSION || ext == OLD_EXTENSION)
}

/// Save the current setup to `destination` (".insertpizza" is appended when missing).
pub fn save(data: &Path, destination: &Path) -> Result<PathBuf> {
    let mut destination = destination.to_owned();
    if !is_setup(&destination) {
        let mut name = destination.as_os_str().to_owned();
        name.push(format!(".{EXTENSION}"));
        destination = PathBuf::from(name);
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_owned);
    fs::create_dir_all(&parent)?;
    let parent = parent.canonicalize()?;
    let destination = parent.join(destination.file_name().context("Choose a file name")?);
    ensure!(!destination.exists(), "{} already exists. Choose another name.", destination.display());
    for name in STATE {
        ensure!(
            !parent.starts_with(data.join(name)),
            "Choose a folder outside Insert Pizza's own folders."
        );
    }

    let scratch = tempfile::tempdir()?;
    let database = Connection::open_with_flags(data.join(DATABASE), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    database.busy_timeout(Duration::from_secs(5))?;
    database.backup(MAIN_DB, scratch.path().join(DATABASE), None)?;
    let favorites: i64 = database
        .query_row("SELECT COUNT(*) FROM favorites", [], |row| row.get(0))
        .unwrap_or(0);
    let changes: i64 = database
        .query_row("SELECT COUNT(*) FROM settings", [], |row| row.get(0))
        .unwrap_or(0);
    fs::write(
        scratch.path().join(MANIFEST),
        serde_json::to_vec_pretty(&json!({
            "format": 1,
            "insert_pizza": env!("CARGO_PKG_VERSION"),
            "created": now(),
            "favorites": favorites,
            "custom_settings": changes,
        }))?,
    )?;

    let staged = tempfile::NamedTempFile::new_in(&parent)?;
    let output = Command::new("tar")
        .arg("-czf")
        .arg(staged.path())
        .arg("-C")
        .arg(scratch.path())
        .args([MANIFEST, DATABASE])
        .arg("-C")
        .arg(data)
        .args(STATE.iter().filter(|name| data.join(name).exists()))
        .output()
        .context("Run tar to save the setup")?;
    if !output.status.success() {
        bail!("Could not save the setup: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    staged.as_file().sync_all()?;
    staged.persist_noclobber(&destination)?;
    Ok(destination)
}

/// Keep an automatic copy of the current setup in `backups/`. `reason` is a
/// short word such as "daily" or "before-load".
pub fn snapshot(data: &Path, reason: &str) -> Result<PathBuf> {
    let folder = backups_folder(data);
    fs::create_dir_all(&folder)?;
    let mut path = folder.join(format!("auto_{}_{reason}.{EXTENSION}", local_stamp()));
    let mut counter = 1;
    while path.exists() {
        counter += 1;
        path = folder.join(format!("auto_{}_{reason}-{counter}.{EXTENSION}", local_stamp()));
    }
    let saved = save(data, &path)?;
    let mut automatic: Vec<Backup> = list(data)?.into_iter().filter(|backup| backup.automatic).collect();
    automatic.sort_by_key(|backup| std::cmp::Reverse(backup.created));
    for old in automatic.iter().skip(KEEP_AUTOMATIC) {
        let _ = fs::remove_file(&old.path);
    }
    Ok(saved)
}

/// Take the daily automatic copy if the last one is older than a day.
pub fn daily(data: &Path) -> Result<Option<PathBuf>> {
    if !data.join(DATABASE).exists() {
        return Ok(None);
    }
    let recent = list(data)?
        .iter()
        .any(|backup| backup.automatic && now().saturating_sub(backup.created) < 24 * 3600);
    if recent {
        return Ok(None);
    }
    snapshot(data, "daily").map(Some)
}

/// Setups in `backups/`, newest first.
pub fn list(data: &Path) -> Result<Vec<Backup>> {
    let Ok(entries) = fs::read_dir(backups_folder(data)) else {
        return Ok(Vec::new());
    };
    let mut backups: Vec<Backup> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| is_setup(path))
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let created = fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |duration| duration.as_secs());
            Some(Backup {
                automatic: name.starts_with("auto_"),
                name,
                path,
                created,
            })
        })
        .collect();
    backups.sort_by_key(|backup| std::cmp::Reverse(backup.created));
    Ok(backups)
}

/// Replace the current setup with a saved one. The current setup is saved
/// automatically first; its path is returned so the load can be undone.
pub fn load(data: &Path, archive: &Path) -> Result<PathBuf> {
    ensure!(archive.is_file(), "{} is not a setup file", archive.display());
    let listing = Command::new("tar")
        .arg("-tzf")
        .arg(archive)
        .output()
        .context("Run tar to read the setup")?;
    ensure!(listing.status.success(), "This file is not an Insert Pizza setup.");
    let entries = String::from_utf8_lossy(&listing.stdout);
    let mut has_database = false;
    for entry in entries.lines() {
        let entry = entry.trim_start_matches("./");
        if entry.is_empty() {
            continue;
        }
        let path = Path::new(entry);
        ensure!(
            path.is_relative()
                && path
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
            "This setup file contains an unsafe path ({entry})."
        );
        let top = entry.split('/').next().unwrap_or_default();
        ensure!(
            top == DATABASE || top == MANIFEST || STATE.contains(&top),
            "This file is not an Insert Pizza setup (unexpected {entry})."
        );
        has_database |= entry == DATABASE;
    }
    ensure!(has_database, "This file is not an Insert Pizza setup (no settings inside).");

    let staging = tempfile::tempdir_in(data)?;
    let output = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(staging.path())
        .output()
        .context("Run tar to open the setup")?;
    ensure!(
        output.status.success(),
        "Could not open the setup: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    reject_links(staging.path())?;
    {
        let check = Connection::open_with_flags(staging.path().join(DATABASE), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let ok: String = check.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        ensure!(ok == "ok", "The settings inside this setup file are damaged.");
    }

    let before = snapshot(data, "before-load")?;

    let mut database = Connection::open(data.join(DATABASE))?;
    database.busy_timeout(Duration::from_secs(5))?;
    database.restore(MAIN_DB, staging.path().join(DATABASE), None::<fn(rusqlite::backup::Progress)>)?;
    crate::library::Store::open(&data.join(DATABASE))?;

    let trash = tempfile::tempdir_in(data)?;
    for name in STATE {
        let current = data.join(name);
        let incoming = staging.path().join(name);
        if current.exists() {
            fs::rename(&current, trash.path().join(name))?;
        }
        if incoming.exists() {
            fs::rename(&incoming, &current)?;
        }
    }
    Ok(before)
}

fn reject_links(folder: &Path) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(!kind.is_symlink(), "This setup file contains a link, which is not allowed.");
        if kind.is_dir() {
            reject_links(&entry.path())?;
        }
    }
    Ok(())
}

/// Seconds since a game was started from the selector, when one is running.
pub fn game_running(connection: &Connection) -> Option<String> {
    let value: String = connection
        .query_row("SELECT value FROM kv WHERE key = 'playing'", [], |row| row.get(0))
        .ok()?;
    let (started, name) = value.split_once(' ')?;
    let started: u64 = started.parse().ok()?;
    // A selector that crashed mid-game leaves the mark behind: ignore old ones.
    (now().saturating_sub(started) < 6 * 3600).then(|| name.to_owned())
}

/// The game that was running when the selector last stopped without coming
/// back from it (power cut, crash), however long ago.
pub fn interrupted(connection: &Connection) -> Option<String> {
    let value: String = connection
        .query_row("SELECT value FROM kv WHERE key = 'playing'", [], |row| row.get(0))
        .ok()?;
    let name = value.split_once(' ')?.1;
    crate::mame::valid_name(name).then(|| name.to_owned())
}

/// Whether the settings database is whole. Only damage counts: a database
/// that is busy or locked is not evidence of anything.
fn database_sound(path: &Path) -> bool {
    let checked = Connection::open(path).and_then(|db| {
        db.busy_timeout(Duration::from_secs(5))?;
        db.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
    });
    match checked {
        Ok(result) => result == "ok",
        Err(rusqlite::Error::SqliteFailure(error, _)) => !matches!(
            error.code,
            rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
        ),
        Err(_) => true,
    }
}

/// Keep a fresh copy of the settings database in safe/, for repair_database:
/// taken at start and after each game, so a repair loses next to nothing.
pub fn keep_database(connection: &Connection, data: &Path) -> Result<()> {
    let folder = data.join("safe");
    fs::create_dir_all(&folder)?;
    let staged = tempfile::NamedTempFile::new_in(&folder)?;
    connection.backup(MAIN_DB, staged.path(), None)?;
    staged.as_file().sync_all()?;
    ensure!(database_sound(staged.path()), "The settings database copy is not sound");
    staged.persist(folder.join(DATABASE))?;
    crate::guard::sync(&folder);
    Ok(())
}

/// At start, when the settings database is damaged: set it aside in
/// backups/ and bring back the newest sound copy (safe/, then the automatic
/// setups). Returns the copy used ("" when there was none and Insert Pizza
/// starts fresh), or None when the database was fine.
pub fn repair_database(data: &Path) -> Result<Option<String>> {
    let path = data.join(DATABASE);
    if !path.exists() || database_sound(&path) {
        return Ok(None);
    }
    let aside = backups_folder(data).join(format!("damaged_{}", local_stamp()));
    fs::create_dir_all(&aside)?;
    for suffix in ["", "-wal", "-shm"] {
        let file = data.join(format!("{DATABASE}{suffix}"));
        if file.exists() {
            fs::rename(&file, aside.join(format!("{DATABASE}{suffix}")))?;
        }
    }
    let fresh = data.join("safe").join(DATABASE);
    if fresh.is_file() && database_sound(&fresh) {
        fs::copy(&fresh, &path)?;
        crate::guard::sync(&path);
        crate::guard::sync(data);
        return Ok(Some("safe".to_owned()));
    }
    for backup in list(data)? {
        let staging = tempfile::tempdir_in(data)?;
        let unpacked = Command::new("tar")
            .arg("-xzf")
            .arg(&backup.path)
            .arg("-C")
            .arg(staging.path())
            .arg(DATABASE)
            .status()
            .is_ok_and(|status| status.success());
        let copy = staging.path().join(DATABASE);
        if unpacked && database_sound(&copy) {
            fs::copy(&copy, &path)?;
            crate::guard::sync(&path);
            crate::guard::sync(data);
            return Ok(Some(backup.name));
        }
    }
    Ok(Some(String::new()))
}

pub fn mark_running(connection: &Connection, game: Option<&str>) -> Result<()> {
    match game {
        Some(name) => connection.execute(
            "INSERT OR REPLACE INTO kv VALUES ('playing', ?1)",
            [format!("{} {name}", now())],
        )?,
        None => connection.execute("DELETE FROM kv WHERE key = 'playing'", [])?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Store;

    #[test]
    fn save_then_load_restores_and_keeps_an_undo_copy() -> Result<()> {
        let data = tempfile::tempdir()?;
        let data = data.path();
        let store = Store::open(&data.join(DATABASE))?;
        store.toggle_favorite("gridlee")?;
        fs::create_dir_all(data.join("cfg"))?;
        fs::write(data.join("cfg/gridlee.cfg"), "mine")?;
        let saved = save(data, &data.join("elsewhere/my-setup"))?;
        assert_eq!(saved.extension().unwrap(), EXTENSION);

        store.toggle_favorite("gridlee")?;
        store.toggle_favorite("robby")?;
        fs::write(data.join("cfg/gridlee.cfg"), "changed")?;
        let before = load(data, &saved)?;
        assert!(before.is_file());
        let saved_state = store.load()?;
        assert!(saved_state.favorites.contains("gridlee"));
        assert!(!saved_state.favorites.contains("robby"));
        assert_eq!(fs::read_to_string(data.join("cfg/gridlee.cfg"))?, "mine");

        // Loading the automatic copy undoes the load.
        load(data, &before)?;
        assert!(store.load()?.favorites.contains("robby"));
        assert_eq!(fs::read_to_string(data.join("cfg/gridlee.cfg"))?, "changed");
        assert!(list(data)?.iter().filter(|backup| backup.automatic).count() >= 2);
        Ok(())
    }

    #[test]
    fn refuses_files_that_are_not_setups() -> Result<()> {
        let data = tempfile::tempdir()?;
        Store::open(&data.path().join(DATABASE))?;
        let bogus = data.path().join(format!("bogus.{EXTENSION}"));
        fs::write(&bogus, b"not a tarball")?;
        assert!(load(data.path(), &bogus).is_err());
        Ok(())
    }

    #[test]
    fn setups_from_before_the_new_name_still_open() -> Result<()> {
        let data = tempfile::tempdir()?;
        let data = data.path();
        let store = Store::open(&data.join(DATABASE))?;
        store.toggle_favorite("gridlee")?;
        let saved = save(data, &backups_folder(data).join("auto_2026-01-01_000000_daily"))?;
        assert_eq!(saved.extension().unwrap(), EXTENSION);
        let old = saved.with_extension(OLD_EXTENSION);
        fs::rename(&saved, &old)?;
        assert!(list(data)?.iter().any(|backup| backup.name == "auto_2026-01-01_000000_daily" && backup.automatic));
        store.toggle_favorite("gridlee")?;
        load(data, &old)?;
        assert!(store.load()?.favorites.contains("gridlee"));
        // A name given with the old extension keeps it.
        let named = save(data, &data.join("elsewhere/mine.lastcoin"))?;
        assert_eq!(named.extension().unwrap(), OLD_EXTENSION);
        Ok(())
    }

    #[test]
    fn a_damaged_database_comes_back_from_the_newest_copy() -> Result<()> {
        let data = tempfile::tempdir()?;
        let data = data.path();
        {
            let store = Store::open(&data.join(DATABASE))?;
            store.toggle_favorite("galaga")?;
        }
        assert_eq!(repair_database(data)?, None);
        snapshot(data, "daily")?;
        // The card lied about a write before the power went.
        for suffix in ["-wal", "-shm"] {
            let _ = fs::remove_file(data.join(format!("{DATABASE}{suffix}")));
        }
        fs::write(data.join(DATABASE), vec![0x5a; 8192])?;
        let restored = repair_database(data)?.expect("repaired");
        assert!(restored.starts_with("auto_"));
        let store = Store::open(&data.join(DATABASE))?;
        assert!(store.load()?.favorites.contains("galaga"));
        // With a fresh copy from the last game, the latest change survives too.
        store.toggle_favorite("dkong")?;
        keep_database(store.connection(), data)?;
        drop(store);
        for suffix in ["-wal", "-shm"] {
            let _ = fs::remove_file(data.join(format!("{DATABASE}{suffix}")));
        }
        fs::write(data.join(DATABASE), vec![0x5a; 8192])?;
        assert_eq!(repair_database(data)?.as_deref(), Some("safe"));
        assert!(Store::open(&data.join(DATABASE))?.load()?.favorites.contains("dkong"));
        assert!(fs::read_dir(backups_folder(data))?.flatten().any(|entry| entry.file_name().to_string_lossy().starts_with("damaged_")));
        Ok(())
    }
}
