//! Platform-independent visibility, exact 2D rectangle-subtraction occlusion solver,
//! conservative transparent-overlap handling, and exposure invalidation tracking.
//!
//! Operates purely on integer `Rect` geometry so it can be reused by both GUI window
//! managers and future TUI multi-pane compositors.
//!
//! ## Scope Note
//! This module computes exact visibility among surfaces within a single OxideGUI process.
//! Cross-process occlusion (e.g., native OS windows or separate future desktop apps)
//! requires compositor visibility/damage coordination and is intentionally not fabricated here.

use std::collections::HashMap;

use crate::math::Rect;

/// Geometry and opacity descriptor for a surface/window in back-to-front z-order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceDescriptor {
    pub id: u64,
    pub rect: Rect,
    pub visible: bool,
    pub minimized: bool,
    /// Only `opaque == true` surfaces occlude surfaces underneath them.
    /// Semi-transparent surfaces are handled conservatively and never hide lower surfaces.
    pub opaque: bool,
}

/// Classification of a surface's visibility after occlusion culling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibilityState {
    /// Closed, hidden, minimized, or completely outside the viewport.
    Hidden,
    /// Covered 100% by one or more opaque surfaces strictly above it.
    FullyOccluded,
    /// Partially covered by opaque upper surfaces; safe to clip to `bounding_clip`
    /// or iterate exact non-overlapping `visible_rects`.
    PartiallyVisible {
        visible_rects: Vec<Rect>,
        bounding_clip: Rect,
    },
    /// Entirely visible within the viewport (no opaque surface overlaps it).
    FullyVisible { rect: Rect },
}

impl VisibilityState {
    #[inline]
    pub fn should_render(&self) -> bool {
        matches!(
            self,
            VisibilityState::FullyVisible { .. } | VisibilityState::PartiallyVisible { .. }
        )
    }

    #[inline]
    pub fn clip_rect(&self) -> Option<Rect> {
        match self {
            VisibilityState::FullyVisible { rect } => Some(*rect),
            VisibilityState::PartiallyVisible { bounding_clip, .. } => Some(*bounding_clip),
            VisibilityState::Hidden | VisibilityState::FullyOccluded => None,
        }
    }

    pub fn visible_area(&self) -> u64 {
        match self {
            VisibilityState::Hidden | VisibilityState::FullyOccluded => 0,
            VisibilityState::FullyVisible { rect } => {
                (rect.width as u64).saturating_mul(rect.height as u64)
            }
            VisibilityState::PartiallyVisible { visible_rects, .. } => {
                visible_rects.iter().fold(0u64, |acc, r| {
                    acc.saturating_add((r.width as u64).saturating_mul(r.height as u64))
                })
            }
        }
    }
}

/// Per-surface visibility calculation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibilityResult {
    pub id: u64,
    pub state: VisibilityState,
}

/// Summary of a visibility pass over a desktop/viewport and its surfaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibilityReport {
    /// Whether the background/desktop surface itself is 100% covered by opaque windows.
    pub background_occluded: bool,
    /// Remaining visible fragments of the background/viewport.
    pub background_visible_rects: Vec<Rect>,
    /// Per-surface results in the same back-to-front order as the input slice.
    pub surfaces: Vec<VisibilityResult>,
    pub rendered_count: usize,
    pub skipped_hidden: usize,
    pub skipped_occluded: usize,
    pub partially_clipped: usize,
    pub occluded_pixels_saved: u64,
}

/// Cumulative diagnostic counters across rendered frames.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderEfficiencyStats {
    pub frames_rendered: u64,
    pub frames_skipped_unchanged: u64,
    pub frames_skipped_minimized: u64,
    pub surfaces_rendered_total: u64,
    pub surfaces_skipped_hidden_total: u64,
    pub surfaces_skipped_occluded_total: u64,
    pub surfaces_partially_clipped_total: u64,
    pub background_skips_total: u64,
    pub occluded_pixels_saved_total: u64,
}

/// Subtracts `occluder` from `subject`, returning 0 to 4 disjoint rectangles covering `subject \ occluder`.
pub fn rect_subtract(subject: Rect, occluder: Rect) -> Vec<Rect> {
    let Some(inter) = subject.intersect(occluder) else {
        return if subject.is_empty() {
            Vec::new()
        } else {
            vec![subject]
        };
    };
    let mut out = Vec::with_capacity(4);
    // Top strip
    if let Some(top) = Rect::from_edges(subject.left(), subject.top(), subject.right(), inter.top())
    {
        out.push(top);
    }
    // Bottom strip
    if let Some(bot) = Rect::from_edges(
        subject.left(),
        inter.bottom(),
        subject.right(),
        subject.bottom(),
    ) {
        out.push(bot);
    }
    // Left middle strip
    if let Some(left) = Rect::from_edges(subject.left(), inter.top(), inter.left(), inter.bottom())
    {
        out.push(left);
    }
    // Right middle strip
    if let Some(right) =
        Rect::from_edges(inter.right(), inter.top(), subject.right(), inter.bottom())
    {
        out.push(right);
    }
    out
}

/// Subtracts an opaque `occluder` from a list of disjoint visible rectangles.
fn subtract_from_region(region: Vec<Rect>, occluder: Rect) -> Vec<Rect> {
    let mut next = Vec::with_capacity(region.len() + 2);
    for r in region {
        if r.intersect(occluder).is_some() {
            next.extend(rect_subtract(r, occluder));
        } else {
            next.push(r);
        }
    }
    next
}

/// Computes exact visibility and conservative occlusion clipping for surfaces ordered
/// from back (`0`) to front (`len - 1`).
///
/// Only surfaces with `visible && !minimized && opaque` occlude surfaces below them.
/// Semi-transparent surfaces (`opaque == false`) never occlude lower surfaces.
pub fn compute_visibility(viewport: Rect, surfaces: &[SurfaceDescriptor]) -> VisibilityReport {
    let mut results = vec![
        VisibilityResult {
            id: 0,
            state: VisibilityState::Hidden,
        };
        surfaces.len()
    ];

    let mut opaque_above: Vec<Rect> = Vec::with_capacity(surfaces.len());
    let mut rendered_count = 0usize;
    let mut skipped_hidden = 0usize;
    let mut skipped_occluded = 0usize;
    let mut partially_clipped = 0usize;
    let mut occluded_pixels_saved = 0u64;

    // Walk front-to-back so opaque_above accumulates exact occluders above each surface.
    for (i, surf) in surfaces.iter().enumerate().rev() {
        if !surf.visible || surf.minimized || surf.rect.is_empty() {
            skipped_hidden += 1;
            results[i] = VisibilityResult {
                id: surf.id,
                state: VisibilityState::Hidden,
            };
            continue;
        }
        let Some(clipped_to_vp) = surf.rect.intersect(viewport) else {
            skipped_hidden += 1;
            results[i] = VisibilityResult {
                id: surf.id,
                state: VisibilityState::Hidden,
            };
            continue;
        };

        let full_area = (clipped_to_vp.width as u64) * (clipped_to_vp.height as u64);
        let mut visible_rects = vec![clipped_to_vp];
        let mut touched = false;
        for &occ in &opaque_above {
            if visible_rects.iter().any(|r| r.intersect(occ).is_some()) {
                touched = true;
                visible_rects = subtract_from_region(visible_rects, occ);
                if visible_rects.is_empty() {
                    break;
                }
            }
        }

        let state = if visible_rects.is_empty() {
            skipped_occluded += 1;
            occluded_pixels_saved = occluded_pixels_saved.saturating_add(full_area);
            VisibilityState::FullyOccluded
        } else if !touched {
            rendered_count += 1;
            VisibilityState::FullyVisible {
                rect: clipped_to_vp,
            }
        } else {
            rendered_count += 1;
            partially_clipped += 1;
            let vis_area: u64 = visible_rects.iter().fold(0u64, |acc, r| {
                acc.saturating_add((r.width as u64).saturating_mul(r.height as u64))
            });
            occluded_pixels_saved =
                occluded_pixels_saved.saturating_add(full_area.saturating_sub(vis_area));
            let bounding_clip = visible_rects
                .iter()
                .copied()
                .reduce(Rect::union)
                .unwrap_or(Rect::ZERO);
            VisibilityState::PartiallyVisible {
                visible_rects,
                bounding_clip,
            }
        };

        results[i] = VisibilityResult { id: surf.id, state };

        if surf.opaque {
            opaque_above.push(clipped_to_vp);
        }
    }

    // Compute remaining visible background/desktop region.
    let mut bg_rects = if viewport.is_empty() {
        Vec::new()
    } else {
        vec![viewport]
    };
    for &occ in &opaque_above {
        if bg_rects.is_empty() {
            break;
        }
        bg_rects = subtract_from_region(bg_rects, occ);
    }
    let background_occluded = bg_rects.is_empty();

    VisibilityReport {
        background_occluded,
        background_visible_rects: bg_rects,
        surfaces: results,
        rendered_count,
        skipped_hidden,
        skipped_occluded,
        partially_clipped,
        occluded_pixels_saved,
    }
}

/// Tracks previous visible regions across frames to detect newly exposed rectangles
/// whenever windows move, close, minimize, restore, or resize.
#[derive(Debug, Default)]
pub struct OcclusionTracker {
    prev_visible: HashMap<u64, Vec<Rect>>,
    prev_viewport: Rect,
}

impl OcclusionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates visibility for `surfaces` and returns both the `VisibilityReport`
    /// and a bounding damage `Rect` covering any newly exposed surface regions.
    pub fn update(
        &mut self,
        viewport: Rect,
        surfaces: &[SurfaceDescriptor],
    ) -> (VisibilityReport, Option<Rect>) {
        let report = compute_visibility(viewport, surfaces);
        let mut exposed_damage: Option<Rect> = None;

        if viewport != self.prev_viewport {
            self.prev_viewport = viewport;
            exposed_damage = if viewport.is_empty() {
                None
            } else {
                Some(viewport)
            };
        }

        let mut next_map = HashMap::with_capacity(surfaces.len());
        for res in &report.surfaces {
            let cur_rects: Vec<Rect> = match &res.state {
                VisibilityState::Hidden | VisibilityState::FullyOccluded => Vec::new(),
                VisibilityState::FullyVisible { rect } => vec![*rect],
                VisibilityState::PartiallyVisible { visible_rects, .. } => visible_rects.clone(),
            };

            if let Some(prev) = self.prev_visible.get(&res.id) {
                // Any current visible pixel not covered by previous visible rects is newly exposed!
                let mut newly_exposed = cur_rects.clone();
                for &pr in prev {
                    if newly_exposed.is_empty() {
                        break;
                    }
                    newly_exposed = subtract_from_region(newly_exposed, pr);
                }
                for er in newly_exposed {
                    exposed_damage = Some(match exposed_damage {
                        Some(d) => d.union(er),
                        None => er,
                    });
                }
            } else if !cur_rects.is_empty() {
                for cr in &cur_rects {
                    exposed_damage = Some(match exposed_damage {
                        Some(d) => d.union(*cr),
                        None => *cr,
                    });
                }
            }
            next_map.insert(res.id, cur_rects);
        }

        // Regions previously occupied by surfaces that moved, shrank, hid, or closed
        // also expose whatever is underneath (including the desktop background)!
        for (old_id, old_rects) in &self.prev_visible {
            let mut vacated = old_rects.clone();
            if let Some(cur_rects) = next_map.get(old_id) {
                for &cr in cur_rects {
                    if vacated.is_empty() {
                        break;
                    }
                    vacated = subtract_from_region(vacated, cr);
                }
            }
            for vr in vacated {
                exposed_damage = Some(match exposed_damage {
                    Some(d) => d.union(vr),
                    None => vr,
                });
            }
        }

        self.prev_visible = next_map;
        (report, exposed_damage)
    }

    pub fn invalidate_all(&mut self) {
        self.prev_visible.clear();
        self.prev_viewport = Rect::ZERO;
    }
}
