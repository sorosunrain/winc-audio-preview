//! AVAudioPlayer and all of its calls stay on the owning thread.
use crate::clock::Clock;
use anyhow::{anyhow, ensure, Context, Result};
use objc2::{rc::Retained, AnyThread};
use objc2_avf_audio::AVAudioPlayer;
use objc2_foundation::NSURL;
use std::path::Path;

pub struct Player {
    audio: Retained<AVAudioPlayer>,
    pub clock: Clock,
}

impl Player {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute() && path.is_file());
        let url = NSURL::from_file_path(path).context("Invalid file URL")?;
        // SAFETY: The URL is a live file URL, and we retain the initialized player
        // until its tab closes. No delegate or external data buffer is installed.
        let audio =
            unsafe { AVAudioPlayer::initWithContentsOfURL_error(AVAudioPlayer::alloc(), &url) }
                .map_err(|_| anyhow!("Unsupported audio"))?;
        // SAFETY: The player initialized successfully and is accessed serially.
        let duration = unsafe { audio.duration() };
        ensure!(duration.is_finite() && duration > 0.);
        Ok(Self {
            audio,
            clock: Clock(duration),
        })
    }
    pub fn time(&self) -> f64 {
        // SAFETY: Each method uses the live, thread-confined player.
        let time = unsafe { self.audio.currentTime() };
        if time.is_finite() {
            time.clamp(0., self.clock.0)
        } else {
            0.
        }
    }
    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() {
            // SAFETY: Seeking is restricted to the duration of the loaded file.
            unsafe { self.audio.setCurrentTime(seconds.clamp(0., self.clock.0)) }
        }
    }
    pub fn play(&self) -> bool {
        if self.time() >= self.clock.0 {
            self.seek(0.)
        }
        // SAFETY: Playback controls are serialized on the player thread.
        unsafe { self.audio.play() }
    }
    pub fn pause(&self) {
        unsafe { self.audio.pause() }
    }
    pub fn playing(&self) -> bool {
        unsafe { self.audio.isPlaying() }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        unsafe { self.audio.stop() }
    }
}
