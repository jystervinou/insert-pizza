use crate::mame::{Game, Mame};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::mpsc,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    All,
    Favorites,
    Recent,
}

impl View {
    pub const ALL: [Self; 3] = [Self::All, Self::Favorites, Self::Recent];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All games",
            Self::Favorites => "Favorites",
            Self::Recent => "Recently played",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Favorites => 1,
            Self::Recent => 2,
        }
    }
}

#[derive(Default)]
pub struct Saved {
    pub view: View,
    pub selected: [String; 3],
    pub favorites: BTreeSet<String>,
    pub recent: Vec<String>,
}

pub struct Store(Connection);

#[derive(Default)]
pub struct Playable {
    pub games: Vec<Game>,
    pub skipped: usize,
    pub error: Option<String>,
    updates: Option<mpsc::Receiver<Update>>,
}

enum Update {
    Batch(Vec<Game>, usize),
    Complete,
    Error(String),
}

impl Playable {
    pub fn demo() -> Self {
        Self {
            games: demo(),
            ..Self::default()
        }
    }

    pub fn start(
        mame: &Mame,
        data: &Path,
        database: &Path,
        store: &Store,
        force: bool,
    ) -> Result<Self> {
        let roms = data.join("roms");
        let stamp = crate::mame::fingerprint(&roms)?;
        if !force {
            if let Some((games, skipped)) = store.verified(&mame.build, &stamp)? {
                return Ok(Self {
                    games,
                    skipped,
                    ..Self::default()
                });
            }
        }
        let mame = mame.clone();
        let database = database.to_owned();
        let (sender, updates) = mpsc::channel();
        std::thread::spawn(move || {
            if let Err(error) = scan(&mame, &database, &roms, &stamp, &sender) {
                let _ = sender.send(Update::Error(format!("Library check failed: {error:#}")));
            }
        });
        Ok(Self {
            updates: Some(updates),
            ..Self::default()
        })
    }

    pub fn scanning(&self) -> bool {
        self.updates.is_some()
    }

    pub fn poll(&mut self) -> bool {
        let Some(updates) = &self.updates else {
            return false;
        };
        let mut changed = false;
        loop {
            match updates.try_recv() {
                Ok(Update::Batch(games, skipped)) => {
                    self.games.extend(games);
                    self.skipped += skipped;
                    changed = true;
                }
                Ok(Update::Error(error)) => {
                    self.error = Some(error);
                    self.updates = None;
                    return true;
                }
                Ok(Update::Complete) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.updates = None;
                    changed = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if changed {
            sort_games(&mut self.games);
        }
        changed
    }
}

fn scan(
    mame: &Mame,
    database: &Path,
    roms: &Path,
    stamp: &str,
    sender: &mpsc::Sender<Update>,
) -> Result<()> {
    let mut store = Store::open(database)?;
    let names = crate::mame::discover(roms)?;
    let mut ready = BTreeSet::new();
    let mut skipped_total = 0;
    for batch in names.chunks(64) {
        let (mut games, excluded) = store.catalog(batch, mame)?;
        let audited = mame.playable(&games)?;
        let total = games.len();
        games.retain(|game| audited.contains(&game.name));
        let skipped = total - games.len() + excluded.len();
        skipped_total += skipped;
        ready.extend(games.iter().map(|game| game.name.clone()));
        if sender.send(Update::Batch(games, skipped)).is_err() {
            return Ok(());
        }
    }
    if crate::mame::fingerprint(roms)? == stamp {
        store.save_verified(&mame.build, stamp, &ready, skipped_total)?;
        let _ = sender.send(Update::Complete);
    } else {
        let _ = sender.send(Update::Error(
            "ROM files changed during the scan. Use F5 to rescan.".into(),
        ));
    }
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(3))?;
        // The selector and the MCP server share this database.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        // Every commit reaches the disk before Insert Pizza goes on: a power cut
        // loses at most the change being made, never the database.
        connection.pragma_update(None, "synchronous", "FULL")?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version < SCHEMA {
            // Metadata and audit results are caches: rebuild them with the new columns.
            connection.execute_batch(
                "DROP TABLE IF EXISTS metadata;
                 DROP TABLE IF EXISTS audit_state;
                 DROP TABLE IF EXISTS audited_games;",
            )?;
        }
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS selector (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                view INTEGER NOT NULL,
                all_selected TEXT NOT NULL,
                favorites_selected TEXT NOT NULL,
                recent_selected TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS favorites (name TEXT PRIMARY KEY NOT NULL);
            CREATE TABLE IF NOT EXISTS recent (
                name TEXT PRIMARY KEY NOT NULL,
                sequence INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS metadata (
                build TEXT NOT NULL,
                name TEXT NOT NULL,
                title TEXT,
                year TEXT NOT NULL,
                maker TEXT NOT NULL,
                parent TEXT NOT NULL,
                players INTEGER NOT NULL DEFAULT 0,
                buttons INTEGER NOT NULL DEFAULT 0,
                controls TEXT NOT NULL DEFAULT '',
                rotate INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (build, name)
            );
            CREATE TABLE IF NOT EXISTS audit_state (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                build TEXT NOT NULL,
                stamp TEXT NOT NULL,
                skipped INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS audited_games (
                name TEXT PRIMARY KEY NOT NULL
            );
            CREATE TABLE IF NOT EXISTS launches (
                name TEXT PRIMARY KEY NOT NULL,
                at TEXT NOT NULL,
                ok INTEGER NOT NULL,
                plays INTEGER NOT NULL DEFAULT 0,
                seconds INTEGER NOT NULL DEFAULT 0,
                message TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);",
        )?;
        crate::settings::create_tables(&connection)?;
        crate::mods::create_table(&connection)?;
        connection.pragma_update(None, "user_version", SCHEMA)?;
        Ok(Self(connection))
    }

    pub fn connection(&self) -> &Connection {
        &self.0
    }

    /// Changes whenever another connection (the MCP server) commits.
    pub fn data_version(&self) -> i64 {
        self.0
            .pragma_query_value(None, "data_version", |row| row.get(0))
            .unwrap_or(0)
    }

    pub fn get_value(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |row| row.get(0))
            .optional()?)
    }

    pub fn set_value(&self, key: &str, value: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO kv VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn set_favorite(&self, name: &str, favorite: bool) -> Result<()> {
        if favorite {
            self.0
                .execute("INSERT OR IGNORE INTO favorites VALUES (?1)", [name])?;
        } else {
            self.0.execute("DELETE FROM favorites WHERE name = ?1", [name])?;
        }
        Ok(())
    }

    pub fn record_launch(&self, name: &str, ok: bool, seconds: u64, message: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO launches VALUES (?1, datetime('now', 'localtime'), ?2, ?3, ?4, ?5)
             ON CONFLICT(name) DO UPDATE SET at = excluded.at, ok = excluded.ok,
             plays = plays + excluded.plays, seconds = seconds + excluded.seconds,
             message = excluded.message",
            params![name, ok, u64::from(ok), seconds, message],
        )?;
        Ok(())
    }

    pub fn launch(&self, name: &str) -> Result<Option<LaunchRecord>> {
        Ok(self
            .0
            .query_row(
                "SELECT at, ok, plays, seconds, message FROM launches WHERE name = ?1",
                [name],
                |row| {
                    Ok(LaunchRecord {
                        name: name.to_owned(),
                        at: row.get(0)?,
                        ok: row.get(1)?,
                        plays: row.get(2)?,
                        seconds: row.get(3)?,
                        message: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn last_launch(&self) -> Result<Option<LaunchRecord>> {
        let name: Option<String> = self
            .0
            .query_row(
                "SELECT name FROM launches ORDER BY at DESC, rowid DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match name {
            Some(name) => self.launch(&name),
            None => Ok(None),
        }
    }

    /// Most played games, for the attract mode's ranking: (name, plays, seconds).
    pub fn top_played(&self, limit: usize) -> Result<Vec<(String, u64, u64)>> {
        let mut query = self.0.prepare(
            "SELECT name, plays, seconds FROM launches WHERE plays > 0
             ORDER BY plays DESC, seconds DESC LIMIT ?1",
        )?;
        let rows = query
            .query_map([limit as i64], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn failed_launches(&self) -> Result<Vec<LaunchRecord>> {
        let mut query = self.0.prepare("SELECT name FROM launches WHERE ok = 0 ORDER BY at DESC")?;
        let names: Vec<String> = query
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(names
            .iter()
            .filter_map(|name| self.launch(name).ok().flatten())
            .collect())
    }

    /// The last verified library, without checking the ROM folder (for the MCP server).
    pub fn cached_library(&self) -> Result<Option<(String, Vec<Game>, usize)>> {
        let Some((build, skipped)) = self
            .0
            .query_row("SELECT build, skipped FROM audit_state WHERE id = 1", [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, usize>(1)?))
            })
            .optional()?
        else {
            return Ok(None);
        };
        let games = self.audited_games(&build)?;
        Ok(Some((build, games, skipped)))
    }

    fn audited_games(&self, build: &str) -> Result<Vec<Game>> {
        let mut query = self.0.prepare(
            "SELECT metadata.name, title, year, maker, parent, players, buttons, controls, rotate
             FROM metadata JOIN audited_games USING(name) WHERE build = ?1",
        )?;
        let mut games = query
            .query_map([build], game_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        sort_games(&mut games);
        Ok(games)
    }

    pub fn load(&self) -> Result<Saved> {
        let mut saved = self.0.query_row(
            "SELECT view, all_selected, favorites_selected, recent_selected FROM selector WHERE id = 1",
            [], |row| {
                let view: usize = row.get(0)?;
                Ok(Saved {
                    view: View::ALL.get(view).copied().unwrap_or_default(),
                    selected: [row.get(1)?, row.get(2)?, row.get(3)?],
                    ..Saved::default()
                })
            }
        ).optional()?.unwrap_or_default();
        let mut favorites = self.0.prepare("SELECT name FROM favorites")?;
        saved.favorites = favorites
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut recent = self
            .0
            .prepare("SELECT name FROM recent ORDER BY sequence DESC")?;
        saved.recent = recent
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(saved)
    }

    pub fn save_focus(&self, saved: &Saved) -> Result<()> {
        self.0.execute(
            "INSERT INTO selector VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET view = excluded.view,
             all_selected = excluded.all_selected, favorites_selected = excluded.favorites_selected,
             recent_selected = excluded.recent_selected",
            params![
                saved.view.index(),
                saved.selected[0],
                saved.selected[1],
                saved.selected[2]
            ],
        )?;
        Ok(())
    }

    pub fn toggle_favorite(&self, name: &str) -> Result<bool> {
        let transaction = self.0.unchecked_transaction()?;
        let added = transaction.execute("DELETE FROM favorites WHERE name = ?1", [name])? == 0;
        if added {
            transaction.execute("INSERT INTO favorites VALUES (?1)", [name])?;
        }
        transaction.commit()?;
        Ok(added)
    }

    pub fn mark_played(&self, name: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO recent VALUES (?1, (SELECT COALESCE(MAX(sequence), 0) + 1 FROM recent))
             ON CONFLICT(name) DO UPDATE SET sequence = excluded.sequence",
            [name],
        )?;
        Ok(())
    }

    fn verified(&self, build: &str, stamp: &str) -> Result<Option<(Vec<Game>, usize)>> {
        let Some(skipped) = self
            .0
            .query_row(
                "SELECT skipped FROM audit_state WHERE id = 1 AND build = ?1 AND stamp = ?2",
                params![build, stamp],
                |row| row.get::<_, usize>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let games = self.audited_games(build)?;
        Ok(Some((games, skipped)))
    }

    fn save_verified(
        &mut self,
        build: &str,
        stamp: &str,
        ready: &BTreeSet<String>,
        skipped: usize,
    ) -> Result<()> {
        let transaction = self.0.transaction()?;
        transaction.execute("DELETE FROM audited_games", [])?;
        {
            let mut insert = transaction.prepare("INSERT INTO audited_games VALUES (?1)")?;
            for name in ready {
                insert.execute([name])?;
            }
        }
        transaction.execute(
            "INSERT OR REPLACE INTO audit_state VALUES (1, ?1, ?2, ?3)",
            params![build, stamp, skipped],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn catalog(&mut self, names: &[String], mame: &Mame) -> Result<(Vec<Game>, Vec<String>)> {
        let mut games = BTreeMap::new();
        let mut missing = Vec::new();
        let mut excluded = Vec::new();
        {
            let mut query = self.0.prepare(
                "SELECT title, year, maker, parent, players, buttons, controls, rotate
                 FROM metadata WHERE build = ?1 AND name = ?2",
            )?;
            for name in names {
                let cached = query
                    .query_row(params![mame.build, name], |row| {
                        let title: Option<String> = row.get(0)?;
                        if let Some(title) = title {
                            Ok(Some(Game {
                                name: name.clone(),
                                title,
                                year: row.get(1)?,
                                maker: row.get(2)?,
                                parent: row.get(3)?,
                                players: row.get(4)?,
                                buttons: row.get(5)?,
                                controls: row.get(6)?,
                                rotate: row.get(7)?,
                            }))
                        } else {
                            Ok(None)
                        }
                    })
                    .optional()?;
                match cached {
                    Some(Some(game)) => {
                        games.insert(name.clone(), game);
                    }
                    Some(None) => excluded.push(name.clone()),
                    None => missing.push(name.clone()),
                }
            }
        }
        if !missing.is_empty() {
            let found = mame.catalog(&missing)?;
            let transaction = self.0.transaction()?;
            {
                let mut insert = transaction
                    .prepare("INSERT OR REPLACE INTO metadata VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)")?;
                for name in missing {
                    if let Some(game) = found.get(&name) {
                        insert.execute(params![
                            mame.build,
                            name,
                            game.title,
                            game.year,
                            game.maker,
                            game.parent,
                            game.players,
                            game.buttons,
                            game.controls,
                            game.rotate
                        ])?;
                    } else {
                        insert.execute(params![
                            mame.build,
                            name,
                            Option::<String>::None,
                            "",
                            "",
                            "",
                            0,
                            0,
                            "",
                            0
                        ])?;
                        excluded.push(name);
                    }
                }
            }
            transaction.commit()?;
            games.extend(found);
        }
        let mut games: Vec<_> = games.into_values().collect();
        sort_games(&mut games);
        Ok((games, excluded))
    }
}

const SCHEMA: i64 = 2;

pub struct LaunchRecord {
    pub name: String,
    pub at: String,
    pub ok: bool,
    pub plays: u64,
    pub seconds: u64,
    pub message: String,
}

fn game_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Game> {
    Ok(Game {
        name: row.get(0)?,
        title: row.get(1)?,
        year: row.get(2)?,
        maker: row.get(3)?,
        parent: row.get(4)?,
        players: row.get(5)?,
        buttons: row.get(6)?,
        controls: row.get(7)?,
        rotate: row.get(8)?,
    })
}

fn sort_games(games: &mut [Game]) {
    games.sort_by_cached_key(|game| (game.title.to_lowercase(), game.name.clone()));
}

pub fn demo() -> Vec<Game> {
    [
        ("afterimage", "Afterimage", "1984", "Vector Works", 2, 2, "joystick 8-way", 0),
        ("copper_circuit", "Copper Circuit (World, rev B)", "1986", "Cinder Studio", 1, 1, "trackball", 0),
        ("glacier_line", "Glacier Line", "1983", "Northstar Labs", 2, 0, "joystick 4-way", 90),
        ("night_freight", "Night Freight", "1985", "Cinder Studio", 1, 3, "analog stick", 0),
        ("signal_drift", "Signal Drift", "1987", "Vector Works", 2, 6, "joystick 8-way", 0),
        ("solar_relay", "Solar Relay", "1982", "Northstar Labs", 2, 1, "joystick 8-way", 270),
        ("tidal_engine", "Tidal Engine", "1988", "Cinder Studio", 4, 3, "joystick 8-way", 0),
    ]
    .into_iter()
    .map(|(name, title, year, maker, players, buttons, controls, rotate)| Game {
        name: name.into(),
        title: title.into(),
        year: year.into(),
        maker: maker.into(),
        players,
        buttons,
        controls: controls.into(),
        rotate,
        ..Game::default()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_favorites_and_recent_survive_reopen() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let db = directory.path().join("state.sqlite3");
        let store = Store::open(&db)?;
        let mut saved = store.load()?;
        saved.view = View::Favorites;
        saved.selected[1] = "gridlee".into();
        store.save_focus(&saved)?;
        assert!(store.toggle_favorite("gridlee")?);
        store.mark_played("alienar")?;
        store.mark_played("gridlee")?;
        store.mark_played("alienar")?;
        drop(store);
        let store = Store::open(&db)?;
        let restored = store.load()?;
        assert!(restored.view == View::Favorites);
        assert_eq!(restored.selected[1], "gridlee");
        assert!(restored.favorites.contains("gridlee"));
        assert_eq!(restored.recent, ["alienar", "gridlee"]);
        assert!(!store.toggle_favorite("gridlee")?);
        Ok(())
    }
}
