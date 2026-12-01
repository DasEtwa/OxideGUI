//! Theming, color palettes, light/dark modes, interface scaling, and per-widget style overrides.

use crate::color::Color;
use crate::font::FontStyle;

/// High-level theme polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Complete visual theme driving colors, radii, typography scaling, and shadows across all widgets.
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub mode: ThemeMode,
    pub background: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub surface_elevated: Color,
    pub surface_hover: Color,
    pub surface_pressed: Color,
    pub panel_bg: Color,
    pub input_bg: Color,
    pub border: Color,
    pub border_strong: Color,
    pub border_focused: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_disabled: Color,
    pub text_on_accent: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub selection_bg: Color,
    pub titlebar_active: Color,
    pub titlebar_inactive: Color,
    pub titlebar_text: Color,
    pub taskbar_bg: Color,
    pub scrollbar_track: Color,
    pub scrollbar_thumb: Color,
    pub scrollbar_thumb_hover: Color,
    pub tooltip_bg: Color,
    pub tooltip_text: Color,
    pub shadow_color: Color,
    pub backdrop_dim: Color,
    pub border_radius: f32,
    pub font_scale: f32,
    pub enable_shadows: bool,
    pub spacing: i32,
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    /// Modern slate dark theme.
    pub fn dark() -> Self {
        let accent = Color::from_hex(0x0EA5E9);
        Self {
            mode: ThemeMode::Dark,
            background: Color::from_hex(0x0F172A),
            surface: Color::from_hex(0x1E293B),
            surface_alt: Color::from_hex(0x172033),
            surface_elevated: Color::from_hex(0x273549),
            surface_hover: Color::from_hex(0x334155),
            surface_pressed: Color::from_hex(0x1B2638),
            panel_bg: Color::from_hex(0x192334),
            input_bg: Color::from_hex(0x0F172A),
            border: Color::from_hex(0x334155),
            border_strong: Color::from_hex(0x475569),
            border_focused: accent,
            text_primary: Color::from_hex(0xF1F5F9),
            text_secondary: Color::from_hex(0x94A3B8),
            text_disabled: Color::from_hex(0x64748B),
            text_on_accent: accent.contrast_text(),
            accent,
            accent_hover: accent.lighten(0.14),
            accent_pressed: accent.darken(0.15),
            success: Color::from_hex(0x22C55E),
            warning: Color::from_hex(0xF59E0B),
            danger: Color::from_hex(0xEF4444),
            selection_bg: accent.with_alpha(95),
            titlebar_active: Color::from_hex(0x1E293B),
            titlebar_inactive: Color::from_hex(0x141C2B),
            titlebar_text: Color::from_hex(0xF8FAFC),
            taskbar_bg: Color::from_hex_rgba(0x0B1120E8),
            scrollbar_track: Color::from_hex(0x111A2B),
            scrollbar_thumb: Color::from_hex(0x475569),
            scrollbar_thumb_hover: Color::from_hex(0x64748B),
            tooltip_bg: Color::from_hex(0x0B1120),
            tooltip_text: Color::from_hex(0xF8FAFC),
            shadow_color: Color::rgba(0, 0, 0, 120),
            backdrop_dim: Color::rgba(4, 8, 18, 155),
            border_radius: 6.0,
            font_scale: 1.0,
            enable_shadows: true,
            spacing: 8,
        }
    }

    /// Clean crisp daylight theme.
    pub fn light() -> Self {
        let accent = Color::from_hex(0x0284C7);
        Self {
            mode: ThemeMode::Light,
            background: Color::from_hex(0xE2E8F0),
            surface: Color::from_hex(0xFFFFFF),
            surface_alt: Color::from_hex(0xF1F5F9),
            surface_elevated: Color::from_hex(0xF8FAFC),
            surface_hover: Color::from_hex(0xE2E8F0),
            surface_pressed: Color::from_hex(0xCBD5E1),
            panel_bg: Color::from_hex(0xF8FAFC),
            input_bg: Color::from_hex(0xFFFFFF),
            border: Color::from_hex(0xCBD5E1),
            border_strong: Color::from_hex(0x94A3B8),
            border_focused: accent,
            text_primary: Color::from_hex(0x0F172A),
            text_secondary: Color::from_hex(0x475569),
            text_disabled: Color::from_hex(0x94A3B8),
            text_on_accent: accent.contrast_text(),
            accent,
            accent_hover: accent.lighten(0.12),
            accent_pressed: accent.darken(0.15),
            success: Color::from_hex(0x16A34A),
            warning: Color::from_hex(0xD97706),
            danger: Color::from_hex(0xDC2626),
            selection_bg: accent.with_alpha(80),
            titlebar_active: Color::from_hex(0xF1F5F9),
            titlebar_inactive: Color::from_hex(0xE2E8F0),
            titlebar_text: Color::from_hex(0x0F172A),
            taskbar_bg: Color::from_hex_rgba(0xF1F5F9EB),
            scrollbar_track: Color::from_hex(0xE2E8F0),
            scrollbar_thumb: Color::from_hex(0x94A3B8),
            scrollbar_thumb_hover: Color::from_hex(0x64748B),
            tooltip_bg: Color::from_hex(0x1E293B),
            tooltip_text: Color::from_hex(0xF8FAFC),
            shadow_color: Color::rgba(15, 23, 42, 65),
            backdrop_dim: Color::rgba(15, 23, 42, 110),
            border_radius: 6.0,
            font_scale: 1.0,
            enable_shadows: true,
            spacing: 8,
        }
    }

    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    /// Returns a copy with an updated accent color and coherent derived hover/pressed/focus colors.
    pub fn with_accent(mut self, accent: Color) -> Self {
        self.set_accent(accent);
        self
    }

    pub fn set_accent(&mut self, accent: Color) {
        self.accent = accent;
        self.accent_hover = accent.lighten(0.14);
        self.accent_pressed = accent.darken(0.16);
        self.border_focused = accent;
        self.text_on_accent = accent.contrast_text();
        self.selection_bg = accent.with_alpha(if self.mode == ThemeMode::Dark { 95 } else { 75 });
    }

    /// Returns a copy with interface font scaling adjusted (`0.75..=1.75`).
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.font_scale = scale.clamp(0.75, 1.75);
        self
    }

    pub fn with_shadows(mut self, enabled: bool) -> Self {
        self.enable_shadows = enabled;
        self
    }

    #[inline]
    pub fn font_regular(&self) -> FontStyle {
        FontStyle::regular().with_scale(self.font_scale)
    }

    #[inline]
    pub fn font_bold(&self) -> FontStyle {
        FontStyle::bold().with_scale(self.font_scale)
    }

    #[inline]
    pub fn font_mono(&self) -> FontStyle {
        FontStyle::mono().with_scale(self.font_scale)
    }

    #[inline]
    pub fn font_small(&self) -> FontStyle {
        FontStyle::regular().with_scale((self.font_scale * 0.85).max(0.7))
    }

    #[inline]
    pub fn font_heading(&self) -> FontStyle {
        FontStyle::bold().with_scale(self.font_scale * 1.15)
    }

    #[inline]
    pub fn scaled(&self, px: i32) -> i32 {
        ((px as f32) * self.font_scale).round() as i32
    }

    #[inline]
    pub fn scaled_u32(&self, px: u32) -> u32 {
        ((px as f32) * self.font_scale).round().max(1.0) as u32
    }
}

/// Optional per-widget styling overrides.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WidgetStyle {
    pub background: Option<Color>,
    pub background_hover: Option<Color>,
    pub background_pressed: Option<Color>,
    pub border: Option<Color>,
    pub text_color: Option<Color>,
    pub border_radius: Option<f32>,
    pub font_scale: Option<f32>,
}

impl WidgetStyle {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }

    pub fn background_hover(mut self, color: Color) -> Self {
        self.background_hover = Some(color);
        self
    }

    pub fn background_pressed(mut self, color: Color) -> Self {
        self.background_pressed = Some(color);
        self
    }

    pub fn border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }

    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }

    pub fn border_radius(mut self, radius: f32) -> Self {
        self.border_radius = Some(radius);
        self
    }

    pub fn font_scale(mut self, scale: f32) -> Self {
        self.font_scale = Some(scale);
        self
    }
}
