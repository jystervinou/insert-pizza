//! Game pictures are found, decoded and downscaled on a worker thread, so the
//! selector never waits on the disk or the PNG decoder while scrolling.

use crate::snaps;
use image::RgbaImage;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

/// Largest picture kept in memory: enough for the monitor at 1080p.
const MAX_WIDTH: u32 = 960;
const MAX_HEIGHT: u32 = 720;
/// Requests older than this many newer ones are skipped while scrolling fast.
const KEEP: usize = 6;

pub enum Loaded {
    Picture(String, RgbaImage),
    Missing(String),
    Skipped(String),
}

pub struct Loader {
    requests: Sender<(String, String)>,
    results: Receiver<Loaded>,
}

impl Loader {
    pub fn start(data: PathBuf) -> Self {
        let (requests, inbox) = mpsc::channel::<(String, String)>();
        let (outbox, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("pizza-art".into())
            .spawn(move || {
                while let Ok(first) = inbox.recv() {
                    let mut batch = vec![first];
                    batch.extend(inbox.try_iter());
                    let keep = batch.len().saturating_sub(KEEP);
                    // Newest first: that is what is on screen now.
                    for (position, (name, parent)) in batch.into_iter().enumerate().rev() {
                        let result = if position < keep {
                            Loaded::Skipped(name)
                        } else {
                            load(&data, name, &parent)
                        };
                        if outbox.send(result).is_err() {
                            return;
                        }
                    }
                }
            })
            .ok();
        Self { requests, results }
    }

    pub fn request(&self, name: &str, parent: &str) {
        let _ = self.requests.send((name.to_owned(), parent.to_owned()));
    }

    pub fn poll(&self) -> Vec<Loaded> {
        self.results.try_iter().collect()
    }
}

fn load(data: &std::path::Path, name: String, parent: &str) -> Loaded {
    let Some(path) = snaps::art_path(data, &name, parent) else {
        return Loaded::Missing(name);
    };
    match image::open(&path) {
        Ok(picture) => {
            let picture = if picture.width() > MAX_WIDTH || picture.height() > MAX_HEIGHT {
                picture.resize(MAX_WIDTH, MAX_HEIGHT, image::imageops::FilterType::Triangle)
            } else {
                picture
            };
            Loaded::Picture(name, picture.to_rgba8())
        }
        Err(_) => Loaded::Missing(name),
    }
}
