#![recursion_limit = "512"]
mod data_files;
mod guard;
mod media;
mod mods;
mod hardware;
mod i18n;
mod library;
mod mame;
mod mcp;
mod remote;
mod scores;
mod settings;
mod setup;
mod snaps;
mod sound_out;
mod ui;

use anyhow::{Context, Result, bail};
use library::{Playable, Store};
use mame::Mame;
use std::{
    env,
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// INSERT_PIZZA_<name> from the environment, or LASTCOIN_<name>, the name it
/// had before the program was called Insert Pizza.
pub fn env_var(name: &str) -> Option<OsString> {
    env::var_os(format!("INSERT_PIZZA_{name}")).or_else(|| env::var_os(format!("LASTCOIN_{name}")))
}

struct Options {
    data: PathBuf,
    executable: PathBuf,
    demo: bool,
    windowed: bool,
    audit: bool,
    mcp: bool,
    allow_other: bool,
    screenshot: Option<PathBuf>,
    screen: Option<String>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Insert Pizza: {error:#}");
        std::process::exit(1);
    }
}

fn options() -> Result<Option<Options>> {
    // The default data folder is only worked out when no other is given.
    let mut data: Option<PathBuf> = env_var("DATA_DIR").map(PathBuf::from);
    let mut options = Options {
        data: PathBuf::new(),
        executable: env_var("MAME").map_or_else(default_mame, PathBuf::from),
        demo: false,
        windowed: false,
        audit: false,
        mcp: false,
        allow_other: false,
        screenshot: None,
        screen: None,
    };
    let mut args = env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("mcp") => options.mcp = true,
            Some("--data-dir") => data = Some(args.next().context("--data-dir needs a path")?.into()),
            Some("--mame") => options.executable = args.next().context("--mame needs an executable")?.into(),
            Some("--demo") => options.demo = true,
            Some("--windowed") => options.windowed = true,
            Some("--audit") => options.audit = true,
            Some("--allow-other-mame") => options.allow_other = true,
            Some("--screenshot") => {
                options.screenshot = Some(args.next().context("--screenshot needs a path")?.into());
                options.windowed = true;
            }
            Some("--screen") => {
                options.screen = Some(args.next().context("--screen needs a name")?.to_string_lossy().into_owned());
            }
            Some("--version") => {
                println!("Insert Pizza {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            Some("--help" | "-h") => {
                println!(
                    "Insert Pizza v{}\n\n\
                     Usage: insert-pizza [--windowed] [--demo] [--data-dir DIR] [--mame PATH]\n\
                     \x20      insert-pizza mcp [--data-dir DIR]   Assistant server (Model Context Protocol, stdio)\n\n\
                     --demo                 Open a sample library without MAME or ROMs\n\
                     --audit                Check the ROM library and exit\n\
                     --windowed             Open the selector and games in windows\n\
                     --screenshot PATH      Save a selector frame and exit (--screen browse|search|options|attract)\n\
                     --allow-other-mame     Accept a MAME build older than 0.254",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(None);
            }
            _ => bail!("Unknown argument {argument:?}. Run insert-pizza --help."),
        }
    }
    options.data = data.unwrap_or_else(default_data_dir);
    Ok(Some(options))
}

/// `data/` next to the project when run from a checkout (cargo run, or the
/// app bundle built in it); otherwise "Insert Pizza" in Application Support
/// on a Mac and ~/.local/share/insert-pizza (XDG) on Linux.
fn default_data_dir() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(project) = exe.ancestors().skip(1).find(|path| path.join("Cargo.toml").is_file()) {
            return project.join("data");
        }
    }
    let (parent, name, old_name) = if cfg!(target_os = "macos") {
        let parent = env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"));
        (parent, "Insert Pizza", "Lastcoin")
    } else {
        let parent = env::var_os("XDG_DATA_HOME")
            .filter(|path| Path::new(path).is_absolute())
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
        (parent, "insert-pizza", "lastcoin")
    };
    match parent {
        Some(parent) => adopt_old_folder(parent.join(name), parent.join(old_name)),
        None => PathBuf::from("data"),
    }
}

/// The data folder of an install from before the new name gets the new
/// name: renamed in one step, beside itself (so on the same disk), never
/// copied, merged or written over. When that cannot be done safely, the
/// old folder stays in use as it is.
fn adopt_old_folder(new: PathBuf, old: PathBuf) -> PathBuf {
    if new.is_dir() || !old.is_dir() {
        return new;
    }
    // Something else already has the new name, or an older version is
    // running: its open database keeps its -wal and -shm files beside it.
    let open = ["-wal", "-shm"]
        .iter()
        .any(|suffix| old.join(format!("{}{suffix}", setup::DATABASE)).exists());
    if fs::symlink_metadata(&new).is_ok() || open {
        return old;
    }
    match fs::rename(&old, &new) {
        Ok(()) => new,
        // Another copy of the program, started at the same time, moved it.
        Err(_) if new.is_dir() && !old.exists() => new,
        Err(_) => old,
    }
}

fn default_mame() -> PathBuf {
    // A MAME shipped next to the program (the packaged app) comes first.
    if let Some(bundled) = env::current_exe().ok().and_then(|exe| mame_next_to(&exe)) {
        return bundled;
    }
    // Homebrew on a Mac; on Arch Linux and Omarchy the real MAME, not the
    // /usr/bin/mame script that writes a ~/.mame folder on first run.
    for known in ["/opt/homebrew/bin/mame", "/usr/lib/mame/mame"] {
        if Path::new(known).is_file() {
            return PathBuf::from(known);
        }
    }
    PathBuf::from("mame")
}

/// The `mame` beside `program`, when it is MAME itself and not a script
/// ("#!"): installed in /usr/bin on Arch, the program would otherwise find
/// the first-run script there.
fn mame_next_to(program: &Path) -> Option<PathBuf> {
    let mame = program.parent()?.join("mame");
    let mut start = [0u8; 2];
    fs::File::open(&mame).ok()?.read_exact(&mut start).ok()?;
    (mame.is_file() && &start != b"#!").then_some(mame)
}

fn run() -> Result<()> {
    let Some(options) = options()? else {
        return Ok(());
    };
    if options.mcp {
        return mcp::serve(options.data, options.executable, options.allow_other);
    }
    if options.demo && options.audit {
        bail!("--audit requires a real ROM library");
    }
    fs::create_dir_all(&options.data)?;
    let data = options.data.canonicalize()?;
    let mame = if options.demo {
        None
    } else {
        let roms = data.join("roms");
        let fresh = !roms.exists() || fs::read_dir(&roms).map_or(true, |mut entries| entries.next().is_none());
        fs::create_dir_all(&roms)?;
        if fresh {
            // Something to play on the very first boot: games without ROM files.
            data_files::seed_built_in_games(&roms)?;
        }
        Some(Mame::open(&options.executable, &data, options.allow_other)?)
    };
    let database = data.join(if options.demo { "demo.sqlite3" } else { setup::DATABASE });
    let first_boot = !database.exists();
    let mut notice = None;
    if !options.demo {
        // A power cut on a card that lies about writes can damage the
        // settings: bring back the newest sound automatic copy.
        if setup::repair_database(&data)?.is_some() {
            notice = Some("SETTINGS REPAIRED AFTER A POWER CUT".to_owned());
        }
    }
    let store = Store::open(&database)?;
    if !options.demo {
        let _ = setup::keep_database(store.connection(), &data);
    }
    if let Some(game) = setup::interrupted(store.connection()) {
        // The last game never came back to the selector (power cut, crash):
        // check the files it was writing.
        if !guard::check(&data, &game).is_empty() {
            notice = Some("POWER CUT? ALL FIXED!".to_owned());
        }
        setup::mark_running(store.connection(), None)?;
    }

    if options.audit {
        let mame = mame.as_ref().context("MAME required")?;
        let mut store = store;
        let catalog = store.catalog(&mame::discover(&data.join("roms"))?, mame)?;
        println!("{}", mame.build);
        let audit = mame.audit(&catalog.games)?;
        for game in &catalog.games {
            match audit.get(&game.name).cloned().flatten() {
                None => println!("OK  {}\t{}", game.name, game.title),
                Some(problem) => println!("ISSUE  {}\t{}", game.name, problem.describe(mame.version())),
            }
        }
        for name in &catalog.unknown {
            println!("ISSUE  {name}\t{}", mame::Problem::Unknown.describe(mame.version()));
        }
        for name in &catalog.support {
            println!("SKIP  {name}\tBIOS, device or unsupported set");
        }
        return Ok(());
    }

    if !options.demo && options.screenshot.is_none() {
        // A copy of the setup per day, taken quietly in the background.
        let data = data.clone();
        std::thread::spawn(move || {
            let _ = setup::daily(&data);
        });
    }
    let snapper = mame
        .as_ref()
        .filter(|_| options.screenshot.is_none())
        .filter(|_| settings::switch(store.connection(), None, settings::SNAPSHOTS))
        .map(|mame| snaps::Snapper::start(mame.clone(), data.clone()));

    let open_library = |force: bool| -> Result<Playable> {
        match mame.as_ref() {
            Some(mame) => {
                let reader = Store::open(&database)?;
                Playable::start(mame, &data, &database, &reader, force)
            }
            None => Ok(Playable::demo()),
        }
    };
    let library = open_library(false)?;
    let mut app = ui::App {
        library,
        reload: &open_library,
        store: &store,
        data: &data,
        mame: mame.as_ref(),
        snapper: snapper.as_ref(),
        windowed: options.windowed,
        screenshot: options.screenshot.as_deref(),
        screen: options.screen.clone(),
        notice,
        first_boot,
    };
    loop {
        match ui::run(&mut app)? {
            ui::Exit::Quit => break,
            // Bare console (Raspberry Pi without a desktop): the selector has
            // released the display; MAME takes it, then the selector returns.
            ui::Exit::Play(game) => {
                app.first_boot = false;
                let Some(mame) = mame.as_ref() else { continue };
                let launch = settings::Launch::resolve(store.connection(), &game.name)?;
                let labels: Vec<(String, String)> = store
                    .get_value("key_labels")?
                    .and_then(|text| serde_json::from_str::<std::collections::BTreeMap<String, String>>(&text).ok())
                    .map(|labels| labels.into_iter().collect())
                    .unwrap_or_default();
                if let Some(snapper) = &snapper {
                    snapper.pause();
                }
                let session = mame::Session {
                    game: &game,
                    launch: &launch,
                    windowed: options.windowed,
                    screen: None,
                    labels: &labels,
                    lang: settings::get(store.connection(), None, settings::LANGUAGE)
                        .ok()
                        .and_then(|value| i18n::Lang::from_code(&value.value))
                        .unwrap_or_else(i18n::system),
                };
                guard::keep(&data, &game.name)?;
                setup::mark_running(store.connection(), Some(&game.name))?;
                let result = mame.play(&session);
                guard::check(&data, &game.name);
                setup::mark_running(store.connection(), None)?;
                let _ = setup::keep_database(store.connection(), &data);
                if let Some(snapper) = &snapper {
                    snapper.resume();
                }
                match result {
                    Ok(played) => {
                        store.record_launch(&game.name, true, played.as_secs(), "")?;
                        store.mark_played(&game.name)?;
                    }
                    Err(error) => {
                        store.record_launch(&game.name, false, 0, &format!("{error:#}"))?;
                        app.notice = Some(format!("OOPS! {} DID NOT START", game.short_title().to_uppercase()));
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_data_folder_is_renamed_once_and_never_merged() -> Result<()> {
        let home = tempfile::tempdir()?;
        let (new, old) = (home.path().join("Insert Pizza"), home.path().join("Lastcoin"));
        // A first install: the new name, nothing made yet.
        assert_eq!(adopt_old_folder(new.clone(), old.clone()), new);
        assert!(!new.exists());

        // An older version is running: its folder stays where it is.
        let shm = old.join(format!("{}-shm", setup::DATABASE));
        fs::create_dir(&old)?;
        fs::write(old.join(setup::DATABASE), "settings")?;
        fs::write(&shm, "")?;
        assert_eq!(adopt_old_folder(new.clone(), old.clone()), old);
        assert!(!new.exists());

        // Once it is closed: renamed, with everything in it.
        fs::remove_file(&shm)?;
        assert_eq!(adopt_old_folder(new.clone(), old.clone()), new);
        assert_eq!(fs::read_to_string(new.join(setup::DATABASE))?, "settings");
        assert!(!old.exists());

        // Both there (an older version ran again): each keeps its own files.
        fs::create_dir(&old)?;
        fs::write(old.join(setup::DATABASE), "older")?;
        assert_eq!(adopt_old_folder(new.clone(), old.clone()), new);
        assert_eq!(fs::read_to_string(new.join(setup::DATABASE))?, "settings");
        assert_eq!(fs::read_to_string(old.join(setup::DATABASE))?, "older");

        // A file in the way of the new name: the old folder stays in use.
        let (blocked, kept) = (home.path().join("blocked"), home.path().join("kept"));
        fs::write(&blocked, "not a folder")?;
        fs::create_dir(&kept)?;
        assert_eq!(adopt_old_folder(blocked.clone(), kept.clone()), kept);
        assert_eq!(fs::read_to_string(&blocked)?, "not a folder");
        Ok(())
    }

    #[test]
    fn a_mame_script_next_to_the_program_is_skipped() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let program = folder.path().join("insert-pizza");
        let mame = folder.path().join("mame");
        assert_eq!(mame_next_to(&program), None);
        // Arch's /usr/bin/mame, which writes ~/.mame on first run.
        fs::write(&mame, "#!/bin/sh\nexec /usr/lib/mame/mame \"$@\"\n")?;
        assert_eq!(mame_next_to(&program), None);
        // MAME itself (an ELF header here).
        fs::write(&mame, b"\x7fELF\x02\x01\x01\x00")?;
        assert_eq!(mame_next_to(&program), Some(mame));
        Ok(())
    }
}
