//! Rasterize the shared layout into a transparent Winc tile using system fonts.
use super::{Bar, Bounds};
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use anyhow::{Context, Result};
use std::{fs, path::PathBuf, sync::OnceLock};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

pub(super) struct Label {
    text: String,
    pub(super) width: f64,
}

impl Label {
    fn advance(ch: char) -> f64 {
        match ch {
            '.' => 3.5,
            ':' => 4.,
            _ => 8.5,
        }
    }
    pub(super) fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            width: text.chars().map(Self::advance).sum(),
        }
    }
    fn draw(&self, canvas: &mut Canvas, right: f64, baseline: f64, rgb: u32) -> Result<()> {
        static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
        let font = FONT
            .get_or_init(|| {
                let dir = PathBuf::from(std::env::var_os("SystemRoot")?).join("Fonts");
                ["seguisb.ttf", "segoeui.ttf", "arial.ttf", "consola.ttf"]
                    .iter()
                    .find_map(|name| FontVec::try_from_vec(fs::read(dir.join(name)).ok()?).ok())
            })
            .as_ref()
            .context("Missing system font")?;
        let z = canvas.scale;
        let size = PxScale::from(
            (13. * z) as f32 * font.height_unscaled() / font.units_per_em().unwrap_or(1000.),
        );
        let scaled = font.as_scaled(size);
        let mut x = (right - self.width) * z;
        let (w, h) = (canvas.pix.width() as i32, canvas.pix.height() as i32);
        let [_, r, g, b] = rgb.to_be_bytes();
        for ch in self.text.chars() {
            let step = Self::advance(ch) * z;
            let id = font.glyph_id(ch);
            let left = x + (step - scaled.h_advance(id) as f64) * 0.5;
            let glyph = id.with_scale_and_position(
                size,
                point(left.round() as f32, (baseline * z).round() as f32),
            );
            x += step;
            if let Some(outline) = font.outline_glyph(glyph) {
                let origin = outline.px_bounds().min;
                outline.draw(|gx, gy, coverage| {
                    let dx = origin.x as i32 + gx as i32;
                    let dy = origin.y as i32 + gy as i32;
                    if dx < 0 || dx >= w || dy < 0 || dy >= h {
                        return;
                    }
                    let start = ((dy * w + dx) * 4) as usize;
                    let dst = &mut canvas.pix.data_mut()[start..start + 4];
                    let alpha = coverage.clamp(0., 1.);
                    for (out, ink) in dst.iter_mut().zip([r, g, b, 255]) {
                        *out = (alpha * ink as f32 + (1. - alpha) * *out as f32).round() as u8;
                    }
                });
            }
        }
        Ok(())
    }
}

struct Canvas {
    pix: Pixmap,
    scale: f64,
}
impl Canvas {
    fn fill(&mut self, path: PathBuilder, rgb: u32, alpha: u8) {
        if let Some(path) = path.finish() {
            let [_, r, g, b] = rgb.to_be_bytes();
            let mut paint = Paint::default();
            paint.set_color_rgba8(r, g, b, alpha);
            let z = self.scale as f32;
            self.pix.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::from_scale(z, z),
                None,
            );
        }
    }
    fn pill(&mut self, rect: Bounds, color: u32, alpha: u8) {
        if rect.w <= 0. || rect.h <= 0. {
            return;
        }
        let (x, y, end, bottom) = (
            rect.x as f32,
            rect.y as f32,
            rect.right() as f32,
            (rect.y + rect.h) as f32,
        );
        let r = rect.w.min(rect.h) as f32 / 2.;
        let d = r * 0.44771525;
        let mut p = PathBuilder::new();
        p.move_to(x + r, y);
        p.line_to(end - r, y);
        p.cubic_to(end - d, y, end, y + d, end, y + r);
        p.line_to(end, bottom - r);
        p.cubic_to(end, bottom - d, end - d, bottom, end - r, bottom);
        p.line_to(x + r, bottom);
        p.cubic_to(x + d, bottom, x, bottom - d, x, bottom - r);
        p.line_to(x, y + r);
        p.cubic_to(x, y + d, x + d, y, x + r, y);
        p.close();
        self.fill(p, color, alpha);
    }
}

impl Bar {
    pub(super) fn draw_tile(
        &self,
        height: usize,
        position: f64,
        elapsed: &str,
        playing: bool,
    ) -> Result<Vec<u8>> {
        let mut c = Canvas {
            pix: Pixmap::new(self.tile as u32, height as u32).context("Cannot allocate tile")?,
            scale: self.scale,
        };
        let a = self.body;
        for i in 1..=7 {
            let e = i as f64;
            c.pill(
                Bounds::new(a.x - e, a.y + 2. - e, a.w + 2. * e, a.h + 2. * e),
                0,
                (13 - i * 2).max(1) as u8,
            );
        }
        c.pill(a, 0x41454C, 255);
        let edge = (1. / self.scale).min(a.h / 3.);
        c.pill(
            Bounds::new(a.x + edge, a.y + edge, a.w - 2. * edge, a.h - 2. * edge),
            0x252930,
            255,
        );
        if a.w < 32. || self.button.h == 0. {
            return Ok(c.pix.take());
        }
        c.pill(self.button, 0x3574F0, 255);
        let (x, y, k) = (
            self.button.mid_x(),
            self.button.mid_y(),
            self.button.w / 36.,
        );
        if playing {
            for dx in [-5.5, 1.5] {
                c.pill(
                    Bounds::new(x + dx * k, y - 7. * k, 4. * k, 14. * k),
                    0xFFFFFF,
                    255,
                );
            }
        } else {
            let mut p = PathBuilder::new();
            let sx = |dx| (x + dx * k) as f32;
            let sy = |dy| (y + dy * k) as f32;
            p.move_to(sx(-4.5), sy(-5.75));
            p.quad_to(sx(-4.5), sy(-8.5), sx(-2.), sy(-7.));
            p.line_to(sx(7.5), sy(-1.5));
            p.quad_to(sx(10.), sy(0.), sx(7.5), sy(1.5));
            p.line_to(sx(-2.), sy(7.));
            p.quad_to(sx(-4.5), sy(8.5), sx(-4.5), sy(5.75));
            p.close();
            c.fill(p, 0xFFFFFF, 255);
        }
        let track = self.track;
        if track.w > 0. {
            let length = position.clamp(0., track.w);
            c.pill(track, 0x49505C, 255);
            c.pill(Bounds { w: length, ..track }, 0x548AF7, 255);
            c.pill(
                Bounds::new(track.x + length - 5., track.mid_y() - 5., 10., 10.),
                0x548AF7,
                255,
            );
        }
        if self.show_time {
            let y = a.mid_y() + 4.5;
            let mut right = a.right() - 19.;
            if self.short {
                Label::new("s").draw(&mut c, right, y, 0xA9B2C0)?;
                right -= 9.;
            }
            if self.show_total {
                self.total.draw(&mut c, right, y, 0xA9B2C0)?;
                right -= self.slot;
                Label::new("/").draw(&mut c, right - 6., y, 0x727E8F)?;
                right -= 18.;
            }
            Label::new(elapsed).draw(&mut c, right, y, 0xF1F4FA)?;
        }
        Ok(c.pix.take())
    }
}
