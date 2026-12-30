//! All geometry is in points. Render and hit-test the same pixel-snapped layout.
use crate::clock::Clock;
use anyhow::{Context, Result};
use objc2::{runtime::AnyObject, AnyThread};
use objc2_app_kit::{NSFont, NSFontAttributeName, NSKernAttributeName};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    kCGColorSpaceSRGB, CGBitmapContextCreate, CGColor, CGColorSpace, CGContext as C, CGPath,
};
use objc2_core_text::{kCTForegroundColorFromContextAttributeName, CTLine};
use objc2_foundation::{NSAttributedString, NSDictionary, NSNumber, NSString};
use std::ptr::{null, null_mut};

struct Label {
    line: CFRetained<CTLine>,
    width: f64,
}
impl Label {
    fn new(s: &str) -> Self {
        let font = NSFont::monospacedDigitSystemFontOfSize_weight(13.0, 0.23);
        let kern = NSNumber::new_i32(0);
        let foreground = NSNumber::new_bool(true);
        let string = NSString::from_str(s);
        // SAFETY: AppKit's immutable attribute keys have process lifetime.
        // Their values are respectively an NSFont, a numeric kern and a boolean.
        unsafe {
            let values: [&AnyObject; 3] = [&font, &kern, &foreground];
            let attrs = NSDictionary::from_slices(
                &[
                    NSFontAttributeName,
                    NSKernAttributeName,
                    kCTForegroundColorFromContextAttributeName.as_ref(),
                ],
                &values,
            );
            let text = NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &string,
                Some(&attrs),
            );
            let line = CTLine::with_attributed_string((*text).as_ref());
            let width = line.typographic_bounds(null_mut(), null_mut(), null_mut());
            Self { line, width }
        }
    }
    fn draw(&self, ctx: &C, right: f64, y: f64, scale: f64, rgb: u32) {
        color(ctx, rgb);
        C::set_text_position(Some(ctx), snap(right - self.width, scale), y);
        // SAFETY: The line and bitmap context remain alive on the main thread.
        unsafe { self.line.draw(ctx) }
    }
}

fn snap(v: f64, scale: f64) -> f64 {
    (v * scale).round() / scale
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}
fn color(ctx: &C, rgb: u32) {
    let channel = |shift: u32| f64::from((rgb >> shift) & 255) / 255.;
    C::set_rgb_fill_color(Some(ctx), channel(16), channel(8), channel(0), 1.);
}
fn pill(ctx: &C, r: CGRect) {
    let radius = r.size.width.min(r.size.height) / 2.;
    // SAFETY: A null transform is the identity. The context copies the path.
    let path = unsafe { CGPath::with_rounded_rect(r, radius, radius, null()) };
    C::add_path(Some(ctx), Some(&path));
}

pub struct Bar {
    body: CGRect,
    button: CGRect,
    track: CGRect,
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
        let body = rect(
            fit((tile as f64 / scale - w) / 2.),
            fit((height as f64 / scale - h) / 2.),
            w,
            h,
        );
        let button_x = if w < 92. {
            body.mid().x - h / 2.
        } else {
            body.origin.x
        };
        let button = rect(
            button_x + 8.,
            body.origin.y + 8.,
            (h - 16.).max(0.),
            (h - 16.).max(0.),
        );
        let show_total = w >= 196. + 2. * slot + suffix;
        let show_time = w >= 144. + slot + suffix;
        let label = if show_total { full } else { slot + suffix };
        let start = fit(body.origin.x + if w >= 200. { 65. } else { 58. });
        let end = fit(body.max().x - if show_time { label + 36. } else { 18. });
        let thickness = 2. * (1.5 * scale).round().max(1.) / scale;
        let track = rect(
            start,
            fit(body.mid().y - thickness / 2.),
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
        let p = self.button.mid();
        self.button.size.width > 0.
            && self.body.size.width >= 32.
            && (x - p.x).hypot(y - p.y) <= self.button.size.width / 2. + 4.
    }
    pub fn track_at(&self, x: f64, y: f64) -> bool {
        let a = self.track.origin;
        let b = self.track.max();
        self.track.size.width > 0.
            && (a.x - 8. ..=b.x + 8.).contains(&x)
            && (a.y - 15. ..=b.y + 15.).contains(&y)
    }
    pub fn seek(&self, x: f64) -> Option<f64> {
        let w = self.track.size.width;
        (w > 0.).then(|| ((x - self.track.origin.x) / w).clamp(0., 1.))
    }
    pub fn position(&self, fraction: f64) -> f64 {
        snap(self.track.size.width * fraction, self.scale)
    }

    fn draw(&self, ctx: &C, position: f64, elapsed: &str, playing: bool) {
        let c = Some(ctx);
        let body = self.body;
        C::save_g_state(c);
        let shadow = CGColor::new_srgb(0., 0., 0., 0.18);
        C::set_shadow_with_color(c, CGSize::new(0., -2.), 7., Some(&shadow));
        color(ctx, 0x252930);
        pill(ctx, body);
        C::fill_path(c);
        C::restore_g_state(c);
        let edge = (1. / self.scale).min(body.size.height / 3.);
        C::set_line_width(c, edge);
        C::set_rgb_stroke_color(c, 1., 1., 1., 0.12);
        pill(
            ctx,
            rect(
                body.origin.x + edge / 2.,
                body.origin.y + edge / 2.,
                body.size.width - edge,
                body.size.height - edge,
            ),
        );
        C::stroke_path(c);
        if body.size.width < 32. || self.button.size.height == 0. {
            return;
        }
        color(ctx, 0x3574F0);
        C::fill_ellipse_in_rect(c, self.button);
        C::save_g_state(c);
        let center = self.button.mid();
        C::translate_ctm(c, center.x, center.y);
        C::scale_ctm(
            c,
            self.button.size.width / 36.,
            self.button.size.height / 36.,
        );
        color(ctx, 0xFFFFFF);
        if playing {
            for x in [-5.5, 1.5] {
                pill(ctx, rect(x, -7., 4., 14.));
            }
        } else {
            C::move_to_point(c, -4.5, 0.);
            C::add_arc_to_point(c, -4.5, 8.75, 10., 0., 1.75);
            C::add_arc_to_point(c, 10., 0., -4.5, -8.75, 1.75);
            C::add_arc_to_point(c, -4.5, -8.75, -4.5, 8.75, 1.75);
            C::close_path(c);
        }
        C::fill_path(c);
        C::restore_g_state(c);
        let track = self.track;
        if track.size.width <= 0. {
            return;
        }
        let length = position.clamp(0., track.size.width);
        color(ctx, 0x49505C);
        pill(ctx, track);
        C::fill_path(c);
        color(ctx, 0x548AF7);
        if length > 0. {
            pill(
                ctx,
                rect(track.origin.x, track.origin.y, length, track.size.height),
            );
            C::fill_path(c);
        }
        C::fill_ellipse_in_rect(
            c,
            rect(track.origin.x + length - 5., track.mid().y - 5., 10., 10.),
        );
        if !self.show_time {
            return;
        }
        let y = snap(body.mid().y - 4.5, self.scale);
        let mut right = body.max().x - 19.;
        if self.short {
            Label::new("s").draw(ctx, right, y, self.scale, 0xA9B2C0);
            right -= 9.;
        }
        if self.show_total {
            self.total.draw(ctx, right, y, self.scale, 0xA9B2C0);
            right -= self.slot;
            Label::new("/").draw(ctx, right - 6., y, self.scale, 0x727E8F);
            right -= 18.;
        }
        Label::new(elapsed).draw(ctx, right, y, self.scale, 0xF1F4FA);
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
        let mut pixels = vec![0u8; stride * height];
        {
            // SAFETY: The bitmap covers exactly height rows of initialized RGBA8.
            // Its backing allocation stays untouched until the context is released.
            let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
                .context("Missing sRGB")?;
            let ctx = unsafe {
                CGBitmapContextCreate(
                    pixels.as_mut_ptr().cast(),
                    self.tile,
                    height,
                    8,
                    stride,
                    Some(&space),
                    1,
                )
            }
            .context("Bitmap context unavailable")?;
            let c = Some(&*ctx);
            C::set_allows_antialiasing(c, true);
            C::set_should_antialias(c, true);
            C::set_allows_font_smoothing(c, false);
            C::set_should_smooth_fonts(c, false);
            C::set_should_subpixel_position_fonts(c, true);
            C::scale_ctm(c, self.scale, self.scale);
            self.draw(&ctx, position, elapsed, playing);
        }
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
