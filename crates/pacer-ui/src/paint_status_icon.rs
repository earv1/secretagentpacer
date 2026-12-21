use pacer_core::presenter::{StatusBarSpec, StatusBarVisual};
use tiny_skia::{Color, Pixmap};

use crate::canvas::{Canvas, FontWeight};
use crate::theme::{with_alpha, ThemeMode, ThemePalette};

pub const STATUS_ICON_SIZE: u32 = 32;

/// Renders a `StatusBarSpec` into a crisp 32x32 RGBA `Pixmap` suitable for tray icons.
pub fn paint_status_icon(spec: &StatusBarSpec, mode: ThemeMode) -> Pixmap {
    let theme = ThemePalette::for_mode(mode);
    let mut canvas = Canvas::new_exact_pixels(STATUS_ICON_SIZE, STATUS_ICON_SIZE, 1.0)
        .expect("32x32 pixmap allocation");

    match &spec.visual {
        StatusBarVisual::SetupPill { label, color, .. } => {
            let pill_color = theme.color_for(*color);
            canvas.fill_rounded_rect(2.0, 5.0, 28.0, 22.0, 8.0, pill_color);
            let glyph = label
                .chars()
                .next()
                .map(|c| c.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| "S".to_string());
            let (gw, gh) = canvas.measure_text(&glyph, 16.0, FontWeight::Bold);
            let white = Color::from_rgba8(255, 255, 255, 255);
            canvas.draw_text(
                &glyph,
                16.0 - gw * 0.5,
                16.0 - gh * 0.5,
                16.0,
                FontWeight::Bold,
                white,
            );
        }
        StatusBarVisual::EmptyOutline { .. } => {
            let outline = with_alpha(theme.label_primary, 0.45);
            canvas.stroke_rounded_rect(10.0, 3.0, 12.0, 26.0, 3.0, 2.0, outline);
        }
        StatusBarVisual::Bars { bars, .. } => {
            let count = bars.len().min(4);
            if count == 0 {
                let outline = with_alpha(theme.label_primary, 0.45);
                canvas.stroke_rounded_rect(10.0, 3.0, 12.0, 26.0, 3.0, 2.0, outline);
            } else {
                let max_h = 26.0f32;
                let y0 = 3.0f32;
                let gap = if count >= 4 { 2.0 } else { 3.0 };
                let avail_w = 28.0f32;
                let bar_w = ((avail_w - (count as f32 - 1.0) * gap) / count as f32)
                    .floor()
                    .clamp(5.0, 12.0);
                let total_w = count as f32 * bar_w + (count as f32 - 1.0) * gap;
                let mut x = (32.0 - total_w) * 0.5;

                for bar in bars.iter().take(count) {
                    let color = theme.color_for(bar.color);
                    let track_color = with_alpha(color, 0.22);
                    let border_color = with_alpha(color, 0.55);
                    canvas.fill_rounded_rect(x, y0, bar_w, max_h, 2.0, track_color);
                    canvas.stroke_rounded_rect(x, y0, bar_w, max_h, 2.0, 1.0, border_color);

                    let frac = bar.fill.unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                    let fill_h = (max_h * frac).max(4.0);
                    let fill_y = y0 + (max_h - fill_h);
                    canvas.fill_rounded_rect(x, fill_y, bar_w, fill_h, 2.0, color);

                    x += bar_w + gap;
                }
            }
        }
    }

    canvas.into_pixmap()
}

/// Converts a `StatusBarSpec` into a 32x32 BGRA byte buffer (4096 bytes) for Win32 `CreateIconIndirect`.
pub fn paint_status_icon_bgra(spec: &StatusBarSpec, mode: ThemeMode) -> Vec<u8> {
    let pixmap = paint_status_icon(spec, mode);
    let pixels = pixmap.pixels();
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        out.push(p.blue());
        out.push(p.green());
        out.push(p.red());
        out.push(p.alpha());
    }
    out
}
