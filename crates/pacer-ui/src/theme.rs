use pacer_core::presenter::SemanticColor;
use tiny_skia::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone)]
pub struct ThemePalette {
    pub mode: ThemeMode,
    pub window_bg: Color,
    pub window_border: Color,
    pub chart_fill: Color,
    pub chart_box_fill: Color,
    pub chart_box_border: Color,
    pub accent: Color,
    pub ok: Color,
    pub amber: Color,
    pub red: Color,
    pub unknown: Color,
    pub label_primary: Color,
    pub label_secondary: Color,
    pub label_tertiary: Color,
    pub banner_success: Color,
    pub banner_error: Color,
    pub separator: Color,
    pub hover_bg: Color,
    pub hover_text: Color,
    pub dot_border: Color,
    pub pill_surface: Color,
    pub tag_bg: Color,
    pub grid_line: Color,
    pub zero_grid_line: Color,
    pub day_divider: Color,
    pub diagonal_line: Color,
}

#[inline]
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba(
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        a.clamp(0.0, 1.0),
    )
    .expect("valid RGBA color")
}

#[inline]
pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    rgba(r, g, b, 1.0)
}

#[inline]
pub fn with_alpha(c: Color, alpha: f32) -> Color {
    Color::from_rgba(c.red(), c.green(), c.blue(), alpha.clamp(0.0, 1.0))
        .expect("valid color with alpha")
}

impl ThemePalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                mode,
                window_bg: rgb(0x29, 0x29, 0x2B),
                window_border: rgba(255, 255, 255, 0.14),
                chart_fill: rgb(0x1E, 0x1E, 0x21),
                chart_box_fill: rgba(255, 255, 255, 0.045),
                chart_box_border: rgba(255, 255, 255, 0.085),
                accent: rgb(0x0A, 0x84, 0xFF),
                ok: rgb(0x30, 0xD1, 0x58),
                amber: rgb(0xFF, 0x9F, 0x0A),
                red: rgb(0xFF, 0x45, 0x3A),
                unknown: rgb(0x8E, 0x8E, 0x93),
                label_primary: rgba(255, 255, 255, 0.92),
                label_secondary: rgb(0xAE, 0xAE, 0xB2),
                label_tertiary: rgba(255, 255, 255, 0.45),
                banner_success: rgb(0x30, 0xD1, 0x58),
                banner_error: rgb(0xFF, 0x45, 0x3A),
                separator: rgba(255, 255, 255, 0.10),
                hover_bg: rgba(0x0A, 0x84, 0xFF, 0.85),
                hover_text: rgb(255, 255, 255),
                dot_border: rgba(255, 255, 255, 0.92),
                pill_surface: rgba(0x32, 0x32, 0x32, 0.86),
                tag_bg: rgba(255, 255, 255, 0.08),
                grid_line: rgba(255, 255, 255, 0.08),
                zero_grid_line: rgba(255, 255, 255, 0.13),
                day_divider: rgba(255, 255, 255, 0.06),
                diagonal_line: rgba(255, 255, 255, 0.34),
            },
            ThemeMode::Light => Self {
                mode,
                window_bg: rgb(0xF6, 0xF6, 0xF6),
                window_border: rgba(0, 0, 0, 0.14),
                chart_fill: rgb(0xFF, 0xFF, 0xFF),
                chart_box_fill: rgba(0, 0, 0, 0.045),
                chart_box_border: rgba(0, 0, 0, 0.085),
                accent: rgb(0x00, 0x7A, 0xFF),
                ok: rgb(0x28, 0xCD, 0x41),
                amber: rgb(0xFF, 0x95, 0x00),
                red: rgb(0xFF, 0x3B, 0x30),
                unknown: rgb(0x8E, 0x8E, 0x93),
                label_primary: rgba(0, 0, 0, 0.88),
                label_secondary: rgb(0x6E, 0x6E, 0x73),
                label_tertiary: rgba(0, 0, 0, 0.45),
                banner_success: rgb(0x1F, 0x9D, 0x3A),
                banner_error: rgb(0xD7, 0x28, 0x20),
                separator: rgba(0, 0, 0, 0.10),
                hover_bg: rgba(0x00, 0x7A, 0xFF, 0.90),
                hover_text: rgb(255, 255, 255),
                dot_border: rgb(255, 255, 255),
                pill_surface: rgba(0xED, 0xED, 0xED, 0.86),
                tag_bg: rgba(0, 0, 0, 0.055),
                grid_line: rgba(0, 0, 0, 0.06),
                zero_grid_line: rgba(0, 0, 0, 0.12),
                day_divider: rgba(0, 0, 0, 0.055),
                diagonal_line: rgba(0, 0, 0, 0.28),
            },
        }
    }

    pub fn color_for(&self, semantic: SemanticColor) -> Color {
        match semantic {
            SemanticColor::Accent => self.accent,
            SemanticColor::Ok => self.ok,
            SemanticColor::Amber => self.amber,
            SemanticColor::Red => self.red,
            SemanticColor::Unknown => self.unknown,
            SemanticColor::LabelPrimary => self.label_primary,
            SemanticColor::LabelSecondary => self.label_secondary,
            SemanticColor::BannerSuccess => self.banner_success,
            SemanticColor::BannerError => self.banner_error,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.mode == ThemeMode::Dark
    }
}
