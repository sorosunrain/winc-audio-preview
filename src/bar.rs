//! All geometry is in points. Render and hit-test the same pixel-snapped layout.
use crate::clock::Clock;
use anyhow::Result;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Label;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Label;

#[derive(Clone, Copy)]
struct Bounds {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Bounds {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    fn mid_x(self) -> f64 {
        self.x + self.w / 2.
    }
    fn mid_y(self) -> f64 {
        self.y + self.h / 2.
    }
    fn right(self) -> f64 {
        self.x + self.w
    }
}

fn snap(v: f64, scale: f64) -> f64 {
    (v * scale).round() / scale
}
pub struct Bar {
    body: Bounds,
    button: Bounds,
    track: Bounds,
    total: Label,
    slot: f64,
    short: bool,
    show_total: bool,
    pub show_time: bool,
    pub tile: usize,
    scale: f64,
}

impl Bar {
    pub fn new(width: usize, height: usize, scale: f64, clock: Clock) -> Self {
        let tile = width.min((500. * scale).ceil() as usize);
        let fit = |v| snap(v, scale);
        let total = Label::new(&clock.display(clock.0));
        let slot = total.width.ceil();
        let short = !clock.unit().is_empty();
        let suffix = if short { 9. } else { 0. };
        let full = 2. * slot + suffix + 18.;
        let fixed = 65. + 36. + full;
        let preferred = fixed + fit((480. - fixed) * 0.75);
        let w = preferred.min((tile as f64 / scale * 0.96).floor().max(1.));
        let h = 52.0_f64.min(w).min(height as f64 / scale);
        let body = Bounds::new(
            fit((tile as f64 / scale - w) / 2.),
            fit((height as f64 / scale - h) / 2.),
            w,
            h,
        );
        let button_x = if w < 92. {
            body.mid_x() - h / 2.
        } else {
            body.x
        };
        let button = Bounds::new(
            button_x + 8.,
            body.y + 8.,
            (h - 16.).max(0.),
            (h - 16.).max(0.),
        );
        let show_total = w >= 196. + 2. * slot + suffix;
        let show_time = w >= 144. + slot + suffix;
        let label = if show_total { full } else { slot + suffix };
        let start = fit(body.x + if w >= 200. { 65. } else { 58. });
        let end = fit(body.right() - if show_time { label + 36. } else { 18. });
        let thickness = 2. * (1.5 * scale).round().max(1.) / scale;
        let track = Bounds::new(
            start,
            fit(body.mid_y() - thickness / 2.),
            if w < 92. { 0. } else { (end - start).max(0.) },
            thickness,
        );
        Self {
            body,
            button,
            track,
            total,
            slot,
            short,
            show_total,
            show_time,
            tile,
            scale,
        }
    }
    pub fn button_at(&self, x: f64, y: f64) -> bool {
        let p = self.button;
        self.button.w > 0.
            && self.body.w >= 32.
            && (x - p.mid_x()).hypot(y - p.mid_y()) <= self.button.w / 2. + 4.
    }
    pub fn track_at(&self, x: f64, y: f64) -> bool {
        let a = self.track;
        self.track.w > 0.
            && (a.x - 8. ..=a.right() + 8.).contains(&x)
            && (a.y - 15. ..=a.y + a.h + 15.).contains(&y)
    }
    pub fn seek(&self, x: f64) -> Option<f64> {
        let w = self.track.w;
        (w > 0.).then(|| ((x - self.track.x) / w).clamp(0., 1.))
    }
    pub fn position(&self, fraction: f64) -> f64 {
        snap(self.track.w * fraction, self.scale)
    }

    pub fn render(
        &self,
        width: usize,
        height: usize,
        position: f64,
        elapsed: &str,
        playing: bool,
    ) -> Result<Vec<u8>> {
        // Render the same centred tile at all wider sizes, preserving subpixel rounding.
        let stride = self.tile * 4;
        let mut pixels = self.draw_tile(height, position, elapsed, playing)?;
        // Winc expects straight alpha. Keep the fully transparent and opaque pixels.
        for px in pixels.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if (1..255).contains(&a) {
                for v in &mut px[..3] {
                    *v = ((u32::from(*v) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        if self.tile == width {
            return Ok(pixels);
        }
        let mut frame = vec![0; width * height * 4];
        let left = (width - self.tile) / 2 * 4;
        for (dst, src) in frame
            .chunks_exact_mut(width * 4)
            .zip(pixels.chunks_exact(stride))
        {
            dst[left..left + stride].copy_from_slice(src);
        }
        Ok(frame)
    }
}
