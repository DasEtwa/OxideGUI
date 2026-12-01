//! Built-in dependency-free 8x16 bitmap font engine with proportional & monospace metrics,
//! smooth fractional scaling, bold synthesis, and text layout helpers.
//!
//! Font provenance: the 95 ASCII and 10 supplemental 8x16 glyphs were emitted
//! inline during AI-assisted project development with a VGA-inspired aesthetic.
//! The original development transcript records no imported font table, external
//! font asset, or system-font rasterization. Similarity to existing glyphs has
//! not been independently ruled out. This is a temporary experimental font.

use crate::color::Color;
use crate::framebuffer::Framebuffer;
use crate::math::{Point, Rect, Size};

/// Base unscaled glyph cell width in pixels.
pub const GLYPH_WIDTH: u32 = 8;
/// Base unscaled glyph cell height in pixels.
pub const GLYPH_HEIGHT: u32 = 16;

/// Text rendering configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontStyle {
    /// Visual scale multiplier (e.g. `1.0` = 16px height, `1.25` = 20px, `1.5` = 24px).
    pub scale: f32,
    /// Synthesizes bold weight via a 1px horizontal stroke expansion.
    pub bold: bool,
    /// Uses fixed 8px advance per character instead of proportional spacing.
    pub monospace: bool,
}

impl Default for FontStyle {
    fn default() -> Self {
        Self::regular()
    }
}

impl FontStyle {
    pub const fn regular() -> Self {
        Self {
            scale: 1.0,
            bold: false,
            monospace: false,
        }
    }

    pub const fn bold() -> Self {
        Self {
            scale: 1.0,
            bold: true,
            monospace: false,
        }
    }

    pub const fn mono() -> Self {
        Self {
            scale: 1.0,
            bold: false,
            monospace: true,
        }
    }

    pub const fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub const fn with_bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    pub const fn with_monospace(mut self, monospace: bool) -> Self {
        self.monospace = monospace;
        self
    }

    #[inline]
    pub fn clamped_scale(self) -> f32 {
        self.scale.clamp(0.5, 6.0)
    }

    /// Returns the vertical line height in pixels for this style.
    #[inline]
    pub fn line_height(self) -> u32 {
        ((GLYPH_HEIGHT as f32) * self.clamped_scale())
            .round()
            .max(8.0) as u32
    }
}

/// Horizontal text alignment inside a bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical text alignment inside a bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalAlign {
    Top,
    #[default]
    Center,
    Bottom,
}

/// Glyph bitmap (16 rows, MSB = leftmost pixel x=0, bit 0 = x=7).
type GlyphBitmap = [u8; 16];

/// Clean, readable 8x16 bitmap glyphs for printable ASCII `0x20..=0x7E`.
/// Cap-height spans rows 2..=11, x-height spans rows 5..=11, baseline at row 11, descenders rows 12..=14.
const ASCII_FONT: [GlyphBitmap; 95] = [
    // 0x20 ' '
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    // 0x21 '!'
    [
        0, 0, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0, 0, 0, 0,
    ],
    // 0x22 '"'
    [0, 0, 0x66, 0x66, 0x66, 0x24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    // 0x23 '#'
    [
        0, 0, 0x24, 0x24, 0x7E, 0x24, 0x24, 0x24, 0x7E, 0x24, 0x24, 0, 0, 0, 0, 0,
    ],
    // 0x24 '$'
    [
        0, 0x18, 0x3C, 0x66, 0x60, 0x3C, 0x06, 0x06, 0x66, 0x3C, 0x18, 0x18, 0, 0, 0, 0,
    ],
    // 0x25 '%'
    [
        0, 0, 0x62, 0x64, 0x08, 0x10, 0x20, 0x26, 0x46, 0, 0, 0, 0, 0, 0, 0,
    ],
    // 0x26 '&'
    [
        0, 0, 0x38, 0x44, 0x44, 0x38, 0x52, 0x4C, 0x44, 0x4C, 0x3A, 0, 0, 0, 0, 0,
    ],
    // 0x27 '\''
    [0, 0, 0x18, 0x18, 0x18, 0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    // 0x28 '('
    [
        0, 0, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x30, 0x30, 0x18, 0x0C, 0, 0, 0, 0, 0,
    ],
    // 0x29 ')'
    [
        0, 0, 0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0, 0, 0, 0, 0,
    ],
    // 0x2A '*'
    [
        0, 0, 0, 0x10, 0x54, 0x38, 0x7C, 0x38, 0x54, 0x10, 0, 0, 0, 0, 0, 0,
    ],
    // 0x2B '+'
    [
        0, 0, 0, 0, 0x18, 0x18, 0x7E, 0x7E, 0x18, 0x18, 0, 0, 0, 0, 0, 0,
    ],
    // 0x2C ','
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0x18, 0x18, 0x18, 0x30, 0, 0, 0],
    // 0x2D '-'
    [0, 0, 0, 0, 0, 0, 0x7E, 0x7E, 0, 0, 0, 0, 0, 0, 0, 0],
    // 0x2E '.'
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x18, 0x18, 0, 0, 0, 0],
    // 0x2F '/'
    [
        0, 0, 0x02, 0x04, 0x04, 0x08, 0x10, 0x10, 0x20, 0x40, 0x40, 0x80, 0, 0, 0, 0,
    ],
    // 0x30 '0'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x6E, 0x76, 0x66, 0x66, 0x66, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x31 '1'
    [
        0, 0, 0x18, 0x38, 0x78, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7E, 0, 0, 0, 0,
    ],
    // 0x32 '2'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x60, 0x7E, 0, 0, 0, 0,
    ],
    // 0x33 '3'
    [
        0, 0, 0x3C, 0x66, 0x06, 0x06, 0x1C, 0x06, 0x06, 0x06, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x34 '4'
    [
        0, 0, 0x0C, 0x1C, 0x3C, 0x6C, 0x6C, 0xCC, 0xFE, 0x0C, 0x0C, 0x0C, 0, 0, 0, 0,
    ],
    // 0x35 '5'
    [
        0, 0, 0x7E, 0x60, 0x60, 0x60, 0x7C, 0x06, 0x06, 0x06, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x36 '6'
    [
        0, 0, 0x3C, 0x66, 0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x37 '7'
    [
        0, 0, 0x7E, 0x66, 0x06, 0x0C, 0x0C, 0x18, 0x18, 0x30, 0x30, 0x30, 0, 0, 0, 0,
    ],
    // 0x38 '8'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x66, 0x3C, 0x66, 0x66, 0x66, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x39 '9'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x3A ':'
    [0, 0, 0, 0, 0x18, 0x18, 0, 0, 0, 0x18, 0x18, 0, 0, 0, 0, 0],
    // 0x3B ';'
    [
        0, 0, 0, 0, 0x18, 0x18, 0, 0, 0, 0x18, 0x18, 0x18, 0x30, 0, 0, 0,
    ],
    // 0x3C '<'
    [
        0, 0, 0, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x30, 0x18, 0x0C, 0x06, 0, 0, 0, 0,
    ],
    // 0x3D '='
    [0, 0, 0, 0, 0, 0x7E, 0x7E, 0, 0x7E, 0x7E, 0, 0, 0, 0, 0, 0],
    // 0x3E '>'
    [
        0, 0, 0, 0x60, 0x30, 0x18, 0x0C, 0x06, 0x0C, 0x18, 0x30, 0x60, 0, 0, 0, 0,
    ],
    // 0x3F '?'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x06, 0x0C, 0x18, 0x18, 0x00, 0x18, 0x18, 0, 0, 0, 0,
    ],
    // 0x40 '@'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x6E, 0x6A, 0x6A, 0x6E, 0x60, 0x62, 0x3C, 0, 0, 0, 0,
    ],
    // 0x41 'A'
    [
        0, 0, 0x18, 0x3C, 0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x42 'B'
    [
        0, 0, 0x7C, 0x66, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x7C, 0, 0, 0, 0,
    ],
    // 0x43 'C'
    [
        0, 0, 0x3C, 0x66, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x44 'D'
    [
        0, 0, 0x78, 0x6C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x6C, 0x78, 0, 0, 0, 0,
    ],
    // 0x45 'E'
    [
        0, 0, 0x7E, 0x60, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x60, 0x60, 0x7E, 0, 0, 0, 0,
    ],
    // 0x46 'F'
    [
        0, 0, 0x7E, 0x60, 0x60, 0x60, 0x7C, 0x60, 0x60, 0x60, 0x60, 0x60, 0, 0, 0, 0,
    ],
    // 0x47 'G'
    [
        0, 0, 0x3C, 0x66, 0x60, 0x60, 0x60, 0x6E, 0x66, 0x66, 0x66, 0x3E, 0, 0, 0, 0,
    ],
    // 0x48 'H'
    [
        0, 0, 0x66, 0x66, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x49 'I'
    [
        0, 0, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0, 0, 0, 0,
    ],
    // 0x4A 'J'
    [
        0, 0, 0x1E, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x6C, 0x6C, 0x38, 0, 0, 0, 0,
    ],
    // 0x4B 'K'
    [
        0, 0, 0x66, 0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x4C 'L'
    [
        0, 0, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7E, 0, 0, 0, 0,
    ],
    // 0x4D 'M'
    [
        0, 0, 0xC6, 0xEE, 0xFE, 0xFE, 0xD6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0, 0, 0, 0,
    ],
    // 0x4E 'N'
    [
        0, 0, 0x66, 0x76, 0x7E, 0x7E, 0x6E, 0x66, 0x66, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x4F 'O'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x50 'P'
    [
        0, 0, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x60, 0, 0, 0, 0,
    ],
    // 0x51 'Q'
    [
        0, 0, 0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x6E, 0x6C, 0x36, 0x02, 0, 0, 0,
    ],
    // 0x52 'R'
    [
        0, 0, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x53 'S'
    [
        0, 0, 0x3C, 0x66, 0x60, 0x60, 0x3C, 0x06, 0x06, 0x06, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x54 'T'
    [
        0, 0, 0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0, 0, 0, 0,
    ],
    // 0x55 'U'
    [
        0, 0, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x56 'V'
    [
        0, 0, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x3C, 0x18, 0, 0, 0, 0,
    ],
    // 0x57 'W'
    [
        0, 0, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xD6, 0xFE, 0xFE, 0xEE, 0xC6, 0, 0, 0, 0,
    ],
    // 0x58 'X'
    [
        0, 0, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x3C, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x59 'Y'
    [
        0, 0, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0, 0, 0, 0,
    ],
    // 0x5A 'Z'
    [
        0, 0, 0x7E, 0x06, 0x0C, 0x0C, 0x18, 0x18, 0x30, 0x30, 0x60, 0x7E, 0, 0, 0, 0,
    ],
    // 0x5B '['
    [
        0, 0, 0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0, 0, 0, 0,
    ],
    // 0x5C '\\'
    [
        0, 0, 0x80, 0x40, 0x40, 0x20, 0x10, 0x10, 0x08, 0x04, 0x04, 0x02, 0, 0, 0, 0,
    ],
    // 0x5D ']'
    [
        0, 0, 0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0, 0, 0, 0,
    ],
    // 0x5E '^'
    [0, 0, 0x18, 0x3C, 0x66, 0x42, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    // 0x5F '_'
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0, 0, 0],
    // 0x60 '`'
    [0, 0, 0x30, 0x18, 0x0C, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    // 0x61 'a'
    [
        0, 0, 0, 0, 0, 0x3C, 0x06, 0x3E, 0x66, 0x66, 0x66, 0x3E, 0, 0, 0, 0,
    ],
    // 0x62 'b'
    [
        0, 0, 0x60, 0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x7C, 0, 0, 0, 0,
    ],
    // 0x63 'c'
    [
        0, 0, 0, 0, 0, 0x3C, 0x66, 0x60, 0x60, 0x60, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x64 'd'
    [
        0, 0, 0x06, 0x06, 0x06, 0x3E, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3E, 0, 0, 0, 0,
    ],
    // 0x65 'e'
    [
        0, 0, 0, 0, 0, 0x3C, 0x66, 0x66, 0x7E, 0x60, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x66 'f'
    [
        0, 0, 0x1C, 0x30, 0x30, 0x7C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0, 0, 0, 0,
    ],
    // 0x67 'g'
    [
        0, 0, 0, 0, 0, 0x3E, 0x66, 0x66, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x66, 0x3C, 0,
    ],
    // 0x68 'h'
    [
        0, 0, 0x60, 0x60, 0x60, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x69 'i'
    [
        0, 0, 0x18, 0x18, 0x00, 0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0, 0, 0, 0,
    ],
    // 0x6A 'j'
    [
        0, 0, 0x0C, 0x0C, 0x00, 0x1C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x6C, 0x38, 0,
    ],
    // 0x6B 'k'
    [
        0, 0, 0x60, 0x60, 0x60, 0x66, 0x6C, 0x78, 0x78, 0x6C, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x6C 'l'
    [
        0, 0, 0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0, 0, 0, 0,
    ],
    // 0x6D 'm'
    [
        0, 0, 0, 0, 0, 0xEC, 0xFE, 0xD6, 0xD6, 0xD6, 0xD6, 0xC6, 0, 0, 0, 0,
    ],
    // 0x6E 'n'
    [
        0, 0, 0, 0, 0, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x6F 'o'
    [
        0, 0, 0, 0, 0, 0x3C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x70 'p'
    [
        0, 0, 0, 0, 0, 0x7C, 0x66, 0x66, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x60, 0,
    ],
    // 0x71 'q'
    [
        0, 0, 0, 0, 0, 0x3E, 0x66, 0x66, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x06, 0x06, 0,
    ],
    // 0x72 'r'
    [
        0, 0, 0, 0, 0, 0x6E, 0x76, 0x60, 0x60, 0x60, 0x60, 0x60, 0, 0, 0, 0,
    ],
    // 0x73 's'
    [
        0, 0, 0, 0, 0, 0x3C, 0x66, 0x60, 0x3C, 0x06, 0x66, 0x3C, 0, 0, 0, 0,
    ],
    // 0x74 't'
    [
        0, 0, 0x30, 0x30, 0x30, 0x7C, 0x30, 0x30, 0x30, 0x30, 0x36, 0x1C, 0, 0, 0, 0,
    ],
    // 0x75 'u'
    [
        0, 0, 0, 0, 0, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3E, 0, 0, 0, 0,
    ],
    // 0x76 'v'
    [
        0, 0, 0, 0, 0, 0x66, 0x66, 0x66, 0x66, 0x3C, 0x3C, 0x18, 0, 0, 0, 0,
    ],
    // 0x77 'w'
    [
        0, 0, 0, 0, 0, 0xC6, 0xC6, 0xD6, 0xD6, 0xFE, 0x6C, 0x44, 0, 0, 0, 0,
    ],
    // 0x78 'x'
    [
        0, 0, 0, 0, 0, 0x66, 0x66, 0x3C, 0x18, 0x3C, 0x66, 0x66, 0, 0, 0, 0,
    ],
    // 0x79 'y'
    [
        0, 0, 0, 0, 0, 0x66, 0x66, 0x66, 0x66, 0x66, 0x3E, 0x06, 0x06, 0x66, 0x3C, 0,
    ],
    // 0x7A 'z'
    [
        0, 0, 0, 0, 0, 0x7E, 0x06, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0, 0, 0, 0,
    ],
    // 0x7B '{'
    [
        0, 0, 0x0E, 0x18, 0x18, 0x18, 0x70, 0x18, 0x18, 0x18, 0x18, 0x0E, 0, 0, 0, 0,
    ],
    // 0x7C '|'
    [
        0, 0, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0, 0, 0, 0,
    ],
    // 0x7D '}'
    [
        0, 0, 0x70, 0x18, 0x18, 0x18, 0x0E, 0x18, 0x18, 0x18, 0x18, 0x70, 0, 0, 0, 0,
    ],
    // 0x7E '~'
    [0, 0, 0, 0, 0, 0x32, 0x4C, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

const GLYPH_BULLET: GlyphBitmap = [
    0, 0, 0, 0, 0, 0x18, 0x3C, 0x3C, 0x3C, 0x18, 0, 0, 0, 0, 0, 0,
];
const GLYPH_MULT: GlyphBitmap = [
    0, 0, 0, 0, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0, 0, 0, 0, 0, 0,
];
const GLYPH_DIV: GlyphBitmap = [
    0, 0, 0, 0x18, 0x18, 0, 0x7E, 0x7E, 0, 0x18, 0x18, 0, 0, 0, 0, 0,
];
const GLYPH_CHECK: GlyphBitmap = [
    0, 0, 0, 0, 0x02, 0x06, 0x0C, 0x58, 0x70, 0x20, 0, 0, 0, 0, 0, 0,
];
const GLYPH_ELLIPSIS: GlyphBitmap = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xDB, 0xDB, 0, 0, 0, 0];
const GLYPH_UP: GlyphBitmap = [0, 0, 0, 0, 0x18, 0x3C, 0x7E, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0];
const GLYPH_DOWN: GlyphBitmap = [0, 0, 0, 0, 0, 0xFF, 0x7E, 0x3C, 0x18, 0, 0, 0, 0, 0, 0, 0];
const GLYPH_LEFT: GlyphBitmap = [
    0, 0, 0, 0x08, 0x18, 0x38, 0x78, 0x38, 0x18, 0x08, 0, 0, 0, 0, 0, 0,
];
const GLYPH_RIGHT: GlyphBitmap = [
    0, 0, 0, 0x20, 0x30, 0x38, 0x3C, 0x38, 0x30, 0x20, 0, 0, 0, 0, 0, 0,
];
const GLYPH_UNKNOWN: GlyphBitmap = [
    0, 0, 0x7E, 0x42, 0x5A, 0x46, 0x4C, 0x58, 0x42, 0x5A, 0x42, 0x7E, 0, 0, 0, 0,
];

fn lookup_glyph(ch: char) -> &'static GlyphBitmap {
    let code = ch as u32;
    if (0x20..=0x7E).contains(&code) {
        return &ASCII_FONT[(code - 0x20) as usize];
    }
    match ch {
        '\u{2022}' | '\u{25CF}' => &GLYPH_BULLET, // • ●
        '\u{00D7}' => &GLYPH_MULT,                // ×
        '\u{00F7}' => &GLYPH_DIV,                 // ÷
        '\u{2212}' => &ASCII_FONT[(b'-' - 0x20) as usize],
        '\u{2713}' | '\u{2714}' => &GLYPH_CHECK, // ✓ ✔
        '\u{2026}' => &GLYPH_ELLIPSIS,           // …
        '\u{25B2}' | '\u{2191}' => &GLYPH_UP,    // ▲ ↑
        '\u{25BC}' | '\u{2193}' => &GLYPH_DOWN,  // ▼ ↓
        '\u{25C0}' | '\u{2190}' => &GLYPH_LEFT,  // ◀ ←
        '\u{25B6}' | '\u{2192}' => &GLYPH_RIGHT, // ▶ →
        '\t' => &ASCII_FONT[0],
        _ => &GLYPH_UNKNOWN,
    }
}

/// Computes `(left_trim, advance_px)` in unscaled glyph pixels.
fn glyph_metrics(ch: char, bitmap: &GlyphBitmap, style: FontStyle) -> (u32, f32) {
    if ch == '\t' {
        return (0, if style.monospace { 32.0 } else { 20.0 });
    }
    if style.monospace {
        return (0, GLYPH_WIDTH as f32);
    }
    if ch == ' ' {
        return (0, 5.0);
    }
    let mut min_x = 8u32;
    let mut max_x = 0u32;
    let mut any = false;
    for &row in bitmap {
        if row != 0 {
            let lead = row.leading_zeros();
            let trail = row.trailing_zeros();
            min_x = min_x.min(lead);
            max_x = max_x.max(7 - trail);
            any = true;
        }
    }
    if !any {
        return (0, 5.0);
    }
    let width = (max_x - min_x + 1) + if style.bold { 1 } else { 0 };
    (min_x, (width + 2) as f32)
}

#[inline]
fn glyph_pixel_on(bitmap: &GlyphBitmap, x: i32, y: i32, bold: bool) -> bool {
    if !(0..8).contains(&x) || !(0..16).contains(&y) {
        return false;
    }
    let row = bitmap[y as usize];
    let on = ((row >> (7 - x)) & 1) != 0;
    if on {
        return true;
    }
    if bold && x > 0 {
        ((row >> (7 - (x - 1))) & 1) != 0
    } else {
        false
    }
}

/// Measures the bounding size of `text` (supports multi-line `\n`).
pub fn measure_text(text: &str, style: FontStyle) -> Size {
    let scale = style.clamped_scale();
    let line_h = style.line_height();
    if text.is_empty() {
        return Size::new(0, line_h);
    }
    let mut max_w = 0.0f32;
    let mut lines = 0u32;
    for line in text.split('\n') {
        lines += 1;
        let mut w = 0.0f32;
        for ch in line.chars() {
            if ch == '\r' {
                continue;
            }
            let bmp = lookup_glyph(ch);
            let (_, adv) = glyph_metrics(ch, bmp, style);
            w += adv * scale;
        }
        max_w = max_w.max(w);
    }
    Size::new(max_w.ceil() as u32, lines.saturating_mul(line_h))
}

/// Measures the advance width of a single character.
pub fn char_advance(ch: char, style: FontStyle) -> f32 {
    if ch == '\r' || ch == '\n' {
        return 0.0;
    }
    let bmp = lookup_glyph(ch);
    let (_, adv) = glyph_metrics(ch, bmp, style);
    adv * style.clamped_scale()
}

/// Returns the character index (in char offsets, `0..=text.chars().count()`)
/// closest to horizontal offset `target_x` in a single-line string.
pub fn char_index_at_x(text: &str, target_x: f32, style: FontStyle) -> usize {
    if target_x <= 0.0 {
        return 0;
    }
    let mut x = 0.0f32;
    for (idx, ch) in text.chars().enumerate() {
        let adv = char_advance(ch, style);
        if target_x < x + adv * 0.5 {
            return idx;
        }
        x += adv;
    }
    text.chars().count()
}

/// Computes the x pixel offset of character index `char_idx` in a single-line string.
pub fn x_offset_at_char(text: &str, char_idx: usize, style: FontStyle) -> f32 {
    let mut x = 0.0f32;
    for ch in text.chars().take(char_idx) {
        x += char_advance(ch, style);
    }
    x
}

/// Word-wraps `text` so lines fit within `max_width` pixels.
pub fn wrap_text(text: &str, max_width: u32, style: FontStyle) -> Vec<String> {
    if max_width == 0 {
        return vec![String::new()];
    }
    let limit = max_width as f32;
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut current_w = 0.0f32;
        for word in raw_line.split_inclusive(' ') {
            let word_w: f32 = word.chars().map(|c| char_advance(c, style)).sum();
            if !current.is_empty() && current_w + word_w > limit {
                out.push(current.trim_end().to_string());
                current.clear();
                current_w = 0.0;
            }
            if word_w > limit && current.is_empty() {
                // Break long word character-by-character.
                for ch in word.chars() {
                    let cw = char_advance(ch, style);
                    if !current.is_empty() && current_w + cw > limit {
                        out.push(current);
                        current = String::new();
                        current_w = 0.0;
                    }
                    current.push(ch);
                    current_w += cw;
                }
            } else {
                current.push_str(word);
                current_w += word_w;
            }
        }
        out.push(current.trim_end().to_string());
    }
    out
}

/// Draws a single glyph at `(origin_x, origin_y)` onto `fb`.
fn draw_glyph(
    fb: &mut Framebuffer,
    origin_x: f32,
    origin_y: f32,
    ch: char,
    style: FontStyle,
    color: Color,
) -> f32 {
    let bmp = lookup_glyph(ch);
    let (trim_x, adv_unscaled) = glyph_metrics(ch, bmp, style);
    let scale = style.clamped_scale();
    let advance = adv_unscaled * scale;
    if ch == ' ' || ch == '\t' || color.a == 0 {
        return advance;
    }

    let clip = fb.current_clip();
    if clip.is_empty() {
        return advance;
    }

    // Check if scale is essentially an integer for crisp 1:1 / 2:1 / 3:1 rendering.
    let int_scale = scale.round();
    if (scale - int_scale).abs() < 0.02 && int_scale >= 1.0 {
        let s = int_scale as i32;
        let ox = origin_x.round() as i32;
        let oy = origin_y.round() as i32;
        let max_gx = 8 + if style.bold { 1 } else { 0 };
        for gy in 0..16i32 {
            let py0 = oy + gy * s;
            let py1 = py0 + s;
            if py1 <= clip.y || py0 >= clip.bottom_i32() {
                continue;
            }
            for gx in (trim_x as i32)..max_gx {
                if !glyph_pixel_on(bmp, gx, gy, style.bold) {
                    continue;
                }
                let px0 = ox + (gx - trim_x as i32) * s;
                let px1 = px0 + s;
                if px1 <= clip.x || px0 >= clip.right_i32() {
                    continue;
                }
                let cx0 = px0.max(clip.x) as usize;
                let cx1 = px1.min(clip.right_i32()) as usize;
                let cy0 = py0.max(clip.y) as usize;
                let cy1 = py1.min(clip.bottom_i32()) as usize;
                for py in cy0..cy1 {
                    for px in cx0..cx1 {
                        fb.blend_pixel_in_bounds(px, py, color);
                    }
                }
            }
        }
        return advance;
    }

    // Smooth fractional scaling via 2x2 supersampled coverage inside destination pixels.
    let glyph_w_px = (((8 - trim_x) + if style.bold { 1 } else { 0 }) as f32 * scale).ceil() as i32;
    let glyph_h_px = ((GLYPH_HEIGHT as f32) * scale).ceil() as i32;
    let ox = origin_x.floor() as i32;
    let oy = origin_y.floor() as i32;
    let x0 = ox.max(clip.x);
    let y0 = oy.max(clip.y);
    let x1 = (ox + glyph_w_px).min(clip.right_i32());
    let y1 = (oy + glyph_h_px).min(clip.bottom_i32());
    if x1 <= x0 || y1 <= y0 {
        return advance;
    }

    let inv_scale = 1.0 / scale;
    let offsets = [0.25f32, 0.75f32];
    for py in y0..y1 {
        for px in x0..x1 {
            let mut hits = 0u32;
            for &sy in &offsets {
                let gy = (((py as f32 + sy) - origin_y) * inv_scale).floor() as i32;
                for &sx in &offsets {
                    let gx =
                        (((px as f32 + sx) - origin_x) * inv_scale).floor() as i32 + trim_x as i32;
                    if glyph_pixel_on(bmp, gx, gy, style.bold) {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                let cov = (hits as f32) * 0.25;
                let c = color.mul_alpha(cov);
                fb.blend_pixel_in_bounds(px as usize, py as usize, c);
            }
        }
    }
    advance
}

/// Draws text starting at `pos` (top-left of first line), supporting `\n` line breaks.
pub fn draw_text(fb: &mut Framebuffer, pos: Point, text: &str, style: FontStyle, color: Color) {
    if text.is_empty() || color.a == 0 {
        return;
    }
    let line_h = style.line_height() as f32;
    let mut y = pos.y as f32;
    for line in text.split('\n') {
        let mut x = pos.x as f32;
        for ch in line.chars() {
            if ch == '\r' {
                continue;
            }
            x += draw_glyph(fb, x, y, ch, style, color);
        }
        y += line_h;
    }
    let measured = measure_text(text, style);
    fb.mark_dirty(Rect::new(
        pos.x,
        pos.y,
        measured.width + 2,
        measured.height + 2,
    ));
}

/// Draws single-line or multi-line text aligned and clipped inside `rect`.
pub fn draw_text_in_rect(
    fb: &mut Framebuffer,
    rect: Rect,
    text: &str,
    h_align: TextAlign,
    v_align: VerticalAlign,
    style: FontStyle,
    color: Color,
) {
    if rect.is_empty() || text.is_empty() || color.a == 0 {
        return;
    }
    fb.push_clip(rect);
    let line_h = style.line_height();
    let lines: Vec<&str> = text.split('\n').collect();
    let total_h = (lines.len() as u32).saturating_mul(line_h);
    let start_y = match v_align {
        VerticalAlign::Top => rect.y,
        VerticalAlign::Center => rect.y + ((rect.height as i32) - (total_h as i32)) / 2,
        VerticalAlign::Bottom => rect.y + (rect.height as i32) - (total_h as i32),
    };
    for (idx, line) in lines.iter().enumerate() {
        let line_w = measure_text(line, style).width as i32;
        let x = match h_align {
            TextAlign::Left => rect.x,
            TextAlign::Center => rect.x + ((rect.width as i32) - line_w) / 2,
            TextAlign::Right => rect.x + (rect.width as i32) - line_w,
        };
        let y = start_y + (idx as i32) * (line_h as i32);
        draw_text(fb, Point::new(x, y), line, style, color);
    }
    fb.pop_clip();
}
