//! Power cuts. A cabinet gets switched off at the wall, sometimes mid-game.
//! MAME rewrites a game's files as it exits (and the hiscore plugin during
//! play), so a cut at the wrong moment can leave one half written: lost
//! controls, a game that boots with garbage, scores that corrupt the game's
//! memory. Before each game Insert Pizza keeps a copy of that game's files;
//! after the game, and at the next start when a game was cut, it checks them
//! and puts back the copy of any file that came out damaged. Our own files are
//! written whole or not at all (`write_atomic`).

use anyhow::Result;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

const SAFE: &str = "safe";

/// Write a file so that a power cut leaves either the old or the new
/// contents, never a mix: a synced temporary file renamed over the old one.
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let folder = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let mut staged = tempfile::NamedTempFile::new_in(folder)?;
    staged.write_all(contents)?;
    staged.as_file().sync_all()?;
    if let Ok(meta) = fs::metadata(path) {
        // Keep the old file's permissions (the assistant's code is private).
        let _ = fs::set_permissions(staged.path(), meta.permissions());
    }
    staged.persist(path)?;
    sync(folder);
    Ok(())
}

/// Ask the disk to keep a file or folder for good (best effort).
pub fn sync(path: &Path) {
    if let Ok(file) = File::open(path) {
        let _ = file.sync_all();
    }
}

/// The files MAME and the session script write for `game`, relative to the
/// data folder.
fn game_files(data: &Path, game: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = [
        format!("cfg/{game}.cfg"),
        "cfg/default.cfg".to_owned(),
        format!("mame-home/hiscore/{game}.hi"),
        format!("controls/{game}.json"),
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    let mut folders = vec![PathBuf::from("nvram").join(game)];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(data.join(&folder)) else { continue };
        for entry in entries.flatten() {
            let relative = folder.join(entry.file_name());
            if entry.path().is_dir() {
                folders.push(relative);
            } else {
                files.push(relative);
            }
        }
    }
    files
}

/// Whether a file MAME wrote looks whole. A cut leaves score and NVRAM dumps
/// empty or shorter than before (a longer one is a newer format, kept);
/// settings files end with their closing tag; JSON parses.
fn whole(path: &Path, previous: Option<&Path>) -> bool {
    let Ok(meta) = fs::metadata(path) else { return true };
    let size = meta.len();
    let previous_size = previous.and_then(|copy| fs::metadata(copy).ok()).map(|meta| meta.len());
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("cfg") => fs::read_to_string(path).is_ok_and(|text| text.trim_end().ends_with("</mameconfig>")),
        Some("json") => fs::read(path).is_ok_and(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).is_ok()),
        _ => size > 0 && previous_size.is_none_or(|before| size >= before),
    }
}

/// Before a game: copy its files that are whole into safe/<game>/.
pub fn keep(data: &Path, game: &str) -> Result<()> {
    let safe = data.join(SAFE).join(game);
    let _ = fs::remove_dir_all(&safe);
    for relative in game_files(data, game) {
        let source = data.join(&relative);
        if source.is_file() && whole(&source, None) {
            let copy = safe.join(&relative);
            fs::create_dir_all(copy.parent().unwrap_or(&safe))?;
            fs::copy(&source, &copy)?;
        }
    }
    Ok(())
}

/// After a game, or at the next start when a game was cut: put back the copy
/// of every damaged file (or remove it when there is none, so MAME starts that
/// part fresh rather than from garbage), then make sure what is on disk stays.
/// Returns the files repaired.
pub fn check(data: &Path, game: &str) -> Vec<PathBuf> {
    let safe = data.join(SAFE).join(game);
    let mut repaired = Vec::new();
    for relative in game_files(data, game) {
        let path = data.join(&relative);
        let copy = safe.join(&relative);
        if !whole(&path, Some(copy.as_path()).filter(|copy| copy.is_file())) {
            let fixed = if copy.is_file() { fs::copy(&copy, &path).map(|_| ()) } else { fs::remove_file(&path) };
            if fixed.is_ok() {
                repaired.push(relative.clone());
            }
        }
        sync(&path);
        if let Some(folder) = path.parent() {
            sync(folder);
        }
    }
    repaired
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_back_files_a_power_cut_damaged() -> Result<()> {
        let data = tempfile::tempdir()?;
        let data = data.path();
        let write = |relative: &str, contents: &[u8]| {
            let path = data.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        };
        write("cfg/galaga.cfg", b"<mameconfig version=\"10\">\n</mameconfig>\n");
        write("mame-home/hiscore/galaga.hi", &[1; 64]);
        write("nvram/galaga/eeprom", &[2; 128]);
        write("controls/galaga.json", b"{\"controls\":[]}");
        keep(data, "galaga")?;
        // The game ran, then the power went: half-written files everywhere.
        write("cfg/galaga.cfg", b"<mameconfig version=\"10\">\n<system name=");
        write("mame-home/hiscore/galaga.hi", &[9; 20]);
        write("nvram/galaga/eeprom", b"");
        write("controls/galaga.json", b"{\"contr");
        let repaired = check(data, "galaga");
        assert_eq!(repaired.len(), 4);
        assert!(fs::read_to_string(data.join("cfg/galaga.cfg"))?.contains("</mameconfig>"));
        assert_eq!(fs::read(data.join("mame-home/hiscore/galaga.hi"))?, vec![1; 64]);
        assert_eq!(fs::read(data.join("nvram/galaga/eeprom"))?, vec![2; 128]);
        // A clean session changes nothing.
        write("mame-home/hiscore/galaga.hi", &[7; 64]);
        assert!(check(data, "galaga").is_empty());
        assert_eq!(fs::read(data.join("mame-home/hiscore/galaga.hi"))?, vec![7; 64]);
        Ok(())
    }

    #[test]
    fn removes_a_damaged_file_that_has_no_copy() -> Result<()> {
        let data = tempfile::tempdir()?;
        let data = data.path();
        fs::create_dir_all(data.join("cfg"))?;
        fs::write(data.join("cfg/pacman.cfg"), "<mameconfig")?;
        assert_eq!(check(data, "pacman"), [PathBuf::from("cfg/pacman.cfg")]);
        assert!(!data.join("cfg/pacman.cfg").exists());
        Ok(())
    }

    #[test]
    fn writes_whole_files() -> Result<()> {
        let data = tempfile::tempdir()?;
        let path = data.path().join("access");
        write_atomic(&path, b"on ABCD2345\n")?;
        write_atomic(&path, b"off ABCD2345\n")?;
        assert_eq!(fs::read_to_string(&path)?, "off ABCD2345\n");
        assert_eq!(fs::read_dir(data.path())?.count(), 1);
        Ok(())
    }
}
