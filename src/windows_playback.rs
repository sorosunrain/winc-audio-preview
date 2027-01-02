//! Keep the decoder and the Windows audio stream alive only during playback.
use crate::clock::Clock;
use anyhow::{ensure, Context, Result};
use rodio::{mixer::Mixer, Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::{
    cell::{Cell, RefCell},
    fs::File,
    path::{Path, PathBuf},
    time::Duration,
};

struct Playing {
    sink: Sink,
    // Drop the sink first. Pausing or closing a tab releases the output device.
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
        let elapsed = self
            .active
            .borrow()
            .as_ref()
            .map_or(0., |p| p.sink.get_pos().as_secs_f64());
        (self.offset.get() + elapsed).min(self.clock.0)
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
            // A live sink reports absolute position after a seek.
            if p.sink.try_seek(Duration::from_secs_f64(target)).is_ok() {
                self.offset.set(0.);
            }
        }
    }

    fn start(&self, mixer: &Mixer) -> Result<Sink> {
        if self.offset.get() >= self.clock.0 {
            self.offset.set(0.);
        }
        let mut source = Decoder::try_from(File::open(&self.path)?)?;
        if self.offset.get() > 0. {
            source
                .try_seek(Duration::from_secs_f64(self.offset.get()))
                .map_err(|e| anyhow::anyhow!("Cannot seek: {e}"))?;
        }
        let sink = Sink::connect_new(mixer);
        sink.append(source);
        Ok(sink)
    }

    pub fn play(&self) -> bool {
        let Ok(mut stream) = OutputStreamBuilder::open_default_stream() else {
            return false;
        };
        stream.log_on_drop(false);
        let Ok(sink) = self.start(stream.mixer()) else {
            return false;
        };
        self.active.replace(Some(Playing {
            sink,
            _stream: Some(stream),
        }));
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
            .is_some_and(|p| !p.sink.empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn playback_drains_through_the_mixer_and_releases_the_source() -> Result<()> {
        // Drive the real decoder, sink and mixer directly on headless Windows CI.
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
            player.active.replace(Some(Playing {
                sink: player.start(&mixer)?,
                _stream: None,
            }));
            Ok(())
        };
        start()?;
        assert!(player.playing());
        assert!(output.by_ref().take(1600).all(|v| v == 0.));
        player.pause();
        let paused = player.time();
        assert!(!player.playing() && (0.15..=0.21).contains(&paused));
        player.seek(0.75);
        start()?;
        assert!(output.by_ref().take(1000).any(|v| v > 0.1));
        output.by_ref().take(9000).for_each(drop);
        assert!(!player.playing());
        player.seek(0.);
        assert_eq!(player.time(), 0.);
        drop(player);
        std::fs::remove_file(path)?;
        Ok(())
    }
}
