use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Default)]
pub struct ImportReport {
    pub added: usize,
    pub existing: usize,
    pub failed: Vec<String>,
}

pub fn import_roms(data: &Path, sources: &[PathBuf]) -> Result<ImportReport> {
    let roms = data.join("roms");
    fs::create_dir_all(&roms)?;
    let mut report = ImportReport::default();
    for source in sources {
        match import_archive(source, &roms) {
            Ok(true) => report.added += 1,
            Ok(false) => report.existing += 1,
            Err(error) => {
                let name = source.file_name().unwrap_or(source.as_os_str());
                report
                    .failed
                    .push(format!("{} — {error}", name.to_string_lossy()));
            }
        }
    }
    Ok(report)
}

fn import_archive(source: &Path, roms: &Path) -> Result<bool> {
    let extension = source
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    ensure!(
        matches!(extension.as_str(), "zip" | "7z"),
        "Choose a ZIP or 7z archive"
    );
    let name = source
        .file_stem()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    ensure!(
        crate::mame::valid_name(&name),
        "Use the MAME set's short name"
    );
    let target = roms.join(format!("{name}.{extension}"));
    if target.exists() {
        return Ok(false);
    }

    let mut source = File::open(source)?;
    ensure!(source.metadata()?.is_file(), "Choose a regular file");
    let mut staged = tempfile::NamedTempFile::new_in(roms)?;
    io::copy(&mut source, &mut staged)?;
    staged.as_file().sync_all()?;
    match staged.persist_noclobber(&target) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Games MAMEdev distributes for free non-commercial use, with permission of
/// their rights holders: <https://www.mamedev.org/roms/>.
pub const FREE_GAMES: &[(&str, &str)] = &[
    ("gridlee", "Gridlee"),
    ("robby", "Robby Roto"),
    ("alienar", "Alien Arena"),
    ("targ", "Targ"),
    ("sidetrac", "Side Trak"),
    ("spectar", "Spectar"),
    ("teetert", "Teeter Torture"),
    ("supertnk", "Super Tank"),
    ("circus", "Circus"),
    ("fax", "Fax"),
];

/// MAME drivers that need no ROM files at all. A fresh library starts with
/// them so the first boot has something to play.
pub const BUILT_IN_GAMES: &[&str] = &["pong", "breakout"];

pub fn seed_built_in_games(roms: &Path) -> Result<()> {
    for name in BUILT_IN_GAMES {
        fs::create_dir_all(roms.join(name))?;
    }
    Ok(())
}

#[derive(Default)]
pub struct DownloadReport {
    pub added: Vec<String>,
    pub existing: Vec<String>,
    pub failed: Vec<String>,
}

/// Download free ROM sets from mamedev.org into the library with curl.
pub fn download_free_games(data: &Path, names: &[&str]) -> Result<DownloadReport> {
    let roms = data.join("roms");
    fs::create_dir_all(&roms)?;
    let mut report = DownloadReport::default();
    for &name in names {
        ensure!(
            FREE_GAMES.iter().any(|(free, _)| *free == name),
            "{name} is not one of the free MAMEdev games"
        );
        let target = roms.join(format!("{name}.zip"));
        if target.exists() {
            report.existing.push(name.into());
            continue;
        }
        let staged = tempfile::NamedTempFile::new_in(&roms)?;
        let status = Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location", "--max-time", "60", "--output"])
            .arg(staged.path())
            .arg(format!("https://www.mamedev.org/roms/{name}/{name}.zip"))
            .status();
        let valid = status.as_ref().is_ok_and(|status| status.success())
            && fs::read(staged.path()).is_ok_and(|bytes| bytes.starts_with(b"PK"));
        if !valid {
            report.failed.push(name.into());
            continue;
        }
        match staged.persist_noclobber(&target) {
            Ok(_) => report.added.push(name.into()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                report.existing.push(name.into())
            }
            Err(_) => report.failed.push(name.into()),
        }
    }
    Ok(report)
}

pub fn open_rom_folder(data: &Path) -> Result<()> {
    let path = data.join("roms");
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let status = Command::new(program)
        .arg(&path)
        .status()
        .with_context(|| format!("ROM folder is {}", path.display()))?;
    ensure!(status.success(), "ROM folder is {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_archives_without_overwriting_an_existing_set() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("Gridlee.ZIP");
        let invalid = root.path().join("readme.txt");
        let data = root.path().join("library");
        fs::write(&source, b"first")?;
        fs::write(&invalid, b"unsupported")?;
        let result = import_roms(&data, &[source.clone(), invalid])?;
        assert_eq!((result.added, result.failed.len()), (1, 1));
        fs::write(&source, b"replacement")?;
        assert_eq!(import_roms(&data, &[source])?.existing, 1);
        assert_eq!(fs::read(data.join("roms/gridlee.zip"))?, b"first");
        Ok(())
    }
}
