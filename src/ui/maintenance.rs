use crate::{data_files::import_roms, setup};
use sdl3::{
    dialog::{
        DialogCallback, DialogError, DialogFileFilter, show_open_file_dialog, show_save_file_dialog,
    },
    video::Window,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

#[derive(Clone, Copy)]
pub enum Kind {
    Import,
    SaveSetup,
    LoadSetup,
}

pub struct Completed {
    pub message: String,
    /// ROMs were added: the library must be checked again.
    pub imported: bool,
    /// A setup was loaded: settings and favorites must be read again.
    pub reloaded: bool,
    /// ROM files chosen in the file dialog: they join the files dropped on
    /// the window, so one already in the library is asked about first.
    pub picked: Vec<PathBuf>,
    /// The games added or replaced, to say how their check went.
    pub names: Vec<String>,
}

impl Completed {
    fn said(message: String, imported: bool, reloaded: bool) -> Self {
        Self { message, imported, reloaded, picked: Vec::new(), names: Vec::new() }
    }
}

#[derive(Default)]
pub struct Maintenance {
    pending: Option<(Kind, Receiver<Option<Completed>>)>,
}

impl Maintenance {
    pub fn message(&self) -> Option<&'static str> {
        self.pending.as_ref().map(|(kind, _)| match kind {
            Kind::Import => "ADDING GAMES...",
            Kind::SaveSetup => "SAVING YOUR SETUP...",
            Kind::LoadSetup => "LOADING SETUP...",
        })
    }

    pub fn begin(&mut self, kind: Kind, window: &Window, data: &Path) -> Result<(), DialogError> {
        if self.pending.is_some() {
            return Ok(());
        }
        let destination = std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join("Documents"))
            .filter(|folder| folder.is_dir())
            .unwrap_or_else(|| data.to_owned())
            .join(format!("My Insert Pizza setup.{}", setup::EXTENSION));
        let data = data.to_owned();
        let (sender, receiver) = mpsc::channel();
        let callback: DialogCallback = Box::new(move |paths, _| {
            std::thread::spawn(move || {
                let result = match paths {
                    Ok(paths) if matches!(kind, Kind::Import) => Some(Completed { picked: paths, ..Completed::said(String::new(), false, false) }),
                    Ok(paths) => Some(complete(kind, &data, paths)),
                    Err(DialogError::Canceled) => None,
                    Err(error) => Some(Completed::said(error.to_string(), false, false)),
                };
                let _ = sender.send(result);
            });
        });

        match kind {
            Kind::Import => show_open_file_dialog(
                &[DialogFileFilter {
                    name: "MAME ROM archives",
                    pattern: "zip;7z",
                }],
                None::<&Path>,
                true,
                window,
                callback,
            )?,
            Kind::SaveSetup => show_save_file_dialog(
                &[DialogFileFilter {
                    name: "Insert Pizza setup",
                    pattern: setup::EXTENSION,
                }],
                destination.to_str().map(Path::new),
                window,
                callback,
            )?,
            Kind::LoadSetup => show_open_file_dialog(
                &[DialogFileFilter {
                    name: "Insert Pizza setup",
                    pattern: setup::OPEN_PATTERN,
                }],
                None::<&Path>,
                false,
                window,
                callback,
            )?,
        }
        self.pending = Some((kind, receiver));
        Ok(())
    }

    pub fn poll(&mut self) -> Option<Option<Completed>> {
        match self.pending.as_ref()?.1.try_recv() {
            Ok(result) => {
                self.pending = None;
                Some(result)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                Some(None)
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

/// Add ROM files in the background: dropped on the window or picked, each
/// with whether it replaces the game's file already there.
pub fn import_dropped(data: &Path, files: Vec<(PathBuf, bool)>) -> Receiver<Option<Completed>> {
    let (sender, receiver) = mpsc::channel();
    let data = data.to_owned();
    std::thread::spawn(move || {
        let _ = sender.send(Some(import(&data, &files)));
    });
    receiver
}

fn import(data: &Path, files: &[(PathBuf, bool)]) -> Completed {
    match import_roms(data, files) {
        Ok(result) => {
            let new = result.added + result.replaced;
            // These match templates of the translation table.
            let message = if new > 0 && !result.failed.is_empty() {
                format!("NEW GAME FILES: {}! CHECKING... ({} SKIPPED)", new, result.failed.len())
            } else if result.added > 0 {
                format!("NEW GAME FILES: {}! CHECKING...", new)
            } else if result.replaced > 0 {
                format!("GAMES REPLACED: {}! THE OLD FILES ARE IN THE BACKUPS", result.replaced)
            } else if let Some(first) = result.failed.first() {
                format!("COULD NOT ADD {first}")
            } else {
                "ALREADY IN YOUR LIBRARY".into()
            };
            Completed { names: result.names, ..Completed::said(message, new > 0, false) }
        }
        Err(error) => Completed::said(format!("COULD NOT ADD GAMES: {error:#}"), false, false),
    }
}

impl Maintenance {
    pub fn watch(&mut self, kind: Kind, receiver: Receiver<Option<Completed>>) {
        self.pending = Some((kind, receiver));
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
}


fn complete(kind: Kind, data: &Path, paths: Vec<PathBuf>) -> Completed {
    let done = Completed::said;
    match kind {
        Kind::Import => import(data, &paths.into_iter().map(|path| (path, false)).collect::<Vec<_>>()),
        Kind::SaveSetup => match paths.first().map(|path| setup::save(data, path)) {
            Some(Ok(path)) => done(
                format!(
                    "SETUP SAVED: {}",
                    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
                ),
                false,
                false,
            ),
            Some(Err(error)) => done(format!("COULD NOT SAVE: {error:#}"), false, false),
            None => done("CHOOSE WHERE TO SAVE YOUR SETUP".into(), false, false),
        },
        Kind::LoadSetup => match paths.first().map(|path| setup::load(data, path)) {
            Some(Ok(_)) => done(
                "SETUP LOADED! (YOUR PREVIOUS ONE WAS SAVED IN BACKUPS)".into(),
                true,
                true,
            ),
            Some(Err(error)) => done(format!("NOT LOADED: {error:#}"), false, false),
            None => done("CHOOSE A SETUP FILE".into(), false, false),
        },
    }
}
