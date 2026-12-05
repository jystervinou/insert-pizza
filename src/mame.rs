use crate::settings::{Effect, Launch, Profile};
use anyhow::{Context, Result, bail, ensure};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// The MAME release Insert Pizza is tested with.
pub const PINNED_VERSION: &str = "0.289";
/// Oldest MAME release with the Lua API the in-game companion uses.
const MINIMUM_MINOR: u32 = 254;

/// The release number in a build string: "MAME v0.289 (mame0289)" gives "0.289".
pub fn version_of(build: &str) -> &str {
    build.split_whitespace().nth(1).map_or(build, |version| version.trim_start_matches('v'))
}

fn minor(version: &str) -> Option<u32> {
    let version = version.trim_start_matches('v');
    let (major, rest) = version.split_once('.')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (major == "0").then(|| digits.parse().ok()).flatten()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    pub name: String,
    pub title: String,
    pub year: String,
    pub maker: String,
    pub parent: String,
    pub players: u8,
    pub buttons: u8,
    /// Human readable control types, e.g. "joystick 8-way, trackball".
    pub controls: String,
    /// Screen rotation in degrees; 90 and 270 are vertical games.
    pub rotate: u16,
    /// Why this MAME cannot play it, when it cannot: it stays in the list,
    /// greyed, with the reason.
    pub problem: Option<Problem>,
}

/// Why a set in the ROM folder does not play with this MAME. A ROM file
/// carries no MAME version: MAME knows each game's files by their checksums,
/// and a set made for another version can miss some or hold other ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Some files are missing (`needs`: the parent game or BIOS they belong
    /// to, when it is another set) or are not the ones this MAME expects.
    Files { missing: usize, wrong: usize, needs: Vec<String> },
    /// The archive holds none of this game's files.
    Empty,
    /// This MAME has no game by that name: a typo, or a set renamed since.
    Unknown,
}

impl Problem {
    /// How it is kept in the database.
    pub fn code(&self) -> String {
        match self {
            Self::Files { missing, wrong, needs } => format!("files:{missing}:{wrong}:{}", needs.join(",")),
            Self::Empty => "empty".into(),
            Self::Unknown => "unknown".into(),
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "" => None,
            "empty" => Some(Self::Empty),
            "unknown" => Some(Self::Unknown),
            _ => {
                let mut parts = code.strip_prefix("files:")?.splitn(3, ':');
                let missing = parts.next()?.parse().ok()?;
                let wrong = parts.next()?.parse().ok()?;
                let needs = parts.next().unwrap_or("").split(',').filter(|name| !name.is_empty()).map(str::to_owned).collect();
                Some(Self::Files { missing, wrong, needs })
            }
        }
    }

    /// The reason in words, for the screen (English: translated through its
    /// template) and for the assistant.
    pub fn describe(&self, version: &str) -> String {
        match self {
            Self::Files { needs, .. } if !needs.is_empty() => {
                format!("ALSO NEEDS {}", needs.iter().map(|name| format!("{}.ZIP", name.to_uppercase())).collect::<Vec<_>>().join(" + "))
            }
            Self::Files { wrong, .. } if *wrong > 0 => format!("FILES MADE FOR ANOTHER MAME (THIS ONE IS {version})"),
            Self::Files { missing: 1, .. } => format!("1 FILE MISSING FOR MAME {version}"),
            Self::Files { missing, .. } => format!("{missing} FILES MISSING FOR MAME {version}"),
            Self::Empty => "NO FILE OF THIS GAME IN THE ARCHIVE".into(),
            Self::Unknown => format!("MAME {version} HAS NO GAME BY THAT NAME"),
        }
    }

    /// What to do about it, in a few words for the screen.
    pub fn hint(&self) -> &'static str {
        match self {
            Self::Files { needs, .. } if !needs.is_empty() => "DROP IT ON THE WINDOW, LIKE A GAME",
            Self::Files { .. } => "YOUR AI CAN SAY WHICH FILES",
            Self::Empty | Self::Unknown => "IS IT THE RIGHT FILE? YOUR AI CAN HELP",
        }
    }
}

impl Game {
    /// A set this MAME cannot play, shown under its file name.
    pub fn unplayable(name: &str, problem: Problem) -> Self {
        Self { name: name.to_owned(), title: name.to_uppercase(), problem: Some(problem), ..Self::default() }
    }

    pub fn playable(&self) -> bool {
        self.problem.is_none()
    }

    /// Title without MAME's set details: "After Burner II (VER 2.00...)" -> "After Burner II".
    pub fn short_title(&self) -> &str {
        let mut title = self.title.trim();
        while title.ends_with(')') {
            match title.rfind(" (") {
                Some(index) if index > 0 => title = title[..index].trim_end(),
                _ => break,
            }
        }
        if title.is_empty() { &self.title } else { title }
    }

    /// The set details removed by `short_title`.
    pub fn variant(&self) -> &str {
        let short = self.short_title().len();
        self.title.get(short..).unwrap_or("").trim()
    }

    pub fn vertical(&self) -> bool {
        matches!(self.rotate, 90 | 270)
    }
}

#[derive(Clone)]
pub struct Mame {
    pub build: String,
    executable: PathBuf,
    data: PathBuf,
    /// MAME's shared files (plugins, bgfx shaders, artwork), when found.
    share: Option<PathBuf>,
}

/// Lua companion loaded into every game session.
const SESSION_SCRIPT: &str = include_str!("mame/session.lua");
const MODS_SCRIPT: &str = include_str!("mame/mods.lua");
const LAB_SCRIPT: &str = include_str!("mame/lab.lua");
/// Lua script that captures attract-mode screenshots.
const SNAPSHOT_SCRIPT: &str = include_str!("mame/snapshot.lua");
/// Lua script that decodes high scores with MAME's own hi2txt reader.
const SCORES_SCRIPT: &str = include_str!("mame/scores.lua");
/// A tiny game every MAME build has and that needs no ROM: it hosts scripts
/// that only read files.
const HOST_MACHINE: &str = "pong";

impl Mame {
    pub fn open(executable: &Path, data: &Path, allow_other: bool) -> Result<Self> {
        let executable = if executable.is_absolute() || executable.components().count() > 1 {
            crate::platform::canonical(executable)?
        } else {
            executable.to_owned()
        };
        let output = crate::platform::command(&executable)
            .arg("-help")
            .env("SDL_MAC_BACKGROUND_APP", "1")
            .output()
            .with_context(|| format!("Start MAME at {}", executable.display()))?;
        ensure!(
            output.status.success(),
            "MAME -help failed: {}",
            report(&output)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        let build = stdout
            .lines()
            .find(|line| line.starts_with("MAME v"))
            .context("MAME did not report its build in -help")?;
        let version = build.split_whitespace().nth(1).unwrap_or_default();
        // Newer MAME builds are accepted: the library is re-audited whenever the
        // build changes, and ROM sets that no longer match say why in the list.
        ensure!(
            allow_other || minor(version).is_some_and(|minor| minor >= MINIMUM_MINOR),
            "Insert Pizza needs MAME 0.{MINIMUM_MINOR} or newer (tested with {PINNED_VERSION}); found {build}."
        );
        Ok(Self {
            build: build.to_owned(),
            share: find_share(&executable),
            executable,
            data: data.to_owned(),
        })
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// The release number, "0.289", from the build ("MAME v0.289 (mame0289)").
    pub fn version(&self) -> &str {
        version_of(&self.build)
    }

    pub fn share(&self) -> Option<&Path> {
        self.share.as_deref()
    }

    /// `path` as MAME, which runs in the data folder, is given it (see
    /// `platform::for_mame`).
    fn seen(&self, path: &Path) -> PathBuf {
        crate::platform::for_mame(&self.data, path)
    }

    fn command(&self) -> Command {
        self.command_in(&self.data)
    }

    /// MAME started in `folder` (the data folder, unless told otherwise).
    fn command_in(&self, folder: &Path) -> Command {
        let mut command = crate::platform::command(&self.executable);
        // MAME uses a semicolon-delimited list even on Unix.
        command
            .current_dir(folder)
            .env("SDL_VIDEO_MAC_FULLSCREEN_SPACES", "0")
            .args(["-noreadconfig", "-rompath", "roms"]);
        if let Some(share) = &self.share {
            for (option, subfolder) in [
                ("-pluginspath", "plugins"),
                ("-bgfx_path", "bgfx"),
                ("-artpath", "artwork"),
                ("-languagepath", "language"),
            ] {
                let path = share.join(subfolder);
                if path.is_dir() {
                    command.arg(option).arg(crate::platform::for_mame(folder, &path));
                }
            }
        }
        command
    }

    /// Arguments that put a mod's backdrop behind the game: its layout is
    /// written into `folder`, added to MAME's artwork path.
    fn art_arguments(&self, mods: &[crate::mods::Mod], vertical: bool, folder: &Path) -> Result<(Vec<std::ffi::OsString>, (u32, u32))> {
        let size = crate::mods::write_art(mods, vertical, folder)?;
        let mut paths = std::ffi::OsString::new();
        if let Some(artwork) = self.share.as_ref().map(|share| share.join("artwork")).filter(|path| path.is_dir()) {
            paths.push(self.seen(&artwork));
            // MAME uses a semicolon-delimited list even on Unix.
            paths.push(";");
        }
        paths.push(self.seen(folder));
        let arguments = vec![
            "-artpath".into(),
            paths,
            "-override_artwork".into(),
            crate::mods::BACKDROP_ART.into(),
            "-view".into(),
            crate::mods::BACKDROP_VIEW.into(),
        ];
        Ok((arguments, size))
    }

    /// Whether the game's screen is vertical, and how many screens it has.
    pub fn display_shape(&self, game: &str) -> Result<(bool, usize)> {
        ensure!(valid_name(game), "{game:?} is not a MAME short name");
        let output = self.background().arg("-listxml").arg(game).output()?;
        display_shape(&String::from_utf8_lossy(&output.stdout), game).with_context(|| format!("MAME does not describe {game}'s screen"))
    }

    /// A MAME command that never shows a window or takes keyboard focus.
    /// MAME runs nobody sees (game list, ROM checks, pictures): SDL's dummy
    /// drivers, so they can never take the screen, the focus or the sound
    /// from the selector (a fullscreen selector would flash black).
    /// The game's driver in MAME's source code, on GitHub, for this
    /// version of MAME: what an AI reads to understand the hardware.
    pub fn driver_source(&self, game: &str) -> Result<Option<String>> {
        ensure!(valid_name(game), "{game:?} is not a MAME short name");
        let listed = self.background().arg("-listsource").arg(game).output()?;
        let Some(file) = String::from_utf8_lossy(&listed.stdout).split_whitespace().nth(1).map(str::to_owned) else {
            return Ok(None);
        };
        let version = self.background().arg("-version").output()?;
        let digits: String = String::from_utf8_lossy(&version.stdout)
            .split_whitespace()
            .next()
            .unwrap_or("")
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let tag = if digits.is_empty() { "master".to_owned() } else { format!("mame{digits}") };
        Ok(Some(format!("https://github.com/mamedev/mame/blob/{tag}/src/mame/{file}")))
    }

    fn background(&self) -> Command {
        self.background_in(&self.data)
    }

    fn background_in(&self, folder: &Path) -> Command {
        let mut command = self.command_in(folder);
        command
            .env("SDL_MAC_BACKGROUND_APP", "1")
            .env("SDL_VIDEO_DRIVER", "dummy")
            .env("SDL_AUDIO_DRIVER", "dummy");
        command
    }

    /// Games' details from MAME, and the names it has no machine for at all.
    pub fn catalog(&self, names: &[String]) -> Result<(BTreeMap<String, Game>, BTreeSet<String>)> {
        let mut found = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for batch in names.chunks(128) {
            let output = self.background().arg("-listxml").args(batch).output()?;
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !output.status.success()
                && !(stderr.contains("No matching machines found")
                    && stderr
                        .lines()
                        .all(|line| line.starts_with("No matching machines found")))
            {
                bail!("MAME metadata scan failed: {}", stderr.trim());
            }
            if !output.stdout.is_empty() {
                let wanted = batch.iter().map(String::as_str).collect();
                found.extend(parse_catalog(output.stdout.as_slice(), &wanted, &mut seen)?);
            }
        }
        let unknown = names.iter().filter(|name| !seen.contains(*name)).cloned().collect();
        Ok((found, unknown))
    }

    pub fn verify(&self, name: &str) -> Result<()> {
        ensure!(valid_name(name), "Invalid MAME short name {name:?}");
        let output = self.background().args(["-verifyroms", name]).output()?;
        ensure!(output.status.success(), "{}", report(&output));
        Ok(())
    }

    /// Full `-verifyroms` report for diagnostics.
    pub fn audit_report(&self, name: &str) -> Result<(bool, String)> {
        ensure!(valid_name(name), "Invalid MAME short name {name:?}");
        let output = self.background().args(["-verifyroms", name]).output()?;
        Ok((output.status.success(), report(&output)))
    }

    /// Check games with this MAME: each one is playable (`None`) or has a
    /// problem.
    pub fn audit(&self, games: &[Game]) -> Result<BTreeMap<String, Option<Problem>>> {
        if games.is_empty() {
            return Ok(BTreeMap::new());
        }
        let output = self
            .background()
            .arg("-verifyroms")
            .args(games.iter().map(|game| &game.name))
            .output()?;
        ensure!(
            output.status.success() || matches!(output.status.code(), Some(2 | 5)),
            "MAME ROM audit failed: {}",
            report(&output)
        );
        let names: Vec<&str> = games.iter().map(|game| game.name.as_str()).collect();
        Ok(parse_audit(&String::from_utf8_lossy(&output.stdout), &names))
    }

    /// Launch a game and wait for it to exit. Returns the time played.
    pub fn play(&self, session: &Session<'_>) -> Result<Duration> {
        for directory in [
            "cfg",
            "nvram",
            "states",
            "snapshots",
            "diff",
            "logs",
            "controls",
            "mame-home/hiscore",
        ] {
            fs::create_dir_all(self.data.join(directory))?;
        }
        let log = self.data.join("logs/mame.log");
        if let Err(error) = self.verify(&session.game.name) {
            fs::write(&log, format!("{error:#}\n"))?;
            return Err(error).context("ROM audit failed");
        }
        forget_session_input_defaults(&self.data.join("cfg/default.cfg"))?;
        let mut script = tempfile::Builder::new()
            .prefix(".insert-pizza-")
            .suffix(".lua")
            .tempfile_in(&self.data)?;
        if session.launch.mods.is_empty() {
            let _ = fs::remove_file(self.data.join("logs/mods.txt"));
        }
        script.write_all(play_script(session, &self.data, &|path| self.seen(path)).as_bytes())?;
        script.flush()?;
        // A mod's picture behind the game: the newest one switched on.
        let art = tempfile::Builder::new().prefix(".insert-pizza-art-").tempdir_in(&self.data)?;
        let mods = &session.launch.mods;
        let backdrop = if crate::mods::needs_art(mods) {
            let vertical = matches!(session.game.rotate, 90 | 270);
            self.art_arguments(mods, vertical, art.path()).map(|(arguments, _)| arguments).unwrap_or_default()
        } else {
            Vec::new()
        };
        // Voice lines: mods.lua names them in logs/events.txt, a listener
        // plays them next to the game.
        let events = self.data.join("logs/events.txt");
        let _ = fs::write(&events, "");
        let voices: std::collections::HashMap<String, PathBuf> = crate::mods::voices(mods)
            .into_iter()
            .filter_map(|(id, wav)| {
                let path = art.path().join(format!("voice_{id}.wav"));
                fs::write(&path, wav).ok().map(|_| (id, path))
            })
            .collect();
        let listening = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let listener = (!voices.is_empty()).then(|| {
            let (listening, events, volume) = (listening.clone(), events.clone(), session.launch.volume);
            std::thread::spawn(move || listen_for_voices(&events, &voices, volume, &listening))
        });
        let _stop_listening = StopOnDrop(listening, listener);

        let mut effect = session.launch.effect;
        loop {
            let started = Instant::now();
            let sink = File::create(&log)?;
            let status = self
                .command()
                .env("SDL_WINDOW_ACTIVATE_WHEN_SHOWN", "1")
                .arg(&session.game.name)
                .args(launch_arguments(session, effect))
                .args(&backdrop)
                .arg("-autoboot_script")
                .arg(self.seen(script.path()))
                .stdout(Stdio::from(sink.try_clone()?))
                .stderr(Stdio::from(sink))
                .status()
                .context("Launch standalone MAME")?;
            let played = started.elapsed();
            if status.success() {
                return Ok(played);
            }
            if matches!(effect, Effect::Crt | Effect::CrtDeluxe) && played < Duration::from_secs(5) {
                // The CRT shader needs bgfx; fall back to plain video once.
                effect = Effect::Sharp;
                continue;
            }
            let output = fs::read_to_string(&log).unwrap_or_default();
            let last_line = output
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("See logs/mame.log for details");
            bail!("MAME exited ({status}). {last_line}");
        }
    }

    /// Run a game headless and capture attract-mode screenshots into `work`.
    /// Never touches the player's saves or settings.
    pub fn capture(
        &self,
        name: &str,
        work: &Path,
        timeout: Duration,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<PathBuf>> {
        ensure!(valid_name(name), "Invalid MAME short name {name:?}");
        let script = work.join("snapshot.lua");
        fs::write(&script, SNAPSHOT_SCRIPT)?;
        let shots = work.join("shots");
        fs::create_dir_all(&shots)?;
        let mut child = self
            .background()
            .arg(name)
            .args([
                "-video",
                "none",
                "-sound",
                "none",
                "-nothrottle",
                "-skip_gameinfo",
                "-noplugins",
                "-keyboardprovider",
                "none",
                "-mouseprovider",
                "none",
                "-joystickprovider",
                "none",
                "-seconds_to_run",
                "45",
                "-snapname",
                "%i",
            ])
            .arg("-snapshot_directory")
            .arg(self.seen(&shots))
            .args(["-cfg_directory", "-nvram_directory", "-diff_directory", "-state_directory"]
                .into_iter()
                .flat_map(|option| [std::ffi::OsString::from(option), self.seen(&work.join("scratch")).into_os_string()])
                .collect::<Vec<std::ffi::OsString>>())
            .arg("-autoboot_script")
            .arg(self.seen(&script))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Start MAME for screenshots")?;
        let deadline = Instant::now() + timeout;
        loop {
            if child.try_wait()?.is_some() {
                break;
            }
            if Instant::now() > deadline || cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut images: Vec<_> = fs::read_dir(&shots)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
            .collect();
        images.sort();
        Ok(images)
    }

    /// Decode the high scores of `sets` with MAME's hi2txt reader, headless.
    /// `work` must hold copies of the score files (hi/<set>.hi and
    /// nvram/<set>/); `definitions` is the folder holding hi2txt/. Returns the
    /// script's report (see mame/scores.lua).
    pub fn decode_scores(&self, work: &Path, definitions: &Path, sets: &[String]) -> Result<String> {
        let decoder = self
            .share
            .as_ref()
            .map(|share| share.join("plugins/data/data_hiscore.lua"))
            .filter(|path| path.is_file())
            .context("This MAME has no data plugin (plugins/data/data_hiscore.lua) to read high scores with")?;
        let report = work.join("scores.txt");
        let quoted: Vec<String> = sets.iter().filter(|set| valid_name(set)).map(|set| lua_string(set)).collect();
        let script = work.join("scores.lua");
        // MAME runs in `work` here.
        let seen = |path: &Path| crate::platform::for_mame(work, path);
        fs::write(
            &script,
            format!(
                "INSERT_PIZZA = {{ decoder = {}, definitions = {}, out = {}, sets = {{ {} }} }}\n{SCORES_SCRIPT}",
                lua_string(&seen(&decoder).to_string_lossy()),
                lua_string(&seen(definitions).to_string_lossy()),
                lua_string(&seen(&report).to_string_lossy()),
                quoted.join(", "),
            ),
        )?;
        let scratch = work.join("scratch");
        fs::create_dir_all(&scratch)?;
        let mut child = self
            .background_in(work)
            .arg(HOST_MACHINE)
            .args([
                "-video", "none", "-sound", "none", "-nothrottle", "-skip_gameinfo", "-noplugins",
                "-keyboardprovider", "none", "-mouseprovider", "none", "-joystickprovider", "none",
                "-seconds_to_run", "120",
            ])
            .arg("-nvram_directory")
            .arg(seen(&work.join("nvram")))
            .args(["-cfg_directory", "-diff_directory", "-state_directory", "-snapshot_directory"]
                .into_iter()
                .flat_map(|option| [std::ffi::OsString::from(option), seen(&scratch).into_os_string()])
                .collect::<Vec<std::ffi::OsString>>())
            .arg("-autoboot_script")
            .arg(seen(&script))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Start MAME to read high scores")?;
        let deadline = Instant::now() + Duration::from_secs(90);
        while child.try_wait()?.is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!("MAME took too long to read the high scores");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        fs::read_to_string(&report).context("MAME did not report any high scores")
    }

    /// How fast this computer emulates `game` with nothing else to do, in
    /// percent of the real machine's speed (100: just fast enough), over
    /// `seconds` emulated seconds, headless. None when it could not finish
    /// within `limit`, that is far too slow. Nothing of the owner's is
    /// touched: MAME's settings and saves go to a scratch folder.
    pub fn benchmark(&self, game: &str, seconds: u32, limit: Duration) -> Result<Option<f64>> {
        ensure!(valid_name(game), "{game:?} is not a MAME short name");
        let scratch = tempfile::tempdir()?;
        let report = scratch.path().join("bench.txt");
        let errors = scratch.path().join("errors.txt");
        let mut child = self
            .background()
            .arg(game)
            .args(["-bench", &seconds.to_string(), "-skip_gameinfo", "-noplugins"])
            .args(["-keyboardprovider", "none", "-mouseprovider", "none", "-joystickprovider", "none"])
            .args(
                ["-cfg_directory", "-nvram_directory", "-diff_directory", "-state_directory", "-snapshot_directory", "-homepath"]
                    .into_iter()
                    .flat_map(|option| [std::ffi::OsString::from(option), scratch.path().as_os_str().to_owned()]),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::from(File::create(&report)?))
            .stderr(Stdio::from(File::create(&errors)?))
            .spawn()
            .context("Start MAME to measure the speed")?;
        let deadline = Instant::now() + limit;
        while child.try_wait()?.is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        match bench_speed(&fs::read_to_string(&report).unwrap_or_default()) {
            Some(speed) => Ok(Some(speed)),
            None => {
                let errors = fs::read_to_string(&errors).unwrap_or_default();
                bail!("MAME could not run {game}: {}", errors.trim().lines().take(8).collect::<Vec<_>>().join(" "))
            }
        }
    }

    /// Run a game headless on the AI's workbench: with `mods` applied, a
    /// coin and START at `start_at`, screenshots at `shots` (emulated
    /// seconds), and with `dump`, every memory region saved to files. The
    /// owner's files are never touched.
    pub fn lab(&self, game: &str, plan: &LabPlan<'_>) -> Result<LabRun> {
        let LabPlan { mods, shots, start_at, coin_only, dump, peek, hold, ram_at, graphics } = *plan;
        ensure!(valid_name(game), "{game:?} is not a MAME short name");
        let work = tempfile::tempdir()?;
        let scratch = work.path().join("scratch");
        let pictures = work.path().join("shots");
        let regions = work.path().join("regions");
        let ram = work.path().join("ram");
        for folder in [&scratch, &pictures, &regions, &ram] {
            fs::create_dir_all(folder)?;
        }
        let events = work.path().join("events.txt");
        let mut ram_at: Vec<f64> = ram_at.iter().copied().filter(|at| at.is_finite() && *at >= 0.0).collect();
        ram_at.sort_by(f64::total_cmp);
        let listing = work.path().join("listing.txt");
        let report = work.path().join("mods.txt");
        let mut shots: Vec<f64> = shots.iter().copied().filter(|at| at.is_finite() && *at >= 0.0).collect();
        shots.sort_by(f64::total_cmp);
        let last = shots.last().copied().unwrap_or(0.0);
        let after = mods.iter().map(|game_mod| game_mod.after_seconds).fold(0.0, f64::max);
        let stop = last
            .max(after)
            .max(start_at.map_or(0.0, |at| at + 1.5))
            .max(peek.map_or(0.0, |peek| peek.at))
            .max(ram_at.last().copied().unwrap_or(0.0))
            .max(graphics.map_or(0.0, |view| view.at))
            + 0.5;
        let graphics_file = work.path().join("graphics.bin");
        let graphics_lua = match graphics {
            Some(view) => {
                ensure!(view.count >= 1 && view.count <= 1024, "1 to 1024 tiles");
                let (palette, first_pen) = view.palette.clone().unwrap_or_default();
                format!(
                    "{{ region = {}, offset = {}, layout = {}, first = {}, count = {}, at = {}, out = {}, palette = {}, first_pen = {first_pen}, colors = {} }}",
                    lua_string(&view.region),
                    view.offset,
                    crate::mods::layout_lua(&view.layout),
                    view.first,
                    view.count,
                    view.at,
                    lua_string(&self.seen(&graphics_file).to_string_lossy()),
                    if palette.is_empty() { "nil".to_owned() } else { lua_string(&palette) },
                    1u32 << view.layout.planes.len()
                )
            }
            None => "nil".to_owned(),
        };
        let peeked = work.path().join("peek.bin");
        let peek_lua = match peek {
            Some(peek) => {
                ensure!(peek.length > 0 && peek.length <= 65536, "Read 1 to 65536 bytes");
                format!(
                    "{{ cpu = {}, space = {}, address = {}, length = {}, at = {}, out = {} }}",
                    lua_string(&peek.cpu),
                    lua_string(&peek.space),
                    peek.address,
                    peek.length,
                    peek.at,
                    lua_string(&self.seen(&peeked).to_string_lossy())
                )
            }
            None => "nil".to_owned(),
        };
        let list = |values: &[f64]| values.iter().map(f64::to_string).collect::<Vec<_>>().join(", ");
        // Backdrop and stickers show in the snapshots too.
        let mut backdrop_arguments = Vec::new();
        if crate::mods::needs_art(mods) {
            let (vertical, _) = self.display_shape(game)?;
            let (arguments, (width, height)) = self.art_arguments(mods, vertical, &work.path().join("art"))?;
            backdrop_arguments = arguments;
            let size = if width < height { "600x800" } else { "800x600" };
            backdrop_arguments.extend(["-snapview", crate::mods::BACKDROP_VIEW, "-snapsize", size].map(Into::into));
        }
        let script = work.path().join("lab.lua");
        fs::write(
            &script,
            format!(
                "INSERT_PIZZA_MODS = {}\nINSERT_PIZZA_MODS_REPORT = {}\nINSERT_PIZZA_EVENTS = {}\nINSERT_PIZZA_LAB = {{ shots = {{ {} }}, start_at = {}, dump = {}, out = {}, stop = {stop}, peek = {peek_lua}, hold = {{ {} }}, ram_at = {{ {} }}, ram = {}, graphics = {graphics_lua}, coin_only = {coin_only} }}\n{MODS_SCRIPT}\n{LAB_SCRIPT}",
                crate::mods::lua(mods),
                lua_string(&self.seen(&report).to_string_lossy()),
                lua_string(&self.seen(&events).to_string_lossy()),
                list(&shots),
                start_at.map_or("nil".to_owned(), |at| at.to_string()),
                if dump { lua_string(&self.seen(&regions).to_string_lossy()) } else { "nil".to_owned() },
                lua_string(&self.seen(&listing).to_string_lossy()),
                hold.iter().map(|name| lua_string(name)).collect::<Vec<_>>().join(", "),
                list(&ram_at),
                lua_string(&self.seen(&ram).to_string_lossy()),
            ),
        )?;
        let mut child = self
            .background()
            .arg(game)
            .args(["-video", "none", "-sound", "none", "-nothrottle", "-skip_gameinfo", "-noplugins"])
            .args(["-keyboardprovider", "none", "-mouseprovider", "none", "-joystickprovider", "none"])
            .args(["-seconds_to_run", &((stop + 30.0).ceil() as u64).to_string(), "-snapname", "%i"])
            .args(&backdrop_arguments)
            .arg("-snapshot_directory")
            .arg(self.seen(&pictures))
            .args(
                ["-cfg_directory", "-nvram_directory", "-diff_directory", "-state_directory", "-homepath"]
                    .into_iter()
                    .flat_map(|option| [std::ffi::OsString::from(option), self.seen(&scratch).into_os_string()]),
            )
            .arg("-autoboot_script")
            .arg(self.seen(&script))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(File::create(work.path().join("errors.txt"))?))
            .spawn()
            .context("Start MAME for the workbench")?;
        let deadline = Instant::now() + Duration::from_secs(120);
        while child.try_wait()?.is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!("MAME took too long on the workbench");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // The files the script names are seen from the folder MAME ran in.
        let listing: String = fs::read_to_string(&listing)
            .unwrap_or_default()
            .lines()
            .map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
                ["region", tag, size, file] if Path::new(file).is_relative() && !file.is_empty() => {
                    format!("region\t{tag}\t{size}\t{}\n", self.data.join(file).display())
                }
                _ => format!("{line}\n"),
            })
            .collect();
        if listing.is_empty() {
            let errors = fs::read_to_string(work.path().join("errors.txt")).unwrap_or_default();
            bail!("MAME could not run {game}: {}", errors.trim().lines().take(8).collect::<Vec<_>>().join(" "));
        }
        let mut pictures: Vec<PathBuf> = fs::read_dir(&pictures)?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
            .collect();
        pictures.sort();
        // For developers: keep the script and the layout to replay a run.
        if let Some(keep) = crate::env_var("KEEP_LAB") {
            let art = Path::new("art").join(crate::mods::BACKDROP_ART);
            let keep = PathBuf::from(keep);
            let _ = fs::create_dir_all(keep.join(&art));
            let _ = fs::copy(&script, keep.join("lab.lua"));
            for entry in fs::read_dir(work.path().join(&art)).into_iter().flatten().flatten() {
                let _ = fs::copy(entry.path(), keep.join(&art).join(entry.file_name()));
            }
        }
        // Work RAM copies: "<moment>\t<cpu>\t<space>\t<start>\t<file>" lines.
        let mut copies = Vec::new();
        for line in fs::read_to_string(ram.join("index.txt")).unwrap_or_default().lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if let [moment, cpu, space, start, file] = fields[..] {
                if let (Ok(moment), Ok(start), Ok(bytes)) = (moment.parse::<usize>(), start.parse::<u64>(), fs::read(self.data.join(file))) {
                    if ram_at.get(moment.wrapping_sub(1)).is_some() {
                        copies.push(RamCopy { cpu: cpu.to_owned(), space: space.to_owned(), start, bytes });
                    }
                }
            }
        }
        let graphics = match graphics {
            Some(_) => {
                let failed = work.path().join("graphics.bin.error");
                if let Ok(problem) = fs::read_to_string(&failed) {
                    bail!("Could not read these graphics: {}", problem.trim());
                }
                let pens = fs::read(&graphics_file).context("MAME did not read the graphics (is the moment past the end of the run?)")?;
                let colours = fs::read_to_string(work.path().join("graphics.bin.pal"))
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|line| u32::from_str_radix(line.trim(), 16).ok())
                    .collect();
                Some(Graphics { pens, colours })
            }
            None => None,
        };
        Ok(LabRun {
            graphics,
            peek: peek.and_then(|_| fs::read(&peeked).ok()),
            listing,
            report: fs::read_to_string(&report).unwrap_or_default(),
            events: fs::read_to_string(&events).unwrap_or_default(),
            ram: copies,
            shots: pictures,
            _work: work,
        })
    }

    /// The game's original screen refresh rate in Hz, from MAME's machine list.
    pub fn refresh_rate(&self, game: &str) -> Result<Option<f64>> {
        ensure!(valid_name(game), "{game:?} is not a MAME short name");
        let output = self.background().arg("-listxml").arg(game).output()?;
        Ok(display_refresh(&String::from_utf8_lossy(&output.stdout), game))
    }
}

/// How fast a game really ran, and how long: MAME's last line, like
/// "Average speed: 87.43% (60 seconds)".
pub fn played_speed(log: &str) -> Option<(f64, u64)> {
    let line = log.lines().rev().find(|line| line.trim_start().starts_with("Average speed:"))?;
    let speed = bench_speed(line)?;
    let seconds = line.split('(').nth(1)?.split_whitespace().next()?.parse().ok()?;
    Some((speed, seconds))
}

/// "Average speed: 1070.62% (19 seconds)" from MAME's -bench.
fn bench_speed(report: &str) -> Option<f64> {
    let line = report.lines().find(|line| line.trim_start().starts_with("Average speed:"))?;
    line.split(':').nth(1)?.trim().split('%').next()?.trim().parse().ok()
}

/// The refresh rate of `game`'s first screen in MAME's -listxml.
fn display_refresh(xml: &str, game: &str) -> Option<f64> {
    let start = xml.find(&format!("<machine name=\"{game}\""))?;
    let machine = &xml[start..];
    let machine = &machine[..machine.find("</machine>").unwrap_or(machine.len())];
    let display = &machine[machine.find("<display ")?..];
    let display = &display[..display.find('>')?];
    let value = &display[display.find("refresh=\"")? + "refresh=\"".len()..];
    value[..value.find('"')?].parse().ok()
}

/// Whether `game`'s first screen is vertical (rotated 90 or 270 degrees),
/// and how many screens it has, from MAME's -listxml.
fn display_shape(xml: &str, game: &str) -> Option<(bool, usize)> {
    let start = xml.find(&format!("<machine name=\"{game}\""))?;
    let machine = &xml[start..];
    let machine = &machine[..machine.find("</machine>").unwrap_or(machine.len())];
    let screens = machine.matches("<display ").count();
    let display = &machine[machine.find("<display ")?..];
    let display = &display[..display.find('>')?];
    let rotate = display.find("rotate=\"").map_or("0", |at| {
        let value = &display[at + "rotate=\"".len()..];
        &value[..value.find('"').unwrap_or(0)]
    });
    Some((matches!(rotate, "90" | "270"), screens))
}

/// Memory to read during a workbench run: `length` bytes at `address` in a
/// CPU's address space, `at` emulated seconds in.
pub struct Peek {
    pub cpu: String,
    pub space: String,
    pub address: u64,
    pub length: u64,
    pub at: f64,
}

/// Numbers in work RAM: with `wanted` (one value per copy, as read on
/// screen), those that hold exactly these values; without, those that went
/// up between the copies and never down: counters (hits, stage) and
/// scores. One to four bytes, binary or BCD, best guesses first.
pub fn find_numbers(copies: &[RamCopy], moments: &[f64], wanted: Option<&[u64]>) -> Vec<serde_json::Value> {
    // Shares (RAM read by name) after CPU addresses: the same RAM is then
    // listed once, at its address.
    let mut blocks: std::collections::BTreeMap<(bool, String, String, u64), Vec<&RamCopy>> = std::collections::BTreeMap::new();
    for copy in copies {
        blocks.entry((copy.space == "share", copy.cpu.clone(), copy.space.clone(), copy.start)).or_default().push(copy);
    }
    let mut found: Vec<(u32, serde_json::Value)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for ((_, cpu, space, start), list) in blocks {
        if list.len() != moments.len() {
            continue;
        }
        let size = list.iter().map(|copy| copy.bytes.len()).min().unwrap_or(0);
        let mut taken = vec![false; size];
        // Wider numbers first, so a score is not also listed byte by byte.
        let kinds = [(4usize, true, false), (4, true, true), (3, true, false), (3, true, true), (2, true, false), (2, true, true), (2, false, false), (2, false, true), (1, true, false), (1, false, false)];
        for (width, bcd, little) in kinds {
            for offset in 0..size.saturating_sub(width - 1) {
                if taken[offset..offset + width].iter().any(|&t| t) {
                    continue;
                }
                let read = |copy: &RamCopy| -> Option<u64> {
                    let mut bytes = copy.bytes[offset..offset + width].to_vec();
                    if little {
                        bytes.reverse();
                    }
                    let mut value = 0u64;
                    for byte in bytes {
                        if bcd {
                            if byte >> 4 > 9 || byte & 15 > 9 {
                                return None;
                            }
                            value = value * 100 + u64::from(byte >> 4) * 10 + u64::from(byte & 15);
                        } else {
                            value = value * 256 + u64::from(byte);
                        }
                    }
                    Some(value)
                };
                let Some(values) = list.iter().map(|copy| read(copy)).collect::<Option<Vec<u64>>>() else { continue };
                let rises = values.windows(2).filter(|pair| pair[1] > pair[0]).count();
                if let Some(wanted) = wanted {
                    if values != wanted {
                        continue;
                    }
                } else if values.windows(2).any(|pair| pair[1] < pair[0]) || rises < 2 || values[0] == 0 && rises < 3 {
                    continue;
                }
                // A wide number has at least two bytes that move, side by
                // side; otherwise it is a narrower one, or two numbers.
                let moves: Vec<bool> = (offset..offset + width)
                    .map(|at| list.iter().any(|copy| copy.bytes[at] != list[0].bytes[at]))
                    .collect();
                let moving = moves.iter().filter(|&&moved| moved).count();
                if width > 1 && moving < 2 && !(wanted.is_some() && moving == 1 && !bcd) {
                    continue;
                }
                let first_moving = moves.iter().position(|&moved| moved).unwrap_or(0);
                let last_moving = moves.iter().rposition(|&moved| moved).unwrap_or(0);
                if moves[first_moving..=last_moving].iter().any(|&moved| !moved) {
                    continue;
                }
                // A top byte that stays 0: the narrower number is the one.
                let top = if little { offset + width - 1 } else { offset };
                if width > 1 && list.iter().all(|copy| copy.bytes[top] == 0) {
                    continue;
                }
                let step = values[values.len() - 1].saturating_sub(values[0]) / rises.max(1) as u64;
                if wanted.is_none() && (!bcd && width == 2 && step > 1000 || !bcd && width == 1 && step > 40) {
                    continue; // a timer
                }
                let mut score = rises as u32 * 10;
                if bcd && width >= 2 {
                    score += 15;
                }
                if !bcd && width == 1 && step <= 5 {
                    score += 8;
                }
                for t in &mut taken[offset..offset + width] {
                    *t = true;
                }
                // The same RAM seen at another address (a mirror): once.
                if !seen.insert((offset, width, bcd, little, values.clone())) {
                    continue;
                }
                let address = start + offset as u64;
                let mut number = if space == "share" {
                    serde_json::json!({ "share": cpu, "offset": format!("0x{address:x}") })
                } else {
                    serde_json::json!({ "cpu": cpu, "space": space, "address": format!("0x{address:x}") })
                };
                number["bytes"] = serde_json::json!(width);
                number["bcd"] = serde_json::json!(bcd);
                number["byte_order"] = serde_json::json!(if little { "little" } else { "big" });
                number["values"] = serde_json::json!(values);
                found.push((score, number));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, value)| value).collect()
}

/// What to do on the workbench.
#[derive(Clone, Copy, Default)]
pub struct LabPlan<'a> {
    pub mods: &'a [crate::mods::Mod],
    /// Screenshots, in emulated seconds.
    pub shots: &'a [f64],
    /// When to insert a coin (START follows a second later).
    pub start_at: Option<f64>,
    /// A coin without START: to see the title screen.
    pub coin_only: bool,
    /// Save every memory region to files.
    pub dump: bool,
    pub peek: Option<&'a Peek>,
    /// Inputs held down from 2 seconds after START (fire buttons...).
    pub hold: &'a [String],
    /// Moments to copy the CPUs' work RAM.
    pub ram_at: &'a [f64],
    pub graphics: Option<&'a GraphicsView>,
}

/// Graphics to read from a memory region on the workbench.
pub struct GraphicsView {
    pub region: String,
    pub offset: u64,
    pub layout: crate::mods::Layout,
    pub first: u64,
    pub count: u64,
    pub at: f64,
    /// The palette and pen of colour 0, for the colours.
    pub palette: Option<(String, u64)>,
}

/// Graphics as read: one pen per pixel, tile after tile, and the colours
/// of the pens when a palette was given.
pub struct Graphics {
    pub pens: Vec<u8>,
    pub colours: Vec<u32>,
}

/// A copy of one block of work RAM at a moment of a workbench run.
pub struct RamCopy {
    pub cpu: String,
    pub space: String,
    pub start: u64,
    pub bytes: Vec<u8>,
}

/// What a workbench run produced. The files go away with it.
pub struct LabRun {
    pub graphics: Option<Graphics>,
    /// Triggers that fired: "mod<TAB>change<TAB>what, at seconds".
    pub events: String,
    pub ram: Vec<RamCopy>,
    /// The bytes read for a Peek, when it worked.
    pub peek: Option<Vec<u8>>,
    /// Lines: "region<TAB>tag<TAB>size<TAB>dump file", "space<TAB>cpu<TAB>name<TAB>mask",
    /// "palette<TAB>tag<TAB>pens<TAB>table entries", "color<TAB>tag<TAB>kind<TAB>index<TAB>rrggbb",
    /// "input<TAB>port<TAB>name".
    pub listing: String,
    /// What each change of the mods did: "mod<TAB>change number<TAB>result".
    pub report: String,
    /// Screenshots, in order.
    pub shots: Vec<PathBuf>,
    _work: tempfile::TempDir,
}

/// What one launch needs besides the game itself.
pub struct Session<'a> {
    pub game: &'a Game,
    pub launch: &'a Launch,
    pub windowed: bool,
    /// The display to play on, as MAME names it ("screen1"); None: the main one.
    pub screen: Option<String>,
    /// MAME keyboard token -> label on the owner's keyboard layout.
    pub labels: &'a [(String, String)],
    /// Language of the words shown in game.
    pub lang: crate::i18n::Lang,
}

fn uses_mouse(controls: &str, cabinet: bool) -> bool {
    controls.split(", ").any(|control| match control {
        "trackball" | "dial" | "mouse" | "light gun" | "positional" => true,
        "paddle" => cabinet,
        _ => false,
    })
}

fn launch_arguments(session: &Session<'_>, effect: Effect) -> Vec<String> {
    let mut arguments: Vec<String> = [
        "-skip_gameinfo",
        "-confirm_quit",
        "-joystick",
        "-cfg_directory",
        "cfg",
        "-nvram_directory",
        "nvram",
        "-state_directory",
        "states",
        "-snapshot_directory",
        "snapshots",
        "-diff_directory",
        "diff",
        "-homepath",
        "mame-home",
        "-autoboot_delay",
        "0",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    arguments.push(if session.windowed { "-window" } else { "-nowindow" }.into());
    // MAME holds the mouse inside its screen while it reads it: only for
    // games played with a trackball, a dial or a gun, and paddles on a
    // cabinet or with an arcade stick plugged in (its trackball is a mouse),
    // so on a computer the mouse can still reach other screens.
    let arcade = crate::hardware::cabinet() || session.launch.profile == Profile::Arcade;
    if uses_mouse(&session.game.controls, arcade) {
        arguments.push("-mouse".into());
    }
    if let Some(screen) = &session.screen {
        arguments.extend(["-screen".into(), screen.clone()]);
    }
    match effect {
        Effect::Crt | Effect::CrtDeluxe => arguments.extend(
            [
                "-video",
                "bgfx",
                "-bgfx_screen_chains",
                if effect == Effect::Crt { "crt-geom" } else { "crt-geom-deluxe" },
                "-filter",
            ]
            .map(String::from),
        ),
        Effect::Smooth => arguments.extend(["-bgfx_screen_chains", "default", "-filter"].map(String::from)),
        Effect::Sharp => {
            arguments.extend(["-bgfx_screen_chains", "unfiltered", "-nofilter"].map(String::from))
        }
    }
    if session.launch.hiscores {
        arguments.extend(["-plugin", "hiscore"].map(String::from));
    }
    if session.launch.volume != 0 {
        arguments.push("-volume".into());
        arguments.push(session.launch.volume.to_string());
    }
    arguments
}

fn lua_string(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            c if c.is_control() => quoted.push_str(&format!("\\{}", c as u32)),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// The Lua script MAME runs with a game: the session (controls, overlay,
/// free play...) and the owner's mods for the game, applied in memory.
/// Stops the voice listener when the game is over (or the launch failed).
struct StopOnDrop(std::sync::Arc<std::sync::atomic::AtomicBool>, Option<std::thread::JoinHandle<()>>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Some(listener) = self.1.take() {
            let _ = listener.join();
        }
    }
}

/// Play the voice lines mods.lua asks for ("say <id>" lines in `events`).
fn listen_for_voices(
    events: &Path,
    voices: &std::collections::HashMap<String, PathBuf>,
    volume: i64,
    listening: &std::sync::atomic::AtomicBool,
) {
    let mut read = 0usize;
    while listening.load(std::sync::atomic::Ordering::Relaxed) {
        if let Ok(text) = fs::read_to_string(events) {
            if text.len() > read {
                let fresh = &text[read..];
                if let Some(end) = fresh.rfind('\n') {
                    for line in fresh[..end].lines() {
                        let id = line.strip_prefix("say ").and_then(|rest| rest.split_whitespace().next());
                        if let Some(path) = id.and_then(|id| voices.get(id)) {
                            crate::media::play_sound(path, volume);
                        }
                    }
                    read += end + 1;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// `seen` gives a path the way MAME is given it (`Mame::seen`).
fn play_script(session: &Session<'_>, data: &Path, seen: &dyn Fn(&Path) -> PathBuf) -> String {
    let mut script = prelude(session, data, seen);
    script.push_str(SESSION_SCRIPT);
    if !session.launch.mods.is_empty() {
        script.push_str(&format!(
            "\nINSERT_PIZZA_MODS = {}\nINSERT_PIZZA_MODS_REPORT = {}\nINSERT_PIZZA_EVENTS = {}\n",
            crate::mods::lua(&session.launch.mods),
            lua_string(&seen(&data.join("logs/mods.txt")).to_string_lossy()),
            lua_string(&seen(&data.join("logs/events.txt")).to_string_lossy())
        ));
        script.push_str(MODS_SCRIPT);
    }
    script
}

fn prelude(session: &Session<'_>, data: &Path, seen: &dyn Fn(&Path) -> PathBuf) -> String {
    let launch = session.launch;
    let labels: Vec<String> = session
        .labels
        .iter()
        .filter(|(token, _)| token.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .map(|(token, label)| format!("{token} = {}", lua_string(label)))
        .collect();
    let inputs: Vec<String> = launch
        .inputs
        .iter()
        .map(|(port, kind, seq)| {
            format!("{{ {}, {}, {} }}", lua_string(port), lua_string(kind), lua_string(seq))
        })
        .collect();
    let controls = data
        .join("controls")
        .join(format!("{}.json", session.game.name));
    format!(
        "INSERT_PIZZA = {{\n  game = {},\n  title = {},\n  profile = {},\n  freeplay = {},\n  overlay = {},\n  menus = {},\n  controls_file = {},\n  labels = {{ {} }},\n  inputs = {{ {} }},\n  text = {{ {} }},\n}}\n",
        lua_string(&session.game.name),
        lua_string(session.game.short_title()),
        lua_string(match launch.profile {
            Profile::Keyboard => "keyboard",
            Profile::Arcade => "arcade",
        }),
        launch.freeplay,
        launch.overlay,
        launch.menus,
        lua_string(&seen(&controls).to_string_lossy()),
        labels.join(", "),
        inputs.join(", "),
        crate::i18n::game_words(session.lang)
            .into_iter()
            .map(|(english, text)| format!("[{}] = {}", lua_string(english), lua_string(text)))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// The session script changes MAME's input defaults for one session, and MAME
/// saves them into cfg/default.cfg on exit. Insert Pizza owns global input
/// defaults, so drop that block before each launch. Per-game changes made in
/// MAME's own menu live in cfg/<game>.cfg and are kept.
fn forget_session_input_defaults(path: &Path) -> Result<()> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(());
    };
    let Some(start) = text.find("<input>") else {
        return Ok(());
    };
    let Some(end) = text[start..].find("</input>") else {
        return Ok(());
    };
    let end = start + end + "</input>".len();
    let line_start = text[..start].rfind('\n').map_or(start, |index| index + 1);
    let line_end = text[end..].find('\n').map_or(end, |index| end + index + 1);
    let cleaned = format!("{}{}", &text[..line_start], &text[line_end..]);
    crate::guard::write_atomic(path, cleaned.as_bytes())
}

fn find_share(executable: &Path) -> Option<PathBuf> {
    let resolved = if executable.components().count() > 1 {
        crate::platform::canonical(executable).ok()
    } else {
        // "mame" on the PATH; Windows adds ".exe" when it starts it.
        let mut names = vec![executable.to_owned()];
        if cfg!(windows) && executable.extension().is_none() {
            names.push(executable.with_extension("exe"));
        }
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
                .find(|path| path.is_file())
                .and_then(|path| crate::platform::canonical(&path).ok())
        })
    };
    let folder = resolved.as_deref().and_then(Path::parent);
    let mut candidates = Vec::new();
    if let Some(folder) = folder {
        candidates.push(folder.to_owned());
        candidates.push(folder.join("../share/mame"));
        // Inside the packaged Mac app: Contents/MacOS/mame, Contents/Resources/mame.
        candidates.push(folder.join("../Resources/mame"));
        candidates.push(folder.join("../share/games/mame"));
    }
    for fixed in [
        "/opt/homebrew/share/mame",
        "/usr/local/share/mame",
        "/usr/share/games/mame",
        "/usr/share/mame",
        // Arch Linux and Omarchy: /usr/bin/mame is a script, MAME lives here.
        "/usr/lib/mame",
    ] {
        candidates.push(PathBuf::from(fixed));
    }
    candidates
        .into_iter()
        .find(|path| path.join("plugins").is_dir())
        .and_then(|path| crate::platform::canonical(&path).ok())
}

pub fn fingerprint(directory: &Path) -> Result<String> {
    let mut hasher = DefaultHasher::new();
    let mut visited = BTreeSet::new();
    hash_directory(directory, &mut visited, &mut hasher)?;
    Ok(format!("{:016x}", hasher.finish()))
}

fn hash_directory(
    directory: &Path,
    visited: &mut BTreeSet<PathBuf>,
    hasher: &mut DefaultHasher,
) -> Result<()> {
    if !visited.insert(directory.canonicalize()?) {
        return Ok(());
    }
    let mut entries = fs::read_dir(directory)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        entry.file_name().hash(hasher);
        let metadata = match entry.metadata() {
            Ok(metadata) if !metadata.file_type().is_symlink() => metadata,
            _ => match fs::metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            },
        };
        metadata.len().hash(hasher);
        metadata.modified().ok().hash(hasher);
        if metadata.is_dir() {
            hash_directory(&entry.path(), visited, hasher)?;
        }
    }
    Ok(())
}

/// Read `-verifyroms` output. Each file it complains about is a line like
/// "outrun      : epr-10380b.133 (65536 bytes) - NOT FOUND (outrun)", where
/// the name in brackets is the parent or BIOS set the file belongs to; then
/// "romset outrundx [outrun] is good|best available|bad". Several sets
/// checked at once: one with none of its files is not reported at all.
fn parse_audit(output: &str, names: &[&str]) -> BTreeMap<String, Option<Problem>> {
    let mut verdicts: BTreeMap<String, Option<Problem>> = BTreeMap::new();
    let mut files: BTreeMap<String, (usize, usize, BTreeSet<String>)> = BTreeMap::new();
    for line in output.lines() {
        if let Some(entry) = line.strip_prefix("romset ") {
            let Some(name) = entry.split_whitespace().next().map(|name| name.trim_matches('"')) else { continue };
            if entry.ends_with(" is good") || entry.ends_with(" is best available") {
                verdicts.insert(name.to_owned(), None);
            } else if entry.ends_with(" is bad") {
                let (missing, wrong, needs) = files.remove(name).unwrap_or_default();
                let problem = if missing + wrong == 0 { Problem::Empty } else { Problem::Files { missing, wrong, needs: needs.into_iter().collect() } };
                verdicts.insert(name.to_owned(), Some(problem));
            } else if entry.ends_with("not found!") {
                verdicts.insert(name.to_owned(), Some(Problem::Empty));
            }
            continue;
        }
        let Some((name, rest)) = line.split_once(':') else { continue };
        let name = name.trim();
        if name.is_empty() || name.contains(' ') || !names.contains(&name) {
            continue;
        }
        let Some((_, status)) = rest.rsplit_once(" - ") else { continue };
        let counts = files.entry(name.to_owned()).or_default();
        if status.starts_with("INCORRECT") {
            counts.1 += 1;
        } else if let Some(after) = status.strip_prefix("NOT FOUND") {
            if after.starts_with(" BUT OPTIONAL") || after.starts_with(" - NO GOOD DUMP KNOWN") {
                continue;
            }
            counts.0 += 1;
            if let Some(owner) = after.trim().strip_prefix('(').and_then(|owner| owner.strip_suffix(')')) {
                if owner != name {
                    counts.2.insert(owner.to_owned());
                }
            }
        }
    }
    for name in names {
        verdicts.entry((*name).to_owned()).or_insert(Some(Problem::Empty));
    }
    verdicts
}

fn report(output: &std::process::Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message = format!("{stdout}\n{stderr}").trim().to_owned();
    if message.is_empty() {
        output.status.to_string()
    } else {
        message
    }
}

pub fn discover(directory: &Path) -> Result<Vec<String>> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let name = if path.is_dir() {
            path.file_name()
        } else if path.is_file()
            && path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
                ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("7z")
            })
        {
            path.file_stem()
        } else {
            None
        };
        if let Some(name) = name.and_then(OsStr::to_str) {
            let name = name.to_ascii_lowercase();
            if valid_name(&name) {
                names.insert(name);
            }
        }
    }
    Ok(names.into_iter().collect())
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

#[derive(Default)]
struct Parsing {
    game: Option<Game>,
    field: Option<u8>,
    controls: Vec<String>,
    rotated: bool,
}

fn control_label(kind: &str, ways: &str) -> String {
    match kind {
        "joy" => match ways {
            "2" | "4" | "8" => format!("joystick {ways}-way"),
            _ => "joystick".into(),
        },
        "doublejoy" => "twin joysticks".into(),
        "triplejoy" => "triple joystick".into(),
        "stick" => "analog stick".into(),
        "lightgun" => "light gun".into(),
        "only_buttons" => "buttons".into(),
        other => other.into(),
    }
}

fn element(reader: &Reader<impl BufRead>, tag: &BytesStart<'_>, state: &mut Parsing) -> Result<()> {
    let attribute = |name: &[u8]| -> Result<Option<String>> {
        for attr in tag.attributes() {
            let attr = attr?;
            if attr.key.as_ref() == name {
                return Ok(Some(
                    attr.decode_and_unescape_value(reader.decoder())?.into_owned(),
                ));
            }
        }
        Ok(None)
    };
    match tag.name().as_ref() {
        b"description" => state.field = Some(0),
        b"year" => state.field = Some(1),
        b"manufacturer" => state.field = Some(2),
        b"driver" => {
            if attribute(b"status")?.as_deref() == Some("preliminary")
                || attribute(b"emulation")?.as_deref() == Some("preliminary")
            {
                state.game = None;
            }
        }
        b"input" => {
            if let Some(game) = state.game.as_mut() {
                game.players = attribute(b"players")?
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
            }
        }
        b"control" => {
            if let Some(game) = state.game.as_mut() {
                let player = attribute(b"player")?;
                if player.is_none() || player.as_deref() == Some("1") {
                    let kind = attribute(b"type")?.unwrap_or_default();
                    let ways = attribute(b"ways")?.unwrap_or_default();
                    let label = control_label(&kind, &ways);
                    if !label.is_empty() && !state.controls.contains(&label) {
                        state.controls.push(label);
                    }
                    let buttons: u8 = attribute(b"buttons")?
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(0);
                    game.buttons = game.buttons.max(buttons);
                }
            }
        }
        b"display" if !state.rotated => {
            state.rotated = true;
            if let Some(game) = state.game.as_mut() {
                game.rotate = attribute(b"rotate")?
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(0);
            }
        }
        _ => {}
    }
    Ok(())
}

fn parse_catalog(source: impl BufRead, wanted: &BTreeSet<&str>, seen: &mut BTreeSet<String>) -> Result<BTreeMap<String, Game>> {
    let mut reader = Reader::from_reader(source);
    let mut buffer = Vec::new();
    let mut state = Parsing::default();
    let mut games = BTreeMap::new();
    loop {
        match reader.read_event_into(&mut buffer)? {
            Event::Start(tag) if tag.name().as_ref() == b"machine" => {
                let mut game = Game::default();
                let mut excluded = false;
                for attr in tag.attributes() {
                    let attr = attr?;
                    let value = attr.decode_and_unescape_value(reader.decoder())?;
                    match attr.key.as_ref() {
                        b"name" => game.name = value.into_owned(),
                        b"cloneof" => game.parent = value.into_owned(),
                        b"isbios" | b"isdevice" if value == "yes" => excluded = true,
                        b"runnable" if value == "no" => excluded = true,
                        _ => {}
                    }
                }
                seen.insert(game.name.clone());
                state = Parsing {
                    game: (!excluded && wanted.contains(game.name.as_str())).then_some(game),
                    ..Parsing::default()
                };
            }
            Event::Start(tag) | Event::Empty(tag) => element(&reader, &tag, &mut state)?,
            Event::End(tag) => {
                if tag.name().as_ref() == b"machine" {
                    if let Some(mut game) = state.game.take() {
                        if game.title.is_empty() {
                            game.title = game.name.clone();
                        }
                        game.controls = state.controls.join(", ");
                        games.insert(game.name.clone(), game);
                    }
                }
                state.field = None;
            }
            Event::Text(text) => {
                if let Some(destination) = metadata_field(state.game.as_mut(), state.field) {
                    destination.push_str(&text.decode()?);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(destination) = metadata_field(state.game.as_mut(), state.field) {
                    if let Some(character) = reference.resolve_char_ref()? {
                        destination.push(character);
                    } else if let Some(entity) =
                        quick_xml::escape::resolve_xml_entity(&reference.decode()?)
                    {
                        destination.push_str(entity);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(games)
}

fn metadata_field(game: Option<&mut Game>, field: Option<u8>) -> Option<&mut String> {
    let game = game?;
    match field {
        Some(0) => Some(&mut game.title),
        Some(1) => Some(&mut game.year),
        Some(2) => Some(&mut game.maker),
        _ => None,
    }
}

#[cfg(test)]
mod numbers {
    use super::*;

    fn copy(bytes: Vec<u8>) -> RamCopy {
        RamCopy { cpu: ":maincpu".into(), space: "program".into(), start: 0x8000, bytes }
    }

    #[test]
    fn counters_and_scores_are_found() {
        // Byte 2: a hit counter (0, 2, 6, 6); bytes 4-6: a BCD score.
        let copies = vec![
            copy(vec![9, 9, 0, 0, 0x00, 0x12, 0x50, 0xff]),
            copy(vec![1, 9, 2, 0, 0x00, 0x25, 0x00, 0xaa]),
            copy(vec![5, 9, 6, 0, 0x01, 0x03, 0x40, 0xcc]),
            copy(vec![9, 9, 6, 0, 0x01, 0x10, 0x00, 0xee]),
        ];
        let moments = [1.0, 2.0, 3.0, 4.0];
        let hits = find_numbers(&copies, &moments, Some(&[0, 2, 6, 6]));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["address"], "0x8002");
        let rising = find_numbers(&copies, &moments, None);
        let score = rising.iter().find(|found| found["address"] == "0x8004").expect("the score");
        assert_eq!(score["values"], serde_json::json!([1250, 2500, 10340, 11000]));
        assert_eq!(score["bcd"], true);
    }

    #[test]
    fn ram_read_by_name_is_found_once() {
        // Out Run's work RAM sits behind a memory mapper: it is read by name
        // (a share). The same RAM also seen at a CPU address is listed there.
        let share = |bytes: Vec<u8>| RamCopy { cpu: ":workram".into(), space: "share".into(), start: 0, bytes };
        let timer = [0x75, 0x73, 0x69, 0x65];
        let moments = [1.0, 2.0, 3.0, 4.0];
        let copies: Vec<RamCopy> = timer.iter().map(|&t| share(vec![0, t, 0, 0x1e])).collect();
        let found = find_numbers(&copies, &moments, Some(&[75, 73, 69, 65]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["share"], ":workram");
        assert_eq!(found[0]["offset"], "0x1");
        assert!(found[0].get("cpu").is_none());
        let mut both: Vec<RamCopy> = timer.iter().map(|&t| share(vec![0, t, 0, 0x1e])).collect();
        both.extend(timer.iter().map(|&t| RamCopy { cpu: ":maincpu".into(), space: "program".into(), start: 0x60000, bytes: vec![0, t, 0, 0x1e] }));
        let found = find_numbers(&both, &moments, Some(&[75, 73, 69, 65]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["address"], "0x60001");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_benchmarks_and_refresh_rates() {
        assert_eq!(bench_speed("Average speed: 1070.62% (19 seconds)\n"), Some(1070.62));
        assert_eq!(played_speed("Insert Pizza: hello\nAverage speed: 87.43% (60 seconds)\n"), Some((87.43, 60)));
        assert_eq!(played_speed("nothing"), None);
        assert_eq!(bench_speed("Error: required files are missing"), None);
        let xml = r#"<mame><machine name="z80" isdevice="yes"></machine>
<machine name="gng" sourcefile="capcom/gng.cpp"><rom name="a"/><display tag="screen" type="raster" rotate="0" width="256" height="224" refresh="59.637405" /></machine></mame>"#;
        assert_eq!(display_refresh(xml, "gng"), Some(59.637405));
        assert_eq!(display_refresh(xml, "z80"), None);
        assert_eq!(display_shape(xml, "gng"), Some((false, 1)));
        let vertical = r#"<machine name="mspacman"><display tag="screen" type="raster" rotate="90" width="288"/></machine>"#;
        assert_eq!(display_shape(vertical, "mspacman"), Some((true, 1)));
    }

    #[test]
    fn audit_says_why_a_game_does_not_play() {
        // Real MAME 0.289 output, five sets checked at once.
        let output = "\
mspacman    : pacman.6j (4096 bytes) - INCORRECT CHECKSUM:
EXPECTED: CRC(817d94e3) SHA1(d4a70d56bb01d27d094d73db8667ffb00ca69cb9)
   FOUND: CRC(53c55405)
mspacman    : u5 (2048 bytes) - NOT FOUND
romset mspacman is bad
circus      : dm74s570-d4.4d (512 bytes) - NEEDS REDUMP
romset circus is best available
mslug       : 201-p1.p1 (2097152 bytes) - NOT FOUND
mslug       : sp-s2.sp1 (131072 bytes) - NOT FOUND (neogeo)
mslug       : sm1.sm1 (131072 bytes) - NOT FOUND (neogeo)
romset mslug [neogeo] is bad
romset outrun is good
3 romsets found, 2 were OK.
";
        let verdicts = parse_audit(output, &["circus", "mslug", "mspacman", "outrun", "pbobble"]);
        assert_eq!(verdicts["outrun"], None);
        assert_eq!(verdicts["circus"], None);
        assert_eq!(verdicts["mspacman"], Some(Problem::Files { missing: 1, wrong: 1, needs: vec![] }));
        assert_eq!(verdicts["mslug"], Some(Problem::Files { missing: 3, wrong: 0, needs: vec!["neogeo".into()] }));
        // Not in the report: none of its files were there.
        assert_eq!(verdicts["pbobble"], Some(Problem::Empty));
        assert_eq!(parse_audit("romset \"mspacmab\" not found!\n", &["mspacmab"])["mspacmab"], Some(Problem::Empty));
        for problem in [Problem::Empty, Problem::Unknown, Problem::Files { missing: 2, wrong: 1, needs: vec!["neogeo".into(), "pgm".into()] }] {
            assert_eq!(Problem::from_code(&problem.code()), Some(problem));
        }
        assert_eq!(Problem::from_code(""), None);
        assert_eq!(verdicts["mslug"].as_ref().unwrap().describe("0.289"), "ALSO NEEDS NEOGEO.ZIP");
        assert_eq!(verdicts["mspacman"].as_ref().unwrap().describe("0.289"), "FILES MADE FOR ANOTHER MAME (THIS ONE IS 0.289)");
    }

    #[test]
    fn discovers_zip_7z_and_folders_without_duplicate_names() -> Result<()> {
        let directory = tempfile::tempdir()?;
        for file in [
            "alienar.zip",
            "gridlee.ZIP",
            "gridlee.7z",
            "-bad.zip",
            "README.md",
        ] {
            File::create(directory.path().join(file))?;
        }
        fs::create_dir(directory.path().join("diskgame"))?;
        assert_eq!(
            discover(directory.path())?,
            ["alienar", "diskgame", "gridlee"]
        );
        Ok(())
    }

    #[test]
    fn parses_clones_entities_controls_and_filters_bios() -> Result<()> {
        let xml = r#"<mame>
          <machine name="clone" cloneof="parent"><description>Stars &amp; Sparks &#x2605; (World, set 2)</description><year>1982</year><manufacturer>Maker</manufacturer>
            <display tag="screen" type="raster" rotate="90" width="288" height="224"/>
            <display tag="screen2" type="raster" rotate="0"/>
            <input players="2" coins="2">
              <control type="joy" player="1" buttons="2" ways="8"/>
              <control type="trackball" player="1"/>
              <control type="joy" player="2" buttons="2" ways="8"/>
            </input>
            <driver status="good" emulation="good"/>
          </machine>
          <machine name="bios" isbios="yes"><description>BIOS</description></machine>
          <machine name="device" runnable="no"><description>Device</description></machine>
          <machine name="broken"><description>Broken</description><driver status="preliminary"/></machine>
        </mame>"#;
        let mut seen = BTreeSet::new();
        let games = parse_catalog(
            xml.as_bytes(),
            &BTreeSet::from(["clone", "bios", "device", "broken"]),
            &mut seen,
        )?;
        assert_eq!(games.len(), 1);
        // Known to MAME, even when not a game to list.
        assert!(["clone", "bios", "device", "broken"].iter().all(|name| seen.contains(*name)));
        let game = &games["clone"];
        assert_eq!(game.title, "Stars & Sparks ★ (World, set 2)");
        assert_eq!(game.short_title(), "Stars & Sparks ★");
        assert_eq!(game.variant(), "(World, set 2)");
        assert_eq!(game.parent, "parent");
        assert_eq!(game.maker, "Maker");
        assert_eq!((game.players, game.buttons, game.rotate), (2, 2, 90));
        assert_eq!(game.controls, "joystick 8-way, trackball");
        assert!(uses_mouse(&game.controls, false));
        // Out Run on a computer: the mouse stays free for the other screens.
        assert!(!uses_mouse("paddle, pedal", false) && uses_mouse("paddle, pedal", true));
        assert!(!uses_mouse("joystick 8-way", true));
        assert!(game.vertical());
        Ok(())
    }

    #[test]
    fn strips_only_the_input_block_from_default_cfg() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("default.cfg");
        fs::write(
            &path,
            "<mameconfig version=\"10\">\n    <system name=\"default\">\n        <input>\n            <port type=\"P1_BUTTON1\"/>\n        </input>\n        <mixer/>\n    </system>\n</mameconfig>\n",
        )?;
        forget_session_input_defaults(&path)?;
        let text = fs::read_to_string(&path)?;
        assert!(!text.contains("<input>") && !text.contains("P1_BUTTON1"));
        assert!(text.contains("<mixer/>") && text.contains("</system>"));
        Ok(())
    }

    #[test]
    /// Writes a real play script with a mod, to run it in MAME by hand:
    /// INSERT_PIZZA_PLAY_SCRIPT=/path/script.lua INSERT_PIZZA_PLAY_DATA=/path/data
    #[test]
    #[ignore]
    fn play_script_with_a_mod() {
        let (Some(path), Some(data)) = (crate::env_var("PLAY_SCRIPT"), crate::env_var("PLAY_DATA")) else {
            return;
        };
        let game = Game {
            name: "mspacman".into(),
            title: "Ms. Pac-Man".into(),
            year: "1981".into(),
            maker: "Midway".into(),
            parent: String::new(),
            players: 2,
            buttons: 0,
            controls: "joy4way".into(),
            rotate: 90,
            problem: None,
        };
        let launch = Launch {
            mods: vec![crate::mods::parse(&serde_json::json!({
                "name": "miam",
                "changes": [{ "region": ":maincpu", "find_text": "HIGH@SCORE", "replace_text": "MIAM@SCORE" }]
            }))
            .unwrap()],
            profile: Profile::Keyboard,
            freeplay: true,
            hiscores: false,
            overlay: true,
            effect: Effect::Sharp,
            volume: 0,
            margin: 0,
            menus: false,
            inputs: Vec::new(),
        };
        let script = play_script(
            &Session { game: &game, launch: &launch, windowed: false, screen: None, labels: &[], lang: crate::i18n::Lang::Fr },
            Path::new(&data),
            &Path::to_path_buf,
        );
        fs::write(path, script).unwrap();
    }

    #[test]
    fn prelude_quotes_untrusted_strings() {
        let game = Game {
            name: "pong".into(),
            title: "Pong \"quoted\" \\ (Rev E)".into(),
            ..Game::default()
        };
        let launch = Launch {
            mods: Vec::new(),
            profile: Profile::Keyboard,
            freeplay: true,
            hiscores: true,
            overlay: true,
            effect: Effect::Crt,
            volume: 0,
            margin: 0,
            menus: false,
            inputs: vec![("P1_BUTTON1".into(), "standard".into(), "KEYCODE_Z".into())],
        };
        let labels = [("KEYCODE_Z".into(), "W\"".into())];
        let text = prelude(
            &Session {
                game: &game,
                launch: &launch,
                windowed: false,
                screen: None,
                labels: &labels,
                lang: crate::i18n::Lang::Fr,
            },
            Path::new("/data"),
            &Path::to_path_buf,
        );
        assert!(text.contains(r#"title = "Pong \"quoted\" \\","#));
        assert!(text.contains(r#"KEYCODE_Z = "W\"""#));
        assert!(text.contains(r#"{ "P1_BUTTON1", "standard", "KEYCODE_Z" }"#));
        assert!(text.contains("freeplay = true"));
        assert!(text.contains(r#"["BACK TO GAMES"] = "RETOUR AUX JEUX""#));
    }
}
