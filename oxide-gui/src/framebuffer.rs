//! Bounds-checked software pixel buffer with clipping stack and dirty-region tracking.

use crate::color::Color;
use crate::math::{validate_dimensions, DimensionError, Point, Rect};
use crate::resource::{ResourceCategory, ResourceLease, ResourceRegistry};

/// Tracks the minimal axis-aligned dirty rectangle modified since the last present.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirtyRegion {
    rect: Option<Rect>,
}

impl DirtyRegion {
    #[inline]
    pub const fn clean() -> Self {
        Self { rect: None }
    }

    #[inline]
    pub const fn is_dirty(&self) -> bool {
        self.rect.is_some()
    }

    #[inline]
    pub const fn rect(&self) -> Option<Rect> {
        self.rect
    }

    pub fn mark(&mut self, region: Rect) {
        if region.is_empty() {
            return;
        }
        self.rect = Some(match self.rect {
            Some(existing) => existing.union(region),
            None => region,
        });
    }

    pub fn mark_all(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.rect = Some(Rect::new(0, 0, width, height));
    }

    #[inline]
    pub fn clear(&mut self) {
        self.rect = None;
    }

    #[inline]
    pub fn take(&mut self) -> Option<Rect> {
        self.rect.take()
    }
}

/// Safe, bounds-checked 32-bit ARGB pixel buffer supporting resolutions up to 4K
/// in both landscape (`3840x2160`) and portrait (`2160x3840`) orientations.
///
/// Pixels are stored packed as `0xAARRGGBB` (`u32`). On little-endian systems this
/// layout is `[B, G, R, A]` in memory, allowing zero-copy presentation via Win32 DIBs
/// while exposing platform-independent `Color` APIs.
#[derive(Debug)]
pub struct Framebuffer {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    clip_stack: Vec<Rect>,
    dirty: DirtyRegion,
    lease: ResourceLease,
}

impl Clone for Framebuffer {
    fn clone(&self) -> Self {
        let pixels = self.pixels.clone();
        let lease = ResourceRegistry::lease_global(
            ResourceCategory::Framebuffer,
            pixels.capacity() * std::mem::size_of::<u32>(),
        );
        Self {
            width: self.width,
            height: self.height,
            pixels,
            clip_stack: self.clip_stack.clone(),
            dirty: self.dirty,
            lease,
        }
    }
}

impl Framebuffer {
    /// Allocates a new framebuffer initialized to transparent black (`0x00000000`).
    ///
    /// Enforces `3840x2160` / `2160x3840` dimension bounds before allocating memory.
    pub fn new(width: u32, height: u32) -> Result<Self, DimensionError> {
        let count = validate_dimensions(width, height)?;
        let pixels = vec![0; count];
        let lease = ResourceRegistry::lease_global(
            ResourceCategory::Framebuffer,
            pixels.capacity() * std::mem::size_of::<u32>(),
        );
        let mut dirty = DirtyRegion::clean();
        dirty.mark_all(width, height);
        Ok(Self {
            width,
            height,
            pixels,
            clip_stack: Vec::with_capacity(16),
            dirty,
            lease,
        })
    }

    /// Allocates a new framebuffer filled with `background`.
    pub fn new_filled(width: u32, height: u32, background: Color) -> Result<Self, DimensionError> {
        let count = validate_dimensions(width, height)?;
        let pixels = vec![background.to_argb_u32(); count];
        let lease = ResourceRegistry::lease_global(
            ResourceCategory::Framebuffer,
            pixels.capacity() * std::mem::size_of::<u32>(),
        );
        let mut dirty = DirtyRegion::clean();
        dirty.mark_all(width, height);
        Ok(Self {
            width,
            height,
            pixels,
            clip_stack: Vec::with_capacity(16),
            dirty,
            lease,
        })
    }

    /// Resizes the framebuffer cleanly after validating the new dimensions.
    /// Does not modify existing storage if validation fails.
    /// Automatically shrinks excess retained heap capacity when downsizing significantly
    /// (e.g., returning from 4K to 720p) to avoid pinning tens of MiB indefinitely.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), DimensionError> {
        self.resize_inner(width, height, true)
    }

    /// Resizes without shrinking retained capacity. Use during a window-size animation to
    /// avoid reallocating the pixel buffer at every intermediate frame, then call
    /// [`Self::shrink_to_fit`] once the animation settles if the smaller size should release RAM.
    pub fn resize_preserving_capacity(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(), DimensionError> {
        self.resize_inner(width, height, false)
    }

    fn resize_inner(
        &mut self,
        width: u32,
        height: u32,
        shrink_excess: bool,
    ) -> Result<(), DimensionError> {
        if self.width == width && self.height == height {
            return Ok(());
        }
        let count = validate_dimensions(width, height)?;
        self.pixels.clear();
        self.pixels.resize(count, Color::BLACK.to_argb_u32());
        let spare_bytes = self
            .pixels
            .capacity()
            .saturating_sub(count)
            .saturating_mul(std::mem::size_of::<u32>());
        if shrink_excess
            && self.pixels.capacity() > count.saturating_mul(2)
            && spare_bytes >= 1024 * 1024
        {
            self.pixels.shrink_to(count);
        }
        self.lease
            .resize(self.pixels.capacity() * std::mem::size_of::<u32>());
        self.width = width;
        self.height = height;
        self.clip_stack.clear();
        self.dirty.mark_all(width, height);
        Ok(())
    }

    /// Releases any excess spare capacity beyond `width * height` pixels.
    pub fn shrink_to_fit(&mut self) {
        self.pixels.shrink_to_fit();
        self.lease
            .resize(self.pixels.capacity() * std::mem::size_of::<u32>());
    }

    /// Returns the actual heap capacity in bytes currently allocated for this framebuffer.
    #[inline]
    pub fn allocated_bytes(&self) -> usize {
        self.pixels.capacity() * std::mem::size_of::<u32>()
    }

    #[inline]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[inline]
    pub const fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    /// Returns the raw packed `0xAARRGGBB` pixel buffer slice.
    #[inline]
    pub fn as_argb_slice(&self) -> &[u32] {
        &self.pixels
    }

    /// Returns a mutable reference to the raw packed `0xAARRGGBB` pixel buffer slice.
    #[inline]
    pub fn as_argb_slice_mut(&mut self) -> &mut [u32] {
        &mut self.pixels
    }

    /// Converts the framebuffer to tight `RGBA8` bytes (`4 * width * height`).
    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for &p in &self.pixels {
            let c = Color::from_argb_u32(p);
            out.push(c.r);
            out.push(c.g);
            out.push(c.b);
            out.push(c.a);
        }
        out
    }

    /// Returns the current effective clip rectangle (always clamped within framebuffer bounds).
    #[inline]
    pub fn current_clip(&self) -> Rect {
        self.clip_stack
            .last()
            .copied()
            .unwrap_or_else(|| self.bounds())
    }

    /// Pushes a clip rectangle intersected with the active clip region.
    pub fn push_clip(&mut self, rect: Rect) {
        let effective = self.current_clip().intersect(rect).unwrap_or(Rect::ZERO);
        self.clip_stack.push(effective);
    }

    /// Pops the top clip rectangle from the stack.
    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    /// Clears all clip rectangles.
    pub fn clear_clips(&mut self) {
        self.clip_stack.clear();
    }

    /// Returns a reference to the dirty-region tracker.
    #[inline]
    pub const fn dirty_region(&self) -> &DirtyRegion {
        &self.dirty
    }

    /// Marks an area of the framebuffer as modified.
    #[inline]
    pub fn mark_dirty(&mut self, rect: Rect) {
        if let Some(clamped) = rect.intersect(self.bounds()) {
            self.dirty.mark(clamped);
        }
    }

    /// Marks the entire framebuffer as dirty.
    #[inline]
    pub fn mark_all_dirty(&mut self) {
        self.dirty.mark_all(self.width, self.height);
    }

    /// Clears the dirty flag after presenting the framebuffer.
    #[inline]
    pub fn clear_dirty(&mut self) {
        self.dirty.clear();
    }

    /// Reads a pixel at `(x, y)`, returning `None` if out of bounds.
    #[inline]
    pub fn get_pixel(&self, x: i32, y: i32) -> Option<Color> {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return None;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        Some(Color::from_argb_u32(self.pixels[idx]))
    }

    /// Replaces a single pixel if inside the active clip rectangle.
    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color) {
        let clip = self.current_clip();
        if !clip.contains_point(Point::new(x, y)) {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        self.pixels[idx] = color.to_argb_u32();
        self.dirty.mark(Rect::new(x, y, 1, 1));
    }

    /// Alpha-blends a single pixel over the framebuffer if inside the active clip rectangle.
    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color) {
        if color.a == 0 {
            return;
        }
        let clip = self.current_clip();
        if !clip.contains_point(Point::new(x, y)) {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        if color.a == 255 {
            self.pixels[idx] = color.to_argb_u32();
        } else {
            self.pixels[idx] = Color::blend_over_argb(color, self.pixels[idx]);
        }
        self.dirty.mark(Rect::new(x, y, 1, 1));
    }

    /// Fast unchecked-bounds (already clipped!) pixel blend used internally by scanline rasterizers.
    #[inline]
    pub(crate) fn blend_pixel_in_bounds(&mut self, x: usize, y: usize, color: Color) {
        if color.a == 0 {
            return;
        }
        let idx = y * (self.width as usize) + x;
        if color.a == 255 {
            self.pixels[idx] = color.to_argb_u32();
        } else {
            self.pixels[idx] = Color::blend_over_argb(color, self.pixels[idx]);
        }
    }

    /// Clears the entire active clip region (or entire buffer if no clip is pushed) to `color`.
    pub fn clear(&mut self, color: Color) {
        if self.clip_stack.is_empty() {
            self.pixels.fill(color.to_argb_u32());
            self.dirty.mark_all(self.width, self.height);
        } else {
            let clip = self.current_clip();
            self.fill_rect_overwrite(clip, color);
        }
    }

    /// Overwrites pixels in `rect` (intersected with clip) directly without blending.
    pub fn fill_rect_overwrite(&mut self, rect: Rect, color: Color) {
        let Some(clipped) = rect.intersect(self.current_clip()) else {
            return;
        };
        let packed = color.to_argb_u32();
        let stride = self.width as usize;
        let x0 = clipped.x as usize;
        let x1 = x0 + clipped.width as usize;
        let y0 = clipped.y as usize;
        let y1 = y0 + clipped.height as usize;
        for y in y0..y1 {
            let row_start = y * stride;
            self.pixels[row_start + x0..row_start + x1].fill(packed);
        }
        self.dirty.mark(clipped);
    }

    /// Fills `rect` with `color` using source-over alpha blending and active clipping.
    pub fn fill_rect_solid(&mut self, rect: Rect, color: Color) {
        if color.a == 0 {
            return;
        }
        if color.a == 255 {
            self.fill_rect_overwrite(rect, color);
            return;
        }
        let Some(clipped) = rect.intersect(self.current_clip()) else {
            return;
        };
        let stride = self.width as usize;
        let x0 = clipped.x as usize;
        let x1 = x0 + clipped.width as usize;
        let y0 = clipped.y as usize;
        let y1 = y0 + clipped.height as usize;
        for y in y0..y1 {
            let row = &mut self.pixels[y * stride + x0..y * stride + x1];
            for px in row.iter_mut() {
                *px = Color::blend_over_argb(color, *px);
            }
        }
        self.dirty.mark(clipped);
    }

    /// Composites another framebuffer onto `self` at `dst_pos` with global `opacity` (`0.0..=1.0`).
    pub fn composite_layer(&mut self, src: &Framebuffer, dst_pos: Point, opacity: f32) {
        let opacity = opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return;
        }
        let dst_rect = Rect::new(dst_pos.x, dst_pos.y, src.width, src.height);
        let Some(clipped) = dst_rect.intersect(self.current_clip()) else {
            return;
        };
        let dst_stride = self.width as usize;
        let src_stride = src.width as usize;
        let x0 = clipped.x as usize;
        let y0 = clipped.y as usize;
        let w = clipped.width as usize;
        let h = clipped.height as usize;
        let sx0 = (clipped.x as i64 - dst_pos.x as i64) as usize;
        let sy0 = (clipped.y as i64 - dst_pos.y as i64) as usize;

        let full_opacity = (opacity - 1.0).abs() < f32::EPSILON;
        for row in 0..h {
            let dst_row =
                &mut self.pixels[(y0 + row) * dst_stride + x0..(y0 + row) * dst_stride + x0 + w];
            let src_row =
                &src.pixels[(sy0 + row) * src_stride + sx0..(sy0 + row) * src_stride + sx0 + w];
            for (d, &s_raw) in dst_row.iter_mut().zip(src_row.iter()) {
                let mut sc = Color::from_argb_u32(s_raw);
                if sc.a == 0 {
                    continue;
                }
                if !full_opacity {
                    sc = sc.mul_alpha(opacity);
                }
                if sc.a == 255 {
                    *d = sc.to_argb_u32();
                } else if sc.a > 0 {
                    *d = Color::blend_over_argb(sc, *d);
                }
            }
        }
        self.dirty.mark(clipped);
    }
}
