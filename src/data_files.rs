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
    pub replaced: usize,
    pub existing: usize,
    pub failed: Vec<String>,
    /// Sets added or replaced: their check says whether they play.
    pub names: Vec<String>,
}

enum Imported {
    Added(String),
    Replaced(String),
    Existing,
}

/// Where a replaced ROM archive is kept, one per game (the last replaced).
pub const REPLACED_ROMS: &str = "backups/replaced-roms";

/// Add ROM archives to the library. With `true` beside it, an archive goes
/// in place of the game's archive already there (the owner said yes): that
/// one is kept in backups/replaced-roms.
pub fn import_roms(data: &Path, sources: &[(PathBuf, bool)]) -> Result<ImportReport> {
    let roms = data.join("roms");
    fs::create_dir_all(&roms)?;
    let mut report = ImportReport::default();
    for (source, replace) in sources {
        match import_archive(source, data, *replace) {
            Ok(Imported::Added(name)) => {
                report.added += 1;
                report.names.push(name);
            }
            Ok(Imported::Replaced(name)) => {
                report.replaced += 1;
                report.names.push(name);
            }
            Ok(Imported::Existing) => report.existing += 1,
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

/// The set name of a ROM archive, from its file name ("OutRun.ZIP": outrun).
pub fn set_name(source: &Path) -> Option<String> {
    let name = source.file_stem()?.to_str()?.to_ascii_lowercase();
    crate::mame::valid_name(&name).then_some(name)
}

/// The game's archives already in the library (.zip or .7z).
fn archives(roms: &Path, name: &str) -> Vec<PathBuf> {
    ["zip", "7z"]
        .iter()
        .map(|extension| roms.join(format!("{name}.{extension}")))
        .filter(|path| path.is_file())
        .collect()
}

/// The set name when the library already has an archive by that name (and
/// it is not this very file): adding it would replace that one.
pub fn already_there(data: &Path, source: &Path) -> Option<String> {
    let name = set_name(source)?;
    let roms = data.join("roms");
    let same = |path: &PathBuf| path.canonicalize().ok() == source.canonicalize().ok();
    let found = archives(&roms, &name);
    (!found.is_empty() && !found.iter().any(same)).then_some(name)
}

fn import_archive(source: &Path, data: &Path, replace: bool) -> Result<Imported> {
    let roms = data.join("roms");
    let extension = source
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    ensure!(
        matches!(extension.as_str(), "zip" | "7z"),
        "Choose a ZIP or 7z archive"
    );
    let name = set_name(source).context("Use the MAME set's short name")?;
    let target = roms.join(format!("{name}.{extension}"));
    let present = archives(&roms, &name);
    if !present.is_empty() && (!replace || already_there(data, source).is_none()) {
        return Ok(Imported::Existing);
    }

    let mut file = File::open(source)?;
    ensure!(file.metadata()?.is_file(), "Choose a regular file");
    let mut staged = tempfile::NamedTempFile::new_in(&roms)?;
    io::copy(&mut file, &mut staged)?;
    staged.as_file().sync_all()?;
    if present.is_empty() {
        return match staged.persist_noclobber(&target) {
            Ok(_) => Ok(Imported::Added(name)),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(Imported::Existing),
            Err(error) => Err(error.into()),
        };
    }
    // The archives it replaces go to the backups first, and come back if
    // the new one cannot take their place.
    let kept = data.join(REPLACED_ROMS);
    fs::create_dir_all(&kept)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for old in &present {
        let aside = free_name(&kept, old.file_name().context("archive name")?);
        if let Err(error) = move_file(old, &aside) {
            for (old, aside) in moved.iter().rev() {
                let _ = move_file(aside, old);
            }
            return Err(error);
        }
        moved.push((old.clone(), aside));
    }
    match staged.persist(&target) {
        Ok(_) => Ok(Imported::Replaced(name)),
        Err(error) => {
            for (old, aside) in moved.iter().rev() {
                let _ = move_file(aside, old);
            }
            Err(error.into())
        }
    }
}

/// A path in `folder` for `name` that holds nothing yet: "outrun.zip", then
/// "outrun (2).zip"... so a game replaced twice keeps both old files.
fn free_name(folder: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let name = Path::new(name);
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name.extension().map(|extension| format!(".{}", extension.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|copy| folder.join(format!("{stem} ({copy}){extension}")))
        .find(|path| !path.exists())
        .unwrap_or(first)
}

/// Rename, or copy then delete when the two places are on different disks.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    fs::remove_file(from)?;
    Ok(())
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

/// The guide to this folder, in the owner's language: what to keep, what
/// comes back by itself. Rewritten when it changes; the other languages'
/// copies are removed.
pub fn write_readme(data: &Path, lang: crate::i18n::Lang, mame_version: &str) -> Result<()> {
    use crate::i18n::Lang;
    const NAMES: [&str; 3] = ["READ ME.txt", "LISEZ-MOI.txt", "LEEME.txt"];
    let (name, text) = match lang {
        Lang::Fr => (NAMES[1], README_FR),
        Lang::Es => (NAMES[2], README_ES),
        _ => (NAMES[0], README_EN),
    };
    let text = text.replace("{mame}", mame_version);
    let path = data.join(name);
    if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        fs::create_dir_all(data)?;
        let mut staged = tempfile::NamedTempFile::new_in(data)?;
        io::Write::write_all(&mut staged, text.as_bytes())?;
        staged.persist(&path)?;
    }
    for other in NAMES.iter().filter(|other| **other != name) {
        let _ = fs::remove_file(data.join(other));
    }
    Ok(())
}

const README_EN: &str = "\
INSERT PIZZA - YOUR DATA
========================

Everything Insert Pizza keeps is in this folder. MAME writes nowhere else.

KEEP
  roms/                Your games. They are NOT in the setup file: keep a copy.
  lastcoin.sqlite3     Your settings, favorites, mods and play times
                       (with its -wal and -shm files).
  nvram/, mame-home/   The games' memory: hi-scores, the cabinets' own settings.
  cfg/                 MAME's settings for each game (keys...).
  states/, diff/       Games saved inside a game, game disks.
  artwork/             The mods' backdrops.
  backups/             A copy of your whole setup every day, and the ROM files
                       you replaced (replaced-roms/).

YOURS
  pictures/            The photos dropped on the window (copies: your
                       originals stay where they were).
  snapshots/           Screenshots taken while playing.

COMES BACK BY ITSELF (can be deleted)
  snaps/, hiscores/, logs/, safe/, controls/, demo.sqlite3, assistant-access

NOT TO LOSE ANYTHING
  Options > My data > Save my setup, plus a copy of roms/.
  Or simply copy this whole folder.

ROMS AND MAME VERSIONS
  A ROM file does not say which MAME version it was made for: MAME knows each
  game's files by their checksums. Insert Pizza checks every game with its
  MAME (MAME {mame}). A game that does not play stays in the list, greyed,
  with the reason: a missing file, a file made for another MAME version, a
  BIOS to add...
";

const README_FR: &str = "\
INSERT PIZZA - TES DONNÉES
==========================

Tout ce qu'Insert Pizza garde est dans ce dossier. MAME n'écrit rien ailleurs.

À GARDER
  roms/                Tes jeux. Ils ne sont PAS dans le fichier de config :
                       fais-en une copie.
  lastcoin.sqlite3     Tes réglages, favoris, mods et temps de jeu
                       (avec ses fichiers -wal et -shm).
  nvram/, mame-home/   La mémoire des jeux : high scores, réglages des bornes.
  cfg/                 Les réglages de MAME pour chaque jeu (touches...).
  states/, diff/       Les parties sauvegardées dans les jeux, les disques.
  artwork/             Les décors des mods.
  backups/             Une copie de toute ta config chaque jour, et les ROMs
                       que tu as remplacées (replaced-roms/).

À TOI
  pictures/            Les photos déposées sur la fenêtre (des copies : tes
                       originaux restent où ils étaient).
  snapshots/           Les captures d'écran prises pendant les parties.

SE RECRÉE TOUT SEUL (tu peux l'effacer)
  snaps/, hiscores/, logs/, safe/, controls/, demo.sqlite3, assistant-access

POUR NE RIEN PERDRE
  Options > Mes données > Sauver ma config, plus une copie de roms/.
  Ou copie simplement tout ce dossier.

LES ROMS ET LES VERSIONS DE MAME
  Un fichier ROM ne dit pas pour quelle version de MAME il a été fait : MAME
  reconnaît les fichiers de chaque jeu à leur empreinte. Insert Pizza vérifie
  chaque jeu avec son MAME (MAME {mame}). Un jeu qui ne marche pas reste dans
  la liste, grisé, avec la raison : un fichier manquant, un fichier fait pour
  une autre version de MAME, un BIOS à ajouter...
";

const README_ES: &str = "\
INSERT PIZZA - TUS DATOS
========================

Todo lo que guarda Insert Pizza está en esta carpeta. MAME no escribe en
ningún otro sitio.

GUARDAR
  roms/                Tus juegos. NO están en el archivo de config: guarda
                       una copia.
  lastcoin.sqlite3     Tus ajustes, favoritos, mods y tiempos de juego
                       (con sus archivos -wal y -shm).
  nvram/, mame-home/   La memoria de los juegos: récords, ajustes de las
                       máquinas.
  cfg/                 Los ajustes de MAME para cada juego (teclas...).
  states/, diff/       Partidas guardadas dentro de los juegos, discos.
  artwork/             Los fondos de los mods.
  backups/             Una copia de toda tu config cada día, y las ROMs que
                       reemplazaste (replaced-roms/).

TUYO
  pictures/            Las fotos soltadas en la ventana (copias: tus
                       originales siguen donde estaban).
  snapshots/           Capturas tomadas jugando.

SE REHACE SOLO (se puede borrar)
  snaps/, hiscores/, logs/, safe/, controls/, demo.sqlite3, assistant-access

PARA NO PERDER NADA
  Opciones > Mis datos > Guardar mi config, y una copia de roms/.
  O copia toda esta carpeta.

LAS ROMS Y LAS VERSIONES DE MAME
  Un archivo ROM no dice para qué versión de MAME se hizo: MAME reconoce los
  archivos de cada juego por su huella. Insert Pizza comprueba cada juego con
  su MAME (MAME {mame}). Un juego que no funciona sigue en la lista, en gris,
  con el motivo: un archivo que falta, un archivo hecho para otra versión de
  MAME, una BIOS que añadir...
";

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
        let result = import_roms(&data, &[(source.clone(), false), (invalid, false)])?;
        assert_eq!((result.added, result.failed.len()), (1, 1));
        assert_eq!(result.names, ["gridlee"]);
        fs::write(&source, b"replacement")?;
        assert_eq!(already_there(&data, &source).as_deref(), Some("gridlee"));
        assert_eq!(import_roms(&data, &[(source, false)])?.existing, 1);
        assert_eq!(fs::read(data.join("roms/gridlee.zip"))?, b"first");
        // The library's own file is not "already there": it is the same one.
        assert_eq!(already_there(&data, &data.join("roms/gridlee.zip")), None);
        Ok(())
    }

    #[test]
    fn replaces_an_archive_and_keeps_the_old_one() -> Result<()> {
        let root = tempfile::tempdir()?;
        let data = root.path().join("library");
        let first = root.path().join("outrun.zip");
        fs::write(&first, b"old dump")?;
        import_roms(&data, &[(first, false)])?;
        // A 7z of the same game takes the zip's place.
        let newer = root.path().join("OUTRUN.7z");
        fs::write(&newer, b"new dump")?;
        let report = import_roms(&data, &[(newer, true)])?;
        assert_eq!((report.added, report.replaced, report.names.clone()), (0, 1, vec!["outrun".to_owned()]));
        assert_eq!(fs::read(data.join("roms/outrun.7z"))?, b"new dump");
        assert!(!data.join("roms/outrun.zip").exists());
        assert_eq!(fs::read(data.join(REPLACED_ROMS).join("outrun.zip"))?, b"old dump");
        // Replaced twice more: every old file stays, none under another's name.
        for dump in ["third dump", "fourth dump"] {
            let next = root.path().join(if dump == "third dump" { "outrun.zip" } else { "outrun.7z" });
            fs::write(&next, dump)?;
            import_roms(&data, &[(next, true)])?;
        }
        assert_eq!(fs::read(data.join("roms/outrun.7z"))?, b"fourth dump");
        let kept = data.join(REPLACED_ROMS);
        assert_eq!(fs::read(kept.join("outrun.zip"))?, b"old dump");
        assert_eq!(fs::read(kept.join("outrun.7z"))?, b"new dump");
        assert_eq!(fs::read(kept.join("outrun (2).zip"))?, b"third dump");
        Ok(())
    }
}
