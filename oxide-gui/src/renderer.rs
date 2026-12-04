//! Custom zero-dependency software 2D rendering engine with anti-aliased shapes,
//! variable-width/patterned/outlined/gradient lines, analytic shadows, layered compositing,
//! text rendering, and transparent PNG blitting/scaling.

use crate::color::{Color, Fill};
use crate::font::{self, FontStyle, TextAlign, VerticalAlign};
use crate::framebuffer::Framebuffer;
use crate::math::{DimensionError, Point, PointF, Rect};
use crate::png::{Image, ScaleMode};

/// Pattern for stroking lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StrokePattern {
    Solid,
    Dashed { dash: f32, gap: f32 },
    Dotted { gap: f32 },
}

/// Color source along a line segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineBrush {
    Solid(Color),
    Gradient { start: Color, end: Color },
}

impl LineBrush {
    #[inline]
    fn sample(self, t: f32) -> Color {
        match self {
            LineBrush::Solid(c) => c,
            LineBrush::Gradient { start, end } => start.lerp(end, t),
        }
    }
}

/// Complete line styling descriptor supporting width, dashes/dots, color/gradient, and outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineStyle {
    pub width: f32,
    pub pattern: StrokePattern,
    pub brush: LineBrush,
    /// Optional outer outline drawn around the line `(color, outline_thickness)`.
    pub outline: Option<(Color, f32)>,
}

impl LineStyle {
    pub const fn solid(color: Color, width: f32) -> Self {
        Self {
            width,
            pattern: StrokePattern::Solid,
            brush: LineBrush::Solid(color),
            outline: None,
        }
    }

    pub const fn dashed(color: Color, width: f32, dash: f32, gap: f32) -> Self {
        Self {
            width,
            pattern: StrokePattern::Dashed { dash, gap },
            brush: LineBrush::Solid(color),
            outline: None,
        }
    }

    pub const fn dotted(color: Color, width: f32, gap: f32) -> Self {
        Self {
            width,
            pattern: StrokePattern::Dotted { gap },
            brush: LineBrush::Solid(color),
            outline: None,
        }
    }

    pub const fn gradient(start: Color, end: Color, width: f32) -> Self {
        Self {
            width,
            pattern: StrokePattern::Solid,
            brush: LineBrush::Gradient { start, end },
            outline: None,
        }
    }

    pub const fn with_outline(mut self, color: Color, thickness: f32) -> Self {
        self.outline = Some((color, thickness));
        self
    }

    pub const fn with_pattern(mut self, pattern: StrokePattern) -> Self {
        self.pattern = pattern;
        self
    }
}

/// Configuration for analytic rounded-rectangle drop shadows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowStyle {
    pub offset_x: i32,
    pub offset_y: i32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
    /// Skips rasterizing shadow pixels strictly hidden under an opaque foreground shape.
    pub cutout_interior: bool,
}

impl ShadowStyle {
    fn blur_and_spread(self) -> (f32, f32) {
        let blur = if self.blur.is_finite() {
            self.blur.max(1.0)
        } else {
            1.0
        };
        let spread = if self.spread.is_finite() {
            self.spread
        } else {
            0.0
        };
        (blur, spread)
    }

    pub(crate) fn paint_bounds(self, rect: Rect) -> Rect {
        let (blur, spread) = self.blur_and_spread();
        let pad = ((blur + spread.max(0.0)).ceil() as i32).saturating_add(1);
        rect.translate(self.offset_x, self.offset_y).inflate(pad)
    }
}

impl Default for ShadowStyle {
    fn default() -> Self {
        Self {
            offset_x: 0,
            offset_y: 6,
            blur: 14.0,
            spread: 0.0,
            color: Color::rgba(0, 0, 0, 105),
            cutout_interior: true,
        }
    }
}

/// An offscreen render layer with z-ordering and global opacity for layered compositing.
#[derive(Debug, Clone)]
pub struct RenderLayer {
    pub z_index: i32,
    pub offset: Point,
    pub opacity: f32,
    pub visible: bool,
    pub buffer: Framebuffer,
}

impl RenderLayer {
    pub fn new(width: u32, height: u32, z_index: i32) -> Result<Self, DimensionError> {
        Ok(Self {
            z_index,
            offset: Point::ZERO,
            opacity: 1.0,
            visible: true,
            buffer: Framebuffer::new(width, height)?,
        })
    }
}

/// Manages multiple render layers and composites them in deterministic ascending `z_index` order.
#[derive(Debug, Default)]
pub struct LayerCompositor {
    layers: Vec<RenderLayer>,
}

impl LayerCompositor {
    pub fn new() -> Self {
        Self { layers: Vec::new() }
    }

    pub fn add_layer(&mut self, layer: RenderLayer) -> usize {
        self.layers.push(layer);
        self.layers.len() - 1
    }

    pub fn layer_mut(&mut self, idx: usize) -> Option<&mut RenderLayer> {
        self.layers.get_mut(idx)
    }

    pub fn clear(&mut self) {
        self.layers.clear();
    }

    /// Composites all visible layers onto `target` sorted by ascending `z_index` (stable order on ties).
    pub fn composite_into(&self, target: &mut Framebuffer) {
        let mut order: Vec<usize> = (0..self.layers.len()).collect();
        order.sort_by_key(|&i| self.layers[i].z_index);
        for idx in order {
            let layer = &self.layers[idx];
            if layer.visible && layer.opacity > 0.0 {
                target.composite_layer(&layer.buffer, layer.offset, layer.opacity);
            }
        }
    }
}

/// Signed distance to a rounded box centered at `(0, 0)` with half-extents `(hx, hy)` and corner radius `r`.
#[inline]
fn sd_rounded_box(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - (hx - r);
    let qy = py.abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn aa_coverage(sdf: f32) -> f32 {
    (0.5 - sdf).clamp(0.0, 1.0)
}

/// Stateful 2D software renderer borrowing a `Framebuffer`.
pub struct Renderer<'a> {
    fb: &'a mut Framebuffer,
    opacity: f32,
}

impl<'a> Renderer<'a> {
    pub fn new(fb: &'a mut Framebuffer) -> Self {
        Self { fb, opacity: 1.0 }
    }

    #[inline]
    pub fn framebuffer(&self) -> &Framebuffer {
        self.fb
    }

    #[inline]
    pub fn framebuffer_mut(&mut self) -> &mut Framebuffer {
        self.fb
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.fb.width()
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.fb.height()
    }

    #[inline]
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    #[inline]
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
    }

    #[inline]
    fn apply_opacity(&self, color: Color) -> Color {
        if (self.opacity - 1.0).abs() < f32::EPSILON {
            color
        } else {
            color.mul_alpha(self.opacity)
        }
    }

    #[inline]
    pub fn push_clip(&mut self, rect: Rect) {
        self.fb.push_clip(rect);
    }

    #[inline]
    pub fn pop_clip(&mut self) {
        self.fb.pop_clip();
    }

    #[inline]
    pub fn current_clip(&self) -> Rect {
        self.fb.current_clip()
    }

    pub fn with_clip<F>(&mut self, rect: Rect, f: F)
    where
        F: FnOnce(&mut Renderer<'_>),
    {
        self.fb.push_clip(rect);
        f(self);
        self.fb.pop_clip();
    }

    /// Clears the clipped area (or entire framebuffer) to `color`.
    pub fn clear(&mut self, color: Color) {
        self.fb.clear(color);
    }

    /// Sets or blends a single pixel at `(x, y)`.
    #[inline]
    pub fn draw_pixel(&mut self, x: i32, y: i32, color: Color) {
        self.fb.blend_pixel(x, y, self.apply_opacity(color));
    }

    /// Fills an axis-aligned rectangle with a solid color or linear/radial gradient.
    pub fn fill_rect(&mut self, rect: Rect, fill: impl Into<Fill>) {
        if rect.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let fill = fill.into();
        match fill {
            Fill::Solid(c) => {
                self.fb.fill_rect_solid(rect, self.apply_opacity(c));
            }
            Fill::Linear(ref grad) => {
                let Some(clipped) = rect.intersect(self.fb.current_clip()) else {
                    return;
                };
                // Precompute a 512-entry LUT for the gradient stops (eliminates per-pixel stop lookup).
                const LUT_LEN: usize = 512;
                let mut lut = [Color::TRANSPARENT; LUT_LEN];
                let mut all_opaque = true;
                for (i, slot) in lut.iter_mut().enumerate() {
                    let t = (i as f32) / ((LUT_LEN - 1) as f32);
                    // Sample along normalized segment by passing a synthetic 1000x1000 rect at start + t*(end-start)
                    let px = rect.x as f32
                        + (grad.start.x + (grad.end.x - grad.start.x) * t)
                            * (rect.width.max(1) as f32);
                    let py = rect.y as f32
                        + (grad.start.y + (grad.end.y - grad.start.y) * t)
                            * (rect.height.max(1) as f32);
                    let c = self.apply_opacity(grad.sample_at(rect, px, py));
                    if c.a < 255 {
                        all_opaque = false;
                    }
                    *slot = c;
                }
                let mut lut_argb = [0u32; LUT_LEN];
                for i in 0..LUT_LEN {
                    lut_argb[i] = lut[i].to_argb_u32();
                }

                let w = (rect.width.max(1)) as f32;
                let h = (rect.height.max(1)) as f32;
                let dx = grad.end.x - grad.start.x;
                let dy = grad.end.y - grad.start.y;
                let len_sq = dx * dx + dy * dy;
                let (dt_dx, dt_dy, t_origin) = if len_sq <= f32::EPSILON {
                    (0.0f32, 0.0f32, 0.0f32)
                } else {
                    let inv = 1.0 / len_sq;
                    let dtdx = (dx / w) * inv;
                    let dtdy = (dy / h) * inv;
                    let u0 = ((clipped.x as f32 + 0.5) - rect.x as f32) / w;
                    let v0 = ((clipped.y as f32 + 0.5) - rect.y as f32) / h;
                    let t0 = ((u0 - grad.start.x) * dx + (v0 - grad.start.y) * dy) * inv;
                    (dtdx, dtdy, t0)
                };

                let stride = self.fb.width() as usize;
                let x0 = clipped.x as usize;
                let cw = clipped.width as usize;
                let y0 = clipped.y as usize;
                let ch = clipped.height as usize;
                let scale = (LUT_LEN - 1) as f32;

                if all_opaque {
                    let pixels = self.fb.as_argb_slice_mut();
                    for row_i in 0..ch {
                        let row = &mut pixels
                            [(y0 + row_i) * stride + x0..(y0 + row_i) * stride + x0 + cw];
                        let mut t = t_origin + (row_i as f32) * dt_dy;
                        for px in row.iter_mut() {
                            let idx = ((t.clamp(0.0, 1.0) * scale + 0.5) as usize).min(LUT_LEN - 1);
                            *px = lut_argb[idx];
                            t += dt_dx;
                        }
                    }
                } else {
                    let pixels = self.fb.as_argb_slice_mut();
                    for row_i in 0..ch {
                        let row = &mut pixels
                            [(y0 + row_i) * stride + x0..(y0 + row_i) * stride + x0 + cw];
                        let mut t = t_origin + (row_i as f32) * dt_dy;
                        for px in row.iter_mut() {
                            let idx = ((t.clamp(0.0, 1.0) * scale + 0.5) as usize).min(LUT_LEN - 1);
                            *px = Color::blend_over_argb(lut[idx], *px);
                            t += dt_dx;
                        }
                    }
                }
                self.fb.mark_dirty(clipped);
            }
            Fill::Radial(_) => {
                let Some(clipped) = rect.intersect(self.fb.current_clip()) else {
                    return;
                };
                let x0 = clipped.x as usize;
                let x1 = x0 + clipped.width as usize;
                let y0 = clipped.y as usize;
                let y1 = y0 + clipped.height as usize;
                for y in y0..y1 {
                    let py = y as f32 + 0.5;
                    for x in x0..x1 {
                        let c = self.apply_opacity(fill.sample_at(rect, x as f32 + 0.5, py));
                        self.fb.blend_pixel_in_bounds(x, y, c);
                    }
                }
                self.fb.mark_dirty(clipped);
            }
        }
    }

    /// Draws the outline of an axis-aligned rectangle with `stroke_width` inside its bounds.
    pub fn stroke_rect(&mut self, rect: Rect, color: Color, stroke_width: u32) {
        if rect.is_empty() || stroke_width == 0 || color.a == 0 || self.opacity <= 0.0 {
            return;
        }
        let c = self.apply_opacity(color);
        let sw = stroke_width.min(rect.width).min(rect.height);
        if sw.saturating_mul(2) >= rect.width || sw.saturating_mul(2) >= rect.height {
            self.fb.fill_rect_solid(rect, c);
            return;
        }
        // Top & bottom bars
        self.fb
            .fill_rect_solid(Rect::new(rect.x, rect.y, rect.width, sw), c);
        if let Some(bot) = Rect::from_edges(
            rect.left(),
            rect.bottom().saturating_sub(sw as i64),
            rect.right(),
            rect.bottom(),
        ) {
            self.fb.fill_rect_solid(bot, c);
        }
        // Left & right bars between top and bottom
        let inner_h = rect.height - sw * 2;
        if inner_h > 0 {
            let inner_top = rect.top().saturating_add(sw as i64);
            let inner_bottom = inner_top.saturating_add(inner_h as i64);
            if let Some(left) = Rect::from_edges(
                rect.left(),
                inner_top,
                rect.left().saturating_add(sw as i64),
                inner_bottom,
            ) {
                self.fb.fill_rect_solid(left, c);
            }
            if let Some(right) = Rect::from_edges(
                rect.right().saturating_sub(sw as i64),
                inner_top,
                rect.right(),
                inner_bottom,
            ) {
                self.fb.fill_rect_solid(right, c);
            }
        }
    }

    /// Fills a rounded rectangle with anti-aliased corners, supporting solid and gradient fills.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, fill: impl Into<Fill>) {
        if rect.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let fill = fill.into();
        let max_r = (rect.width.min(rect.height) as f32) * 0.5;
        let r = if radius.is_finite() {
            radius.clamp(0.0, max_r)
        } else {
            0.0
        };
        if r <= 0.5 {
            self.fill_rect(rect, fill);
            return;
        }
        let Some(clipped) = rect.intersect(self.fb.current_clip()) else {
            return;
        };

        // Fast band-split path for solid colors: avoid SDF math on the flat center band!
        if let Fill::Solid(base_color) = fill {
            let color = self.apply_opacity(base_color);
            if color.a == 0 {
                return;
            }
            let r_ceil = r.ceil() as i32;
            let mid_top = rect.y.saturating_add(r_ceil);
            let mid_bottom = rect.bottom_i32().saturating_sub(r_ceil);
            if mid_bottom > mid_top {
                let mid_rect = Rect::new(
                    rect.x,
                    mid_top,
                    rect.width,
                    (mid_bottom as i64 - mid_top as i64) as u32,
                );
                self.fb.fill_rect_solid(mid_rect, color);
            }
            let cx = rect.x as f32 + (rect.width as f32) * 0.5;
            let cy = rect.y as f32 + (rect.height as f32) * 0.5;
            let hx = (rect.width as f32) * 0.5;
            let hy = (rect.height as f32) * 0.5;

            let left_inner = rect.x.saturating_add(r_ceil);
            let right_inner = rect.right_i32().saturating_sub(r_ceil);

            let y0 = clipped.y;
            let y1 = clipped.bottom_i32();
            for py_i in y0..y1 {
                if py_i >= mid_top && py_i < mid_bottom {
                    continue;
                }
                let py = py_i as f32 + 0.5 - cy;
                // Flat interior span between left and right corner arcs.
                if right_inner > left_inner {
                    let span = Rect::new(left_inner, py_i, (right_inner - left_inner) as u32, 1);
                    self.fb.fill_rect_solid(span, color);
                }
                // Left corner region
                let lx0 = clipped.x;
                let lx1 = left_inner.min(clipped.right_i32());
                for px_i in lx0..lx1 {
                    let px = px_i as f32 + 0.5 - cx;
                    let cov = aa_coverage(sd_rounded_box(px, py, hx, hy, r));
                    if cov > 0.0 {
                        let c = if cov >= 0.999 {
                            color
                        } else {
                            color.mul_alpha(cov)
                        };
                        self.fb
                            .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                    }
                }
                // Right corner region
                let rx0 = right_inner.max(clipped.x).max(lx1);
                let rx1 = clipped.right_i32();
                for px_i in rx0..rx1 {
                    let px = px_i as f32 + 0.5 - cx;
                    let cov = aa_coverage(sd_rounded_box(px, py, hx, hy, r));
                    if cov > 0.0 {
                        let c = if cov >= 0.999 {
                            color
                        } else {
                            color.mul_alpha(cov)
                        };
                        self.fb
                            .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                    }
                }
            }
            self.fb.mark_dirty(clipped);
            return;
        }

        // Gradient rounded rect path.
        let cx = rect.x as f32 + (rect.width as f32) * 0.5;
        let cy = rect.y as f32 + (rect.height as f32) * 0.5;
        let hx = (rect.width as f32) * 0.5;
        let hy = (rect.height as f32) * 0.5;
        for py_i in clipped.y..clipped.bottom_i32() {
            let fy = py_i as f32 + 0.5;
            let dy = fy - cy;
            for px_i in clipped.x..clipped.right_i32() {
                let fx = px_i as f32 + 0.5;
                let cov = aa_coverage(sd_rounded_box(fx - cx, dy, hx, hy, r));
                if cov > 0.0 {
                    let c = self
                        .apply_opacity(fill.sample_at(rect, fx, fy))
                        .mul_alpha(cov);
                    self.fb
                        .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws an anti-aliased rounded rectangle outline.
    pub fn stroke_rounded_rect(
        &mut self,
        rect: Rect,
        radius: f32,
        color: Color,
        stroke_width: f32,
    ) {
        if rect.is_empty()
            || !stroke_width.is_finite()
            || stroke_width <= 0.0
            || color.a == 0
            || self.opacity <= 0.0
        {
            return;
        }
        let max_r = (rect.width.min(rect.height) as f32) * 0.5;
        let r = if radius.is_finite() {
            radius.clamp(0.0, max_r)
        } else {
            0.0
        };
        if r <= 0.5 {
            self.stroke_rect(rect, color, stroke_width.round().max(1.0) as u32);
            return;
        }
        let Some(clipped) = rect.intersect(self.fb.current_clip()) else {
            return;
        };
        let base_c = self.apply_opacity(color);
        let cx = rect.x as f32 + (rect.width as f32) * 0.5;
        let cy = rect.y as f32 + (rect.height as f32) * 0.5;
        let hx = (rect.width as f32) * 0.5;
        let hy = (rect.height as f32) * 0.5;
        let sw = stroke_width;

        // Fast skip rectangle strictly inside the border.
        let pad_in = (r.max(sw).ceil() as i32).saturating_add(1);
        let inner_x0 = rect.x.saturating_add(pad_in);
        let inner_x1 = rect.right_i32().saturating_sub(pad_in);
        let inner_y0 = rect.y.saturating_add(pad_in);
        let inner_y1 = rect.bottom_i32().saturating_sub(pad_in);

        for py_i in clipped.y..clipped.bottom_i32() {
            let dy = py_i as f32 + 0.5 - cy;
            let in_mid_y = py_i >= inner_y0 && py_i < inner_y1 && inner_x1 > inner_x0;
            if in_mid_y {
                // O(1) skip of the entire interior span — only evaluate left & right border strips!
                let left_end = inner_x0.min(clipped.right_i32());
                for px_i in clipped.x..left_end {
                    let dx = px_i as f32 + 0.5 - cx;
                    let dist = sd_rounded_box(dx, dy, hx, hy, r);
                    let cov = aa_coverage(dist).min(aa_coverage(-dist - sw));
                    if cov > 0.0 {
                        self.fb.blend_pixel_in_bounds(
                            px_i as usize,
                            py_i as usize,
                            base_c.mul_alpha(cov),
                        );
                    }
                }
                let right_start = inner_x1.max(clipped.x).max(left_end);
                for px_i in right_start..clipped.right_i32() {
                    let dx = px_i as f32 + 0.5 - cx;
                    let dist = sd_rounded_box(dx, dy, hx, hy, r);
                    let cov = aa_coverage(dist).min(aa_coverage(-dist - sw));
                    if cov > 0.0 {
                        self.fb.blend_pixel_in_bounds(
                            px_i as usize,
                            py_i as usize,
                            base_c.mul_alpha(cov),
                        );
                    }
                }
            } else {
                for px_i in clipped.x..clipped.right_i32() {
                    let dx = px_i as f32 + 0.5 - cx;
                    let dist = sd_rounded_box(dx, dy, hx, hy, r);
                    let cov = aa_coverage(dist).min(aa_coverage(-dist - sw));
                    if cov > 0.0 {
                        self.fb.blend_pixel_in_bounds(
                            px_i as usize,
                            py_i as usize,
                            base_c.mul_alpha(cov),
                        );
                    }
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Fills an anti-aliased circle centered at `(cx, cy)` with radius `radius`.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, fill: impl Into<Fill>) {
        if !cx.is_finite()
            || !cy.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || self.opacity <= 0.0
        {
            return;
        }
        let bounds = Rect::new(
            (cx - radius - 1.0).floor() as i32,
            (cy - radius - 1.0).floor() as i32,
            ((radius * 2.0) + 3.0).ceil() as u32,
            ((radius * 2.0) + 3.0).ceil() as u32,
        );
        let Some(clipped) = bounds.intersect(self.fb.current_clip()) else {
            return;
        };
        let fill = fill.into();
        let grad_bounds = Rect::new(
            (cx - radius).floor() as i32,
            (cy - radius).floor() as i32,
            (radius * 2.0).ceil().max(1.0) as u32,
            (radius * 2.0).ceil().max(1.0) as u32,
        );
        for py_i in clipped.y..clipped.bottom_i32() {
            let fy = py_i as f32 + 0.5;
            let dy = fy - cy;
            for px_i in clipped.x..clipped.right_i32() {
                let fx = px_i as f32 + 0.5;
                let dx = fx - cx;
                let d = (dx * dx + dy * dy).sqrt() - radius;
                let cov = aa_coverage(d);
                if cov > 0.0 {
                    let c = self
                        .apply_opacity(fill.sample_at(grad_bounds, fx, fy))
                        .mul_alpha(cov);
                    self.fb
                        .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws an anti-aliased circle outline centered at `(cx, cy)`.
    pub fn stroke_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: Color,
        stroke_width: f32,
    ) {
        if !cx.is_finite()
            || !cy.is_finite()
            || !radius.is_finite()
            || !stroke_width.is_finite()
            || radius <= 0.0
            || stroke_width <= 0.0
            || color.a == 0
            || self.opacity <= 0.0
        {
            return;
        }
        let half_w = stroke_width * 0.5;
        let outer = radius + half_w;
        let bounds = Rect::new(
            (cx - outer - 1.0).floor() as i32,
            (cy - outer - 1.0).floor() as i32,
            ((outer * 2.0) + 3.0).ceil() as u32,
            ((outer * 2.0) + 3.0).ceil() as u32,
        );
        let Some(clipped) = bounds.intersect(self.fb.current_clip()) else {
            return;
        };
        let base_c = self.apply_opacity(color);
        for py_i in clipped.y..clipped.bottom_i32() {
            let dy = py_i as f32 + 0.5 - cy;
            for px_i in clipped.x..clipped.right_i32() {
                let dx = px_i as f32 + 0.5 - cx;
                let dist_to_ring = ((dx * dx + dy * dy).sqrt() - radius).abs() - half_w;
                let cov = aa_coverage(dist_to_ring);
                if cov > 0.0 {
                    self.fb.blend_pixel_in_bounds(
                        px_i as usize,
                        py_i as usize,
                        base_c.mul_alpha(cov),
                    );
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Paints the track and its clockwise fill in one pass so translucent colors
    /// are not double-blended at the track edges.
    pub(crate) fn draw_meter_ring(
        &mut self,
        bounds: Rect,
        fraction: f32,
        track: Color,
        fill: Color,
    ) {
        use std::f32::consts::TAU;

        if self.opacity <= 0.0 {
            return;
        }
        let Some(clipped) = bounds.intersect(self.fb.current_clip()) else {
            return;
        };
        let diameter = bounds.width.min(bounds.height) as f32;
        let outer = diameter * 0.5;
        let thickness = (diameter * 0.10).clamp(1.0, outer.max(1.0));
        let inner = (outer - thickness).max(0.0);
        let cx = bounds.x as f32 + bounds.width as f32 * 0.5;
        let cy = bounds.y as f32 + bounds.height as f32 * 0.5;
        let min_sq = (inner - 1.0).max(0.0).powi(2);
        let max_sq = (outer + 1.0).powi(2);
        let sweep = fraction * TAU;
        for y in clipped.y..clipped.bottom_i32() {
            let dy = y as f32 + 0.5 - cy;
            for x in clipped.x..clipped.right_i32() {
                let dx = x as f32 + 0.5 - cx;
                let dsq = dx * dx + dy * dy;
                if dsq < min_sq || dsq > max_sq {
                    continue;
                }
                let radius = dsq.sqrt();
                let mut d = radius - outer;
                if inner > 0.0 {
                    d = d.max(inner - radius);
                }
                let coverage = aa_coverage(d);
                if coverage <= 0.0 {
                    continue;
                }
                let color = if fraction <= 0.0 {
                    track
                } else if fraction >= 1.0 {
                    fill
                } else {
                    let angle = dx.atan2(-dy).rem_euclid(TAU);
                    let angular_distance = if angle <= sweep {
                        -angle.min(sweep - angle)
                    } else {
                        (angle - sweep).min(TAU - angle)
                    };
                    track.lerp(fill, aa_coverage(angular_distance * radius))
                };
                if color.a > 0 {
                    self.fb.blend_pixel_in_bounds(
                        x as usize,
                        y as usize,
                        self.apply_opacity(color).mul_alpha(coverage),
                    );
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Fills an anti-aliased ellipse inscribed within `rect`.
    pub fn fill_ellipse(&mut self, rect: Rect, fill: impl Into<Fill>) {
        if rect.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let Some(clipped) = rect.intersect(self.fb.current_clip()) else {
            return;
        };
        let fill = fill.into();
        let rx = (rect.width as f32) * 0.5;
        let ry = (rect.height as f32) * 0.5;
        let cx = rect.x as f32 + rx;
        let cy = rect.y as f32 + ry;
        let inv_rx = 1.0 / rx.max(0.5);
        let inv_ry = 1.0 / ry.max(0.5);

        for py_i in clipped.y..clipped.bottom_i32() {
            let fy = py_i as f32 + 0.5;
            let ny = (fy - cy) * inv_ry;
            for px_i in clipped.x..clipped.right_i32() {
                let fx = px_i as f32 + 0.5;
                let nx = (fx - cx) * inv_rx;
                // Approximate pixel-space signed distance using ellipse gradient magnitude.
                let f = nx * nx + ny * ny - 1.0;
                let gx = 2.0 * nx * inv_rx;
                let gy = 2.0 * ny * inv_ry;
                let grad = (gx * gx + gy * gy).sqrt().max(1e-4);
                let sd = f / grad;
                let cov = aa_coverage(sd);
                if cov > 0.0 {
                    let c = self
                        .apply_opacity(fill.sample_at(rect, fx, fy))
                        .mul_alpha(cov);
                    self.fb
                        .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws an anti-aliased ellipse outline inscribed within `rect`.
    pub fn stroke_ellipse(&mut self, rect: Rect, color: Color, stroke_width: f32) {
        if rect.is_empty()
            || !stroke_width.is_finite()
            || stroke_width <= 0.0
            || color.a == 0
            || self.opacity <= 0.0
        {
            return;
        }
        let half_w = stroke_width * 0.5;
        let expanded = rect.inflate(half_w.ceil() as i32 + 1);
        let Some(clipped) = expanded.intersect(self.fb.current_clip()) else {
            return;
        };
        let base_c = self.apply_opacity(color);
        let rx = ((rect.width as f32) * 0.5 - half_w).max(0.5);
        let ry = ((rect.height as f32) * 0.5 - half_w).max(0.5);
        let cx = rect.x as f32 + (rect.width as f32) * 0.5;
        let cy = rect.y as f32 + (rect.height as f32) * 0.5;
        let inv_rx = 1.0 / rx;
        let inv_ry = 1.0 / ry;

        for py_i in clipped.y..clipped.bottom_i32() {
            let fy = py_i as f32 + 0.5;
            let ny = (fy - cy) * inv_ry;
            for px_i in clipped.x..clipped.right_i32() {
                let fx = px_i as f32 + 0.5;
                let nx = (fx - cx) * inv_rx;
                let f = nx * nx + ny * ny - 1.0;
                let gx = 2.0 * nx * inv_rx;
                let gy = 2.0 * ny * inv_ry;
                let grad = (gx * gx + gy * gy).sqrt().max(1e-4);
                let sd = (f / grad).abs() - half_w;
                let cov = aa_coverage(sd);
                if cov > 0.0 {
                    self.fb.blend_pixel_in_bounds(
                        px_i as usize,
                        py_i as usize,
                        base_c.mul_alpha(cov),
                    );
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws a styled line segment supporting solid, dashed, dotted, variable-width,
    /// gradient-colored, and outlined strokes.
    pub fn draw_line(&mut self, p0: PointF, p1: PointF, style: LineStyle) {
        if !p0.x.is_finite()
            || !p0.y.is_finite()
            || !p1.x.is_finite()
            || !p1.y.is_finite()
            || !style.width.is_finite()
            || style.width <= 0.0
            || self.opacity <= 0.0
        {
            return;
        }
        // If outlined, draw the wider outline pass first underneath the main stroke.
        if let Some((outline_color, outline_thickness)) = style.outline {
            if outline_thickness > 0.0 && outline_color.a > 0 {
                let outline_style = LineStyle {
                    width: style.width + outline_thickness * 2.0,
                    pattern: style.pattern,
                    brush: LineBrush::Solid(outline_color),
                    outline: None,
                };
                self.draw_line_core(p0, p1, outline_style);
            }
        }
        self.draw_line_core(p0, p1, style);
    }

    fn draw_line_core(&mut self, p0: PointF, p1: PointF, style: LineStyle) {
        let dx = p1.x - p0.x;
        let dy = p1.y - p0.y;
        let len = (dx * dx + dy * dy).sqrt();
        let half_w = (style.width * 0.5).max(0.5);

        if len < 1e-4 {
            self.fill_circle(p0.x, p0.y, half_w, style.brush.sample(0.0));
            return;
        }

        let min_x = (p0.x.min(p1.x) - half_w - 1.5).floor() as i32;
        let min_y = (p0.y.min(p1.y) - half_w - 1.5).floor() as i32;
        let max_x = (p0.x.max(p1.x) + half_w + 2.5).ceil() as i32;
        let max_y = (p0.y.max(p1.y) + half_w + 2.5).ceil() as i32;
        let Some(bounds) = Rect::from_edges(min_x as i64, min_y as i64, max_x as i64, max_y as i64)
        else {
            return;
        };
        let Some(clipped) = bounds.intersect(self.fb.current_clip()) else {
            return;
        };

        let ux = dx / len;
        let uy = dy / len;

        for py_i in clipped.y..clipped.bottom_i32() {
            let py = py_i as f32 + 0.5;
            for px_i in clipped.x..clipped.right_i32() {
                let px = px_i as f32 + 0.5;
                let rx = px - p0.x;
                let ry = py - p0.y;
                let proj = rx * ux + ry * uy;
                let clamped_proj = proj.clamp(0.0, len);
                let cx = p0.x + ux * clamped_proj;
                let cy = p0.y + uy * clamped_proj;
                let dist = ((px - cx) * (px - cx) + (py - cy) * (py - cy)).sqrt();
                if dist > half_w + 1.0 {
                    continue;
                }

                let cov = match style.pattern {
                    StrokePattern::Solid => aa_coverage(dist - half_w),
                    StrokePattern::Dashed { dash, gap } => {
                        let d_len = dash.max(1.0);
                        let g_len = gap.max(1.0);
                        let period = d_len + g_len;
                        let s = clamped_proj % period;
                        if s <= d_len {
                            let edge_cov = (s.min(d_len - s) + 0.5).clamp(0.0, 1.0);
                            aa_coverage(dist - half_w).min(edge_cov)
                        } else {
                            0.0
                        }
                    }
                    StrokePattern::Dotted { gap } => {
                        let step = (style.width + gap.max(1.0)).max(2.0);
                        let dot_idx = (proj / step).round().max(0.0);
                        let dot_pos = (dot_idx * step).min(len);
                        let dcx = p0.x + ux * dot_pos;
                        let dcy = p0.y + uy * dot_pos;
                        let dot_dist = ((px - dcx) * (px - dcx) + (py - dcy) * (py - dcy)).sqrt();
                        aa_coverage(dot_dist - half_w)
                    }
                };

                if cov > 0.0 {
                    let t = (clamped_proj / len).clamp(0.0, 1.0);
                    let c = self.apply_opacity(style.brush.sample(t)).mul_alpha(cov);
                    self.fb
                        .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws an analytic soft drop shadow around a rounded rectangle.
    pub fn draw_shadow(&mut self, rect: Rect, radius: f32, shadow: ShadowStyle) {
        if rect.is_empty() || shadow.color.a == 0 || self.opacity <= 0.0 {
            return;
        }
        let (blur, spread) = shadow.blur_and_spread();
        let shifted = rect.translate(shadow.offset_x, shadow.offset_y);
        let outer = shadow.paint_bounds(rect);
        let Some(clipped) = outer.intersect(self.fb.current_clip()) else {
            return;
        };

        let base_c = self.apply_opacity(shadow.color);
        let max_r = (rect.width.min(rect.height) as f32) * 0.5;
        let clamped_r = if radius.is_finite() {
            radius.clamp(0.0, max_r)
        } else {
            0.0
        };
        let r = (clamped_r + spread.max(0.0)).max(0.0);

        let cx = shifted.x as f32 + (shifted.width as f32) * 0.5;
        let cy = shifted.y as f32 + (shifted.height as f32) * 0.5;
        let hx = (shifted.width as f32) * 0.5 + spread;
        let hy = (shifted.height as f32) * 0.5 + spread;

        // Optional interior cutout skipping pixels strictly under the opaque host rectangle.
        let cut_pad = (clamped_r.ceil() as u32).saturating_add(1);
        let cut_double = cut_pad.saturating_mul(2);
        let cut_rect =
            if shadow.cutout_interior && rect.width > cut_double && rect.height > cut_double {
                Some(Rect::new(
                    rect.x.saturating_add(cut_pad as i32),
                    rect.y.saturating_add(cut_pad as i32),
                    rect.width - cut_double,
                    rect.height - cut_double,
                ))
            } else {
                None
            };

        let inv_blur = 1.0 / blur;
        for py_i in clipped.y..clipped.bottom_i32() {
            let dy = py_i as f32 + 0.5 - cy;
            let cut_span = cut_rect.and_then(|cr| {
                if py_i >= cr.y && py_i < cr.bottom_i32() {
                    Some((cr.x, cr.right_i32()))
                } else {
                    None
                }
            });
            let ranges = if let Some((cx0, cx1)) = cut_span {
                [
                    (clipped.x, cx0.min(clipped.right_i32())),
                    (cx1.max(clipped.x), clipped.right_i32()),
                ]
            } else {
                [(clipped.x, clipped.right_i32()), (0, 0)]
            };
            for (rx0, rx1) in ranges {
                if rx1 <= rx0 {
                    continue;
                }
                for px_i in rx0..rx1 {
                    let dx = px_i as f32 + 0.5 - cx;
                    let sd = sd_rounded_box(dx, dy, hx, hy, r);
                    if sd >= blur {
                        continue;
                    }
                    let t = 1.0 - ((sd + blur * 0.35) * inv_blur / 1.35).clamp(0.0, 1.0);
                    let falloff = t * t * (3.0 - 2.0 * t);
                    if falloff > 0.004 {
                        let c = base_c.mul_alpha(falloff);
                        self.fb
                            .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                    }
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws text starting at `pos`.
    pub fn draw_text(&mut self, pos: Point, text: &str, style: FontStyle, color: Color) {
        font::draw_text(self.fb, pos, text, style, self.apply_opacity(color));
    }

    /// Draws aligned, clipped text inside `rect`.
    pub fn draw_text_in_rect(
        &mut self,
        rect: Rect,
        text: &str,
        h_align: TextAlign,
        v_align: VerticalAlign,
        style: FontStyle,
        color: Color,
    ) {
        font::draw_text_in_rect(
            self.fb,
            rect,
            text,
            h_align,
            v_align,
            style,
            self.apply_opacity(color),
        );
    }

    /// Draws word-wrapped text clipped inside `rect`.
    pub fn draw_text_wrapped(&mut self, rect: Rect, text: &str, style: FontStyle, color: Color) {
        if rect.is_empty() || text.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let lines = font::wrap_text(text, rect.width, style);
        let line_h = style.line_height() as i32;
        let c = self.apply_opacity(color);
        self.fb.push_clip(rect);
        for (i, line) in lines.iter().enumerate() {
            let y = rect.y + (i as i32) * line_h;
            if y >= rect.bottom_i32() {
                break;
            }
            font::draw_text(self.fb, Point::new(rect.x, y), line, style, c);
        }
        self.fb.pop_clip();
    }

    /// Renders an `Image` at its native 1:1 size at `pos`, alpha-blending transparent pixels.
    pub fn draw_image_at(&mut self, image: &Image, pos: Point) {
        let dst = Rect::new(pos.x, pos.y, image.width(), image.height());
        self.draw_image(image, dst, ScaleMode::Nearest);
    }

    /// Renders an `Image` scaled into `dst` using `ScaleMode::Nearest` or `ScaleMode::Bilinear`,
    /// accurately alpha-blending transparent pixels over existing framebuffer content.
    pub fn draw_image(&mut self, image: &Image, dst: Rect, mode: ScaleMode) {
        if dst.is_empty() || self.opacity <= 0.0 {
            return;
        }
        let Some(clipped) = dst.intersect(self.fb.current_clip()) else {
            return;
        };

        let img_w = image.width();
        let img_h = image.height();
        let full_opacity = (self.opacity - 1.0).abs() < f32::EPSILON;

        // Fast 1:1 blit path when unscaled.
        if dst.width == img_w && dst.height == img_h {
            let src_pixels = image.pixels_rgba();
            let src_stride = img_w as usize;
            let dst_stride = self.fb.width() as usize;
            let dst_x0 = clipped.x as usize;
            let cw = clipped.width as usize;
            let sx0 = (clipped.x as i64 - dst.x as i64) as usize;
            let pixels = self.fb.as_argb_slice_mut();
            let op = self.opacity;

            for py_i in clipped.y..clipped.bottom_i32() {
                let sy = (py_i as i64 - dst.y as i64) as usize;
                let dst_row = &mut pixels[(py_i as usize) * dst_stride + dst_x0
                    ..(py_i as usize) * dst_stride + dst_x0 + cw];
                let src_base = (sy * src_stride + sx0) * 4;
                let src_row = &src_pixels[src_base..src_base + cw * 4];
                if full_opacity {
                    for (d, sp) in dst_row.iter_mut().zip(src_row.as_chunks::<4>().0) {
                        let a = sp[3];
                        if a == 255 {
                            *d = 0xFF00_0000
                                | ((sp[0] as u32) << 16)
                                | ((sp[1] as u32) << 8)
                                | (sp[2] as u32);
                        } else if a > 0 {
                            *d = Color::blend_over_argb(Color::rgba(sp[0], sp[1], sp[2], a), *d);
                        }
                    }
                } else {
                    for (d, sp) in dst_row.iter_mut().zip(src_row.as_chunks::<4>().0) {
                        let a = sp[3];
                        if a > 0 {
                            let c = Color::rgba(sp[0], sp[1], sp[2], a).mul_alpha(op);
                            *d = Color::blend_over_argb(c, *d);
                        }
                    }
                }
            }
            self.fb.mark_dirty(clipped);
            return;
        }

        // Scaled rendering path.
        let scale_x = (img_w as f32) / (dst.width as f32);
        let scale_y = (img_h as f32) / (dst.height as f32);
        match mode {
            ScaleMode::Nearest => {
                let src_pixels = image.pixels_rgba();
                let stride = img_w as usize;
                let x_map: Vec<usize> = (clipped.x..clipped.right_i32())
                    .map(|px_i| {
                        let fx = ((px_i as i64 - dst.x as i64) as f32 + 0.5) * scale_x;
                        (fx.floor() as i64).clamp(0, (img_w as i64) - 1) as usize
                    })
                    .collect();
                for py_i in clipped.y..clipped.bottom_i32() {
                    let fy = ((py_i as i64 - dst.y as i64) as f32 + 0.5) * scale_y;
                    let sy = (fy.floor() as i64).clamp(0, (img_h as i64) - 1) as usize;
                    let row_base = sy * stride;
                    for (i, px_i) in (clipped.x..clipped.right_i32()).enumerate() {
                        let o = (row_base + x_map[i]) * 4;
                        let a = src_pixels[o + 3];
                        if a == 0 {
                            continue;
                        }
                        let mut c =
                            Color::rgba(src_pixels[o], src_pixels[o + 1], src_pixels[o + 2], a);
                        if !full_opacity {
                            c = c.mul_alpha(self.opacity);
                        }
                        self.fb
                            .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                    }
                }
            }
            ScaleMode::Bilinear => {
                for py_i in clipped.y..clipped.bottom_i32() {
                    let fy = ((py_i as i64 - dst.y as i64) as f32 + 0.5) * scale_y;
                    for px_i in clipped.x..clipped.right_i32() {
                        let fx = ((px_i as i64 - dst.x as i64) as f32 + 0.5) * scale_x;
                        let mut c = image.sample(fx, fy, ScaleMode::Bilinear);
                        if c.a == 0 {
                            continue;
                        }
                        if !full_opacity {
                            c = c.mul_alpha(self.opacity);
                        }
                        self.fb
                            .blend_pixel_in_bounds(px_i as usize, py_i as usize, c);
                    }
                }
            }
        }
        self.fb.mark_dirty(clipped);
    }

    /// Draws a checkerboard pattern (useful for transparent image backdrops).
    pub fn draw_checkerboard(&mut self, rect: Rect, cell_size: u32, light: Color, dark: Color) {
        if rect.is_empty() || cell_size == 0 {
            return;
        }
        let Some(clipped) = rect.intersect(self.fb.current_clip()) else {
            return;
        };
        let cs = cell_size as i64;
        let l = self.apply_opacity(light);
        let d = self.apply_opacity(dark);
        for py_i in clipped.y..clipped.bottom_i32() {
            let cy = (py_i as i64 - rect.y as i64).div_euclid(cs);
            for px_i in clipped.x..clipped.right_i32() {
                let cx = (px_i as i64 - rect.x as i64).div_euclid(cs);
                let col = if ((cx + cy) & 1) == 0 { l } else { d };
                self.fb
                    .blend_pixel_in_bounds(px_i as usize, py_i as usize, col);
            }
        }
        self.fb.mark_dirty(clipped);
    }
}
