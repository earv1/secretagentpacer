use std::fs::File;
use std::io::BufWriter;
use std::path::Path as FsPath;
use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};
use pacer_core::Rect2D;
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint,
    Path, PathBuilder, Pixmap, Point, PremultipliedColorU8, SpreadMode, Stroke, StrokeDash,
    Transform,
};

static INTER_REGULAR: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
static INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");
static INTER_BOLD: &[u8] = include_bytes!("../assets/Inter-Bold.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Regular,
    SemiBold,
    Bold,
}

pub struct FontSet {
    pub regular: FontRef<'static>,
    pub semibold: FontRef<'static>,
    pub bold: FontRef<'static>,
}

impl FontSet {
    pub fn global() -> &'static FontSet {
        static FONTS: OnceLock<FontSet> = OnceLock::new();
        FONTS.get_or_init(|| FontSet {
            regular: FontRef::try_from_slice(INTER_REGULAR).expect("valid Inter-Regular.ttf"),
            semibold: FontRef::try_from_slice(INTER_SEMIBOLD).expect("valid Inter-SemiBold.ttf"),
            bold: FontRef::try_from_slice(INTER_BOLD).expect("valid Inter-Bold.ttf"),
        })
    }

    pub fn get(&self, weight: FontWeight) -> &FontRef<'static> {
        match weight {
            FontWeight::Regular => &self.regular,
            FontWeight::SemiBold => &self.semibold,
            FontWeight::Bold => &self.bold,
        }
    }
}

pub struct Canvas {
    pixmap: Pixmap,
    scale: f32,
    logical_width: f32,
    logical_height: f32,
}

impl Canvas {
    pub fn new(logical_width: f32, logical_height: f32, scale: f32) -> Result<Self, String> {
        let scale = scale.max(0.5);
        let px_w = ((logical_width * scale).ceil() as u32).max(1);
        let px_h = ((logical_height * scale).ceil() as u32).max(1);
        let pixmap = Pixmap::new(px_w, px_h)
            .ok_or_else(|| format!("failed to allocate pixmap {px_w}x{px_h}"))?;
        Ok(Self {
            pixmap,
            scale,
            logical_width,
            logical_height,
        })
    }

    pub fn new_exact_pixels(px_w: u32, px_h: u32, scale: f32) -> Result<Self, String> {
        let scale = scale.max(0.5);
        let pixmap = Pixmap::new(px_w.max(1), px_h.max(1))
            .ok_or_else(|| format!("failed to allocate pixmap {px_w}x{px_h}"))?;
        Ok(Self {
            pixmap,
            scale,
            logical_width: px_w as f32 / scale,
            logical_height: px_h as f32 / scale,
        })
    }

    pub fn logical_width(&self) -> f32 {
        self.logical_width
    }

    pub fn logical_height(&self) -> f32 {
        self.logical_height
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn pixmap(&self) -> &Pixmap {
        &self.pixmap
    }

    pub fn into_pixmap(self) -> Pixmap {
        self.pixmap
    }

    pub fn clear(&mut self, color: Color) {
        self.pixmap.fill(color);
    }

    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    fn solid_paint(color: Color) -> Paint<'static> {
        Paint {
            shader: tiny_skia::Shader::SolidColor(color),
            blend_mode: BlendMode::SourceOver,
            anti_alias: true,
            ..Default::default()
        }
    }

    pub fn fill_rect(&mut self, rect: Rect2D, color: Color) {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        if let Some(r) = tiny_skia::Rect::from_xywh(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
        ) {
            self.pixmap
                .fill_rect(r, &Self::solid_paint(color), self.transform(), None);
        }
    }

    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
        if let Some(path) = rounded_rect_path(x, y, w, h, r) {
            self.pixmap.fill_path(
                &path,
                &Self::solid_paint(color),
                FillRule::Winding,
                self.transform(),
                None,
            );
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke_width: f32,
        color: Color,
    ) {
        if let Some(path) = rounded_rect_path(x, y, w, h, r) {
            let stroke = Stroke {
                width: stroke_width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::solid_paint(color),
                &stroke,
                self.transform(),
                None,
            );
        }
    }

    pub fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::solid_paint(color),
                &stroke,
                self.transform(),
                None,
            );
        }
    }

    pub fn draw_dashed_line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        width: f32,
        dash: [f32; 2],
        color: Color,
    ) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                dash: StrokeDash::new(vec![dash[0], dash[1]], 0.0),
                ..Default::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::solid_paint(color),
                &stroke,
                self.transform(),
                None,
            );
        }
    }

    pub fn draw_polyline(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            pb.line_to(x, y);
        }
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::solid_paint(color),
                &stroke,
                self.transform(),
                None,
            );
        }
    }

    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            pb.line_to(x, y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(
                &path,
                &Self::solid_paint(color),
                FillRule::Winding,
                self.transform(),
                None,
            );
        }
    }

    pub fn fill_polygon_vertical_gradient(
        &mut self,
        points: &[(f32, f32)],
        top_y: f32,
        bottom_y: f32,
        top_color: Color,
        bottom_color: Color,
    ) {
        if points.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            pb.line_to(x, y);
        }
        pb.close();
        let Some(path) = pb.finish() else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(0.0, top_y),
            Point::from_xy(0.0, bottom_y),
            vec![
                GradientStop::new(0.0, top_color),
                GradientStop::new(1.0, bottom_color),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let paint = Paint {
            shader,
            blend_mode: BlendMode::SourceOver,
            anti_alias: true,
            ..Default::default()
        };
        let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height());
        if let Some(ref mut m) = mask {
            m.fill_path(&path, FillRule::Winding, true, self.transform());
            self.pixmap
                .fill_path(&path, &paint, FillRule::Winding, self.transform(), Some(m));
        } else {
            self.pixmap
                .fill_path(&path, &paint, FillRule::Winding, self.transform(), None);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        if radius <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            self.pixmap.fill_path(
                &path,
                &Self::solid_paint(color),
                FillRule::Winding,
                self.transform(),
                None,
            );
        }
    }

    pub fn stroke_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke_width: f32,
        color: Color,
    ) {
        if radius <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            let stroke = Stroke {
                width: stroke_width,
                ..Default::default()
            };
            self.pixmap.stroke_path(
                &path,
                &Self::solid_paint(color),
                &stroke,
                self.transform(),
                None,
            );
        }
    }

    pub fn measure_text(&self, text: &str, size: f32, weight: FontWeight) -> (f32, f32) {
        let font = FontSet::global().get(weight);
        let scaled = font.as_scaled(PxScale::from(size));
        let mut width = 0.0f32;
        let mut prev: Option<GlyphId> = None;
        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                width += scaled.kern(p, id);
            }
            width += scaled.h_advance(id);
            prev = Some(id);
        }
        let height = (scaled.ascent() - scaled.descent()).ceil();
        (width, height)
    }

    pub fn wrap_text(
        &self,
        text: &str,
        size: f32,
        weight: FontWeight,
        max_width: f32,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut current = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if current.is_empty() {
                    word.to_string()
                } else {
                    format!("{current} {word}")
                };
                let (w, _) = self.measure_text(&candidate, size, weight);
                if w > max_width && !current.is_empty() {
                    lines.push(current);
                    current = word.to_string();
                } else {
                    current = candidate;
                }
            }
            if !current.is_empty() || lines.is_empty() {
                lines.push(current);
            }
        }
        lines
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        let font = FontSet::global().get(weight);
        let px_scale = PxScale::from(size * self.scale);
        let scaled = font.as_scaled(px_scale);
        let baseline_y = y * self.scale + scaled.ascent();
        let mut caret_x = x * self.scale;
        let mut prev: Option<GlyphId> = None;

        let pix_w = self.pixmap.width() as i32;
        let pix_h = self.pixmap.height() as i32;
        let pixels = self.pixmap.pixels_mut();

        let src_r = color.red() * 255.0;
        let src_g = color.green() * 255.0;
        let src_b = color.blue() * 255.0;
        let src_a = color.alpha();

        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                caret_x += scaled.kern(p, id);
            }
            let glyph = id.with_scale_and_position(px_scale, ab_glyph::point(caret_x, baseline_y));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if px < 0 || py < 0 || px >= pix_w || py >= pix_h {
                        return;
                    }
                    let a = (cov * src_a).clamp(0.0, 1.0);
                    if a <= 0.001 {
                        return;
                    }
                    let idx = (py as usize) * (pix_w as usize) + (px as usize);
                    let dst = pixels[idx];
                    let inv_a = 1.0 - a;
                    let out_r = (src_r * a + f32::from(dst.red()) * inv_a).round().min(255.0) as u8;
                    let out_g = (src_g * a + f32::from(dst.green()) * inv_a).round().min(255.0) as u8;
                    let out_b = (src_b * a + f32::from(dst.blue()) * inv_a).round().min(255.0) as u8;
                    let out_a = (a * 255.0 + f32::from(dst.alpha()) * inv_a).round().min(255.0) as u8;
                    pixels[idx] =
                        PremultipliedColorU8::from_rgba(out_r, out_g, out_b, out_a).unwrap_or(dst);
                });
            }
            caret_x += scaled.h_advance(id);
            prev = Some(id);
        }
    }

    pub fn draw_text_truncated(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        size: f32,
        weight: FontWeight,
        color: Color,
    ) {
        let (w, _) = self.measure_text(text, size, weight);
        if w <= max_width {
            self.draw_text(text, x, y, size, weight, color);
            return;
        }
        let ellipsis = "…";
        let mut truncated = String::new();
        for ch in text.chars() {
            let candidate = format!("{truncated}{ch}{ellipsis}");
            let (cw, _) = self.measure_text(&candidate, size, weight);
            if cw > max_width && !truncated.is_empty() {
                break;
            }
            truncated.push(ch);
        }
        truncated.push('…');
        self.draw_text(&truncated, x, y, size, weight, color);
    }

    /// Converts premultiplied RGBA pixels into BGRA bytes (for Win32 GDI / `SetDIBitsToDevice` / `CreateIconIndirect`).
    pub fn to_bgra_bytes(&self) -> Vec<u8> {
        let pixels = self.pixmap.pixels();
        let mut out = Vec::with_capacity(pixels.len() * 4);
        for p in pixels {
            out.push(p.blue());
            out.push(p.green());
            out.push(p.red());
            out.push(p.alpha());
        }
        out
    }

    pub fn save_png(&self, path: &FsPath) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
        }
        let file = File::create(path)
            .map_err(|e| format!("failed to create {}: {e}", path.display()))?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.pixmap.width(), self.pixmap.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut png_writer = encoder
            .write_header()
            .map_err(|e| format!("failed to write PNG header: {e}"))?;

        // tiny-skia stores premultiplied RGBA; un-premultiply for standard PNG RGBA
        let pixels = self.pixmap.pixels();
        let mut rgba = Vec::with_capacity(pixels.len() * 4);
        for p in pixels {
            let a = p.alpha();
            if a == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                rgba.extend_from_slice(&[p.red(), p.green(), p.blue(), 255]);
            } else {
                let af = f32::from(a) / 255.0;
                let r = (f32::from(p.red()) / af).round().min(255.0) as u8;
                let g = (f32::from(p.green()) / af).round().min(255.0) as u8;
                let b = (f32::from(p.blue()) / af).round().min(255.0) as u8;
                rgba.extend_from_slice(&[r, g, b, a]);
            }
        }
        png_writer
            .write_image_data(&rgba)
            .map_err(|e| format!("failed to write PNG data: {e}"))?;
        Ok(())
    }
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    if r <= 0.01 {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
        pb.line_to(x + w, y + h);
        pb.line_to(x, y + h);
        pb.close();
        return pb.finish();
    }
    // Kappa approximation for 90-degree circular arc
    let k = r * 0.552_284_8;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}
