//! `insert-pizza mcp`: a Model Context Protocol server over stdio. The same tools
//! are served over the home network by `remote`, when the owner turns it on.
//!
//! Its tools inspect the library,
//! diagnose launches and change settings. Every change goes through the same
//! validation as the selector's options screen and is journaled for undo.
//! Changes apply at the next game launch; the running selector picks up
//! favorites and settings live.

use crate::{
    data_files,
    library::{LaunchRecord, Store},
    mame::{Game, GraphicsView, LabPlan, Mame},
    media, mods,
    scores::{self, Scores},
    settings::{self, Scope},
    setup, snaps,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, Write},
    net::{IpAddr, ToSocketAddrs},
    path::PathBuf,
};

const PROTOCOLS: &[&str] = &["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Insert Pizza is an arcade cabinet frontend for standalone MAME. \
Use list_games / get_game to find games (short names like 'mspacman' or titles). \
get_settings shows every setting with its allowed values, its effective value and where it comes from \
(default, global, or a per-game override). change_setting validates and applies a change for all games or one game; \
it takes effect at the next launch and can be reverted with undo_last_change. \
Keyboard inputs are MAME tokens for physical key positions on a US QWERTY layout (KEYCODE_Z is the key left of X); \
get_settings returns how those keys are labelled on the owner's keyboard. \
For per-game controls, call get_game first: it lists the game's real control names and current sequences \
once the game has been played. When a game fails to start, call diagnose_game. \
get_high_scores reads the score tables MAME saved, decoded per game. \
Games can be modded (texts, colours, graphics, values in memory) without touching the ROM files: \
inspect_game_memory finds where things are, try_game_mod shows the result as screenshots, \
save_game_mod keeps a mod for every launch, switch_game_mods brings back the original game. \
Mods can also put the owner's photos in a game (list_pictures: they drop photos on the Insert Pizza window) \
as a backdrop or as stickers over the game, and speak voice lines made on this computer; \
stickers and voices can wait for a moment of play found with find_game_numbers (a score, hits, a stage). \
To repaint the game's own graphics (sprites, logos, letters), read its driver in MAME's source (get_game gives the link) \
to learn where and how its graphics are stored, look at them with view_game_graphics, then paint them with draw changes. \
Nothing here can lose the owner's data: settings changes are journaled (undo_last_change), and the whole setup \
(settings, favorites, high scores, saves, controls) can be saved and loaded with save_setup / load_setup; \
loading always saves the current setup first, and automatic copies are listed by list_setups. \
Never edit MAME's own files: use these tools.";

pub struct Server {
    data: PathBuf,
    store: Store,
    mame_path: PathBuf,
    allow_other: bool,
    /// Requests come over the home network: tools take no paths on this
    /// computer, only pictures and files sent with the request.
    network: bool,
}

pub fn serve(data: PathBuf, mame_path: PathBuf, allow_other: bool) -> Result<()> {
    let mut server = Server::open(data, mame_path, allow_other)?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.reply(&line) {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

impl Server {
    pub fn open(data: PathBuf, mame_path: PathBuf, allow_other: bool) -> Result<Server> {
        fs::create_dir_all(&data)?;
        let data = crate::platform::canonical(&data)?;
        let store = Store::open(&data.join(setup::DATABASE))?;
        Ok(Server {
            data,
            store,
            mame_path,
            allow_other,
            network: false,
        })
    }

    /// Serve requests from the home network rather than from this computer.
    pub fn over_network(&mut self) {
        self.network = true;
    }

    /// A file on this computer named by the assistant: only over stdio, where
    /// the assistant runs here with the owner's own rights anyway.
    fn local_file(&self, key: &str, path: &str) -> Result<PathBuf> {
        ensure!(
            !self.network,
            "{key}: over the network, files on the arcade's computer are out of reach. Send the file itself (base64), \
             use a picture name from list_pictures, or ask the owner to drop it on the Insert Pizza window."
        );
        Ok(PathBuf::from(path.trim()))
    }

    /// Answers one JSON-RPC message or batch, whatever carried it (stdio or
    /// the network). None when there is nothing to send back: notifications.
    pub fn reply(&mut self, text: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|message| self.handle(message)).collect();
                (!replies.is_empty()).then(|| Value::Array(replies))
            }
            Ok(message) => self.handle(&message),
            Err(error) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {error}") }
            })),
        }
    }
}

impl Server {
    fn handle(&mut self, message: &Value) -> Option<Value> {
        let method = message.get("method")?.as_str()?;
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        // Notifications get no reply.
        let id = id?;
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => Ok(self.call(&params)),
            "resources/list" => Ok(json!({ "resources": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
            }
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(PROTOCOLS[0]);
        let version = if PROTOCOLS.contains(&requested) {
            requested
        } else {
            PROTOCOLS[0]
        };
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": {
                "name": "insert-pizza",
                "title": "Insert Pizza arcade",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": INSTRUCTIONS
        })
    }

    fn call(&mut self, params: &Value) -> Value {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
        let outcome = match name {
            "status" => self.status(),
            "list_games" => self.list_games(&arguments),
            "get_game" => self.get_game(&arguments),
            "diagnose_game" => self.diagnose_game(&arguments),
            "get_high_scores" => self.get_high_scores(&arguments),
            "check_game_speed" => self.check_game_speed(&arguments),
            "inspect_game_memory" => self.inspect_game_memory(&arguments),
            "try_game_mod" => self.try_game_mod(&arguments),
            "find_game_numbers" => self.find_game_numbers(&arguments),
            "view_game_graphics" => self.view_game_graphics(&arguments),
            "list_pictures" => self.list_pictures(),
            "add_picture" => self.add_picture(&arguments),
            "save_game_mod" => self.save_game_mod(&arguments),
            "switch_game_mods" => self.switch_game_mods(&arguments),
            "delete_game_mod" => self.delete_game_mod(&arguments),
            "export_game_mod" => self.export_game_mod(&arguments),
            "import_game_mod" => self.import_game_mod(&arguments),
            "get_settings" => self.get_settings(&arguments),
            "change_setting" => self.change_setting(&arguments),
            "reset_setting" => self.reset_setting(&arguments),
            "undo_last_change" => self.undo(),
            "set_favorite" => self.set_favorite(&arguments),
            "reset_mame_controls" => self.reset_mame_controls(&arguments),
            "download_free_games" => self.download_free_games(&arguments),
            "list_setups" => self.list_setups(),
            "save_setup" => self.save_setup(&arguments),
            "load_setup" => self.load_setup(&arguments),
            other => Err(anyhow::anyhow!("Unknown tool {other}")),
        };
        match outcome {
            Ok(mut value) => {
                // Screenshots travel as images next to the text.
                let pictures = value.as_object_mut().and_then(|object| object.remove(IMAGES));
                let mut content = vec![json!({ "type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default() })];
                for data in pictures.as_ref().and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    content.push(json!({ "type": "image", "data": data, "mimeType": "image/png" }));
                }
                json!({ "content": content, "structuredContent": value, "isError": false })
            }
            Err(error) => json!({
                "content": [{ "type": "text", "text": format!("{error:#}") }],
                "isError": true
            }),
        }
    }

    fn library(&self) -> Result<(String, Vec<Game>, usize)> {
        self.store.cached_library()?.context(
            "The library has not been checked yet. Open Insert Pizza once so it can audit the ROM folder.",
        )
    }

    fn mame(&self) -> Result<Mame> {
        Mame::open(&self.mame_path, &self.data, self.allow_other)
    }

    /// Accept a short name, or a title fragment that matches one game.
    fn resolve(&self, query: &str) -> Result<Game> {
        let (_, games, _) = self.library()?;
        let query = query.trim();
        if let Some(game) = games.iter().find(|game| game.name == query) {
            return Ok(game.clone());
        }
        let lower = query.to_lowercase();
        let matches: Vec<&Game> = games
            .iter()
            .filter(|game| game.title.to_lowercase().contains(&lower))
            .collect();
        match matches.as_slice() {
            [game] => Ok((*game).clone()),
            [] => bail!("No playable game matches {query:?}. Use list_games."),
            many => bail!(
                "{query:?} matches several games: {}",
                many.iter()
                    .take(12)
                    .map(|game| format!("{} ({})", game.name, game.title))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn status(&self) -> Result<Value> {
        let library = self.store.cached_library()?;
        let saved = self.store.load()?;
        Ok(json!({
            "insert_pizza": env!("CARGO_PKG_VERSION"),
            "data_folder": self.data,
            "rom_folder": self.data.join("roms"),
            "mame_build": library.as_ref().map(|(build, _, _)| build.clone()),
            "playable_games": library.as_ref().map(|(_, games, _)| games.iter().filter(|game| game.playable()).count()),
            "games_to_fix": library.as_ref().map(|(_, games, _)| games.iter().filter(|game| !game.playable()).count()),
            "excluded_sets": library.as_ref().map(|(_, _, skipped)| *skipped),
            "favorites": saved.favorites.len(),
            "settings": values(&settings::effective(self.store.connection(), None)?),
            "games_with_overrides": settings::customized_games(self.store.connection())?,
            "last_launch": self.store.last_launch()?.map(|record| launch_json(&record)),
            "failed_launches": self.store.failed_launches()?.iter().map(launch_json).collect::<Vec<_>>(),
        }))
    }

    fn list_games(&self, arguments: &Value) -> Result<Value> {
        let (build, games, _) = self.library()?;
        let version = crate::mame::version_of(&build);
        let saved = self.store.load()?;
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let filter = arguments.get("filter").and_then(Value::as_str).unwrap_or("all");
        let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
        let customized = settings::customized_games(self.store.connection())?;
        let failed: Vec<String> = self
            .store
            .failed_launches()?
            .into_iter()
            .map(|record| record.name)
            .collect();
        let ordered: Vec<&Game> = if filter == "recent" {
            saved
                .recent
                .iter()
                .filter_map(|name| games.iter().find(|game| &game.name == name))
                .collect()
        } else {
            games.iter().collect()
        };
        let matching: Vec<Value> = ordered
            .into_iter()
            .filter(|game| match filter {
                "favorites" => saved.favorites.contains(&game.name),
                "failed" => failed.contains(&game.name),
                "to_fix" => !game.playable(),
                "customized" => customized.contains(&game.name),
                "vertical" => game.vertical(),
                "two_players" => game.players >= 2,
                _ => true,
            })
            .filter(|game| {
                query.is_empty()
                    || game.name.contains(&query)
                    || game.title.to_lowercase().contains(&query)
                    || game.maker.to_lowercase().contains(&query)
                    || game.year.contains(&query)
                    || game.controls.contains(&query)
            })
            .map(|game| {
                let mut value = game_json(game, version);
                value["favorite"] = json!(saved.favorites.contains(&game.name));
                value
            })
            .collect();
        Ok(json!({
            "count": matching.len(),
            "games": matching.into_iter().take(limit).collect::<Vec<_>>(),
        }))
    }

    fn get_game(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let saved = self.store.load()?;
        let controls = fs::read_to_string(self.data.join("controls").join(format!("{}.json", game.name)))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let mame_cfg = self.data.join("cfg").join(format!("{}.cfg", game.name));
        let mame_remaps = fs::read_to_string(&mame_cfg).is_ok_and(|text| text.contains("<input>"));
        let build = self.library()?.0;
        let mut value = game_json(&game, crate::mame::version_of(&build));
        value["favorite"] = json!(saved.favorites.contains(&game.name));
        value["settings"] = values(&settings::effective(self.store.connection(), Some(&game.name))?);
        value["controls"] = controls.unwrap_or_else(|| {
            json!("Not known yet: Insert Pizza learns the game's control names the first time it is played.")
        });
        value["mame_menu_remaps"] = json!(if mame_remaps {
            "This game has controls remapped in MAME's own menu (cfg file). They take precedence over Insert Pizza settings; reset_mame_controls removes them."
        } else {
            "none"
        });
        value["mods"] = json!(mods::list(self.store.connection(), &game.name)?.iter().map(mods::to_json).collect::<Vec<_>>());
        value["launches"] = self
            .store
            .launch(&game.name)?
            .map_or(Value::Null, |record| launch_json(&record));
        value["picture"] = json!(snaps::art_path(&self.data, &game.name, &game.parent));
        if let Ok(Some(source)) = self.mame().and_then(|mame| mame.driver_source(&game.name)) {
            value["mame_driver_source"] = json!(source);
        }
        Ok(value)
    }

    fn get_high_scores(&self, arguments: &Value) -> Result<Value> {
        let (_, games, _) = self.library()?;
        let wanted = match arguments.get("game").and_then(Value::as_str).filter(|text| !text.trim().is_empty()) {
            Some(query) => {
                // A game that is no longer in the library may still have scores.
                let name = match self.resolve(query) {
                    Ok(game) => game.name,
                    Err(_) if crate::mame::valid_name(query) => query.to_owned(),
                    Err(error) => return Err(error),
                };
                vec![name]
            }
            None => Vec::new(),
        };
        let single = !wanted.is_empty();
        let found = scores::read(&self.mame()?, &self.data, &wanted)?;
        let title = |name: &str| games.iter().find(|game| game.name == name).map(|game| game.title.clone());
        let mut readable = Vec::new();
        let mut unreadable = Vec::new();
        for (name, result) in &found {
            match result {
                Scores::Read { tables, text } => readable.push(json!({
                    "game": name,
                    "title": title(name),
                    "best": result.best().map(|record| json!({ "score": record.score, "name": record.name })),
                    "tables": tables.iter().map(|table| json!({ "columns": table.columns, "rows": table.rows })).collect::<Vec<_>>(),
                    "as_shown": text,
                })),
                Scores::Unreadable(reason) => {
                    let (bytes, definition) = scores::raw(&self.data, name);
                    // NVRAM alone often holds settings, not scores: only list
                    // games with a score file, unless one game was asked for.
                    if bytes.is_none() && !single {
                        continue;
                    }
                    unreadable.push(json!({
                        "game": name,
                        "title": title(name),
                        "why": reason,
                        "saved_bytes_hex": bytes,
                        "hi2txt_definition": definition,
                    }));
                }
            }
        }
        Ok(json!({
            "games": readable,
            "not_decoded": unreadable,
            "how_scores_are_saved": "Scores are saved when a game ends, with the 'save high scores' setting on (MAME's hiscore plugin); some games keep them in their own NVRAM. Decoding uses the hi2txt definitions (about 3,000 games). For a game in not_decoded you can read saved_bytes_hex yourself with its hi2txt_definition.",
        }))
    }

    fn check_game_speed(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let mame = self.mame()?;
        const SECONDS: u32 = 15;
        let limit = std::time::Duration::from_secs(120);
        let speed = mame.benchmark(&game.name, SECONDS, limit)?;
        let original = mame.refresh_rate(&game.name)?;
        let verdict = match speed {
            None => "too slow: this computer could not emulate the game anywhere near full speed",
            Some(speed) if speed < 100.0 => "too slow: the game will run slower than the original and stutter",
            Some(speed) if speed < 150.0 => "just enough: full speed, but a CRT effect or work in the background can make it stutter",
            Some(_) => "comfortable: full original speed with plenty to spare",
        };
        // How the game's frames fall on each screen the selector last saw.
        let screens: Vec<Value> = self
            .store
            .get_value("environment")?
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|environment| environment.get("displays").and_then(Value::as_array).cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|display| {
                let screen = display.get("refresh_hz")?.as_f64().filter(|hz| *hz > 1.0)?;
                let game_hz = original?;
                let per_frame = (screen / game_hz).round().max(1.0);
                let beat = (screen - per_frame * game_hz).abs();
                Some(json!({
                    "screen": display.get("name"),
                    "screen_refresh_hz": (screen * 100.0).round() / 100.0,
                    "a_frame_shows_twice_every_seconds": (beat > 0.01).then(|| (100.0 / beat).round() / 100.0),
                }))
            })
            .collect();
        Ok(json!({
            "game": game.name,
            "title": game.title,
            "original_refresh_hz": original,
            "speed_percent": speed.map(|speed| speed.round()),
            "measured_over_emulated_seconds": SECONDS,
            "verdict": verdict,
            "screens": screens,
            "how_speed_works": "MAME plays every game at its original speed, to the thousandth of a hertz (Pac-Man's board runs at 60.606 Hz, not 60), and keeps the sound in step. speed_percent is how much faster than that this computer can emulate the game with nothing else to do: 100 is just enough, 1000 is ten times more than needed. A screen at a fixed 60 Hz cannot show a 59.64 Hz game perfectly: now and then one frame stays up twice (a_frame_shows_twice_every_seconds). A variable refresh rate screen (VRR, FreeSync, G-Sync, ProMotion) removes that.",
        }))
    }

    fn inspect_game_memory(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let (start_at, coin_only) = start_plan(arguments, false)?;
        let peek = match arguments.get("cpu").and_then(Value::as_str) {
            Some(cpu) => {
                let probe = mods::parse(&json!({ "name": "x", "changes": [{
                    "cpu": cpu,
                    "space": arguments.get("space").cloned().unwrap_or(json!("program")),
                    "address": arguments.get("address").cloned().unwrap_or(json!(0)),
                    "bytes_hex": "00",
                }] }))?;
                let Some(mods::Change::Poke { cpu, space, address, .. }) = probe.changes.into_iter().next() else {
                    bail!("cpu, space and address could not be read");
                };
                let at = arguments.get("at_seconds").and_then(Value::as_f64).unwrap_or(1.0);
                ensure!((0.0..=300.0).contains(&at), "at_seconds: 0 to 300");
                Some(crate::mame::Peek {
                    cpu,
                    space,
                    address,
                    length: arguments.get("length").and_then(Value::as_u64).unwrap_or(256).clamp(1, 4096),
                    at,
                })
            }
            None => None,
        };
        let run = self.mame()?.lab(&game.name, &LabPlan { start_at, coin_only, dump: true, peek: peek.as_ref(), ..LabPlan::default() })?;
        let mut regions = Vec::new();
        let mut dumps: Vec<(String, Vec<u8>)> = Vec::new();
        let mut cpus = Vec::new();
        let mut palettes: Vec<Value> = Vec::new();
        let mut inputs = Vec::new();
        for line in run.listing.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["region", tag, size, file] => {
                    regions.push(json!({ "region": tag, "size": size.parse::<u64>().unwrap_or(0) }));
                    if !file.is_empty() {
                        if let Ok(bytes) = fs::read(file) {
                            dumps.push(((*tag).to_owned(), bytes));
                        }
                    }
                }
                ["space", cpu, name, _] => cpus.push(json!({ "cpu": cpu, "space": name })),
                ["palette", tag, pens, table] => palettes.push(json!({
                    "palette": tag,
                    "pens": pens.parse::<u64>().unwrap_or(0),
                    "colour_table_entries": table.parse::<u64>().unwrap_or(0),
                    "colour_table": [],
                    "first_pens": [],
                })),
                ["color", tag, kind, index, rgb, rest @ ..] => {
                    let list = if *kind == "indirect" { "colour_table" } else { "first_pens" };
                    let entry = rest.first().filter(|entry| !entry.starts_with('-'));
                    if let Some(palette) = palettes.iter_mut().find(|palette| palette["palette"] == *tag) {
                        if let Some(colours) = palette[list].as_array_mut() {
                            colours.push(json!(match entry {
                                Some(entry) => format!("{index}: #{rgb} (table entry {entry})"),
                                None => format!("{index}: #{rgb}"),
                            }));
                        }
                    }
                }
                ["input", port, name] => inputs.push(format!("{port} {name}")),
                _ => {}
            }
        }
        regions.sort_by_key(|region| region["region"].as_str().unwrap_or_default().to_owned());
        dumps.sort_by(|a, b| a.0.cmp(&b.0));
        inputs.sort();
        let context = |bytes: &[u8], at: usize, length: usize| {
            let start = at.saturating_sub(16);
            let end = (at + length + 16).min(bytes.len());
            let window = &bytes[start..end];
            json!({
                "from_offset": format!("0x{start:x}"),
                "hex": mods::to_hex(window),
                "as_ascii": window.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect::<String>(),
            })
        };
        let mut found = Vec::new();
        // A search looks in the region asked for, or in all of them; it shows
        // 20 hits per region and says how many there are in all.
        let wanted = arguments.get("region").and_then(Value::as_str);
        if let Some(region) = wanted {
            ensure!(dumps.iter().any(|(tag, _)| tag == region), "No region {region} (see regions)");
        }
        let searched: Vec<&(String, Vec<u8>)> = dumps.iter().filter(|(tag, _)| wanted.is_none_or(|region| region == tag)).collect();
        let mut more = Vec::new();
        if let Some(text) = arguments.get("find_text").and_then(Value::as_str).filter(|text| !text.is_empty()) {
            for (tag, bytes) in searched.iter().copied() {
                let total = bytes.windows(text.len()).filter(|window| *window == text.as_bytes()).count();
                if total > 20 {
                    more.push(format!("{tag}: {total} matches, the first 20 shown"));
                }
                for (at, _) in bytes.windows(text.len()).enumerate().filter(|(_, window)| *window == text.as_bytes()).take(20) {
                    found.push(json!({ "region": tag, "offset": format!("0x{at:x}"), "kind": "ascii", "around": context(bytes, at, text.len()) }));
                }
                let exact: Vec<String> = found.iter().filter(|hit| hit["region"] == *tag).filter_map(|hit| hit["offset"].as_str().map(str::to_owned)).collect();
                for (at, a_code) in mods::relative_search(bytes, text.trim(), 20) {
                    if exact.contains(&format!("0x{at:x}")) {
                        continue;
                    }
                    found.push(json!({
                        "region": tag,
                        "offset": format!("0x{at:x}"),
                        "kind": if a_code == i32::from(b'A') {
                            "ASCII letters, spaces or punctuation coded the game's way".to_owned()
                        } else {
                            format!("the game's own letter codes: 'A' is 0x{:02x}", a_code.rem_euclid(256))
                        },
                        "around": context(bytes, at, text.trim().len()),
                    }));
                }
            }
        }
        if let Some(pattern) = arguments.get("find_hex").and_then(Value::as_str).filter(|text| !text.is_empty()) {
            let pattern = mods::parse(&json!({ "name": "x", "changes": [{ "region": ":x", "find_hex": pattern, "replace_hex": pattern }] }))
                .ok()
                .and_then(|game_mod| match game_mod.changes.into_iter().next() {
                    Some(mods::Change::Replace { find, .. }) => Some(find),
                    _ => None,
                })
                .context("find_hex must be hex bytes, like \"48 49 47 48\"")?;
            for (tag, bytes) in searched.iter().copied() {
                let total = bytes.windows(pattern.len()).filter(|window| *window == pattern.as_slice()).count();
                if total > 20 {
                    more.push(format!("{tag}: {total} matches, the first 20 shown"));
                }
                for (at, _) in bytes.windows(pattern.len()).enumerate().filter(|(_, window)| *window == pattern.as_slice()).take(20) {
                    found.push(json!({ "region": tag, "offset": format!("0x{at:x}"), "kind": "hex", "around": context(bytes, at, pattern.len()) }));
                }
            }
        }
        if found.len() > 60 {
            more.push(format!("{} hits in all, the first 60 shown", found.len()));
            found.truncate(60);
        }
        let more = if more.is_empty() {
            Value::Null
        } else {
            json!(format!("{}. Search a longer piece, or dump the region around the offsets.", more.join("; ")))
        };
        let hex_lines = |bytes: &[u8], first: usize| -> Vec<String> {
            bytes
                .chunks(16)
                .enumerate()
                .map(|(row, chunk)| {
                    let ascii: String = chunk.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
                    format!("{:06x}  {:<48} {ascii}", first + row * 16, chunk.iter().map(|b| format!("{b:02x} ")).collect::<String>())
                })
                .collect()
        };
        let mut dump = Value::Null;
        if let Some(peek) = &peek {
            let bytes = run.peek.as_ref().with_context(|| format!("Could not read {} {} at 0x{:x}", peek.cpu, peek.space, peek.address))?;
            dump = json!({
                "cpu": peek.cpu,
                "space": peek.space,
                "at_seconds": peek.at,
                "game_started_at": start_at,
                "lines": hex_lines(bytes, peek.address as usize),
            });
        } else if let Some(region) = wanted.filter(|_| found.is_empty() || arguments.get("offset").is_some()) {
            let bytes = &dumps.iter().find(|(tag, _)| tag == region).with_context(|| format!("No region {region} (see regions)"))?.1;
            let offset = match arguments.get("offset") {
                Some(Value::String(text)) => u64::from_str_radix(text.trim_start_matches("0x"), 16).ok(),
                Some(value) => value.as_u64(),
                None => Some(0),
            }
            .context("offset: a number, or hex like \"0x3700\"")? as usize;
            let length = arguments.get("length").and_then(Value::as_u64).unwrap_or(256).min(4096) as usize;
            ensure!(offset < bytes.len(), "offset is past the end of {region} ({} bytes)", bytes.len());
            let end = (offset + length).min(bytes.len());
            let lines: Vec<String> = bytes[offset..end]
                .chunks(16)
                .enumerate()
                .map(|(row, chunk)| {
                    let ascii: String = chunk.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' }).collect();
                    format!("{:06x}  {:<48} {ascii}", offset + row * 16, chunk.iter().map(|b| format!("{b:02x} ")).collect::<String>())
                })
                .collect();
            dump = json!({ "region": region, "lines": lines });
        }
        // Keep answers small (an AI app's conversation fills up): colours
        // only when asked, and a search or a dump answers just that.
        let colours = arguments.get("colours").and_then(Value::as_bool).unwrap_or(false);
        if !colours {
            for palette in &mut palettes {
                if let Some(fields) = palette.as_object_mut() {
                    fields.remove("colour_table");
                    fields.remove("first_pens");
                }
            }
        }
        let focused = ["find_text", "find_hex", "region", "cpu"].iter().any(|key| arguments.get(*key).is_some_and(|value| !value.is_null()));
        if focused && !colours {
            return Ok(json!({
                "game": game.name,
                "found": found,
                "found_more": more,
                "dump": dump,
                "note": "Only what was asked. Call with just the game for its regions, CPUs, palettes and inputs; colours: true lists each palette's colours.",
            }));
        }
        Ok(json!({
            "game": game.name,
            "title": game.title,
            "regions": regions,
            "cpu_spaces": cpus,
            "palettes": palettes,
            "inputs": inputs,
            "found": found,
            "found_more": more,
            "dump": dump,
            "colours": if colours { "listed" } else { "colours: true lists each palette's colours (view_game_graphics already gives the colours of what it draws)" },
            "how_to_mod": "Regions hold the game's ROMs as MAME loaded them (decrypted): program code and texts (usually :maincpu), graphics (gfx*), colour PROMs. Texts are often in the game's own letter codes: find_text also looks for those ('own letter codes'). Try a change with try_game_mod and look at the screenshots, then keep it with save_game_mod. If the screenshots go black or the game resets, apply the changes later (after_seconds 3 or more): many games test their memory and ROMs at power-on. To find a sprite's colour code, read the sprite table in live memory during play (cpu + address + start_game).",
        }))
    }

    /// A mod's backdrop as the AI gives it (a photo by path, URL or base64,
    /// or keep: the saved mod's picture) made into the stored pixel picture.
    fn with_backdrop(&self, game: &str, arguments: &Value) -> Result<Value> {
        let mut body = arguments.clone();
        let Some(backdrop) = arguments.get("backdrop").filter(|value| !value.is_null()) else { return Ok(body) };
        if backdrop.get("pixels_png_base64").is_some() {
            return Ok(body);
        }
        if backdrop.get("keep").and_then(Value::as_bool) == Some(true) {
            let name = arguments.get("name").and_then(Value::as_str).unwrap_or_default();
            let kept = mods::list(self.store.connection(), game)?
                .into_iter()
                .find(|game_mod| game_mod.name == name)
                .and_then(|game_mod| game_mod.backdrop)
                .with_context(|| format!("backdrop keep: {game} has no saved mod named {name:?} with a backdrop"))?;
            body["backdrop"] = mods::backdrop_json(&kept);
            return Ok(body);
        }
        let text = |key: &str| backdrop.get(key).and_then(Value::as_str).filter(|value| !value.trim().is_empty());
        let picture = if let Some(name) = text("picture") {
            media::picture(&self.data, name)?
        } else if let Some(path) = text("image_path") {
            let path = self.local_file("image_path", path)?;
            let size = fs::metadata(&path).with_context(|| format!("No picture at {}", path.display()))?.len();
            ensure!(size <= MAX_PICTURE, "The picture is too large (40 MB at most)");
            fs::read(&path)?
        } else if let Some(url) = text("image_url") {
            download_picture(url.trim())?
        } else if let Some(encoded) = text("image_base64") {
            mods::from_base64(encoded)?
        } else {
            bail!("backdrop: give picture (a name from list_pictures), image_path (a PNG or JPEG on the arcade's computer), image_url or image_base64");
        };
        let (vertical, screens) = self.mame()?.display_shape(game)?;
        ensure!(screens == 1, "Backdrops work on games with one screen; {game} has {screens}");
        let number = |key: &str, default: u64| backdrop.get(key).and_then(Value::as_u64).unwrap_or(default).min(1000) as u32;
        let made = mods::pixelate(&picture, vertical, number("pixels", 64), number("brightness", 40))?;
        body["backdrop"] = mods::backdrop_json(&made);
        Ok(body)
    }

    /// What the AI sends, made ready to store: the backdrop and stickers
    /// made from the owner's pictures, the voice lines spoken. Also returns
    /// the new stickers, to show them.
    fn prepare(&self, game: &str, arguments: &Value) -> Result<(Value, Vec<Vec<u8>>)> {
        let mut body = self.with_backdrop(game, arguments)?;
        let saved = mods::list(self.store.connection(), game)?;
        let kept = mods::kept_media(&saved);
        let mut previews = Vec::new();
        let Some(changes) = body.get_mut("changes").and_then(Value::as_array_mut) else { return Ok((body, previews)) };
        for (index, change) in changes.iter_mut().enumerate() {
            let n = index + 1;
            let Some(object) = change.as_object_mut() else { continue };
            if let Some(draw) = object.get_mut("draw").and_then(Value::as_object_mut) {
                let picture = draw.remove("picture");
                let text = draw.remove("text");
                if picture.is_some() || text.is_some() {
                    let layout = mods::parse_layout(&Value::Object(draw.clone())).with_context(|| format!("change {n}"))?;
                    let planes = layout.planes.len();
                    let rows = if let Some(text) = text {
                        let words = text.as_str().with_context(|| format!("change {n}: draw.text is a string"))?;
                        let pen = draw.get("pen").and_then(Value::as_u64).with_context(|| format!("change {n}: draw.pen is the pen of the letters"))?;
                        let outline = draw.get("outline_pen").and_then(Value::as_u64);
                        let scale = draw.get("scale").and_then(Value::as_u64).unwrap_or(1).min(100) as u32;
                        media::text_pens(words, pen as u8, outline.map(|pen| pen as u8), scale)?
                    } else {
                        let name = picture.as_ref().and_then(Value::as_str).with_context(|| format!("change {n}: draw.picture is a name from list_pictures"))?;
                        let photo = media::picture(&self.data, name)?;
                        let colours = pen_colours(draw.get("colours")).with_context(|| format!("change {n}"))?;
                        let x = draw.get("x").and_then(Value::as_u64).unwrap_or(0) as u32;
                        let y = draw.get("y").and_then(Value::as_u64).unwrap_or(0) as u32;
                        let width = draw.get("width").and_then(Value::as_u64).map_or(layout.width.saturating_sub(x), |w| w as u32);
                        let height = draw.get("height").and_then(Value::as_u64).map_or(layout.height.saturating_sub(y), |h| h as u32);
                        media::to_pens(&photo, width, height, &colours).with_context(|| format!("change {n}"))?
                    };
                    draw.insert("rows".into(), mods::rows_json(&rows, planes));
                }
            }
            if let Some(sticker) = object.remove("sticker") {
                let png = if let Some(hash) = sticker.get("kept").and_then(Value::as_str) {
                    kept.get(hash)
                        .cloned()
                        .with_context(|| format!("change {n}: {game} has no saved sticker {hash}: make it again from a picture"))?
                } else if let Some(name) = sticker.get("picture").and_then(Value::as_str) {
                    let photo = media::picture(&self.data, name)?;
                    let pixels = sticker.get("pixels").and_then(Value::as_u64).unwrap_or(40).min(1000) as u32;
                    let round = sticker.get("shape").and_then(Value::as_str).unwrap_or("round") != "square";
                    let caption = sticker.get("caption").and_then(Value::as_str);
                    let (png, ..) = media::sticker(&photo, pixels, round, caption).with_context(|| format!("change {n}"))?;
                    previews.push(png.clone());
                    png
                } else {
                    bail!("change {n}: sticker needs picture (a name from list_pictures) or kept");
                };
                object.insert("sticker_png_base64".into(), json!(mods::to_base64(&png)));
            }
            let Some(text) = object.get("say").and_then(Value::as_str).map(str::to_owned) else { continue };
            if object.contains_key("voice_wav_base64") {
                continue;
            }
            let voice = object.get("voice").and_then(Value::as_str).unwrap_or("arcade").to_owned();
            let french = object.get("language").and_then(Value::as_str).is_some_and(|language| language.starts_with("fr"));
            // The same line already spoken: keep its sound.
            let hash = object.remove("kept_sound");
            let same = saved.iter().flat_map(|game_mod| &game_mod.changes).find_map(|change| match change {
                mods::Change::Say { text: said, voice: by, wav, .. }
                    if *said == text && *by == voice && hash.as_ref().and_then(Value::as_str) == Some(mods::fingerprint(wav).as_str()) =>
                {
                    Some(wav.clone())
                }
                _ => None,
            });
            let wav = match same {
                Some(wav) => wav,
                None => media::speak(&text, &voice, french).with_context(|| format!("change {n}"))?,
            };
            object.insert("voice".into(), json!(voice));
            object.insert("voice_wav_base64".into(), json!(mods::to_base64(&wav)));
        }
        Ok((body, previews))
    }

    fn try_game_mod(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let (arguments, previews) = self.prepare(&game.name, arguments)?;
        let arguments = &arguments;
        let mut tried: Vec<mods::Mod> = if arguments.get("with_saved_mods").and_then(Value::as_bool).unwrap_or(true) {
            mods::enabled(self.store.connection(), &game.name)?
        } else {
            Vec::new()
        };
        let candidate = match arguments.get("changes").or(arguments.get("backdrop")) {
            Some(_) => {
                let mut body = arguments.clone();
                body["name"] = json!("trying");
                let candidate = mods::parse(&body)?;
                tried.retain(|game_mod| game_mod.name != candidate.name);
                tried.push(candidate.clone());
                Some(candidate)
            }
            None => None,
        };
        let shots: Vec<f64> = match arguments.get("screenshots_at").and_then(Value::as_array) {
            Some(moments) => moments.iter().filter_map(Value::as_f64).take(6).collect(),
            None => vec![4.0, 10.0],
        };
        ensure!(shots.iter().all(|at| (0.0..=300.0).contains(at)), "screenshots_at: seconds between 0 and 300");
        let press = names(arguments, "press")?;
        let (start_at, coin_only) = start_plan(arguments, !press.is_empty())?;
        let plan = LabPlan { mods: &tried, shots: &shots, start_at, coin_only, hold: &press, ..LabPlan::default() };
        let run = self.mame()?.lab(&game.name, &plan)?;
        // Stickers shown and lines spoken: "say 1_2<TAB>12.34" lines.
        let moments: Vec<Value> = run
            .events
            .lines()
            .filter_map(|line| {
                let (what, rest) = line.split_once(' ')?;
                let (id, at) = rest.split_once('\t')?;
                let (mod_index, change_index) = id.split_once('_')?;
                let game_mod = tried.get(mod_index.parse::<usize>().ok()?.checked_sub(1)?)?;
                Some(json!({
                    "mod": game_mod.name,
                    "change": change_index.parse::<u64>().ok()?,
                    "what": if what == "say" { "spoke" } else { "sticker shown" },
                    "at_seconds": at.trim().parse::<f64>().ok()?,
                }))
            })
            .collect();
        let mut pictures: Vec<String> = run.shots.iter().filter_map(|path| screenshot_png(path).ok()).map(|png| base64(&png)).collect();
        pictures.extend(previews.iter().filter_map(|png| media::enlarge(png, 6).ok()).map(|png| base64(&png)));
        let results: Vec<Value> = run
            .report
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(3, '\t');
                let (name, number, what) = (fields.next()?, fields.next()?, fields.next()?);
                Some(json!({ "mod": name, "change": number.parse::<u64>().unwrap_or(0), "result": what }))
            })
            .collect();
        Ok(json!({
            "game": game.name,
            "tried": candidate.as_ref().map(mods::to_json),
            "with_saved_mods": tried.iter().filter(|game_mod| Some(&game_mod.name) != candidate.as_ref().map(|c| &c.name)).map(|game_mod| &game_mod.name).collect::<Vec<_>>(),
            "results": results,
            "screenshots_at": shots,
            "started_a_game_at": start_at,
            "pressed": press,
            "stickers_and_voices": moments,
            "note": format!(
                "Screenshots follow as images, in order{}. Stickers with a trigger only show while it fires: take screenshots just after the moments listed in stickers_and_voices. Nothing was saved: save_game_mod keeps the change for every launch.",
                if previews.is_empty() { String::new() } else { format!(", then the {} new sticker(s), enlarged", previews.len()) }
            ),
            IMAGES: pictures,
        }))
    }

    fn save_game_mod(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let game_mod = mods::parse(&self.prepare(&game.name, arguments)?.0)?;
        // Check every change does something before keeping it.
        let others: Vec<mods::Mod> = mods::enabled(self.store.connection(), &game.name)?
            .into_iter()
            .filter(|other| other.name != game_mod.name)
            .collect();
        let mut tried = others.clone();
        tried.push(game_mod.clone());
        // A screenshot a few seconds after the changes: a game that stops
        // (a power-on memory test that fails, a crash) shows nothing.
        let moment = game_mod.after_seconds + 6.0;
        let mame = self.mame()?;
        let run = mame.lab(&game.name, &LabPlan { mods: &tried, shots: &[moment], ..LabPlan::default() })?;
        if game_mod.backdrop.is_none() && run.shots.first().is_some_and(|shot| blank(shot)) {
            let without = mame.lab(&game.name, &LabPlan { mods: &others, shots: &[moment], ..LabPlan::default() })?;
            ensure!(
                without.shots.first().is_some_and(|shot| blank(shot)),
                "Not saved: with this mod the game shows nothing {moment} seconds in, while it shows the game without it. Many games test their memory and ROMs at power-on: apply the changes later (after_seconds 3 or more), then try again."
            );
        }
        let problems: Vec<String> = run
            .report
            .lines()
            .filter(|line| line.starts_with(&format!("{}\t", game_mod.name)))
            .filter(|line| line.contains("NOT FOUND") || line.contains("ERROR") || line.contains("SKIPPED"))
            .map(|line| line.splitn(2, '\t').nth(1).unwrap_or(line).replace('\t', ": change "))
            .collect();
        ensure!(
            problems.is_empty(),
            "Not saved: some changes do nothing in this game. {}",
            problems.join("; ")
        );
        mods::save(self.store.connection(), &game.name, &game_mod)?;
        Ok(json!({
            "game": game.name,
            "saved": mods::to_json(&game_mod),
            "message": "Saved and switched on: it applies at every launch. switch_game_mods turns it off (back to the original game) or on again.",
        }))
    }

    /// Find the numbers a game keeps while it is played (score, hits,
    /// lives, stage...): copies of its work RAM at a few moments of a game
    /// started with a coin, with buttons pressed, compared.
    fn find_game_numbers(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let start_at = arguments.get("start_at").and_then(Value::as_f64).unwrap_or(5.0).clamp(0.0, 120.0);
        let press = names(arguments, "press")?;
        let moments: Vec<f64> = match arguments.get("moments").and_then(Value::as_array) {
            Some(list) => list.iter().filter_map(Value::as_f64).take(8).collect(),
            None => [10.0, 16.0, 22.0, 28.0, 34.0, 40.0].iter().map(|after| start_at + after).collect(),
        };
        ensure!(moments.len() >= 3, "moments: 3 to 8 emulated seconds");
        let wanted: Option<Vec<u64>> = match arguments.get("values_on_screen").filter(|value| !value.is_null()) {
            Some(list) => {
                let list: Vec<u64> = list.as_array().context("values_on_screen is a list of numbers")?.iter().filter_map(Value::as_u64).collect();
                ensure!(
                    list.len() == moments.len(),
                    "values_on_screen: one number per moment ({} moments: {moments:?})",
                    moments.len()
                );
                Some(list)
            }
            None => None,
        };
        ensure!(moments.iter().all(|at| (0.0..=300.0).contains(at)), "moments: seconds between 0 and 300");
        let plan = LabPlan { shots: &moments, start_at: Some(start_at), hold: &press, ram_at: &moments, ..LabPlan::default() };
        let run = self.mame()?.lab(&game.name, &plan)?;
        let inputs: std::collections::BTreeSet<&str> = run
            .listing
            .lines()
            .filter_map(|line| line.strip_prefix("input\t")?.split_once('\t').map(|(_, name)| name))
            .collect();
        let unknown: Vec<&String> = press.iter().filter(|name| !inputs.contains(name.as_str())).collect();
        ensure!(
            unknown.is_empty(),
            "Unknown inputs {unknown:?}. This game's inputs: {}",
            inputs.iter().copied().collect::<Vec<_>>().join(", ")
        );
        let candidates = crate::mame::find_numbers(&run.ram, &moments, wanted.as_deref());
        let found = candidates.len();
        let pictures: Vec<String> = run.shots.iter().filter_map(|path| screenshot_png(path).ok()).map(|png| base64(&png)).collect();
        Ok(json!({
            "game": game.name,
            "started_a_game_at": start_at,
            "pressed": press,
            "moments": moments,
            "numbers": candidates.into_iter().take(40).collect::<Vec<_>>(),
            "looked_for": wanted.map_or(json!("numbers that went up and never down"), |values| json!({ "values_on_screen": values })),
            "found": found,
            "inputs": if press.is_empty() { inputs.iter().copied().collect::<Vec<_>>() } else { Vec::new() },
            "note": "Screenshots at each moment follow as images. Best: read the number you want on them (a hit count, a stage) and call again with the same press and moments and values_on_screen: the run is the same, so only that number is listed (scores often show an extra 0 on screen). A number that also rises without pressing anything is a timer. Use one as the when of a sticker or voice line: { cpu, space, address (or share, offset), bytes, bcd, byte_order, increases | every | becomes }.",
            IMAGES: pictures,
        }))
    }

    /// Graphics from a memory region drawn as a picture, with the game's
    /// colours: to find a sprite or letters and see them before and after
    /// painting them.
    fn view_game_graphics(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let (arguments, _) = self.prepare(&game.name, arguments)?;
        let layout = mods::parse_layout(&arguments)?;
        let planes = layout.planes.len();
        let offset = arguments.get("offset").map_or(Ok(0), |offset| mods::parse_number(offset, "offset"))?;
        let first = arguments.get("first").map_or(Ok(0), |first| mods::parse_number(first, "first"))?;
        let count = arguments.get("count").and_then(Value::as_u64).unwrap_or(1).clamp(1, 1024);
        let columns = arguments.get("columns").and_then(Value::as_u64).unwrap_or(count.min(16)).clamp(1, 64).min(count);
        // A bounded amount of graphics per call, checked before MAME runs.
        let pixels = count * u64::from(layout.width) * u64::from(layout.height);
        ensure!(
            pixels <= MAX_GRAPHICS_PIXELS,
            "That is {pixels} pixels of graphics: {MAX_GRAPHICS_PIXELS} at most per call. Ask for fewer tiles (count) or smaller ones."
        );
        let palette = match arguments.get("palette").and_then(Value::as_str) {
            Some(tag) => {
                let pens = 1u64 << planes;
                let first_pen = match (arguments.get("first_pen"), arguments.get("colour_code")) {
                    (Some(pen), _) => mods::parse_number(pen, "first_pen")?,
                    (None, Some(code)) => mods::parse_number(code, "colour_code")? * pens,
                    (None, None) => 0,
                };
                Some((tag.to_owned(), first_pen))
            }
            None => None,
        };
        let at = arguments.get("at_seconds").and_then(Value::as_f64).unwrap_or(2.0).clamp(0.0, 300.0);
        let mut tried: Vec<mods::Mod> = if arguments.get("with_saved_mods").and_then(Value::as_bool).unwrap_or(true) {
            mods::enabled(self.store.connection(), &game.name)?
        } else {
            Vec::new()
        };
        if arguments.get("changes").is_some() {
            let mut body = arguments.clone();
            body["name"] = json!("trying");
            tried.push(mods::parse(&body)?);
        }
        let view = GraphicsView {
            region: mods::parse_tag(&arguments, "region")?,
            offset,
            layout: layout.clone(),
            first,
            count,
            at,
            palette: palette.clone(),
        };
        let (start_at, coin_only) = start_plan(&arguments, false)?;
        let run = self.mame()?.lab(&game.name, &LabPlan { mods: &tried, start_at, coin_only, graphics: Some(&view), ..LabPlan::default() })?;
        let graphics = run.graphics.context("MAME did not read the graphics")?;
        let colours: Vec<u32> = if graphics.colours.len() >= 1 << planes {
            graphics.colours.clone()
        } else {
            // No palette: shades of grey.
            let top = (1u32 << planes) - 1;
            (0..=top).map(|pen| {
                let level = pen * 255 / top.max(1);
                level << 16 | level << 8 | level
            }).collect()
        };
        let (width, height) = (layout.width, layout.height);
        let gap = u32::from(count > 1);
        // The picture stays under MAX_SHEET_PIXELS: enlarged less, or refused.
        let sheet_width = columns * u64::from(width + gap);
        let sheet_height = count.div_ceil(columns) * u64::from(height + gap);
        ensure!(sheet_width * sheet_height <= MAX_SHEET_PIXELS, "The picture would be too large: ask for fewer tiles (count) or fewer columns.");
        let mut scale = (640 / sheet_width.max(1)).clamp(1, 8);
        while scale > 1 && sheet_width * sheet_height * scale * scale > MAX_SHEET_PIXELS {
            scale -= 1;
        }
        let (sheet_width, sheet_height, scale) = (sheet_width as u32, sheet_height as u32, scale as u32);
        let mut sheet = image::RgbImage::from_pixel(sheet_width * scale, sheet_height * scale, image::Rgb([60, 40, 70]));
        let per_tile = (width * height) as usize;
        for tile in 0..count as usize {
            let (left, top) = ((tile as u32 % columns as u32) * (width + gap), (tile as u32 / columns as u32) * (height + gap));
            for y in 0..height {
                for x in 0..width {
                    let pen = graphics.pens.get(tile * per_tile + (y * width + x) as usize).copied().unwrap_or(0);
                    let rgb = colours.get(pen as usize).copied().unwrap_or(0);
                    let color = image::Rgb([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
                    for dy in 0..scale {
                        for dx in 0..scale {
                            sheet.put_pixel((left + x) * scale + dx, (top + y) * scale + dy, color);
                        }
                    }
                }
            }
        }
        let mut png = Vec::new();
        sheet.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
        let mut value = json!({
            "game": game.name,
            "region": view.region,
            "offset": format!("0x{offset:x}"),
            "first": first,
            "count": count,
            "columns": columns,
            "size": format!("{width}x{height}"),
            "planes": planes,
            "colours": if palette.is_some() {
                json!(colours.iter().enumerate().map(|(pen, rgb)| json!({ "pen": pen, "rgb": format!("#{rgb:06x}") })).collect::<Vec<_>>())
            } else {
                json!("no palette given: shades of grey, pen 0 black")
            },
            "at_seconds": at,
            "with_mods": tried.iter().map(|game_mod| &game_mod.name).collect::<Vec<_>>(),
            "note": "The picture follows as an image: tiles left to right, top to bottom, enlarged. Paint with a draw change (same region, offset and layout) in try_game_mod, then look again here.",
        });
        if count == 1 && width * height <= 32768 {
            let rows: Vec<Vec<Option<u8>>> = graphics.pens[..per_tile.min(graphics.pens.len())]
                .chunks(width as usize)
                .map(|row| row.iter().map(|&pen| Some(pen)).collect())
                .collect();
            value["rows"] = mods::rows_json(&rows, planes);
        }
        value[IMAGES] = json!([base64(&png)]);
        Ok(value)
    }

    fn list_pictures(&self) -> Result<Value> {
        let pictures = media::list_pictures(&self.data);
        let mut thumbnails = Vec::new();
        let mut names = Vec::new();
        for (name, path) in &pictures {
            names.push(name.clone());
            if let Ok(thumbnail) = fs::read(path).map_err(anyhow::Error::from).and_then(|bytes| media::thumbnail(&bytes, 160)) {
                thumbnails.push(base64(&thumbnail));
            }
        }
        Ok(json!({
            "pictures": names,
            "how_to_add": "The owner drops a photo (JPEG, PNG, HEIC) on the Insert Pizza window: it is kept here under its file name. add_picture also takes a file on this computer or a web address.",
            "note": "Small previews follow as images, in the same order. Use a name as picture in a backdrop or a sticker of try_game_mod / save_game_mod.",
            IMAGES: thumbnails,
        }))
    }

    fn add_picture(&self, arguments: &Value) -> Result<Value> {
        let text = |key: &str| arguments.get(key).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        // The wanted name only ever becomes a plain file name in a temporary
        // folder: letters, digits and dashes.
        let name = text("name").map(media::clean_picture_name);
        let folder = tempfile::tempdir()?;
        let source = if let Some(path) = text("image_path") {
            let path = self.local_file("image_path", path)?;
            match &name {
                Some(name) => {
                    let ext = path.extension().map(|ext| media::clean_picture_name(&ext.to_string_lossy())).unwrap_or_else(|| "jpg".into());
                    let copy = folder.path().join(format!("{name}.{ext}"));
                    fs::copy(&path, &copy).with_context(|| format!("No picture at {}", path.display()))?;
                    copy
                }
                None => path,
            }
        } else {
            let bytes = if let Some(url) = text("image_url") {
                download_picture(url)?
            } else if let Some(encoded) = text("image_base64") {
                mods::from_base64(encoded)?
            } else {
                bail!("Give image_path (a file on this computer), image_url or image_base64. The owner can also drop a photo on the Insert Pizza window.");
            };
            let ext = match image::guess_format(&bytes) {
                Ok(image::ImageFormat::Png) => "png",
                Ok(image::ImageFormat::Jpeg) => "jpg",
                _ => bail!("Pictures sent this way are PNG or JPEG"),
            };
            let file = folder.path().join(format!("{}.{ext}", name.as_deref().unwrap_or("photo")));
            fs::write(&file, &bytes)?;
            file
        };
        let saved = media::import_picture(&self.data, &source)?;
        Ok(json!({ "saved_as": saved, "pictures": media::list_pictures(&self.data).into_iter().map(|(name, _)| name).collect::<Vec<_>>() }))
    }

    fn switch_game_mods(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let on = arguments.get("enabled").and_then(Value::as_bool).context("enabled is required (true or false)")?;
        let name = arguments.get("name").and_then(Value::as_str).filter(|name| !name.trim().is_empty());
        if let Some(name) = name {
            ensure!(
                mods::list(self.store.connection(), &game.name)?.iter().any(|game_mod| game_mod.name == name),
                "{} has no mod named {name:?}",
                game.name
            );
        }
        let changed = mods::switch(self.store.connection(), &game.name, name, on)?;
        let mods: Vec<Value> = mods::list(self.store.connection(), &game.name)?
            .iter()
            .map(|game_mod| json!({ "name": game_mod.name, "enabled": game_mod.enabled }))
            .collect();
        Ok(json!({
            "game": game.name,
            "changed": changed,
            "mods": mods,
            "message": if on { "Switched on: applies from the next launch." } else { "Switched off: the next launch is the original game. The mods are kept, to switch on again any time." },
        }))
    }

    fn delete_game_mod(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let name = string(arguments, "name")?;
        ensure!(
            mods::list(self.store.connection(), &game.name)?.iter().any(|game_mod| game_mod.name == name),
            "{} has no mod named {name:?}",
            game.name
        );
        let before = setup::snapshot(&self.data, "before-delete-mod")?;
        mods::delete(self.store.connection(), &game.name, name)?;
        Ok(json!({
            "game": game.name,
            "deleted": name,
            "undo": format!("load_setup with name {:?}", before.file_stem().map(|name| name.to_string_lossy()).unwrap_or_default()),
        }))
    }

    fn export_game_mod(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let name = string(arguments, "name")?;
        let folder = mods::share_folder(&self.data);
        let path = mods::export(self.store.connection(), &folder, &game.name, &game.title, name)?;
        let size = fs::metadata(&path)?.len();
        Ok(json!({
            "game": game.name,
            "mod": name,
            "file": path,
            "size_kb": size.div_ceil(1024),
            "message": "The mod is in this file, pictures and voices included (never the game's own files). The owner sends it to a friend (message, mail...); the friend drops it on their Insert Pizza window, or their AI gives it to import_game_mod. The friend needs the same game in their library to play it.",
        }))
    }

    fn import_game_mod(&self, arguments: &Value) -> Result<Value> {
        let text = |key: &str| arguments.get(key).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        let bytes = if let Some(path) = text("file_path") {
            let path = self.local_file("file_path", path)?;
            fs::read(&path).with_context(|| format!("No mod file at {}", path.display()))?
        } else if let Some(url) = text("file_url") {
            download_picture(url)?
        } else if let Some(encoded) = text("file_base64") {
            mods::from_base64(encoded)?
        } else {
            bail!("Give file_path (a .pizza file on the arcade's computer), file_url or file_base64");
        };
        let arrived = mods::import(self.store.connection(), &bytes)?;
        let in_library = self.resolve(&arrived.game).is_ok_and(|game| game.name == arrived.game);
        Ok(json!({
            "game": arrived.game,
            "game_title": arrived.title,
            "mod": arrived.name,
            "switched_on": true,
            "was_already_there": arrived.already,
            "game_in_library": in_library,
            "message": if in_library {
                "Added and switched on: it shows at the next launch of the game. switch_game_mods turns it off.".to_owned()
            } else {
                format!("Added and switched on, but {} is not in the library yet: it shows once the game is added.", arrived.title)
            },
        }))
    }

    fn diagnose_game(&self, arguments: &Value) -> Result<Value> {
        let query = string(arguments, "game")?;
        // A game that never passed the audit is not in the library: accept short names.
        let name = match self.resolve(query) {
            Ok(game) => game.name,
            Err(_) if crate::mame::valid_name(query) => query.to_owned(),
            Err(error) => return Err(error),
        };
        let mame = self.mame()?;
        let (ok, report) = mame.audit_report(&name)?;
        let lower = report.to_lowercase();
        let mut findings = Vec::new();
        if lower.contains("not found") || lower.contains("no such file") {
            findings.push("Files are missing. If the report names another set (parent or BIOS such as neogeo), add that set's ZIP to the ROM folder too.");
        }
        if lower.contains("incorrect checksum") || lower.contains("incorrect length") {
            findings.push("Some files have the wrong checksum: this ROM set was made for another MAME version. Insert Pizza needs sets matching its pinned MAME build.");
        }
        if lower.contains("no romset") || lower.contains("not supported") {
            findings.push("MAME does not know this set name. Check the ZIP is named with the MAME short name.");
        }
        let record = self.store.launch(&name)?;
        let last_name = self.store.last_launch()?.map(|record| record.name);
        let log = (last_name.as_deref() == Some(name.as_str()))
            .then(|| fs::read_to_string(self.data.join("logs/mame.log")).ok())
            .flatten()
            .map(|text| {
                let lines: Vec<&str> = text.lines().collect();
                lines[lines.len().saturating_sub(40)..].join("\n")
            });
        Ok(json!({
            "game": name,
            "mame_build": mame.build,
            "rom_audit_passed": ok,
            "rom_audit_report": report,
            "findings": findings,
            "last_launch": record.map(|record| launch_json(&record)),
            "last_mame_log": log,
        }))
    }

    fn get_settings(&self, arguments: &Value) -> Result<Value> {
        let game = match arguments.get("game").and_then(Value::as_str) {
            Some(query) => Some(self.resolve(query)?.name),
            None => None,
        };
        let connection = self.store.connection();
        let schema: Vec<Value> = settings::SPECS
            .iter()
            .map(|spec| {
                let allowed = match spec.kind {
                    settings::Kind::Choice(choices) => json!(choices),
                    settings::Kind::Switch => json!(["on", "off"]),
                    settings::Kind::Range(low, high) => json!(format!("{low}..{high}")),
                    settings::Kind::Text(_) if spec.key == settings::SOUND_OUTPUT => json!(
                        std::iter::once("auto".to_owned()).chain(crate::sound_out::outputs().into_iter().map(|output| output.name)).collect::<Vec<_>>()
                    ),
                    settings::Kind::Text(longest) => json!(format!("text, {longest} characters at most")),
                };
                json!({
                    "key": spec.key,
                    "allowed": allowed,
                    "per_game": spec.per_game,
                    "default": settings::default_value(spec.key),
                    "description": spec.summary,
                })
            })
            .collect();
        let labels: Value = self
            .store
            .get_value("key_labels")?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(json!({}));
        let history: Vec<Value> = settings::history(connection, 10)?
            .into_iter()
            .map(|(at, scope, key, old, new, origin)| {
                json!({ "at": at, "scope": scope, "key": key, "old": old, "new": new, "by": origin })
            })
            .collect();
        Ok(json!({
            "scope": game.as_deref().unwrap_or("all games"),
            "effective": values(&settings::effective(connection, game.as_deref())?),
            "available": schema,
            "input_overrides": {
                "key": "input.<PORT>[.increment|.decrement], e.g. input.P1_BUTTON1 or input.P1_PEDAL.increment",
                "value": "MAME input sequence: tokens joined by OR, e.g. 'KEYCODE_V OR JOYCODE_1_BUTTON3'. 'NONE' clears it. Keep the JOYCODE part to keep gamepads working.",
                "ports": "P1_JOYSTICK_UP/DOWN/LEFT/RIGHT, P1_BUTTON1..16, P1_START, START1, COIN1, P1_PEDAL, P1_AD_STICK_X/Y/Z, P1_PADDLE, P1_DIAL, P1_TRACKBALL_X/Y, P1_LIGHTGUN_X/Y, and the same for P2..P4.",
            },
            "keyboard_labels_on_this_keyboard": labels,
            "recent_changes": history,
        }))
    }

    fn change_setting(&self, arguments: &Value) -> Result<Value> {
        let key = string(arguments, "key")?;
        let value = match arguments.get("value") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Bool(flag)) => if *flag { "on" } else { "off" }.to_owned(),
            Some(Value::Number(number)) => number.to_string(),
            _ => bail!("value is required"),
        };
        let game = match arguments.get("game").and_then(Value::as_str) {
            Some(query) => Some(self.resolve(query)?.name),
            None => None,
        };
        let scope = game.as_deref().map_or(Scope::Global, Scope::Game);
        let change = settings::set(self.store.connection(), scope, key, &value, "assistant")?;
        Ok(json!({
            "changed": change.key,
            "for": scope.describe(),
            "before": change.old,
            "after": change.new,
            "effective_now": settings::get(self.store.connection(), game.as_deref(), key).map(|value| value.value).ok(),
            "takes_effect": "at the next game launch",
            "undo": "undo_last_change",
        }))
    }

    fn reset_setting(&self, arguments: &Value) -> Result<Value> {
        let key = string(arguments, "key")?;
        let game = match arguments.get("game").and_then(Value::as_str) {
            Some(query) => Some(self.resolve(query)?.name),
            None => None,
        };
        let scope = game.as_deref().map_or(Scope::Global, Scope::Game);
        let change = settings::reset(self.store.connection(), scope, key, "assistant")?;
        let effective = settings::get(self.store.connection(), game.as_deref(), key)
            .map(|value| json!({ "value": value.value, "source": value.source }))
            .unwrap_or(Value::Null);
        Ok(json!({
            "reset": change.key,
            "for": scope.describe(),
            "removed_value": change.old,
            "now_inherits": effective,
        }))
    }

    fn undo(&self) -> Result<Value> {
        match settings::undo(self.store.connection())? {
            Some(change) => Ok(json!({
                "reverted": change.key,
                "scope": change.scope,
                "from": change.old,
                "back_to": change.new.unwrap_or_else(|| "inherited value".into()),
            })),
            None => Ok(json!({ "reverted": Value::Null, "message": "No changes to undo." })),
        }
    }

    fn set_favorite(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let favorite = arguments
            .get("favorite")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        self.store.set_favorite(&game.name, favorite)?;
        Ok(json!({ "game": game.name, "title": game.title, "favorite": favorite }))
    }

    fn reset_mame_controls(&self, arguments: &Value) -> Result<Value> {
        let game = self.resolve(string(arguments, "game")?)?;
        let path = self.data.join("cfg").join(format!("{}.cfg", game.name));
        let Ok(text) = fs::read_to_string(&path) else {
            return Ok(json!({ "game": game.name, "changed": false, "message": "No MAME settings file for this game." }));
        };
        let Some(cleaned) = without_input_block(&text) else {
            return Ok(json!({ "game": game.name, "changed": false, "message": "No controls were remapped in MAME's menu." }));
        };
        let before = setup::snapshot(&self.data, "before-reset-controls")?;
        crate::guard::write_atomic(&path, cleaned.as_bytes())?;
        Ok(json!({
            "game": game.name,
            "changed": true,
            "undo": format!("load_setup with name {:?}", before.file_stem().map(|name| name.to_string_lossy()).unwrap_or_default()),
            "message": "Controls remapped in MAME's menu were removed; Insert Pizza's profile and overrides now apply.",
        }))
    }

    fn download_free_games(&self, arguments: &Value) -> Result<Value> {
        let requested: Vec<String> = match arguments.get("games").and_then(Value::as_array) {
            Some(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            None => data_files::FREE_GAMES
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .collect(),
        };
        let names: Vec<&str> = requested.iter().map(String::as_str).collect();
        let report = data_files::download_free_games(&self.data, &names)?;
        Ok(json!({
            "added": report.added,
            "already_present": report.existing,
            "failed": report.failed,
            "next": "Insert Pizza checks new ROM sets in the background; press F5 in the selector to rescan now.",
            "license": "MAMEdev distributes these ROMs for free non-commercial use with the rights holders' permission.",
        }))
    }
}

impl Server {
    fn list_setups(&self) -> Result<Value> {
        let setups: Vec<Value> = setup::list(&self.data)?
            .into_iter()
            .map(|backup| {
                json!({
                    "name": backup.name,
                    "automatic": backup.automatic,
                    "created_unix": backup.created,
                })
            })
            .collect();
        Ok(json!({ "folder": setup::backups_folder(&self.data), "setups": setups }))
    }

    fn save_setup(&self, arguments: &Value) -> Result<Value> {
        let name = arguments
            .get("name")
            .and_then(Value::as_str)
            .map(clean_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "saved-by-assistant".into());
        let path = setup::save(&self.data, &setup::backups_folder(&self.data).join(&name))?;
        Ok(json!({ "saved": name, "file": path }))
    }

    fn load_setup(&self, arguments: &Value) -> Result<Value> {
        let name = string(arguments, "name")?;
        if let Some(game) = setup::game_running(self.store.connection()) {
            bail!("{game} is being played right now. Load the setup after the game.");
        }
        let backup = setup::list(&self.data)?
            .into_iter()
            .find(|backup| backup.name == name)
            .with_context(|| format!("No setup named {name:?}. Use list_setups."))?;
        let before = setup::load(&self.data, &backup.path)?;
        Ok(json!({
            "loaded": name,
            "previous_setup_saved_as": before.file_stem().map(|name| name.to_string_lossy().into_owned()),
            "undo": "load_setup with the previous_setup_saved_as name",
        }))
    }
}

fn clean_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .take(60)
        .collect::<String>()
        .trim_matches('-')
        .to_owned()
}

fn without_input_block(text: &str) -> Option<String> {
    let start = text.find("<input>")?;
    let end = start + text[start..].find("</input>")? + "</input>".len();
    let line_start = text[..start].rfind('\n').map_or(start, |index| index + 1);
    let line_end = text[end..].find('\n').map_or(end, |index| end + index + 1);
    Some(format!("{}{}", &text[..line_start], &text[line_end..]))
}

/// start_game: true (a coin, then START a second later), "coin" (a coin
/// only: the title screen) or false. Returns when the coin goes in.
fn start_plan(arguments: &Value, default: bool) -> Result<(Option<f64>, bool)> {
    let (start, coin_only) = match arguments.get("start_game") {
        None | Some(Value::Null) => (default, false),
        Some(Value::Bool(start)) => (*start, false),
        Some(Value::String(text)) if text == "coin" => (true, true),
        _ => bail!("start_game is true, false or \"coin\""),
    };
    let at = arguments.get("start_at").and_then(Value::as_f64).unwrap_or(5.0).clamp(0.0, 290.0);
    Ok((start.then_some(at), coin_only))
}

/// Pens with their colours, for painting a picture: {"3": "#ff0000", ...}
/// or [{"pen": 3, "rgb": "#ff0000"}, ...] (as view_game_graphics gives them).
fn pen_colours(value: Option<&Value>) -> Result<Vec<(u8, [u8; 3])>> {
    let colour = |text: &str| -> Result<[u8; 3]> {
        let digits = text.trim().trim_start_matches('#');
        ensure!(digits.len() == 6, "colours look like \"#ff80c0\"");
        let rgb = u32::from_str_radix(digits, 16).context("colours look like \"#ff80c0\"")?;
        Ok([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
    };
    let mut out = Vec::new();
    match value.context("draw.colours: the pens the picture may use, with their colours (from view_game_graphics)")? {
        Value::Object(map) => {
            for (pen, rgb) in map {
                out.push((pen.parse::<u8>().context("colours: pens are numbers")?, colour(rgb.as_str().unwrap_or_default())?));
            }
        }
        Value::Array(list) => {
            for item in list {
                let pen = item.get("pen").and_then(Value::as_u64).context("colours: each has a pen")?;
                out.push((pen as u8, colour(item.get("rgb").and_then(Value::as_str).unwrap_or_default())?));
            }
        }
        _ => bail!("draw.colours: {{\"3\": \"#ff0000\"}} or [{{\"pen\": 3, \"rgb\": \"#ff0000\"}}]"),
    }
    Ok(out)
}

/// A list of names, like inputs to press.
fn names(arguments: &Value, key: &str) -> Result<Vec<String>> {
    let Some(list) = arguments.get(key).filter(|value| !value.is_null()) else { return Ok(Vec::new()) };
    let list = list.as_array().with_context(|| format!("{key} is a list of names"))?;
    ensure!(list.len() <= 8, "{key}: 8 names at most");
    list.iter()
        .map(|name| name.as_str().map(str::to_owned).with_context(|| format!("{key} is a list of names")))
        .collect()
}

fn string<'a>(arguments: &'a Value, key: &str) -> Result<&'a str> {
    let value = arguments
        .get(key)
        .and_then(Value::as_str)
        .with_context(|| format!("{key} is required"))?;
    ensure!(!value.trim().is_empty(), "{key} is required");
    Ok(value)
}

fn values(values: &[settings::Value]) -> Value {
    Value::Array(
        values
            .iter()
            .map(|value| json!({ "key": value.key, "value": value.value, "source": value.source }))
            .collect(),
    )
}

fn game_json(game: &Game, version: &str) -> Value {
    json!({
        "name": game.name,
        "plays": game.playable(),
        "problem": game.problem.as_ref().map(|problem| problem.describe(version).to_lowercase()),
        "title": game.title,
        "short_title": game.short_title(),
        "year": game.year,
        "maker": game.maker,
        "parent": if game.parent.is_empty() { Value::Null } else { json!(game.parent) },
        "players": game.players,
        "buttons": game.buttons,
        "controls": game.controls,
        "screen": if game.vertical() { "vertical" } else { "horizontal" },
    })
}

fn launch_json(record: &LaunchRecord) -> Value {
    json!({
        "game": record.name,
        "at": record.at,
        "started": record.ok,
        "plays": record.plays,
        "minutes_played": record.seconds / 60,
        "error": if record.message.is_empty() { Value::Null } else { json!(record.message) },
    })
}

/// Key a tool's result uses for screenshots (PNG, base64) sent as images.
const IMAGES: &str = "_images";

/// A screenshot as PNG, doubled in size when small so details read well.
fn screenshot_png(path: &std::path::Path) -> Result<Vec<u8>> {
    let picture = image::open(path)?;
    let picture = if picture.width() < 400 {
        picture.resize(picture.width() * 2, picture.height() * 2, image::imageops::FilterType::Nearest)
    } else {
        picture
    };
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(png)
}

/// Whether a screenshot is one flat colour (a game that stopped).
fn blank(path: &std::path::Path) -> bool {
    let Ok(picture) = image::open(path) else { return false };
    let picture = picture.to_rgb8();
    let mut pixels = picture.pixels();
    let Some(first) = pixels.next() else { return true };
    pixels.all(|pixel| pixel == first)
}

fn base64(bytes: &[u8]) -> String {
    mods::to_base64(bytes)
}

/// The largest photo a backdrop is made from.
const MAX_PICTURE: u64 = 40 << 20;
/// view_game_graphics: pixels read from a game per call, and pixels in the
/// picture it returns.
const MAX_GRAPHICS_PIXELS: u64 = 4 << 20;
const MAX_SHEET_PIXELS: u64 = 16 << 20;

/// A picture (or a .pizza file) from the web, with curl: http and https only,
/// size-limited, and only from public internet addresses, so that nobody can
/// reach the home network's own devices (the router, a NAS...) or this
/// computer through Insert Pizza. Every connection curl makes goes to the
/// address that was checked, however curl reads the host name, and
/// redirections are followed one by one, each checked again.
fn download_picture(url: &str) -> Result<Vec<u8>> {
    let file = tempfile::NamedTempFile::new()?;
    let mut url = url.trim().to_owned();
    for _ in 0..5 {
        let (_, port, address) = public_address(&url)?;
        let forced = match address {
            IpAddr::V4(ip) => format!("::{ip}:{port}"),
            IpAddr::V6(ip) => format!("::[{ip}]:{port}"),
        };
        let output = crate::platform::command("curl")
            .args(["-fsS", "--proto", "=http,https", "--max-time", "60", "--max-filesize"])
            .arg(MAX_PICTURE.to_string())
            .arg("--connect-to")
            .arg(forced)
            .args(["-w", "%{redirect_url}", "-o"])
            .arg(file.path())
            .arg(&url)
            .output()
            .context("curl is needed to download pictures")?;
        ensure!(output.status.success(), "Could not download the picture: {}", String::from_utf8_lossy(&output.stderr).trim());
        let next = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if next.is_empty() {
            return Ok(fs::read(file.path())?);
        }
        url = next;
    }
    bail!("Could not download the picture: too many redirections")
}

/// The host, port and checked address of an http(s) address on the public
/// internet; an error for anything at home, on this computer or reserved.
fn public_address(url: &str) -> Result<(String, u16, IpAddr)> {
    let (rest, default_port) = if let Some(rest) = url.strip_prefix("https://") {
        (rest, 443)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (rest, 80)
    } else {
        bail!("The address must start with https:// or http://");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    ensure!(!authority.contains('@'), "The address must not carry a user name or password");
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, after) = inner.split_once(']').context("The address is not valid")?;
        (host, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port = match port {
        Some(port) => port.parse::<u16>().ok().context("The address has a wrong port")?,
        None => default_port,
    };
    // Plain host names only (letters, digits, dots and dashes, no empty
    // label, no final dot) or IP addresses: nothing curl could read otherwise.
    let host = host.to_ascii_lowercase();
    let plain = host.split('.').all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    ensure!(plain || host.parse::<std::net::Ipv6Addr>().is_ok(), "The address has an unusual host name");
    let addresses: Vec<IpAddr> = (host.as_str(), port)
        .to_socket_addrs()
        .with_context(|| format!("Could not find {host} on the internet"))?
        .map(|address| address.ip())
        .collect();
    ensure!(!addresses.is_empty(), "Could not find {host} on the internet");
    ensure!(
        addresses.iter().all(|address| is_public(*address)),
        "{host} is not on the public internet: Insert Pizza only downloads from public addresses. Send the file itself (base64) instead."
    );
    let address = addresses.iter().find(|address| address.is_ipv4()).unwrap_or(&addresses[0]);
    Ok((host, port, *address))
}

/// An address on the public internet: not this computer, not the home
/// network, not link-local (cloud metadata), shared, reserved or multicast.
fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_documentation()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (b == 18 || b == 19))
                || (a == 192 && b == 0 && ip.octets()[2] == 0))
        }
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let first = ip.segments()[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || first == 0x2001 && ip.segments()[1] == 0x0db8
                || ip.segments()[..6] == [0x64, 0xff9b, 0, 0, 0, 0])
        }
    }
}

fn tools() -> Value {
    let game = json!({ "type": "string", "description": "MAME short name (e.g. 'mspacman') or a unique part of the title" });
    let read_only = json!({ "readOnlyHint": true, "openWorldHint": false });
    let local_write = json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false });
    let backdrop = json!({
        "type": "object",
        "description": "A picture behind the game, seen wherever the game draws black: a photo of the owner, their pet, their home town... It is cut to the game's screen shape, pixelated like the game and dimmed so the game stays in front. Give one of picture (a name from list_pictures), image_path (a PNG or JPEG on the arcade's computer), image_url or image_base64; or {\"keep\": true} to keep the picture of the saved mod with the same name.",
        "properties": {
            "picture": { "type": "string" },
            "image_path": { "type": "string" },
            "image_url": { "type": "string" },
            "image_base64": { "type": "string" },
            "keep": { "type": "boolean" },
            "pixels": { "type": "integer", "description": "Blocks along the long side, 16 to 160 (64 by default): fewer is chunkier" },
            "brightness": { "type": "integer", "description": "Percent, 5 to 100 (40 by default): lower keeps the game easier to read" }
        }
    });
    let changes = json!({
        "type": "array",
        "description": "Each change is one of: {region, find_text|find_hex, replace_text|replace_hex} replaces every occurrence in a memory region (same length); {region, offset, bytes_hex, was_hex?} writes at an offset (was_hex: what must be there first); {cpu, space?, address, bytes_hex, every_frame?} writes into a CPU's address space, like work RAM (every_frame keeps a value, e.g. lives); {cpu, space?, address, bytes_hex, on_game_write: true, when_hex?} replaces what the game itself writes there (8-bit CPUs), only when it writes when_hex if given: change what the game decides each frame, like a sprite's colour code; {palette, pen, colour_table_entry} points a pen at another colour table entry, to give a spare colour code the same colours as another before recolouring it; {palette, index, rgb, indirect?, frames_per_color?} changes a colour: rgb is \"#rrggbb\", a list of colours taking turns, or \"rainbow\"; by default index is an entry of the palette's colour table (shared by everything drawn with it), with indirect false it is a pen (one colour of one colour code: on boards with 4 colours per code, pens 4 to 7 are code 1, so only what is drawn with code 1 changes, like one ghost). {draw: {region, offset, layout | packed, tile?, x?, y?, rows}} paints pixels into graphics stored in a region (sprites, tiles, letters, logos), laid out as view_game_graphics describes: rows are strings, one character per pixel (pens 0-9 then a-v, \".\" keeps the pixel; two hex digits per pixel, \"..\" to keep, with 6 to 8 planes), from (x, y) of the tile; instead of rows, text with pen, outline_pen? and scale? writes letters in a pixel font (8 pixels high times scale), or picture (a name from list_pictures) with colours (the pens it may use: [{pen, rgb}] from view_game_graphics) and width?, height? paints a photo with those pens. Graphics that MAME decodes once (most tiles and sprites) only take a draw made at power-on: after_seconds 0. Keep (\".\") the pixels you do not mean to change: some boards use a pen as an end mark (Sega X-Board and Y-Board sprites end each row with pen 15), so start from the rows view_game_graphics gives. A sticker puts one of the owner's pictures over the game: {sticker: {picture, pixels?, shape?, caption?}, x?, y?, width?, when?, seconds?}: picture is a name from list_pictures, pixels its size in blocks (12 to 96, 40 by default), shape \"round\" (default) or \"square\", caption a short text under it like \"PLAYER 1\"; x, y (top left) and width are fractions of the game's screen (0.03, 0.55 and 0.3 by default); without when it shows all the time, with when it shows for seconds (3 by default) each time it fires. A voice line: {say: \"Good job, player one!\", voice?, language?, when}: spoken by this computer, voice \"arcade\" (default, like 80s sampled voices), \"clear\" or a voice name of the system, language \"en\" (default) or \"fr\". when is {at_seconds} (once, emulated seconds after power-on) or a number in memory from find_game_numbers: {cpu, space?, address (or share and offset: RAM named by the driver), bytes?, bcd?, byte_order?, then one of increases: true, every: N (each time it passes a multiple of N), becomes: N, changes: true; at_most_every_seconds? (3 by default); also_in_demo? (numbers wait for a coin or START by default, as the demo and power-on tests move them too)}. Saved stickers and voices come back as {sticker: {kept}} and {kept_sound}: send them back unchanged to keep them. Offsets and addresses: numbers or hex strings like \"0x3715\". Tags come from inspect_game_memory.",
        "items": { "type": "object" }
    });
    json!([
        {
            "name": "status",
            "title": "Cabinet status",
            "description": "Overview: MAME build, library size, global settings, last launch and failed launches.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only
        },
        {
            "name": "list_games",
            "title": "List games",
            "description": "Games in the ROM folder, optionally filtered by text (title, maker, year, control type) and by list. A game with plays: false does not play with this MAME; its problem says why (a file missing or made for another MAME version, a parent or BIOS archive to add, a name MAME does not know): the list filter to_fix shows only those.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Text to search in title, maker, year or controls (e.g. 'trackball')" },
                    "filter": { "type": "string", "enum": ["all", "favorites", "recent", "failed", "customized", "vertical", "two_players", "to_fix"] },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000 }
                }
            },
            "annotations": read_only
        },
        {
            "name": "get_game",
            "title": "Game details",
            "description": "Metadata, effective settings with their source, the game's real control names and keys (once played), MAME-menu remaps and launch history.",
            "inputSchema": { "type": "object", "properties": { "game": game }, "required": ["game"] },
            "annotations": read_only
        },
        {
            "name": "diagnose_game",
            "title": "Diagnose a game",
            "description": "Explain why a game is missing or does not start: runs MAME's ROM audit and returns the last launch error and MAME log.",
            "inputSchema": { "type": "object", "properties": { "game": game }, "required": ["game"] },
            "annotations": read_only
        },
        {
            "name": "get_high_scores",
            "title": "High scores",
            "description": "The high score tables MAME saved, decoded as each game shows them (rank, score, initials...). Without 'game': every game with saved scores. Takes a few seconds; the decoding definitions are downloaded on first use.",
            "inputSchema": { "type": "object", "properties": { "game": game } },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "check_game_speed",
            "title": "Check a game's speed",
            "description": "Measure whether this computer is powerful enough for a game: runs MAME's benchmark headless (15 to 120 seconds) and returns the speed in percent of the original machine, the game's original refresh rate and how it fits each screen. Use it when a game seems slow or stutters, or before recommending heavy games on a Raspberry Pi.",
            "inputSchema": { "type": "object", "properties": { "game": game }, "required": ["game"] },
            "annotations": read_only
        },
        {
            "name": "inspect_game_memory",
            "title": "Look inside a game",
            "description": "What a game is made of, to mod it: with just the game, its memory regions (ROMs as MAME loaded them, decrypted), CPU address spaces, palettes and inputs. find_text finds a text in every region, in ASCII and in the game's own letter codes; find_hex finds bytes; region + offset + length shows a hex dump; cpu + address reads live memory. A search or a dump answers only that. Runs the game headless for a second; changes nothing.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "find_text": { "type": "string", "description": "Text seen on screen, like \"HIGH SCORE\" (letters matter, spaces and punctuation may be coded differently)" },
                "find_hex": { "type": "string", "description": "Bytes to find, like \"48 49 47 48\"" },
                "region": { "type": "string", "description": "Region to dump, like \":maincpu\"; with find_text or find_hex, the only region searched" },
                "cpu": { "type": "string", "description": "To read live memory instead (work RAM, sprite tables...): a CPU tag like \":maincpu\", with address, length, space (program by default) and at_seconds" },
                "address": { "type": ["string", "integer"], "description": "Address in the CPU's space, like \"0x4c00\"" },
                "space": { "type": "string", "description": "program (default), data, io or opcodes" },
                "at_seconds": { "type": "number", "description": "When to read live memory, in emulated seconds (1 by default)" },
                "start_game": { "type": ["boolean", "string"], "description": "true: insert a coin and press START first (to read memory during play); \"coin\": a coin only (the title screen)" },
                "start_at": { "type": "number", "description": "When to insert the coin (5 seconds by default)" },
                "offset": { "type": ["string", "integer"], "description": "Where the dump starts: a number or hex like \"0x3700\"" },
                "length": { "type": "integer", "description": "Bytes to dump, up to 4096 (256 by default)" },
                "colours": { "type": "boolean", "description": "true: also list each palette's colours (long; view_game_graphics already gives the colours of what it draws)" }
            }, "required": ["game"] },
            "annotations": read_only
        },
        {
            "name": "try_game_mod",
            "title": "Try a game mod",
            "description": "Run a game headless with changes applied in memory and get screenshots back as images, to check a mod before saving it. Without changes: just screenshots (with the saved mods). start_game inserts a coin and presses START to see gameplay. Saves nothing.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "changes": changes,
                "backdrop": backdrop,
                "after_seconds": { "type": "number", "description": "When to apply the changes, in emulated seconds (0 by default; later lets a game pass its power-on ROM check first)" },
                "screenshots_at": { "type": "array", "items": { "type": "number" }, "description": "Emulated seconds, up to 6 (default [4, 10])" },
                "start_game": { "type": ["boolean", "string"], "description": "true: insert a coin then press START; \"coin\": a coin only (the title screen)" },
                "start_at": { "type": "number", "description": "When to insert the coin (5 seconds by default)" },
                "press": { "type": "array", "items": { "type": "string" }, "description": "Inputs pressed over and over once the game is started, by name, like [\"P1 Button 1\"] (to shoot, so triggers fire); starts a game" },
                "with_saved_mods": { "type": "boolean", "description": "Also apply the mods already saved and on (true by default)" }
            }, "required": ["game"] },
            "annotations": read_only
        },
        {
            "name": "find_game_numbers",
            "title": "Find a game's counters",
            "description": "Find the numbers a game keeps during play (score, enemies hit, stage, bonus...), to make stickers or voice lines react to them. Starts a game headless (coin, START), presses the given inputs over and over, copies the work RAM at a few moments and lists numbers that went up and never down, with a screenshot at each moment. Saves nothing.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "press": { "type": "array", "items": { "type": "string" }, "description": "Inputs to press over and over, like [\"P1 Button 1\"]; leave out to get the game's input names" },
                "start_at": { "type": "number", "description": "When to insert the coin (5 seconds by default)" },
                "moments": { "type": "array", "items": { "type": "number" }, "description": "3 to 8 emulated seconds to copy the memory at (default: 10, 16, 22, 28, 34 and 40 seconds after the coin)" },
                "values_on_screen": { "type": "array", "items": { "type": "integer" }, "description": "The number you read on the screenshots of a previous call, one per moment, to list only what holds exactly these values" }
            }, "required": ["game"] },
            "annotations": read_only
        },
        {
            "name": "view_game_graphics",
            "title": "Look at a game's graphics",
            "description": "Draw graphics stored in a memory region (sprites, tiles, letters, logos) as a picture, with the game's colours, to find them and see them before and after a draw change. The layout comes from the game's driver in MAME's source (get_game gives the link): copy a gfx_layout as layout {width, height, planes, x, y, increment} (bit offsets, bit 0 = top bit of the first byte; plane offsets may be \"RGN_FRAC(1,3)\"; expand STEP8 and similar macros), or for pixels side by side give packed {bpp, width, height, row_bytes?, word_bytes?, byte_order?} (the leftmost pixel in the top bits of each word; ROM_REGION32_LE regions are little-endian 4-byte words). With one tile, rows gives every pixel as text, ready to edit. Reads the region a few seconds after power-on, with the saved mods and the given changes applied; saves nothing.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "region": { "type": "string", "description": "Region tag from inspect_game_memory, like \":gfx1\" or \":mainpcb:sprites\"" },
                "offset": { "type": ["string", "integer"], "description": "Bytes from the start of the region (0 by default)" },
                "layout": { "type": "object", "description": "MAME gfx_layout: {width, height, planes: [bit offsets], x: [bit offsets], y: [bit offsets], increment: bits per tile}" },
                "packed": { "type": "object", "description": "{bpp: 1|2|4|8, width, height, row_bytes?, word_bytes?: 1|2|4|8, byte_order?: big|little, tile_bytes?}" },
                "first": { "type": ["string", "integer"], "description": "First tile (0 by default)" },
                "count": { "type": "integer", "description": "Tiles to draw, 1 to 1024 (1 by default)" },
                "columns": { "type": "integer", "description": "Tiles per row of the picture (16 by default)" },
                "palette": { "type": "string", "description": "Palette tag for the colours (from inspect_game_memory); shades of grey without" },
                "colour_code": { "type": ["string", "integer"], "description": "The colour code the game draws these graphics with: pens from colour_code x (2^planes)" },
                "first_pen": { "type": ["string", "integer"], "description": "Or the palette pen of colour 0 directly" },
                "at_seconds": { "type": "number", "description": "When to read, in emulated seconds (2 by default); colours can change with time" },
                "start_game": { "type": ["boolean", "string"], "description": "true: a coin then START; \"coin\": a coin only; start_at: when (5 s by default)" },
                "start_at": { "type": "number" },
                "changes": changes,
                "with_saved_mods": { "type": "boolean", "description": "Apply the saved mods first (true by default)" }
            }, "required": ["game", "region"] },
            "annotations": read_only
        },
        {
            "name": "list_pictures",
            "title": "The owner's photos",
            "description": "The photos the owner gave Insert Pizza (dropped on its window), with small previews, to put them in games as a backdrop or stickers.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only
        },
        {
            "name": "add_picture",
            "title": "Add a photo",
            "description": "Keep a photo for game mods, from a file on this computer, a web address or base64. The owner can also simply drop a photo on the Insert Pizza window.",
            "inputSchema": { "type": "object", "properties": {
                "image_path": { "type": "string" },
                "image_url": { "type": "string" },
                "image_base64": { "type": "string" },
                "name": { "type": "string", "description": "A short name, like \"grandpa\"" }
            } },
            "annotations": local_write
        },
        {
            "name": "save_game_mod",
            "title": "Save a game mod",
            "description": "Keep a mod for a game: applied in memory at every launch, the ROM files are never changed. Checks first that every change does something in this game. Saving under an existing name replaces that mod.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "name": { "type": "string", "description": "Short name, like \"miam score\"" },
                "description": { "type": "string", "description": "What it changes, in the owner's words" },
                "changes": changes,
                "backdrop": backdrop,
                "after_seconds": { "type": "number", "description": "When to apply the changes, in emulated seconds (0 by default)" }
            }, "required": ["game", "name"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        },
        {
            "name": "switch_game_mods",
            "title": "Switch game mods on or off",
            "description": "Turn a game's mods off (back to the original game, mods kept) or on again. Without name: all the game's mods.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "enabled": { "type": "boolean" },
                "name": { "type": "string", "description": "One mod's name; all mods of the game when left out" }
            }, "required": ["game", "enabled"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        },
        {
            "name": "delete_game_mod",
            "title": "Delete a game mod",
            "description": "Delete one mod for good. The setup is saved automatically first, so load_setup can undo it. To just go back to the original game, prefer switch_game_mods.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "name": { "type": "string" }
            }, "required": ["game", "name"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false }
        },
        {
            "name": "export_game_mod",
            "title": "Share a game mod",
            "description": "Put one mod in a file the owner can send to a friend: \"<game> - <mod>.pizza\" on the desktop, with its pictures and voices (never the game's own files). The friend drops it on their Insert Pizza window, or their AI uses import_game_mod. The owner can also do it in the app: the mod's SHARE button.",
            "inputSchema": { "type": "object", "properties": {
                "game": game,
                "name": { "type": "string", "description": "The mod's name, as get_game lists it" }
            }, "required": ["game", "name"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        },
        {
            "name": "import_game_mod",
            "title": "Add a mod someone sent",
            "description": "Add the mod in a .pizza file (made by export_game_mod or the SHARE button on another Insert Pizza), switched on. The owner's own mods are never replaced: a taken name gets a number. Give file_path, file_url or file_base64.",
            "inputSchema": { "type": "object", "properties": {
                "file_path": { "type": "string" },
                "file_url": { "type": "string" },
                "file_base64": { "type": "string" }
            } },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true }
        },
        {
            "name": "get_settings",
            "title": "Get settings",
            "description": "All settings with allowed values, descriptions and effective values (default, global or per-game), how input overrides work, the owner's keyboard labels and recent changes.",
            "inputSchema": { "type": "object", "properties": { "game": game } },
            "annotations": read_only
        },
        {
            "name": "change_setting",
            "title": "Change a setting",
            "description": "Validate and save a setting for all games, or for one game when 'game' is given. Keys come from get_settings, plus input.<PORT> overrides. Takes effect at the next launch.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "e.g. video.effect, play.freeplay, controls.profile, input.P1_BUTTON1" },
                    "value": { "type": ["string", "boolean", "number"] },
                    "game": game
                },
                "required": ["key", "value"]
            },
            "annotations": local_write
        },
        {
            "name": "reset_setting",
            "title": "Reset a setting",
            "description": "Remove a global value (back to default) or a per-game override (back to the global value).",
            "inputSchema": {
                "type": "object",
                "properties": { "key": { "type": "string" }, "game": game },
                "required": ["key"]
            },
            "annotations": local_write
        },
        {
            "name": "undo_last_change",
            "title": "Undo last change",
            "description": "Revert the most recent settings change, whoever made it.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        },
        {
            "name": "set_favorite",
            "title": "Set favorite",
            "description": "Add a game to Favorites or remove it. The selector updates live.",
            "inputSchema": {
                "type": "object",
                "properties": { "game": game, "favorite": { "type": "boolean", "default": true } },
                "required": ["game"]
            },
            "annotations": local_write
        },
        {
            "name": "reset_mame_controls",
            "title": "Reset MAME menu remaps",
            "description": "Remove controls remapped in MAME's own Tab menu for one game (keeps a backup), so Insert Pizza's settings apply again.",
            "inputSchema": { "type": "object", "properties": { "game": game }, "required": ["game"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false }
        },
        {
            "name": "download_free_games",
            "title": "Download free games",
            "description": format!(
                "Download ROM sets that MAMEdev distributes for free non-commercial use (mamedev.org): {}. Defaults to all of them.",
                data_files::FREE_GAMES.iter().map(|(name, title)| format!("{name} ({title})")).collect::<Vec<_>>().join(", ")
            ),
            "inputSchema": {
                "type": "object",
                "properties": { "games": { "type": "array", "items": { "type": "string" } } }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true }
        },
        {
            "name": "list_setups",
            "title": "List saved setups",
            "description": "Saved setups (settings, favorites, high scores, game saves, controls), newest first, including automatic daily copies and copies taken before risky changes.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only
        },
        {
            "name": "save_setup",
            "title": "Save the setup",
            "description": "Save the whole current setup under a name, to come back to it later with load_setup.",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } } },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }
        },
        {
            "name": "load_setup",
            "title": "Load a setup",
            "description": "Replace the current setup with a saved one. The current setup is saved automatically first, so this can be undone by loading that copy.",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false }
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Result<(tempfile::TempDir, Server)> {
        let directory = tempfile::tempdir()?;
        let store = Store::open(&directory.path().join(setup::DATABASE))?;
        let server = Server {
            data: directory.path().to_owned(),
            store,
            mame_path: PathBuf::from("mame"),
            allow_other: false,
            network: false,
        };
        Ok((directory, server))
    }

    fn request(server: &mut Server, id: u64, method: &str, params: Value) -> Value {
        server
            .handle(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .expect("a reply")
    }

    #[test]
    fn handshake_lists_tools_and_changes_settings() -> Result<()> {
        let (_directory, mut server) = server()?;
        let init = request(&mut server, 1, "initialize", json!({ "protocolVersion": "2025-06-18" }));
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(server
            .handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .is_none());
        let tools = request(&mut server, 2, "tools/list", json!({}));
        assert!(tools["result"]["tools"].as_array().unwrap().len() >= 10);

        let changed = request(
            &mut server,
            3,
            "tools/call",
            json!({ "name": "change_setting", "arguments": { "key": "video.effect", "value": "sharp" } }),
        );
        assert_eq!(changed["result"]["isError"], false);
        assert_eq!(changed["result"]["structuredContent"]["after"], "sharp");

        let rejected = request(
            &mut server,
            4,
            "tools/call",
            json!({ "name": "change_setting", "arguments": { "key": "video.effect", "value": "vaporwave" } }),
        );
        assert_eq!(rejected["result"]["isError"], true);

        let undone = request(&mut server, 5, "tools/call", json!({ "name": "undo_last_change" }));
        assert_eq!(undone["result"]["structuredContent"]["reverted"], "video.effect");
        let unknown = request(&mut server, 6, "nope", json!({}));
        assert_eq!(unknown["error"]["code"], -32601);
        Ok(())
    }

    #[test]
    fn removes_only_the_input_block() {
        let text = "<system name=\"sf2\">\n    <input>\n        <port/>\n    </input>\n    <counters/>\n</system>\n";
        let cleaned = without_input_block(text).unwrap();
        assert_eq!(cleaned, "<system name=\"sf2\">\n    <counters/>\n</system>\n");
        assert!(without_input_block(&cleaned).is_none());
    }

    #[test]
    fn a_picture_name_never_leaves_the_pictures_folder() -> Result<()> {
        let (directory, mut server) = server()?;
        let mut png = Vec::new();
        image::RgbImage::new(4, 4).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
        let added = request(
            &mut server,
            1,
            "tools/call",
            json!({ "name": "add_picture", "arguments": { "name": "../../../escape", "image_base64": mods::to_base64(&png) } }),
        );
        assert_eq!(added["result"]["isError"], false, "{added}");
        assert_eq!(added["result"]["structuredContent"]["saved_as"], "escape");
        assert!(media::list_pictures(directory.path()).iter().any(|(name, _)| name == "escape"));
        assert!(!directory.path().parent().unwrap().join("escape.png").exists());
        Ok(())
    }

    #[test]
    fn over_the_network_no_tool_reads_a_path_on_this_computer() -> Result<()> {
        let (directory, mut server) = server()?;
        server.over_network();
        let secret = directory.path().join("secret.png");
        image::RgbImage::new(4, 4).save(&secret)?;
        let path = secret.to_string_lossy().into_owned();
        for (id, call) in [
            json!({ "name": "add_picture", "arguments": { "image_path": path } }),
            json!({ "name": "import_game_mod", "arguments": { "file_path": path } }),
        ]
        .into_iter()
        .enumerate()
        {
            let refused = request(&mut server, id as u64, "tools/call", call);
            assert_eq!(refused["result"]["isError"], true);
            assert!(refused["result"]["content"][0]["text"].as_str().unwrap_or_default().contains("out of reach"), "{refused}");
        }
        assert!(media::list_pictures(directory.path()).is_empty());
        Ok(())
    }

    #[test]
    fn downloads_only_reach_the_public_internet() {
        for url in [
            "http://127.0.0.1/cat.png",
            "http://localhost:8477/x",
            "http://192.168.1.1/",
            "http://10.0.0.8/a.png",
            "http://172.20.0.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:192.168.0.1]/",
            "http://user:secret@8.8.8.8/",
            "ftp://8.8.8.8/cat.png",
            "file:///etc/hosts",
            "https://8.8.8.8:99999/",
            "http://localhost./",
            "http://example%2ecom/",
            "http://8.8.8.8\\@127.0.0.1/",
            "http://exa_mple.com/",
            "http:///x",
        ] {
            assert!(public_address(url).is_err(), "{url} should be refused");
        }
        let (host, port, address) = public_address("https://8.8.8.8/cat.png?size=big").unwrap();
        assert_eq!((host.as_str(), port, address.to_string().as_str()), ("8.8.8.8", 443, "8.8.8.8"));
        assert_eq!(public_address("http://1.1.1.1:8080/x").unwrap().1, 8080);
        assert!(public_address("https://[2606:4700:4700::1111]/x").is_ok());
    }
}
