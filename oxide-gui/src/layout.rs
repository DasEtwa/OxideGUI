//! Reusable layout engine supporting horizontal/vertical flex boxes, absolute positioning,
//! grids, padding, margins, alignment, min/max dimensions, nested containers, and responsive resizing.

use std::collections::HashMap;

use crate::math::{Edges, Point, Rect};

/// Main axis direction for `FlexLayout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Horizontal,
    Vertical,
}

/// Cross-axis alignment inside a flex container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    Start,
    Center,
    End,
    #[default]
    Stretch,
}

/// Main-axis distribution inside a flex container when leftover space remains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

/// Per-item sizing rules, margins, min/max bounds, and flex weights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeConstraint {
    pub min_width: u32,
    pub max_width: u32,
    pub min_height: u32,
    pub max_height: u32,
    pub preferred_width: Option<u32>,
    pub preferred_height: Option<u32>,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub margin: Edges,
}

impl Default for SizeConstraint {
    fn default() -> Self {
        Self {
            min_width: 0,
            max_width: u32::MAX,
            min_height: 0,
            max_height: u32::MAX,
            preferred_width: None,
            preferred_height: None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            margin: Edges::ZERO,
        }
    }
}

impl SizeConstraint {
    pub fn fixed(width: u32, height: u32) -> Self {
        Self {
            min_width: width,
            max_width: width,
            min_height: height,
            max_height: height,
            preferred_width: Some(width),
            preferred_height: Some(height),
            flex_grow: 0.0,
            flex_shrink: 0.0,
            margin: Edges::ZERO,
        }
    }

    pub fn flex(grow: f32) -> Self {
        Self {
            flex_grow: grow.max(0.0),
            ..Self::default()
        }
    }

    pub fn width(mut self, w: u32) -> Self {
        self.preferred_width = Some(w);
        self
    }

    pub fn height(mut self, h: u32) -> Self {
        self.preferred_height = Some(h);
        self
    }

    pub fn min_size(mut self, w: u32, h: u32) -> Self {
        self.min_width = w;
        self.min_height = h;
        self
    }

    pub fn max_size(mut self, w: u32, h: u32) -> Self {
        self.max_width = w;
        self.max_height = h;
        self
    }

    pub fn margin(mut self, margin: Edges) -> Self {
        self.margin = margin;
        self
    }

    pub fn grow(mut self, grow: f32) -> Self {
        self.flex_grow = grow.max(0.0);
        self
    }

    pub fn shrink(mut self, shrink: f32) -> Self {
        self.flex_shrink = shrink.max(0.0);
        self
    }

    #[inline]
    fn clamp_w(self, w: i64) -> u32 {
        let min_w = self.min_width as i64;
        let max_w = (self.max_width as i64).max(min_w);
        w.clamp(min_w, max_w) as u32
    }

    #[inline]
    fn clamp_h(self, h: i64) -> u32 {
        let min_h = self.min_height as i64;
        let max_h = (self.max_height as i64).max(min_h);
        h.clamp(min_h, max_h) as u32
    }
}

/// Horizontal or vertical flex layout solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlexLayout {
    pub direction: Direction,
    pub padding: Edges,
    pub spacing: i32,
    pub align: Align,
    pub justify: Justify,
}

impl Default for FlexLayout {
    fn default() -> Self {
        Self {
            direction: Direction::Vertical,
            padding: Edges::ZERO,
            spacing: 0,
            align: Align::Stretch,
            justify: Justify::Start,
        }
    }
}

impl FlexLayout {
    pub fn horizontal() -> Self {
        Self {
            direction: Direction::Horizontal,
            ..Self::default()
        }
    }

    pub fn vertical() -> Self {
        Self {
            direction: Direction::Vertical,
            ..Self::default()
        }
    }

    pub fn padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    pub fn spacing(mut self, spacing: i32) -> Self {
        self.spacing = spacing.max(0);
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn justify(mut self, justify: Justify) -> Self {
        self.justify = justify;
        self
    }

    /// Computes child rectangles inside `bounds` for `items`.
    pub fn compute(&self, bounds: Rect, items: &[SizeConstraint]) -> Vec<Rect> {
        if items.is_empty() {
            return Vec::new();
        }
        let inner = bounds.inset(self.padding);
        let n = items.len();
        let total_gaps = (self.spacing.max(0) as i64) * ((n.saturating_sub(1)) as i64);

        let is_horiz = self.direction == Direction::Horizontal;
        let avail_main = if is_horiz {
            inner.width as i64
        } else {
            inner.height as i64
        };
        let avail_cross = if is_horiz {
            inner.height as i64
        } else {
            inner.width as i64
        };

        // Compute initial flex basis & margin sum.
        let mut bases: Vec<f64> = Vec::with_capacity(n);
        let mut total_margins: i64 = 0;
        for item in items {
            let m_main = if is_horiz {
                item.margin.horizontal() as i64
            } else {
                item.margin.vertical() as i64
            };
            total_margins += m_main;
            let base = if is_horiz {
                match item.preferred_width {
                    Some(pw) => item.clamp_w(pw as i64) as f64,
                    None if item.flex_grow > 0.0 => 0.0,
                    None => item.min_width as f64,
                }
            } else {
                match item.preferred_height {
                    Some(ph) => item.clamp_h(ph as i64) as f64,
                    None if item.flex_grow > 0.0 => 0.0,
                    None => item.min_height as f64,
                }
            };
            bases.push(base);
        }

        let mut sizes = bases.clone();
        let target_main = (avail_main - total_gaps - total_margins) as f64;
        let used_base: f64 = bases.iter().sum();
        let free_space = target_main - used_base;

        // Iterative flex grow/shrink distribution honoring per-item min/max clamps (CSS flex resolve).
        if free_space > 0.0 {
            let mut locked: Vec<bool> = items.iter().map(|it| it.flex_grow <= 0.0).collect();
            for _ in 0..=n {
                let locked_sum: f64 = sizes
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| locked[i])
                    .map(|(_, &s)| s)
                    .sum();
                let unlocked_base_sum: f64 = bases
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| !locked[i])
                    .map(|(_, &b)| b)
                    .sum();
                let total_grow: f64 = items
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| !locked[i])
                    .map(|(_, it)| it.flex_grow.max(0.0) as f64)
                    .sum();
                if total_grow <= 1e-6 {
                    break;
                }
                let rem = (target_main - locked_sum - unlocked_base_sum).max(0.0);
                let mut total_violation = 0.0f64;
                let mut candidates = vec![0.0f64; n];
                let mut violations = vec![0i8; n]; // -1 = hit min, +1 = hit max

                for (i, item) in items.iter().enumerate() {
                    if locked[i] {
                        continue;
                    }
                    let min_m = if is_horiz {
                        item.min_width as f64
                    } else {
                        item.min_height as f64
                    };
                    let max_m = (if is_horiz {
                        item.max_width as f64
                    } else {
                        item.max_height as f64
                    })
                    .max(min_m);
                    let raw = bases[i] + rem * (item.flex_grow as f64 / total_grow);
                    let clamped = raw.clamp(min_m, max_m);
                    candidates[i] = clamped;
                    let diff = clamped - raw;
                    total_violation += diff;
                    if diff > 1e-6 {
                        violations[i] = -1;
                    } else if diff < -1e-6 {
                        violations[i] = 1;
                    }
                }

                if violations.iter().all(|&v| v == 0) {
                    for i in 0..n {
                        if !locked[i] {
                            sizes[i] = candidates[i];
                        }
                    }
                    break;
                }

                let mut froze_any = false;
                for i in 0..n {
                    if locked[i] {
                        continue;
                    }
                    let freeze = if total_violation > 1e-6 {
                        violations[i] == -1
                    } else if total_violation < -1e-6 {
                        violations[i] == 1
                    } else {
                        violations[i] != 0
                    };
                    if freeze {
                        sizes[i] = candidates[i];
                        locked[i] = true;
                        froze_any = true;
                    }
                }
                if !froze_any {
                    for i in 0..n {
                        if !locked[i] {
                            sizes[i] = candidates[i];
                        }
                    }
                    break;
                }
            }
        } else if free_space < 0.0 {
            let mut deficit = -free_space;
            let mut locked = vec![false; n];
            for _ in 0..n {
                let total_shrink: f64 = items
                    .iter()
                    .enumerate()
                    .filter(|&(i, _)| !locked[i])
                    .map(|(_, it)| it.flex_shrink.max(0.0) as f64)
                    .sum();
                if total_shrink <= 1e-6 || deficit <= 0.5 {
                    break;
                }
                let mut any_clamped = false;
                let mut reduced = 0.0;
                for (i, item) in items.iter().enumerate() {
                    if locked[i] || item.flex_shrink <= 0.0 {
                        continue;
                    }
                    let share = deficit * (item.flex_shrink as f64 / total_shrink);
                    let min_m = if is_horiz {
                        item.min_width as f64
                    } else {
                        item.min_height as f64
                    };
                    if sizes[i] - share <= min_m {
                        reduced += (sizes[i] - min_m).max(0.0);
                        sizes[i] = min_m;
                        locked[i] = true;
                        any_clamped = true;
                    } else {
                        sizes[i] -= share;
                        reduced += share;
                    }
                }
                deficit -= reduced;
                if !any_clamped {
                    break;
                }
            }
        }

        // Guarantee min/max bounds on every item even when space was exact.
        for (i, item) in items.iter().enumerate() {
            let (min_m, raw_max_m) = if is_horiz {
                (item.min_width as f64, item.max_width as f64)
            } else {
                (item.min_height as f64, item.max_height as f64)
            };
            sizes[i] = sizes[i].clamp(min_m, raw_max_m.max(min_m));
        }

        // Convert to integer main sizes and compute justify offsets.
        let int_sizes: Vec<u32> = sizes.iter().map(|s| s.round().max(0.0) as u32).collect();
        let used_final: i64 =
            int_sizes.iter().map(|&s| s as i64).sum::<i64>() + total_gaps + total_margins;
        let leftover = (avail_main - used_final).max(0);

        let (start_offset, extra_gap) = match self.justify {
            Justify::Start => (0.0, 0.0),
            Justify::Center => (leftover as f64 * 0.5, 0.0),
            Justify::End => (leftover as f64, 0.0),
            Justify::SpaceBetween => {
                if n > 1 {
                    (0.0, leftover as f64 / ((n - 1) as f64))
                } else {
                    (0.0, 0.0)
                }
            }
            Justify::SpaceAround => {
                let per = leftover as f64 / (n as f64);
                (per * 0.5, per)
            }
        };

        let mut cursor = start_offset;
        let mut out = Vec::with_capacity(n);
        for (i, item) in items.iter().enumerate() {
            let main_sz = int_sizes[i];
            if is_horiz {
                let cross_avail = (avail_cross - item.margin.vertical() as i64).max(0);
                let cross_raw = match self.align {
                    Align::Stretch => cross_avail,
                    _ => item
                        .preferred_height
                        .map(|h| h as i64)
                        .unwrap_or(cross_avail),
                };
                let cross_sz = item.clamp_h(cross_raw);
                let cross_off = match self.align {
                    Align::Start | Align::Stretch => item.margin.top,
                    Align::Center => item.margin.top + ((cross_avail - cross_sz as i64) / 2) as i32,
                    Align::End => item.margin.top + (cross_avail - cross_sz as i64) as i32,
                };
                let x = inner.x + cursor.round() as i32 + item.margin.left;
                let y = inner.y + cross_off;
                out.push(Rect::new(x, y, main_sz, cross_sz));
                cursor += (main_sz as f64)
                    + (item.margin.horizontal() as f64)
                    + (self.spacing as f64)
                    + extra_gap;
            } else {
                let cross_avail = (avail_cross - item.margin.horizontal() as i64).max(0);
                let cross_raw = match self.align {
                    Align::Stretch => cross_avail,
                    _ => item
                        .preferred_width
                        .map(|w| w as i64)
                        .unwrap_or(cross_avail),
                };
                let cross_sz = item.clamp_w(cross_raw);
                let cross_off = match self.align {
                    Align::Start | Align::Stretch => item.margin.left,
                    Align::Center => {
                        item.margin.left + ((cross_avail - cross_sz as i64) / 2) as i32
                    }
                    Align::End => item.margin.left + (cross_avail - cross_sz as i64) as i32,
                };
                let x = inner.x + cross_off;
                let y = inner.y + cursor.round() as i32 + item.margin.top;
                out.push(Rect::new(x, y, cross_sz, main_sz));
                cursor += (main_sz as f64)
                    + (item.margin.vertical() as f64)
                    + (self.spacing as f64)
                    + extra_gap;
            }
        }
        out
    }
}

/// Absolute positioning descriptor inside a parent container, with optional right/bottom anchoring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AbsoluteSpec {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub anchor_right: bool,
    pub anchor_bottom: bool,
}

impl AbsoluteSpec {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            anchor_right: false,
            anchor_bottom: false,
        }
    }

    pub const fn anchored_bottom_right(
        margin_right: i32,
        margin_bottom: i32,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            x: margin_right,
            y: margin_bottom,
            width,
            height,
            anchor_right: true,
            anchor_bottom: true,
        }
    }

    pub fn resolve(&self, container: Rect) -> Rect {
        let rx = if self.anchor_right {
            container.right_i32() - self.x - (self.width as i32)
        } else {
            container.x + self.x
        };
        let ry = if self.anchor_bottom {
            container.bottom_i32() - self.y - (self.height as i32)
        } else {
            container.y + self.y
        };
        Rect::new(rx, ry, self.width, self.height)
    }
}

/// Uniform grid layout solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridLayout {
    pub columns: usize,
    pub padding: Edges,
    pub col_gap: i32,
    pub row_gap: i32,
    pub row_height: Option<u32>,
}

impl GridLayout {
    pub fn new(columns: usize) -> Self {
        Self {
            columns: columns.max(1),
            padding: Edges::ZERO,
            col_gap: 6,
            row_gap: 6,
            row_height: None,
        }
    }

    pub fn padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    pub fn gap(mut self, col_gap: i32, row_gap: i32) -> Self {
        self.col_gap = col_gap.max(0);
        self.row_gap = row_gap.max(0);
        self
    }

    pub fn row_height(mut self, height: u32) -> Self {
        self.row_height = Some(height);
        self
    }

    pub fn compute(&self, bounds: Rect, count: usize) -> Vec<Rect> {
        if count == 0 {
            return Vec::new();
        }
        let inner = bounds.inset(self.padding);
        let cols = self.columns.max(1);
        let rows = count.div_ceil(cols);
        let col_gap = self.col_gap.max(0) as i64;
        let row_gap = self.row_gap.max(0) as i64;
        let total_col_gaps = (cols.saturating_sub(1) as i64).saturating_mul(col_gap);
        let total_row_gaps = (rows.saturating_sub(1) as i64).saturating_mul(row_gap);
        let cell_w = (((inner.width as i64).saturating_sub(total_col_gaps)).max(0) / (cols as i64))
            .min(u32::MAX as i64) as u32;
        let cell_h = self.row_height.unwrap_or_else(|| {
            (((inner.height as i64).saturating_sub(total_row_gaps)).max(0) / (rows.max(1) as i64))
                .min(u32::MAX as i64) as u32
        });

        let mut out = Vec::with_capacity(count);
        let step_x = (cell_w as i64).saturating_add(col_gap);
        let step_y = (cell_h as i64).saturating_add(row_gap);
        for i in 0..count {
            let c = (i % cols) as i64;
            let r = (i / cols) as i64;
            let x = (inner.x as i64)
                .saturating_add(c.saturating_mul(step_x))
                .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            let y = (inner.y as i64)
                .saturating_add(r.saturating_mul(step_y))
                .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
            out.push(Rect::new(x, y, cell_w, cell_h));
        }
        out
    }
}

/// Declarative nested layout tree supporting mixed flex and absolute containers.
#[derive(Debug, Clone)]
pub enum LayoutNode {
    Leaf {
        id: u64,
        constraint: SizeConstraint,
    },
    Flex {
        id: u64,
        layout: FlexLayout,
        constraint: SizeConstraint,
        children: Vec<LayoutNode>,
    },
    Absolute {
        id: u64,
        padding: Edges,
        constraint: SizeConstraint,
        children: Vec<(Point, LayoutNode)>,
    },
}

impl LayoutNode {
    pub fn constraint(&self) -> SizeConstraint {
        match self {
            LayoutNode::Leaf { constraint, .. }
            | LayoutNode::Flex { constraint, .. }
            | LayoutNode::Absolute { constraint, .. } => *constraint,
        }
    }

    /// Recursively solves the layout tree within `viewport`, returning a map from node `id` to `Rect`.
    pub fn solve(&self, viewport: Rect) -> HashMap<u64, Rect> {
        let mut results = HashMap::new();
        self.solve_into(viewport, &mut results);
        results
    }

    fn solve_into(&self, rect: Rect, out: &mut HashMap<u64, Rect>) {
        match self {
            LayoutNode::Leaf { id, .. } => {
                out.insert(*id, rect);
            }
            LayoutNode::Flex {
                id,
                layout,
                children,
                ..
            } => {
                out.insert(*id, rect);
                let constraints: Vec<SizeConstraint> =
                    children.iter().map(LayoutNode::constraint).collect();
                let child_rects = layout.compute(rect, &constraints);
                for (child, child_rect) in children.iter().zip(child_rects) {
                    child.solve_into(child_rect, out);
                }
            }
            LayoutNode::Absolute {
                id,
                padding,
                children,
                ..
            } => {
                out.insert(*id, rect);
                let inner = rect.inset(*padding);
                for (pos, child) in children {
                    let c = child.constraint();
                    let w = c.clamp_w(c.preferred_width.unwrap_or(c.min_width) as i64);
                    let h = c.clamp_h(c.preferred_height.unwrap_or(c.min_height) as i64);
                    let child_rect = Rect::new(inner.x + pos.x, inner.y + pos.y, w, h);
                    child.solve_into(child_rect, out);
                }
            }
        }
    }
}
