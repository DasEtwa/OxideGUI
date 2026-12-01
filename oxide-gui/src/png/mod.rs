//! Native, zero-dependency PNG decoding, encoding, dimension inspection, and image scaling.
//!
//! `Image` stores its RGBA8 pixel buffer behind an `Arc` with an RAII `ResourceLease`, so
//! sharing an icon or wallpaper across multiple widgets is O(1) and never double-counts memory.

pub mod crc32;
pub mod decoder;
pub mod encoder;
pub mod inflate;

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Weak};

use crate::color::Color;
use crate::math::{validate_dimensions, DimensionError};
use crate::resource::{ResourceCategory, ResourceLease, ResourceRegistry};

pub use decoder::{
    decode_png, inspect_png_header, ColorType, InterlaceMethod, PngError, PngHeader,
};
pub use encoder::encode_png;
pub use inflate::InflateError;

/// Sampling filter used when scaling images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScaleMode {
    /// Crisp pixel-replicated scaling (ideal for pixel art / sharp inspection).
    Nearest,
    /// Smooth bilinear filtering with premultiplied-alpha weighting (prevents edge halos).
    #[default]
    Bilinear,
}

#[derive(Debug)]
struct ImageStorage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    _lease: ResourceLease,
}

/// Weak non-owning handle to an `Image`, useful for verifying deterministic cleanup and
/// preventing stale dangling references after cache eviction or close.
#[derive(Debug, Clone)]
pub struct WeakImage {
    inner: Weak<ImageStorage>,
}

impl WeakImage {
    pub fn upgrade(&self) -> Option<Image> {
        self.inner.upgrade().map(|inner| Image { inner })
    }

    pub fn is_alive(&self) -> bool {
        self.inner.strong_count() > 0
    }
}

/// Reference-counted decoded RGBA8 image with guaranteed valid, bounded dimensions
/// (`<= 3840x2160` landscape or `2160x3840` portrait) and deterministic RAII resource accounting.
///
/// Cloning an `Image` is an O(1) `Arc` handle clone that does not duplicate pixel memory
/// or double-count allocations in `ResourceRegistry`.
#[derive(Debug, Clone)]
pub struct Image {
    inner: Arc<ImageStorage>,
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
            || (self.inner.width == other.inner.width
                && self.inner.height == other.inner.height
                && self.inner.pixels == other.inner.pixels)
    }
}

impl Eq for Image {}

impl Image {
    pub(crate) fn from_validated_rgba(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        category: ResourceCategory,
    ) -> Self {
        let cap_bytes = pixels.capacity();
        let lease = ResourceRegistry::lease_global(category, cap_bytes);
        Self {
            inner: Arc::new(ImageStorage {
                width,
                height,
                pixels,
                _lease: lease,
            }),
        }
    }

    /// Constructs a validated RGBA8 image from raw pixel bytes (`width * height * 4`).
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, PngError> {
        let count = validate_dimensions(width, height)?;
        if pixels.len() != count * 4 {
            return Err(PngError::DecompressedSizeMismatch {
                expected: count * 4,
                actual: pixels.len(),
            });
        }
        Ok(Self::from_validated_rgba(
            width,
            height,
            pixels,
            ResourceCategory::DecodedImage,
        ))
    }

    /// Generates an RGBA8 image procedurally from a pixel callback `f(x, y) -> Color`.
    pub fn from_fn<F>(width: u32, height: u32, mut f: F) -> Result<Self, DimensionError>
    where
        F: FnMut(u32, u32) -> Color,
    {
        let count = validate_dimensions(width, height)?;
        let mut pixels = Vec::with_capacity(count * 4);
        for y in 0..height {
            for x in 0..width {
                let c = f(x, y);
                pixels.push(c.r);
                pixels.push(c.g);
                pixels.push(c.b);
                pixels.push(c.a);
            }
        }
        Ok(Self::from_validated_rgba(
            width,
            height,
            pixels,
            ResourceCategory::DecodedImage,
        ))
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.inner.height
    }

    /// Exact capacity-based heap byte footprint of the backing RGBA8 pixel buffer.
    #[inline]
    pub fn memory_bytes(&self) -> usize {
        self.inner.pixels.capacity()
    }

    /// Number of active `Image` handles sharing this pixel buffer.
    #[inline]
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.inner)
    }

    /// Creates a weak non-owning reference for lifecycle/stale-handle verification.
    #[inline]
    pub fn downgrade(&self) -> WeakImage {
        WeakImage {
            inner: Arc::downgrade(&self.inner),
        }
    }

    /// Returns the raw RGBA8 byte buffer (`[r, g, b, a, ...]`).
    #[inline]
    pub fn pixels_rgba(&self) -> &[u8] {
        &self.inner.pixels
    }

    /// Reads the pixel at `(x, y)`, or `None` if out of bounds.
    #[inline]
    pub fn get_pixel(&self, x: u32, y: u32) -> Option<Color> {
        if x >= self.inner.width || y >= self.inner.height {
            return None;
        }
        let idx = ((y as usize) * (self.inner.width as usize) + (x as usize)) * 4;
        Some(Color::rgba(
            self.inner.pixels[idx],
            self.inner.pixels[idx + 1],
            self.inner.pixels[idx + 2],
            self.inner.pixels[idx + 3],
        ))
    }

    /// Samples the image at normalized/source floating-point coordinates using `mode`.
    #[inline]
    pub(crate) fn sample(&self, fx: f32, fy: f32, mode: ScaleMode) -> Color {
        let w = self.inner.width;
        let h = self.inner.height;
        match mode {
            ScaleMode::Nearest => {
                let sx = (fx.floor() as i64).clamp(0, (w as i64) - 1) as u32;
                let sy = (fy.floor() as i64).clamp(0, (h as i64) - 1) as u32;
                self.get_pixel(sx, sy).unwrap_or(Color::TRANSPARENT)
            }
            ScaleMode::Bilinear => {
                let max_x = (w - 1) as f32;
                let max_y = (h - 1) as f32;
                let cx = (fx - 0.5).clamp(0.0, max_x);
                let cy = (fy - 0.5).clamp(0.0, max_y);
                let x0 = cx.floor() as u32;
                let y0 = cy.floor() as u32;
                let x1 = (x0 + 1).min(w - 1);
                let y1 = (y0 + 1).min(h - 1);
                let tx = cx - (x0 as f32);
                let ty = cy - (y0 as f32);

                let c00 = self.get_pixel(x0, y0).unwrap_or(Color::TRANSPARENT);
                let c10 = self.get_pixel(x1, y0).unwrap_or(Color::TRANSPARENT);
                let c01 = self.get_pixel(x0, y1).unwrap_or(Color::TRANSPARENT);
                let c11 = self.get_pixel(x1, y1).unwrap_or(Color::TRANSPARENT);

                let w00 = (1.0 - tx) * (1.0 - ty);
                let w10 = tx * (1.0 - ty);
                let w01 = (1.0 - tx) * ty;
                let w11 = tx * ty;

                // Premultiplied-alpha bilinear filtering prevents dark fringe artifacts around transparent edges.
                let a00 = c00.a as f32 * w00;
                let a10 = c10.a as f32 * w10;
                let a01 = c01.a as f32 * w01;
                let a11 = c11.a as f32 * w11;
                let alpha = a00 + a10 + a01 + a11;
                if alpha <= 0.001 {
                    return Color::TRANSPARENT;
                }
                let r = (c00.r as f32 * a00
                    + c10.r as f32 * a10
                    + c01.r as f32 * a01
                    + c11.r as f32 * a11)
                    / alpha;
                let g = (c00.g as f32 * a00
                    + c10.g as f32 * a10
                    + c01.g as f32 * a01
                    + c11.g as f32 * a11)
                    / alpha;
                let b = (c00.b as f32 * a00
                    + c10.b as f32 * a10
                    + c01.b as f32 * a01
                    + c11.b as f32 * a11)
                    / alpha;
                Color::rgba(
                    (r + 0.5).clamp(0.0, 255.0) as u8,
                    (g + 0.5).clamp(0.0, 255.0) as u8,
                    (b + 0.5).clamp(0.0, 255.0) as u8,
                    (alpha + 0.5).clamp(0.0, 255.0) as u8,
                )
            }
        }
    }

    /// Returns a scaled copy of this image using `ScaleMode::Nearest` or `ScaleMode::Bilinear`.
    /// Validates target dimensions before allocating memory and accounts derived buffers under `ImageCache`.
    pub fn scale(
        &self,
        new_width: u32,
        new_height: u32,
        mode: ScaleMode,
    ) -> Result<Image, DimensionError> {
        self.scale_with_category(new_width, new_height, mode, ResourceCategory::ImageCache)
    }

    /// Scales into a new `Image` accounted under an explicit `ResourceCategory`.
    pub fn scale_with_category(
        &self,
        new_width: u32,
        new_height: u32,
        mode: ScaleMode,
        category: ResourceCategory,
    ) -> Result<Image, DimensionError> {
        let count = validate_dimensions(new_width, new_height)?;
        if new_width == self.inner.width && new_height == self.inner.height {
            return Ok(self.clone());
        }
        let mut pixels = vec![0u8; count * 4];
        let scale_x = (self.inner.width as f32) / (new_width as f32);
        let scale_y = (self.inner.height as f32) / (new_height as f32);
        for y in 0..new_height {
            let fy = (y as f32 + 0.5) * scale_y;
            for x in 0..new_width {
                let fx = (x as f32 + 0.5) * scale_x;
                let c = self.sample(fx, fy, mode);
                let idx = ((y as usize) * (new_width as usize) + (x as usize)) * 4;
                pixels[idx] = c.r;
                pixels[idx + 1] = c.g;
                pixels[idx + 2] = c.b;
                pixels[idx + 3] = c.a;
            }
        }
        Ok(Self::from_validated_rgba(
            new_width, new_height, pixels, category,
        ))
    }
}

/// Inspects a PNG byte slice and returns its `(width, height)` without decoding pixel data.
pub fn inspect_png_dimensions(data: &[u8]) -> Result<(u32, u32), PngError> {
    let hdr = inspect_png_header(data)?;
    Ok((hdr.width, hdr.height))
}

/// Maximum PNG file size read from disk by `decode_png_file` (~68 MiB).
pub const MAX_PNG_FILE_BYTES: usize = decoder::MAX_COMPRESSED_IDAT_BYTES + 4 * 1024 * 1024;

/// Reads and decodes a PNG file from disk using the native pure-Rust decoder.
///
/// Enforces `MAX_PNG_FILE_BYTES` before and during reading so oversized files cannot
/// exhaust memory prior to PNG header/chunk validation. Temporary raw PNG file bytes
/// are dropped immediately after decoding completes.
pub fn decode_png_file<P: AsRef<Path>>(path: P) -> Result<Image, PngError> {
    let p = path.as_ref();
    let meta = fs::metadata(p).map_err(|e| PngError::Io(e.to_string()))?;
    if meta.len() > MAX_PNG_FILE_BYTES as u64 {
        return Err(PngError::MemoryLimitExceeded);
    }
    let file = File::open(p).map_err(|e| PngError::Io(e.to_string()))?;
    let mut bytes = Vec::with_capacity((meta.len() as usize).min(MAX_PNG_FILE_BYTES));
    file.take((MAX_PNG_FILE_BYTES as u64) + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| PngError::Io(e.to_string()))?;
    if bytes.len() > MAX_PNG_FILE_BYTES {
        return Err(PngError::MemoryLimitExceeded);
    }
    let raw_lease =
        ResourceRegistry::lease_global(ResourceCategory::RawAssetBytes, bytes.capacity());
    let img = decode_png(&bytes)?;
    drop(bytes);
    drop(raw_lease);
    Ok(img)
}
