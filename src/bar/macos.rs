use super::{snap, Bar, Bounds};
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

pub(super) struct Label {
    line: CFRetained<CTLine>,
    pub(super) width: f64,
}
impl Label {
    pub(super) fn new(s: &str) -> Self {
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

impl Bounds {
    fn cg(self) -> CGRect {
        rect(self.x, self.y, self.w, self.h)
    }
}

impl Bar {
    fn draw(&self, ctx: &C, position: f64, elapsed: &str, playing: bool) {
        let c = Some(ctx);
        let body = self.body.cg();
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
        if body.size.width < 32. || self.button.h == 0. {
            return;
        }
        color(ctx, 0x3574F0);
        C::fill_ellipse_in_rect(c, self.button.cg());
        C::save_g_state(c);
        let center = self.button.cg().mid();
        C::translate_ctm(c, center.x, center.y);
        C::scale_ctm(c, self.button.w / 36., self.button.h / 36.);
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
        let track = self.track.cg();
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

    pub(super) fn draw_tile(
        &self,
        height: usize,
        position: f64,
        elapsed: &str,
        playing: bool,
    ) -> Result<Vec<u8>> {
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
        Ok(pixels)
    }
}
