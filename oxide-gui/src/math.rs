//! Core 2D geometry, dimension validation, and safe arithmetic primitives.

use std::fmt;

/// Maximum long-edge resolution supported for framebuffers and decoded images (4K UHD).
pub const MAX_LONG_EDGE: u32 = 3840;
/// Maximum short-edge resolution supported for framebuffers and decoded images (4K UHD).
pub const MAX_SHORT_EDGE: u32 = 2160;
/// Maximum total pixel count (3840 * 2160 = 8,294,400 pixels).
pub const MAX_PIXELS: usize = (MAX_LONG_EDGE as usize) * (MAX_SHORT_EDGE as usize);
/// Maximum RGBA pixel buffer size in bytes (~33.18 MB).
pub const MAX_BUFFER_BYTES: usize = MAX_PIXELS * 4;

/// Errors returned when validating image or framebuffer dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimensionError {
    /// Width or height was zero.
    ZeroDimension { width: u32, height: u32 },
    /// Dimensions exceed the 3840x2160 (landscape) or 2160x3840 (portrait) limit.
    ExceedsLimit { width: u32, height: u32 },
    /// Arithmetic overflow occurred while computing buffer size.
    Overflow { width: u32, height: u32 },
}

impl fmt::Display for DimensionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            DimensionError::ZeroDimension { width, height } => {
                write!(f, "invalid zero dimension: {}x{}", width, height)
            }
            DimensionError::ExceedsLimit { width, height } => write!(
                f,
                "dimensions {}x{} exceed maximum allowed resolution (3840x2160 or 2160x3840)",
                width, height
            ),
            DimensionError::Overflow { width, height } => {
                write!(
                    f,
                    "buffer size arithmetic overflow for {}x{}",
                    width, height
                )
            }
        }
    }
}

impl std::error::Error for DimensionError {}

/// Validates framebuffer or image dimensions against orientation-aware 4K bounds
/// and returns the checked pixel count (`width * height`).
pub fn validate_dimensions(width: u32, height: u32) -> Result<usize, DimensionError> {
    if width == 0 || height == 0 {
        return Err(DimensionError::ZeroDimension { width, height });
    }
    let fits_landscape = width <= MAX_LONG_EDGE && height <= MAX_SHORT_EDGE;
    let fits_portrait = width <= MAX_SHORT_EDGE && height <= MAX_LONG_EDGE;
    if !fits_landscape && !fits_portrait {
        return Err(DimensionError::ExceedsLimit { width, height });
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or(DimensionError::Overflow { width, height })?;
    let bytes = pixels
        .checked_mul(4)
        .ok_or(DimensionError::Overflow { width, height })?;
    if pixels > MAX_PIXELS || bytes > MAX_BUFFER_BYTES {
        return Err(DimensionError::ExceedsLimit { width, height });
    }
    Ok(pixels)
}

/// An integer 2D coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0, y: 0 };

    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x.saturating_add(dx),
            y: self.y.saturating_add(dy),
        }
    }

    #[inline]
    pub const fn sub(self, other: Point) -> Self {
        Self {
            x: self.x.saturating_sub(other.x),
            y: self.y.saturating_sub(other.y),
        }
    }

    #[inline]
    pub const fn to_f32(self) -> PointF {
        PointF {
            x: self.x as f32,
            y: self.y as f32,
        }
    }

    #[inline]
    pub fn distance_sq(self, other: Point) -> i64 {
        let dx = (self.x as i64) - (other.x as i64);
        let dy = (self.y as i64) - (other.y as i64);
        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
    }
}

/// A floating-point 2D coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

impl PointF {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// An unsigned 2D size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const ZERO: Self = Self {
        width: 0,
        height: 0,
    };

    #[inline]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Padding or margin insets for all four edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Edges {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

impl Edges {
    pub const ZERO: Self = Self {
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
    };

    #[inline]
    pub const fn new(top: i32, right: i32, bottom: i32, left: i32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }

    #[inline]
    pub const fn all(v: i32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }

    #[inline]
    pub const fn symmetric(vertical: i32, horizontal: i32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    #[inline]
    pub const fn horizontal(self) -> i32 {
        self.left.saturating_add(self.right)
    }

    #[inline]
    pub const fn vertical(self) -> i32 {
        self.top.saturating_add(self.bottom)
    }
}

/// An axis-aligned integer rectangle with overflow-safe geometry helpers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    #[inline]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub const fn from_pos_size(pos: Point, size: Size) -> Self {
        Self {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
        }
    }

    /// Constructs a rectangle from exclusive right/bottom edges (`i64` safe).
    pub fn from_edges(left: i64, top: i64, right: i64, bottom: i64) -> Option<Self> {
        if right <= left || bottom <= top {
            return None;
        }
        let x = left.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let y = top.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let w = right.saturating_sub(left).min(u32::MAX as i64) as u32;
        let h = bottom.saturating_sub(top).min(u32::MAX as i64) as u32;
        Some(Self {
            x,
            y,
            width: w,
            height: h,
        })
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    #[inline]
    pub const fn pos(self) -> Point {
        Point {
            x: self.x,
            y: self.y,
        }
    }

    #[inline]
    pub const fn size(self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }

    #[inline]
    pub const fn left(self) -> i64 {
        self.x as i64
    }

    #[inline]
    pub const fn top(self) -> i64 {
        self.y as i64
    }

    #[inline]
    pub const fn right(self) -> i64 {
        (self.x as i64) + (self.width as i64)
    }

    #[inline]
    pub const fn bottom(self) -> i64 {
        (self.y as i64) + (self.height as i64)
    }

    #[inline]
    pub const fn right_i32(self) -> i32 {
        let r = self.right();
        if r > i32::MAX as i64 {
            i32::MAX
        } else if r < i32::MIN as i64 {
            i32::MIN
        } else {
            r as i32
        }
    }

    #[inline]
    pub const fn bottom_i32(self) -> i32 {
        let b = self.bottom();
        if b > i32::MAX as i64 {
            i32::MAX
        } else if b < i32::MIN as i64 {
            i32::MIN
        } else {
            b as i32
        }
    }

    #[inline]
    pub const fn center(self) -> Point {
        let cx = self.x as i64 + (self.width as i64) / 2;
        let cy = self.y as i64 + (self.height as i64) / 2;
        let x = if cx > i32::MAX as i64 {
            i32::MAX
        } else if cx < i32::MIN as i64 {
            i32::MIN
        } else {
            cx as i32
        };
        let y = if cy > i32::MAX as i64 {
            i32::MAX
        } else if cy < i32::MIN as i64 {
            i32::MIN
        } else {
            cy as i32
        };
        Point { x, y }
    }

    #[inline]
    pub const fn contains_point(self, p: Point) -> bool {
        if self.is_empty() {
            return false;
        }
        let px = p.x as i64;
        let py = p.y as i64;
        px >= self.left() && px < self.right() && py >= self.top() && py < self.bottom()
    }

    /// Computes the intersection of two rectangles, returning `None` if disjoint or empty.
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        let left = self.left().max(other.left());
        let top = self.top().max(other.top());
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect::from_edges(left, top, right, bottom)
    }

    /// Computes the bounding box enclosing both rectangles.
    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let left = self.left().min(other.left());
        let top = self.top().min(other.top());
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::from_edges(left, top, right, bottom).unwrap_or(Rect::ZERO)
    }

    /// Shrinks the rectangle inward by `edges`, clamping dimensions to zero.
    pub fn inset(self, edges: Edges) -> Rect {
        let left = self.left() + edges.left as i64;
        let top = self.top() + edges.top as i64;
        let right = self.right() - edges.right as i64;
        let bottom = self.bottom() - edges.bottom as i64;
        if right <= left || bottom <= top {
            return Rect::new(
                left.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                top.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                0,
                0,
            );
        }
        Rect::from_edges(left, top, right, bottom).unwrap_or(Rect::ZERO)
    }

    /// Expands (or shrinks if negative) all four edges by `amount`.
    pub fn inflate(self, amount: i32) -> Rect {
        let a = amount as i64;
        let left = self.left() - a;
        let top = self.top() - a;
        let right = self.right() + a;
        let bottom = self.bottom() + a;
        Rect::from_edges(left, top, right, bottom).unwrap_or(Rect::ZERO)
    }

    #[inline]
    pub const fn translate(self, dx: i32, dy: i32) -> Rect {
        Rect {
            x: self.x.saturating_add(dx),
            y: self.y.saturating_add(dy),
            width: self.width,
            height: self.height,
        }
    }
}
