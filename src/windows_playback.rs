//! Keep the decoder and the Windows audio stream alive only during playback.
use crate::clock::Clock;
use anyhow::{ensure, Context, Result};
use rodio::{mixer::Mixer, source::Done, Decoder, OutputStream, OutputStreamBuilder, Source};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

struct Cursor {
    seconds: f64,
    seek: Option<f64>,
}

struct Playing {
    cursor: Arc<Mutex<Cursor>>,
    remaining: Arc<AtomicUsize>,
    // Pausing or closing a tab drops the stream and releases the device.
    _stream: Option<OutputStream>,
}

pub struct Player {
    path: PathBuf,
    pub clock: Clock,
    offset: Cell<f64>,
    active: RefCell<Option<Playing>>,
}

impl Player {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(path.is_absolute() && path.is_file());
        let decoder = Decoder::try_from(File::open(path)?)?;
        let duration = decoder
            .total_duration()
            .context("Unknown duration")?
            .as_secs_f64();
        ensure!(duration.is_finite() && duration > 0.);
        Ok(Self {
            path: path.to_owned(),
            clock: Clock(duration),
            offset: Cell::new(0.),
            active: RefCell::new(None),
        })
    }

    pub fn time(&self) -> f64 {
        self.active
            .borrow()
            .as_ref()
            .map_or_else(|| self.offset.get(), |p| p.cursor.lock().unwrap().seconds)
            .min(self.clock.0)
    }

    pub fn seek(&self, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let target = seconds.clamp(0., self.clock.0);
        if !self.playing() || target >= self.clock.0 {
            self.active.take();
            self.offset.set(target);
        } else if let Some(p) = self.active.borrow().as_ref() {
            let mut cursor = p.cursor.lock().unwrap();
            cursor.seconds = target;
            cursor.seek = Some(target);
        }
    }

    fn start(&self, mixer: &Mixer) -> Result<Playing> {
        if self.offset.get() >= self.clock.0 {
            self.offset.set(0.);
        }
        let mut source = Decoder::try_from(File::open(&self.path)?)?.track_position();
        let seconds = self.offset.get();
        if seconds > 0. {
            source
                .try_seek(Duration::from_secs_f64(seconds))
                .map_err(|e| anyhow::anyhow!("Cannot seek: {e}"))?;
        }
        let cursor = Arc::new(Mutex::new(Cursor {
            seconds,
            seek: None,
        }));
        let state = Arc::downgrade(&cursor);
        let remaining = Arc::new(AtomicUsize::new(1));
        // Give the mixer the actual source format from the first sample. An
        // empty queue reports 48 kHz mono until it consumes its first buffer.
        let source = source
            .stoppable()
            .periodic_access(Duration::from_millis(5), move |audio| {
                let Some(cursor) = state.upgrade() else {
                    audio.stop();
                    return;
                };
                let Ok(mut pos) = cursor.try_lock() else {
                    return;
                };
                if let Some(target) = pos.seek.take() {
                    drop(pos);
                    let _ = audio.try_seek(Duration::from_secs_f64(target));
                } else {
                    pos.seconds = audio.inner().get_pos().as_secs_f64();
                }
            });
        mixer.add(Done::new(source, remaining.clone()));
        Ok(Playing {
            cursor,
            remaining,
            _stream: None,
        })
    }

    pub fn play(&self) -> bool {
        let Ok(mut stream) = OutputStreamBuilder::open_default_stream() else {
            return false;
        };
        stream.log_on_drop(false);
        let Ok(mut playing) = self.start(stream.mixer()) else {
            return false;
        };
        playing._stream = Some(stream);
        self.active.replace(Some(playing));
        true
    }
    pub fn pause(&self) {
        self.offset.set(self.time());
        self.active.take();
    }
    pub fn playing(&self) -> bool {
        self.active
            .borrow()
            .as_ref()
            .is_some_and(|p| p.remaining.load(Ordering::Relaxed) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn playback_drains_through_the_mixer_and_releases_the_source() -> Result<()> {
        // Drive the real decoder and mixer directly on headless Windows CI.
        let path = std::env::temp_dir().join(format!("winc-audio-{}.wav", std::process::id()));
        let mut file = File::create_new(&path)?;
        let mut pcm = Vec::new();
        for i in 0..8000 {
            pcm.extend_from_slice(&(if i < 4000 { 0i16 } else { 4096i16 }).to_le_bytes());
        }
        file.write_all(b"RIFF")?;
        file.write_all(&(36 + pcm.len() as u32).to_le_bytes())?;
        file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data")?;
        file.write_all(&(pcm.len() as u32).to_le_bytes())?;
        file.write_all(&pcm)?;
        drop(file);
        let player = Player::open(&path)?;
        assert_eq!(player.clock.0, 1.);
        let (mixer, mut output) = rodio::mixer::mixer(1, 8000);
        let start = || -> Result<()> {
            player.active.replace(Some(player.start(&mixer)?));
            Ok(())
        };
        start()?;
        assert!(player.playing());
        assert!(output.by_ref().take(1600).all(|v| v == 0.));
        player.pause();
        let paused = player.time();
        assert!(
            !player.playing() && (0.19..=0.21).contains(&paused),
            "{paused}"
        );
        start()?;
        player.seek(0.55);
        assert!(output.by_ref().take(300).any(|v| v > 0.1));
        player.pause();
        player.seek(0.75);
        start()?;
        assert!(output.by_ref().take(1000).any(|v| v > 0.1));
        output.by_ref().take(9000).for_each(drop);
        assert!(!player.playing());
        player.seek(0.);
        assert_eq!(player.time(), 0.);
        start()?;
        assert!(output.next().is_some());
        drop(player);
        assert!(
            output.by_ref().take(256).count() < 256,
            "audio continued after closing the tab"
        );
        std::fs::remove_file(path)?;
        Ok(())
    }
}
