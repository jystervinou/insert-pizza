//! High scores. MAME's hiscore plugin saves each game's score table as raw
//! memory (mame-home/hiscore/<set>.hi); some games keep theirs in NVRAM. The
//! hi2txt definitions (GreatStone, GPL-2) say how to read about 3,000 games,
//! and MAME's data plugin knows how to apply them. Insert Pizza downloads
//! the definitions on first use, refreshes them once a month, and reads
//! scores from copies of the files: the player's own are never opened for
//! writing.

use crate::mame::{Mame, valid_name};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const DEFINITIONS_URL: &str = "https://codeload.github.com/GreatStoneEx/hi2txt-xml/tar.gz/refs/heads/master";
const DEFINITIONS_IN_ARCHIVE: &str = "hi2txt-xml-master/src/main/db";
const REFRESH: Duration = Duration::from_secs(30 * 24 * 3600);

/// One decoded table: column names, then rows, as the game shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// A game's best score and, when the game kept them, the player's initials.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub score: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Scores {
    Read { tables: Vec<Table>, text: String },
    Unreadable(String),
}

impl Scores {
    /// The best score, when the first table has a score column, and who made
    /// it when the game saved initials.
    pub fn best(&self) -> Option<Record> {
        let Scores::Read { tables, .. } = self else { return None };
        let table = tables.first()?;
        let row = table.rows.first()?;
        let cell = |wanted: &[&str]| {
            let column = table.columns.iter().position(|name| {
                let name = name.to_lowercase();
                wanted.iter().any(|word| name.contains(word))
            })?;
            Some(row.get(column)?.trim().to_owned()).filter(|value| !value.is_empty())
        };
        // A table nobody has played yet holds only zeros.
        let score = cell(&["score"]).filter(|score| score.chars().any(|c| c.is_ascii_digit() && c != '0'))?;
        // Unentered initials show as dots, dashes or spaces.
        let name = cell(&["name", "initial"]).filter(|name| name.chars().any(char::is_alphanumeric));
        Some(Record { score, name })
    }
}

fn root(data: &Path) -> PathBuf {
    data.join("hiscores")
}

fn hiscore_file(data: &Path, set: &str) -> PathBuf {
    data.join("mame-home/hiscore").join(format!("{set}.hi"))
}

/// Games with saved scores: a hiscore file or an NVRAM folder.
pub fn saved(data: &Path) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (folder, strip) in [(data.join("mame-home/hiscore"), Some(".hi")), (data.join("nvram"), None)] {
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let name = match strip {
                Some(suffix) => match name.strip_suffix(suffix) {
                    Some(name) => name.to_owned(),
                    None => continue,
                },
                None if entry.path().is_dir() => name,
                None => continue,
            };
            if valid_name(&name) && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

/// The folder holding hi2txt/: downloaded when missing, refreshed when a month
/// old (an old copy is kept when the refresh fails, e.g. offline).
pub fn definitions(data: &Path) -> Result<PathBuf> {
    let root = root(data);
    let folder = root.join("hi2txt");
    let stamp = root.join("downloaded");
    let fresh = fs::metadata(&stamp)
        .and_then(|meta| meta.modified())
        .is_ok_and(|time| SystemTime::now().duration_since(time).unwrap_or_default() < REFRESH);
    let present = folder.join("puckman.xml").is_file();
    if present && fresh {
        return Ok(root);
    }
    match download(&root) {
        Ok(()) => Ok(root),
        Err(_) if present => Ok(root),
        Err(error) => Err(error),
    }
}

fn download(root: &Path) -> Result<()> {
    fs::create_dir_all(root)?;
    let unique = std::process::id();
    let archive = root.join(format!(".download-{unique}.tar.gz"));
    let staging = root.join(format!(".new-{unique}"));
    let result = (|| -> Result<()> {
        let status = crate::platform::command("curl")
            .args(["-fsSL", "--retry", "2", "--max-time", "120", "-o"])
            .arg(&archive)
            .arg(DEFINITIONS_URL)
            .status()
            .context("Run curl to download the high score definitions")?;
        ensure!(status.success(), "Could not download the high score definitions (offline?)");
        fs::create_dir_all(&staging)?;
        let status = crate::platform::command("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&staging)
            .args(["--strip-components=4", DEFINITIONS_IN_ARCHIVE])
            .status()
            .context("Run tar to unpack the high score definitions")?;
        ensure!(status.success(), "Could not unpack the high score definitions");
        ensure!(staging.join("puckman.xml").is_file(), "The high score definitions look incomplete");
        let folder = root.join("hi2txt");
        let old = root.join(format!(".old-{unique}"));
        if folder.exists() {
            fs::rename(&folder, &old)?;
        }
        fs::rename(&staging, &folder)?;
        let _ = fs::remove_dir_all(&old);
        fs::write(root.join("downloaded"), "hi2txt definitions from github.com/GreatStoneEx/hi2txt-xml (GPL-2.0)\n")?;
        Ok(())
    })();
    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir_all(&staging);
    result
}

/// Decode the scores of `sets` (all games with saved scores when empty).
pub fn read(mame: &Mame, data: &Path, sets: &[String]) -> Result<BTreeMap<String, Scores>> {
    let sets: Vec<String> = if sets.is_empty() { saved(data) } else { sets.to_vec() };
    let sets: Vec<String> = sets.into_iter().filter(|set| valid_name(set)).collect();
    if sets.is_empty() {
        return Ok(BTreeMap::new());
    }
    let definitions = definitions(data)?;
    // The decoder caches a script per game beside the definitions; a cache
    // from another MAME or older definitions could be wrong.
    if let Ok(entries) = fs::read_dir(definitions.join("hi2txt")) {
        for entry in entries.flatten() {
            if entry.path().extension().is_some_and(|ext| ext == "lua") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let work = tempfile::Builder::new().prefix(".scores-").tempdir_in(data)?;
    fs::create_dir_all(work.path().join("hi"))?;
    fs::create_dir_all(work.path().join("nvram"))?;
    for set in &sets {
        let hi = hiscore_file(data, set);
        if hi.is_file() {
            fs::copy(&hi, work.path().join("hi").join(format!("{set}.hi")))?;
        }
        copy_folder(&data.join("nvram").join(set), &work.path().join("nvram").join(set))?;
    }
    let report = mame.decode_scores(work.path(), &definitions, &sets)?;
    parse_report(&report)
}

fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    let Ok(entries) = fs::read_dir(from) else { return Ok(()) };
    fs::create_dir_all(to)?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            copy_folder(&path, &to.join(entry.file_name()))?;
        } else {
            fs::copy(&path, to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn parse_report(report: &str) -> Result<BTreeMap<String, Scores>> {
    let mut found = BTreeMap::new();
    let mut current: Option<(String, Option<Vec<String>>)> = None;
    let finish = |current: Option<(String, Option<Vec<String>>)>, found: &mut BTreeMap<String, Scores>| {
        if let Some((set, Some(lines))) = current {
            let text = lines.join("\n").trim_end().to_owned();
            found.insert(set, Scores::Read { tables: tables(&text), text });
        }
    };
    for line in report.lines() {
        if let Some(problem) = line.strip_prefix("@@fatal ") {
            bail!("Reading high scores failed: {problem}");
        } else if let Some(set) = line.strip_prefix("@@set ") {
            finish(current.take(), &mut found);
            current = Some((set.trim().to_owned(), None));
        } else if line == "@@ok" {
            if let Some((_, lines)) = current.as_mut() {
                *lines = Some(Vec::new());
            }
        } else if let Some(problem) = line.strip_prefix("@@error ") {
            if let Some((set, _)) = current.take() {
                found.insert(set, Scores::Unreadable(problem.trim().to_owned()));
            }
        } else if let Some((_, Some(lines))) = current.as_mut() {
            lines.push(line.to_owned());
        }
    }
    finish(current, &mut found);
    Ok(found)
}

/// Split the decoder's text (tab-separated, header first) into tables: a line
/// with a different number of cells after a blank line starts a new table.
fn tables(text: &str) -> Vec<Table> {
    let mut tables: Vec<Table> = Vec::new();
    let mut after_blank = true;
    for line in text.lines() {
        let cells: Vec<String> = line.trim_end_matches('\t').split('\t').map(|cell| cell.trim().to_owned()).collect();
        if line.trim().is_empty() {
            after_blank = true;
            continue;
        }
        match tables.last_mut() {
            Some(table) if !after_blank || table.columns.len() == cells.len() && !table.rows.is_empty() => {
                table.rows.push(cells)
            }
            _ => tables.push(Table { columns: cells, rows: Vec::new() }),
        }
        after_blank = false;
    }
    tables
}

/// The raw saved bytes and the definition, so an assistant can read scores
/// the decoder cannot.
pub fn raw(data: &Path, set: &str) -> (Option<String>, Option<String>) {
    let bytes = fs::read(hiscore_file(data, set)).ok().map(|bytes| {
        bytes.iter().take(1024).map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ")
    });
    let folder = root(data).join("hi2txt");
    let mut definition = fs::read_to_string(folder.join(format!("{set}.xml"))).ok();
    if let Some(parent) = definition
        .as_deref()
        .and_then(|text| text.split("<sameas id=\"").nth(1))
        .and_then(|rest| rest.split('"').next())
        .map(str::to_owned)
    {
        definition = fs::read_to_string(folder.join(format!("{parent}.xml"))).ok().or(definition);
    }
    (bytes, definition.filter(|text| text.len() <= 12_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_decoder_report() {
        let report = "@@set mspacman\n@@ok\nRANK\tSCORE\t\n1\t17730\t\n\n@@set galaga\n@@error no definition for this game\n";
        let found = parse_report(report).unwrap();
        let Scores::Read { tables, .. } = &found["mspacman"] else { panic!("not read") };
        assert_eq!(tables[0].columns, ["RANK", "SCORE"]);
        assert_eq!(tables[0].rows, [["1", "17730"]]);
        assert_eq!(found["mspacman"].best(), Some(Record { score: "17730".into(), name: None }));
        let report = "@@set galaga\n@@ok\nRANK\tSCORE\tNAME\n1\t50000\tAAA\n2\t40000\tN.N\n";
        let best = parse_report(report).unwrap()["galaga"].best().unwrap();
        assert_eq!((best.score.as_str(), best.name.as_deref()), ("50000", Some("AAA")));
        let report = "@@set dkong\n@@ok\nRANK\tSCORE\tNAME\n1\t7650\t...\n";
        assert_eq!(parse_report(report).unwrap()["dkong"].best().unwrap().name, None);
        let report = "@@set dkong\n@@ok\nRANK\tSCORE\tNAME\n1\t0\t000\n";
        assert_eq!(parse_report(report).unwrap()["dkong"].best(), None);
        assert_eq!(found["galaga"], Scores::Unreadable("no definition for this game".into()));
        assert!(parse_report("@@fatal no plugin\n").is_err());
    }

    #[test]
    fn splits_several_tables() {
        let text = "RANK\tSCORE\tNAME\n1\t50000\tAAA\n2\t40000\tBBB\n\nROUND\tTIME\n1\t0:42";
        let found = tables(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].columns, ["ROUND", "TIME"]);
        assert_eq!(found[1].rows, [["1", "0:42"]]);
    }
}
