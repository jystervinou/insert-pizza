//! Automatic screenshots: games without artwork are run headless for a few
//! emulated seconds of attract mode, and the most colorful frame becomes their
//! picture. Runs in the background, never during play, and never touches the
//! player's saves.

use crate::mame::{Game, Mame};
use anyhow::Result;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

/// Best local picture for a game: owner artwork, then the player's latest F12
/// screenshot, then the automatic screenshot; then the same for the parent set.
pub fn art_path(data: &Path, name: &str, parent: &str) -> Option<PathBuf> {
    [name, parent]
        .into_iter()
        .filter(|name| !name.is_empty())
        .find_map(|name| {
            ["png", "jpg", "jpeg"]
                .into_iter()
                .map(|ext| data.join("artwork").join(format!("{name}.{ext}")))
                .find(|path| path.is_file())
                .or_else(|| latest_screenshot(&data.join("snapshots").join(name)))
                .or_else(|| Some(data.join("snaps").join(format!("{name}.png"))).filter(|path| path.is_file()))
        })
}

fn latest_screenshot(folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .max()
}

#[derive(Default)]
struct Queue {
    pending: VecDeque<String>,
    known: HashSet<String>,
    paused: bool,
    current: Option<String>,
}

pub struct Snapper {
    shared: Arc<(Mutex<Queue>, Condvar)>,
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<String>,
}

impl Snapper {
    pub fn start(mame: Mame, data: PathBuf) -> Self {
        let shared = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, done) = mpsc::channel();
        let worker = (Arc::clone(&shared), Arc::clone(&cancel));
        std::thread::Builder::new()
            .name("pizza-snaps".into())
            .spawn(move || work(&mame, &data, &worker.0, &worker.1, &sender))
            .ok();
        Self {
            shared,
            cancel,
            done,
        }
    }

    /// Queue games that have no picture yet. Already queued names are ignored.
    pub fn request(&self, data: &Path, games: &[Game]) {
        let (lock, wake) = &*self.shared;
        let Ok(mut queue) = lock.lock() else { return };
        for game in games {
            if !queue.known.contains(&game.name)
                && art_path(data, &game.name, &game.parent).is_none()
                && !failed_marker(data, &game.name).exists()
            {
                queue.known.insert(game.name.clone());
                queue.pending.push_back(game.name.clone());
            }
        }
        wake.notify_all();
    }

    /// Capture this game next (the one on screen).
    pub fn prioritize(&self, name: &str) {
        let (lock, wake) = &*self.shared;
        let Ok(mut queue) = lock.lock() else { return };
        if let Some(index) = queue.pending.iter().position(|pending| pending == name) {
            if let Some(name) = queue.pending.remove(index) {
                queue.pending.push_front(name);
                wake.notify_all();
            }
        }
    }

    pub fn is_pending(&self, name: &str) -> bool {
        let (lock, _) = &*self.shared;
        lock.lock().is_ok_and(|queue| {
            queue.current.as_deref() == Some(name) || queue.pending.iter().any(|pending| pending == name)
        })
    }

    pub fn remaining(&self) -> usize {
        let (lock, _) = &*self.shared;
        lock.lock()
            .map(|queue| queue.pending.len() + usize::from(queue.current.is_some()))
            .unwrap_or(0)
    }

    /// Stop capturing (kills a capture in progress) while a game is played.
    pub fn pause(&self) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut queue) = lock.lock() {
            queue.paused = true;
            if let Some(current) = queue.current.clone() {
                // Retry the interrupted game later.
                queue.pending.push_front(current);
            }
        }
        self.cancel.store(true, Ordering::SeqCst);
        wake.notify_all();
    }

    pub fn resume(&self) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut queue) = lock.lock() {
            queue.paused = false;
        }
        wake.notify_all();
    }

    /// Names of games whose screenshot just became available.
    pub fn finished(&self) -> Vec<String> {
        self.done.try_iter().collect()
    }
}

fn failed_marker(data: &Path, name: &str) -> PathBuf {
    data.join("snaps").join(".failed").join(name)
}

fn work(
    mame: &Mame,
    data: &Path,
    shared: &(Mutex<Queue>, Condvar),
    cancel: &AtomicBool,
    done: &mpsc::Sender<String>,
) {
    let (lock, wake) = shared;
    loop {
        let name = {
            let Ok(mut queue) = lock.lock() else { return };
            queue.current = None;
            loop {
                if !queue.paused {
                    if let Some(name) = queue.pending.pop_front() {
                        queue.current = Some(name.clone());
                        break name;
                    }
                }
                queue = match wake.wait(queue) {
                    Ok(queue) => queue,
                    Err(_) => return,
                };
            }
        };
        cancel.store(false, Ordering::SeqCst);
        match capture(mame, data, &name, cancel) {
            Ok(true) => {
                if done.send(name).is_err() {
                    return;
                }
            }
            Ok(false) if cancel.load(Ordering::SeqCst) => {}
            Ok(false) | Err(_) => {
                let marker = failed_marker(data, &name);
                if let Some(folder) = marker.parent() {
                    let _ = fs::create_dir_all(folder);
                }
                let _ = fs::write(marker, b"");
            }
        }
    }
}

fn capture(mame: &Mame, data: &Path, name: &str, cancel: &AtomicBool) -> Result<bool> {
    let work = tempfile::tempdir()?;
    let shots = mame.capture(name, work.path(), Duration::from_secs(40), &|| {
        cancel.load(Ordering::SeqCst)
    })?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(false);
    }
    let Some(best) = shots
        .iter()
        .filter_map(|path| Some((score(path).ok()?, path)))
        .filter(|(score, _)| *score > 0.0)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, path)| path)
    else {
        return Ok(false);
    };
    let folder = data.join("snaps");
    fs::create_dir_all(&folder)?;
    let staged = tempfile::NamedTempFile::new_in(&folder)?;
    fs::copy(best, staged.path())?;
    staged.persist(folder.join(format!("{name}.png")))?;
    Ok(true)
}

/// Prefer busy, colorful frames over black screens, test grids and blank
/// title cards.
fn score(path: &Path) -> Result<f32> {
    let image = image::open(path)?.to_rgb8();
    let total = (image.width() * image.height()).max(1) as f32;
    let mut colors = HashSet::new();
    let mut lit = 0u32;
    for pixel in image.pixels() {
        let [r, g, b] = pixel.0;
        if u32::from(r) + u32::from(g) + u32::from(b) > 60 {
            lit += 1;
        }
        if colors.len() < 4096 {
            colors.insert((r >> 3, g >> 3, b >> 3));
        }
    }
    let coverage = lit as f32 / total;
    if colors.len() < 4 || coverage < 0.02 {
        return Ok(0.0);
    }
    Ok((colors.len() as f32).sqrt() * (0.25 + coverage.min(0.6)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorful_frames_beat_blank_ones() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let blank = directory.path().join("blank.png");
        let busy = directory.path().join("busy.png");
        image::RgbImage::from_pixel(64, 48, image::Rgb([0, 0, 0])).save(&blank)?;
        image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, ((x + y) * 3) as u8])
        })
        .save(&busy)?;
        assert_eq!(score(&blank)?, 0.0);
        assert!(score(&busy)? > 1.0);
        Ok(())
    }

    #[test]
    fn owner_artwork_wins_over_automatic_screenshots() -> Result<()> {
        let data = tempfile::tempdir()?;
        let data = data.path();
        fs::create_dir_all(data.join("snaps"))?;
        fs::create_dir_all(data.join("artwork"))?;
        assert_eq!(art_path(data, "gng", ""), None);
        fs::write(data.join("snaps/gng.png"), b"x")?;
        assert_eq!(art_path(data, "gng", ""), Some(data.join("snaps/gng.png")));
        fs::create_dir_all(data.join("snapshots/gng"))?;
        fs::write(data.join("snapshots/gng/0000.png"), b"x")?;
        fs::write(data.join("snapshots/gng/0001.png"), b"x")?;
        assert_eq!(art_path(data, "gng", ""), Some(data.join("snapshots/gng/0001.png")));
        fs::write(data.join("artwork/gng.jpg"), b"x")?;
        assert_eq!(art_path(data, "gng", ""), Some(data.join("artwork/gng.jpg")));
        assert_eq!(art_path(data, "gngc", "gng"), Some(data.join("artwork/gng.jpg")));
        Ok(())
    }
}
