//! Tiny synthesizer for selector sound effects: square-wave blips and a coin
//! chime, generated on the fly so no audio assets are needed.

use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};
use std::f32::consts::TAU;

const RATE: f32 = 48_000.0;

#[derive(Clone, Copy)]
pub enum Effect {
    Move,
    List,
    Favorite,
    Unfavorite,
    Coin,
    Deny,
    Boot,
    Open,
}

pub struct Sound {
    stream: Option<AudioStreamOwner>,
    pub enabled: bool,
    pub music: Music,
}

/// (frequency Hz, start s, length s, volume, square wave?)
type Note = (f32, f32, f32, f32, bool);

impl Sound {
    pub fn new(sdl: &sdl3::Sdl, enabled: bool) -> Self {
        let stream = sdl.audio().ok().and_then(|audio| {
            let spec = AudioSpec {
                freq: Some(RATE as i32),
                channels: Some(1),
                format: Some(AudioFormat::f32_sys()),
            };
            let stream = audio
                .default_playback_device()
                .open_device_stream(Some(&spec))
                .ok()?;
            stream.resume().ok()?;
            Some(stream)
        });
        Self { stream, enabled, music: Music::new(sdl) }
    }

    pub fn play(&self, effect: Effect) {
        if !self.enabled && !matches!(effect, Effect::Coin) {
            return;
        }
        let Some(stream) = &self.stream else { return };
        let notes: &[Note] = match effect {
            Effect::Move => &[(1318.5, 0.0, 0.028, 0.05, true)],
            Effect::List => &[(659.3, 0.0, 0.05, 0.06, true), (987.8, 0.05, 0.07, 0.06, true)],
            Effect::Favorite => &[
                (1046.5, 0.0, 0.05, 0.05, true),
                (1318.5, 0.05, 0.05, 0.05, true),
                (1568.0, 0.10, 0.05, 0.05, true),
                (2093.0, 0.15, 0.10, 0.05, true),
            ],
            Effect::Unfavorite => &[(784.0, 0.0, 0.06, 0.05, true), (523.3, 0.06, 0.09, 0.05, true)],
            Effect::Coin => &[(987.8, 0.0, 0.07, 0.16, false), (1318.5, 0.07, 0.36, 0.16, false)],
            Effect::Deny => &[(155.6, 0.0, 0.14, 0.08, true)],
            Effect::Boot => &[
                (523.3, 0.0, 0.07, 0.05, true),
                (659.3, 0.07, 0.07, 0.05, true),
                (784.0, 0.14, 0.07, 0.05, true),
                (1046.5, 0.21, 0.07, 0.05, true),
                (1318.5, 0.28, 0.18, 0.05, true),
            ],
            Effect::Open => &[(880.0, 0.0, 0.04, 0.05, true), (1174.7, 0.04, 0.06, 0.05, true)],
        };
        let length = notes
            .iter()
            .map(|(_, start, duration, _, _)| start + duration)
            .fold(0.0, f32::max);
        let mut samples = vec![0.0f32; (length * RATE) as usize + 1];
        for &(frequency, start, duration, volume, square) in notes {
            let first = (start * RATE) as usize;
            let count = (duration * RATE) as usize;
            for index in 0..count {
                let time = index as f32 / RATE;
                let phase = (frequency * time).fract();
                let wave = if square {
                    if phase < 0.5 { 1.0 } else { -1.0 }
                } else {
                    let angle = TAU * frequency * time;
                    angle.sin() + 0.3 * (angle * 2.0).sin() + 0.12 * (angle * 3.0).sin()
                };
                let attack = (time / 0.004).min(1.0);
                let release = (1.0 - time / duration).max(0.0);
                if let Some(sample) = samples.get_mut(first + index) {
                    *sample += wave * volume * attack * release.powf(if square { 0.6 } else { 2.0 });
                }
            }
        }
        if matches!(effect, Effect::Move) {
            // Keep fast scrolling responsive: drop blips that have not played yet.
            let _ = stream.clear();
        }
        let _ = stream.put_data_f32(&samples);
    }
}

// Music ----------------------------------------------------------------------

/// Seconds of music kept queued ahead of the speakers.
const AHEAD: f32 = 0.35;
const STEP: f32 = 60.0 / 120.0 / 4.0; // a sixteenth note at 120 BPM

/// Menu music: an original chiptune loop rendered once on a worker thread,
/// then fed to its own audio stream a little at a time, so it can fade, stop
/// for a game and pick up where it was.
pub struct Music {
    stream: Option<AudioStreamOwner>,
    pending: Option<std::sync::mpsc::Receiver<Vec<f32>>>,
    song: Vec<f32>,
    position: usize,
    gain: f32,
}

impl Music {
    pub fn new(sdl: &sdl3::Sdl) -> Self {
        let stream = sdl.audio().ok().and_then(|audio| {
            let spec = AudioSpec {
                freq: Some(RATE as i32),
                channels: Some(1),
                format: Some(AudioFormat::f32_sys()),
            };
            let stream = audio.default_playback_device().open_device_stream(Some(&spec)).ok()?;
            stream.resume().ok()?;
            Some(stream)
        });
        Self { stream, pending: None, song: Vec::new(), position: 0, gain: 0.0 }
    }

    /// Keep the music going (or fading out) every frame.
    /// `volume` 0..1; 0 fades the music out.
    pub fn pump(&mut self, volume: f32) {
        let playing = volume > 0.0;
        let Some(stream) = &self.stream else { return };
        if self.song.is_empty() {
            if !playing {
                return;
            }
            match &self.pending {
                None => {
                    let (sender, receiver) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = sender.send(song());
                    });
                    self.pending = Some(receiver);
                    return;
                }
                Some(receiver) => match receiver.try_recv() {
                    Ok(song) => {
                        self.song = song;
                        self.pending = None;
                    }
                    Err(_) => return,
                },
            }
        }
        if !playing && self.gain <= 0.0 {
            return;
        }
        let queued = stream.queued_bytes().unwrap_or(0).max(0) as f32 / 4.0 / RATE;
        if queued >= AHEAD {
            return;
        }
        let wanted = ((AHEAD * 1.5 - queued) * RATE) as usize;
        let target = volume.clamp(0.0, 1.0);
        // Fade over half a second.
        let slope = 1.0 / (0.5 * RATE);
        let mut chunk = Vec::with_capacity(wanted);
        for _ in 0..wanted {
            self.gain += (target - self.gain).clamp(-slope, slope);
            chunk.push(self.song[self.position] * self.gain);
            self.position = (self.position + 1) % self.song.len();
        }
        let _ = stream.put_data_f32(&chunk);
    }

    /// Silence at once (a game is starting).
    pub fn stop(&mut self) {
        self.gain = 0.0;
        if let Some(stream) = &self.stream {
            let _ = stream.clear();
        }
    }
}

/// MIDI note number to Hz.
fn hz(note: u8) -> f32 {
    440.0 * 2f32.powf((f32::from(note) - 69.0) / 12.0)
}

/// Pulse wave with the given duty cycle, like the old sound chips.
fn pulse(phase: f32, duty: f32) -> f32 {
    if phase.fract() < duty { 1.0 } else { -1.0 }
}

/// An original loop in C major: verse on the F-G-Em-Am progression, chorus
/// on Am-F-C-G. Lead, arpeggio, bass and drums, 16 bars at 120 BPM.
fn song() -> Vec<f32> {
    // Melody, one entry per eighth note: a MIDI note, 1 = hold, 0 = rest.
    const LEAD: [[u8; 8]; 16] = [
        [72, 1, 76, 1, 77, 76, 72, 1],
        [74, 1, 71, 1, 74, 76, 79, 1],
        [76, 1, 1, 74, 71, 1, 67, 1],
        [69, 1, 72, 1, 76, 1, 1, 0],
        [77, 1, 76, 77, 81, 1, 79, 1],
        [79, 1, 77, 76, 74, 1, 71, 74],
        [76, 1, 79, 1, 84, 1, 83, 1],
        [81, 1, 1, 1, 1, 1, 0, 0],
        [76, 76, 0, 76, 79, 1, 76, 1],
        [77, 1, 76, 1, 72, 1, 69, 1],
        [72, 72, 0, 72, 76, 1, 79, 1],
        [79, 1, 77, 1, 74, 1, 71, 1],
        [76, 76, 0, 76, 81, 1, 79, 1],
        [77, 1, 79, 1, 81, 1, 84, 1],
        [83, 1, 1, 81, 79, 1, 1, 74],
        [79, 1, 1, 1, 1, 1, 0, 0],
    ];
    // Chord tones per bar (arpeggio) and the bass root.
    const F: [u8; 4] = [65, 69, 72, 76];
    const G: [u8; 4] = [67, 71, 74, 79];
    const EM: [u8; 4] = [64, 67, 71, 74];
    const AM: [u8; 4] = [69, 72, 76, 79];
    const C: [u8; 4] = [67, 72, 76, 79];
    const CHORDS: [([u8; 4], u8); 16] = [
        (F, 41), (G, 43), (EM, 40), (AM, 45), (F, 41), (G, 43), (C, 36), (AM, 45),
        (AM, 45), (F, 41), (C, 36), (G, 43), (AM, 45), (F, 41), (G, 43), (G, 43),
    ];
    let step = (STEP * RATE) as usize; // samples per sixteenth
    let total = step * 16 * 16;
    let mut out = vec![0.0f32; total];
    let mut noise: u32 = 0x1234_5678;
    let mut random = move || {
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        (noise as f32 / u32::MAX as f32) * 2.0 - 1.0
    };
    for bar in 0..16 {
        let chorus = bar >= 8;
        let (chord, root) = CHORDS[bar];
        let bar_start = bar * 16 * step;
        // Lead: pulse 50% with a little vibrato on long notes.
        let mut index = 0;
        while index < 8 {
            let note = LEAD[bar][index];
            let mut length = 1;
            while index + length < 8 && LEAD[bar][index + length] == 1 {
                length += 1;
            }
            if note > 1 {
                let frequency = hz(note);
                let start = bar_start + index * 2 * step;
                let count = length * 2 * step - step / 4;
                let mut phase = 0.0f32;
                for i in 0..count {
                    let time = i as f32 / RATE;
                    let vibrato = if time > 0.18 { 1.0 + 0.006 * (TAU * 5.5 * time).sin() } else { 1.0 };
                    phase += frequency * vibrato / RATE;
                    let envelope = (time / 0.01).min(1.0) * (0.75 + 0.25 * (-time * 3.0).exp());
                    let release = ((count - i) as f32 / (0.02 * RATE)).min(1.0);
                    if let Some(sample) = out.get_mut(start + i) {
                        *sample += pulse(phase, 0.5) * 0.075 * envelope * release;
                    }
                }
            }
            index += length;
        }
        // Arpeggio: quiet 12.5% pulse on sixteenths.
        for sixteenth in 0..16 {
            let note = chord[[0, 1, 2, 3, 2, 1, 2, 3][sixteenth % 8]];
            let frequency = hz(note);
            let start = bar_start + sixteenth * step;
            for i in 0..step {
                let time = i as f32 / RATE;
                let envelope = (-time * 14.0).exp();
                if let Some(sample) = out.get_mut(start + i) {
                    *sample += pulse(frequency * time, 0.125) * 0.03 * envelope;
                }
            }
        }
        // Bass: triangle-ish wave bouncing between octaves on eighths.
        for eighth in 0..8 {
            let note = if eighth % 2 == 0 { root } else { root + 12 };
            let frequency = hz(note);
            let start = bar_start + eighth * 2 * step;
            let count = 2 * step - step / 3;
            for i in 0..count {
                let time = i as f32 / RATE;
                let phase = (frequency * time).fract();
                let triangle = 4.0 * (phase - 0.5).abs() - 1.0;
                let release = ((count - i) as f32 / (0.01 * RATE)).min(1.0);
                if let Some(sample) = out.get_mut(start + i) {
                    *sample += triangle * 0.11 * release;
                }
            }
        }
        // Drums.
        for sixteenth in 0..16 {
            let start = bar_start + sixteenth * step;
            let kick = sixteenth == 0 || sixteenth == 8 || (chorus && sixteenth == 10);
            let snare = sixteenth == 4 || sixteenth == 12 || (bar % 8 == 7 && sixteenth >= 13);
            let hat = if chorus { true } else { sixteenth % 2 == 0 };
            for i in 0..step * 2 {
                let time = i as f32 / RATE;
                let mut value = 0.0;
                if kick && i < step * 2 {
                    let frequency = 50.0 + 110.0 * (-time * 35.0).exp();
                    value += (TAU * frequency * time).sin() * 0.22 * (-time * 18.0).exp();
                }
                if snare && i < step * 2 {
                    value += random() * 0.07 * (-time * 22.0).exp();
                }
                if hat && i < step {
                    value += random() * 0.025 * (-time * 90.0).exp();
                }
                if value != 0.0 {
                    if let Some(sample) = out.get_mut(start + i) {
                        *sample += value;
                    }
                }
            }
        }
    }
    // Soft limit.
    for sample in &mut out {
        *sample = sample.tanh() * 0.8;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn renders_a_loop_without_clipping() {
        let song = super::song();
        assert_eq!(song.len(), (super::STEP * super::RATE) as usize * 256);
        assert!(song.iter().all(|sample| sample.abs() <= 0.8));
        assert!(song.iter().any(|sample| sample.abs() > 0.1));
    }
}
