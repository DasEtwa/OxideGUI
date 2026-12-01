//! Color representations, Porter-Duff alpha compositing, and multi-stop gradients.

use crate::math::{PointF, Rect};

/// An 8-bit-per-channel RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const RED: Self = Self::rgb(239, 68, 68);
    pub const GREEN: Self = Self::rgb(34, 197, 94);
    pub const BLUE: Self = Self::rgb(59, 130, 246);
    pub const CYAN: Self = Self::rgb(6, 182, 212);
    pub const YELLOW: Self = Self::rgb(234, 179, 8);
    pub const ORANGE: Self = Self::rgb(249, 115, 22);
    pub const PURPLE: Self = Self::rgb(168, 85, 247);
    pub const MAGENTA: Self = Self::rgb(236, 72, 153);
    pub const GRAY: Self = Self::rgb(128, 128, 128);

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Creates an opaque color from a `0xRRGGBB` hex literal.
    #[inline]
    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 255,
        }
    }

    /// Creates a color from a `0xRRGGBBAA` hex literal.
    #[inline]
    pub const fn from_hex_rgba(hex: u32) -> Self {
        Self {
            r: ((hex >> 24) & 0xFF) as u8,
            g: ((hex >> 16) & 0xFF) as u8,
            b: ((hex >> 8) & 0xFF) as u8,
            a: (hex & 0xFF) as u8,
        }
    }

    /// Packs into `0xAARRGGBB` layout (matches Windows 32-bit `BI_RGB` little-endian memory `[B, G, R, A]`).
    #[inline]
    pub const fn to_argb_u32(self) -> u32 {
        ((self.a as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Unpacks from `0xAARRGGBB` layout.
    #[inline]
    pub const fn from_argb_u32(v: u32) -> Self {
        Self {
            a: ((v >> 24) & 0xFF) as u8,
            r: ((v >> 16) & 0xFF) as u8,
            g: ((v >> 8) & 0xFF) as u8,
            b: (v & 0xFF) as u8,
        }
    }

    #[inline]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    #[inline]
    pub fn mul_alpha(self, factor: f32) -> Self {
        let clamped = factor.clamp(0.0, 1.0);
        let a = ((self.a as f32) * clamped + 0.5).floor().clamp(0.0, 255.0) as u8;
        Self { a, ..self }
    }

    /// Porter-Duff source-over compositing: blends `self` (source) over `dst` (destination).
    #[inline]
    pub const fn blend_over(self, dst: Color) -> Color {
        if self.a == 255 {
            return self;
        }
        if self.a == 0 {
            return dst;
        }
        let sa = self.a as u32;
        let inv_sa = 255 - sa;
        if dst.a == 255 {
            let r = (self.r as u32 * sa + dst.r as u32 * inv_sa + 127) / 255;
            let g = (self.g as u32 * sa + dst.g as u32 * inv_sa + 127) / 255;
            let b = (self.b as u32 * sa + dst.b as u32 * inv_sa + 127) / 255;
            return Color {
                r: r as u8,
                g: g as u8,
                b: b as u8,
                a: 255,
            };
        }
        if dst.a == 0 {
            return self;
        }
        // Full straight-alpha Porter-Duff over:
        // out_a = sa + da * (1 - sa)
        // out_c = (sc * sa + dc * da * (1 - sa)) / out_a
        let da = dst.a as u32;
        let da_scaled = da * inv_sa; // scaled by 255*255
        let out_a_255 = sa * 255 + da_scaled; // in [1, 65025]
        let out_a = (out_a_255 + 127) / 255;
        if out_a_255 == 0 {
            return Color::TRANSPARENT;
        }
        let r = (self.r as u32 * sa * 255 + dst.r as u32 * da_scaled + out_a_255 / 2) / out_a_255;
        let g = (self.g as u32 * sa * 255 + dst.g as u32 * da_scaled + out_a_255 / 2) / out_a_255;
        let b = (self.b as u32 * sa * 255 + dst.b as u32 * da_scaled + out_a_255 / 2) / out_a_255;
        Color {
            r: if r > 255 { 255 } else { r as u8 },
            g: if g > 255 { 255 } else { g as u8 },
            b: if b > 255 { 255 } else { b as u8 },
            a: if out_a > 255 { 255 } else { out_a as u8 },
        }
    }

    /// Fast inline blend of packed `0xAARRGGBB` source over packed `0xAARRGGBB` destination.
    #[inline]
    pub const fn blend_over_argb(src: Color, dst_argb: u32) -> u32 {
        if src.a == 255 {
            return src.to_argb_u32();
        }
        if src.a == 0 {
            return dst_argb;
        }
        src.blend_over(Color::from_argb_u32(dst_argb)).to_argb_u32()
    }

    /// Linearly interpolates between `self` and `other` by `t` in `[0.0, 1.0]`.
    #[inline]
    pub fn lerp(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Color {
            r: (self.r as f32 * inv + other.r as f32 * t + 0.5) as u8,
            g: (self.g as f32 * inv + other.g as f32 * t + 0.5) as u8,
            b: (self.b as f32 * inv + other.b as f32 * t + 0.5) as u8,
            a: (self.a as f32 * inv + other.a as f32 * t + 0.5) as u8,
        }
    }

    /// Lightens the RGB channels toward white by `amount` in `[0.0, 1.0]`.
    #[inline]
    pub fn lighten(self, amount: f32) -> Color {
        self.lerp(Color::rgba(255, 255, 255, self.a), amount)
    }

    /// Darkens the RGB channels toward black by `amount` in `[0.0, 1.0]`.
    #[inline]
    pub fn darken(self, amount: f32) -> Color {
        self.lerp(Color::rgba(0, 0, 0, self.a), amount)
    }

    /// Returns black or white depending on relative perceptual luminance.
    #[inline]
    pub fn contrast_text(self) -> Color {
        let lum = 0.299 * (self.r as f32) + 0.587 * (self.g as f32) + 0.114 * (self.b as f32);
        if lum > 148.0 {
            Color::rgb(18, 22, 28)
        } else {
            Color::rgb(248, 250, 252)
        }
    }

    /// Constructs an RGBA color from HSV (`h` in degrees `0..360`, `s` and `v` in `0..=1`).
    pub fn from_hsv(h: f32, s: f32, v: f32, a: u8) -> Color {
        let h = ((h % 360.0) + 360.0) % 360.0;
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
        let m = v - c;
        let (r1, g1, b1) = if h < 60.0 {
            (c, x, 0.0)
        } else if h < 120.0 {
            (x, c, 0.0)
        } else if h < 180.0 {
            (0.0, c, x)
        } else if h < 240.0 {
            (0.0, x, c)
        } else if h < 300.0 {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };
        Color::rgba(
            ((r1 + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
            ((g1 + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
            ((b1 + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
            a,
        )
    }
}

/// A position/color stop along a gradient (`offset` in `0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Color,
}

impl GradientStop {
    #[inline]
    pub const fn new(offset: f32, color: Color) -> Self {
        Self { offset, color }
    }
}

fn sample_stops(stops: &[GradientStop], t: f32) -> Color {
    if stops.is_empty() {
        return Color::TRANSPARENT;
    }
    if stops.len() == 1 {
        return stops[0].color;
    }
    let t = t.clamp(0.0, 1.0);
    if t <= stops[0].offset {
        return stops[0].color;
    }
    for pair in stops.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if t <= b.offset {
            let span = b.offset - a.offset;
            if span <= f32::EPSILON {
                return b.color;
            }
            return a.color.lerp(b.color, (t - a.offset) / span);
        }
    }
    stops[stops.len() - 1].color
}

/// A linear color gradient defined in normalized bounding-box coordinates (`0.0..=1.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct LinearGradient {
    pub start: PointF,
    pub end: PointF,
    pub stops: Vec<GradientStop>,
}

impl LinearGradient {
    pub fn new(start: PointF, end: PointF, mut stops: Vec<GradientStop>) -> Self {
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        Self { start, end, stops }
    }

    pub fn horizontal(left: Color, right: Color) -> Self {
        Self {
            start: PointF::new(0.0, 0.5),
            end: PointF::new(1.0, 0.5),
            stops: vec![GradientStop::new(0.0, left), GradientStop::new(1.0, right)],
        }
    }

    pub fn vertical(top: Color, bottom: Color) -> Self {
        Self {
            start: PointF::new(0.5, 0.0),
            end: PointF::new(0.5, 1.0),
            stops: vec![GradientStop::new(0.0, top), GradientStop::new(1.0, bottom)],
        }
    }

    pub fn diagonal(top_left: Color, bottom_right: Color) -> Self {
        Self {
            start: PointF::new(0.0, 0.0),
            end: PointF::new(1.0, 1.0),
            stops: vec![
                GradientStop::new(0.0, top_left),
                GradientStop::new(1.0, bottom_right),
            ],
        }
    }

    /// Evaluates the gradient at a pixel coordinate `(px, py)` relative to `bounds`.
    pub fn sample_at(&self, bounds: Rect, px: f32, py: f32) -> Color {
        let w = (bounds.width.max(1)) as f32;
        let h = (bounds.height.max(1)) as f32;
        let u = (px - bounds.x as f32) / w;
        let v = (py - bounds.y as f32) / h;
        let dx = self.end.x - self.start.x;
        let dy = self.end.y - self.start.y;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq <= f32::EPSILON {
            0.0
        } else {
            ((u - self.start.x) * dx + (v - self.start.y) * dy) / len_sq
        };
        sample_stops(&self.stops, t)
    }
}

/// A radial color gradient defined in normalized bounding-box coordinates (`0.0..=1.0`).
#[derive(Debug, Clone, PartialEq)]
pub struct RadialGradient {
    pub center: PointF,
    pub radius: f32,
    pub stops: Vec<GradientStop>,
}

impl RadialGradient {
    pub fn new(center: PointF, radius: f32, mut stops: Vec<GradientStop>) -> Self {
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        Self {
            center,
            radius: radius.max(0.0001),
            stops,
        }
    }

    pub fn centered(inner: Color, outer: Color) -> Self {
        Self {
            center: PointF::new(0.5, 0.5),
            radius: 0.5,
            stops: vec![GradientStop::new(0.0, inner), GradientStop::new(1.0, outer)],
        }
    }

    pub fn sample_at(&self, bounds: Rect, px: f32, py: f32) -> Color {
        let w = (bounds.width.max(1)) as f32;
        let h = (bounds.height.max(1)) as f32;
        let u = (px - bounds.x as f32) / w;
        let v = (py - bounds.y as f32) / h;
        let dx = u - self.center.x;
        let dy = v - self.center.y;
        let dist = (dx * dx + dy * dy).sqrt();
        sample_stops(&self.stops, dist / self.radius)
    }
}

/// Fill style for geometric primitives.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    Solid(Color),
    Linear(LinearGradient),
    Radial(RadialGradient),
}

impl Fill {
    #[inline]
    pub fn sample_at(&self, bounds: Rect, px: f32, py: f32) -> Color {
        match self {
            Fill::Solid(c) => *c,
            Fill::Linear(g) => g.sample_at(bounds, px, py),
            Fill::Radial(g) => g.sample_at(bounds, px, py),
        }
    }
}

impl From<Color> for Fill {
    #[inline]
    fn from(c: Color) -> Self {
        Fill::Solid(c)
    }
}

impl From<LinearGradient> for Fill {
    #[inline]
    fn from(g: LinearGradient) -> Self {
        Fill::Linear(g)
    }
}

impl From<RadialGradient> for Fill {
    #[inline]
    fn from(g: RadialGradient) -> Self {
        Fill::Radial(g)
    }
}
