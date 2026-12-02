//! Draggable, resizable internal windows (`InternalWindow`) and z-ordered `WindowManager`.

use crate::color::Color;
use crate::event::{CursorIcon, Event, EventOutcome, MouseButton};
use crate::font::{TextAlign, VerticalAlign};
use crate::math::{Point, Rect, Size};
use crate::png::{Image, ScaleMode};
use crate::renderer::{Renderer, ShadowStyle};
use crate::theme::Theme;
use crate::visibility::{compute_visibility, SurfaceDescriptor, VisibilityReport};

/// Resize edge/corner hit mask for an internal window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ResizeEdge {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl ResizeEdge {
    fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }

    fn cursor(self) -> CursorIcon {
        match (self.left, self.right, self.top, self.bottom) {
            (true, _, true, _) | (_, true, _, true) => CursorIcon::ResizeNWSE,
            (_, true, true, _) | (true, _, _, true) => CursorIcon::ResizeNESW,
            (true, _, _, _) | (_, true, _, _) => CursorIcon::ResizeEW,
            (_, _, true, _) | (_, _, _, true) => CursorIcon::ResizeNS,
            _ => CursorIcon::Default,
        }
    }
}

/// Actions emitted by window chrome controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    None,
    Focused,
    Minimized,
    Maximized,
    Restored,
    Closed,
    Moved,
    Resized,
}

/// A reusable draggable, resizable, minimizable, maximizable internal GUI window.
#[derive(Debug, Clone)]
pub struct InternalWindow {
    pub id: String,
    pub title: String,
    pub icon: Option<Image>,
    pub rect: Rect,
    pub restore_rect: Rect,
    pub min_size: Size,
    pub resizable: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub open: bool,
    /// Whether this window's interior is fully opaque and may occlude windows below it.
    /// Set to `false` for semi-transparent overlays/windows so lower windows render conservatively.
    pub opaque: bool,
    pub titlebar_height: u32,
    dragging: bool,
    drag_offset: Point,
    resizing: ResizeEdge,
    resize_anchor_mouse: Point,
    resize_anchor_rect: Rect,
    hovered_btn: Option<u8>, // 0 = min, 1 = max, 2 = close
}

impl InternalWindow {
    pub fn new(id: impl Into<String>, title: impl Into<String>, rect: Rect) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            icon: None,
            rect,
            restore_rect: rect,
            min_size: Size::new(280, 200),
            resizable: true,
            minimized: false,
            maximized: false,
            open: true,
            opaque: true,
            titlebar_height: 34,
            dragging: false,
            drag_offset: Point::ZERO,
            resizing: ResizeEdge::default(),
            resize_anchor_mouse: Point::ZERO,
            resize_anchor_rect: rect,
            hovered_btn: None,
        }
    }

    pub fn with_icon(mut self, icon: Image) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_min_size(mut self, min_size: Size) -> Self {
        self.min_size = min_size;
        self
    }

    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub fn with_opaque(mut self, opaque: bool) -> Self {
        self.opaque = opaque;
        self
    }

    /// Returns the conservative fully-opaque occlusion rectangle for this window.
    /// Maximized windows have square corners so the entire rect is opaque; floating
    /// rounded windows inset top/bottom by corner radius so background pixels showing
    /// through anti-aliased rounded corners are never falsely culled.
    pub fn opaque_occluder_rect(&self, border_radius: f32) -> Rect {
        if !self.opaque || !self.is_visible() {
            return Rect::ZERO;
        }
        if self.maximized || border_radius <= 0.5 {
            self.rect
        } else {
            let inset = (border_radius + 2.0).ceil() as i32;
            self.rect.inset(crate::math::Edges::symmetric(inset, 0))
        }
    }

    pub fn is_visible(&self) -> bool {
        self.open && !self.minimized
    }

    pub fn titlebar_rect(&self) -> Rect {
        Rect::new(
            self.rect.x,
            self.rect.y,
            self.rect.width,
            self.titlebar_height,
        )
    }

    /// Returns the strictly inset client area below the titlebar.
    pub fn client_rect(&self) -> Rect {
        Rect::new(
            self.rect.x + 1,
            self.rect.y + self.titlebar_height as i32,
            self.rect.width.saturating_sub(2),
            self.rect.height.saturating_sub(self.titlebar_height + 1),
        )
    }

    fn control_button_rects(&self) -> [Rect; 3] {
        let bw = 30u32;
        let bh = 24u32;
        let y = self.rect.y + ((self.titlebar_height as i32 - bh as i32) / 2);
        let right = self.rect.right_i32() - 6;
        let close = Rect::new(right - bw as i32, y, bw, bh);
        let max = Rect::new(close.x - bw as i32 - 3, y, bw, bh);
        let min = Rect::new(max.x - bw as i32 - 3, y, bw, bh);
        [min, max, close]
    }

    fn detect_resize_edge(&self, pos: Point) -> ResizeEdge {
        if !self.resizable || self.maximized {
            return ResizeEdge::default();
        }
        let margin = 6i32;
        let outer = self.rect.inflate(2);
        if !outer.contains_point(pos) {
            return ResizeEdge::default();
        }
        let left = (pos.x - self.rect.x).abs() <= margin;
        let right = (pos.x - self.rect.right_i32()).abs() <= margin;
        let top = (pos.y - self.rect.y).abs() <= margin;
        let bottom = (pos.y - self.rect.bottom_i32()).abs() <= margin;
        ResizeEdge {
            left,
            right,
            top,
            bottom,
        }
    }

    pub fn toggle_maximize(&mut self, workspace: Rect) -> WindowAction {
        if self.maximized {
            self.maximized = false;
            self.rect = self.restore_rect;
            self.clamp_to_workspace(workspace);
            WindowAction::Restored
        } else {
            self.restore_rect = self.rect;
            self.maximized = true;
            self.rect = workspace;
            WindowAction::Maximized
        }
    }

    pub fn clamp_to_workspace(&mut self, workspace: Rect) {
        if self.maximized {
            self.rect = workspace;
            return;
        }
        if workspace.width < 100 || workspace.height < 100 {
            return;
        }
        self.rect.width = self
            .rect
            .width
            .min(workspace.width)
            .max(self.min_size.width.min(workspace.width));
        self.rect.height = self
            .rect
            .height
            .min(workspace.height)
            .max(self.min_size.height.min(workspace.height));
        let keep_vis = 80i32
            .min(self.rect.width as i32)
            .min(workspace.width as i32);
        let min_x = workspace
            .x
            .saturating_sub(self.rect.width as i32)
            .saturating_add(keep_vis);
        let max_x = workspace.right_i32().saturating_sub(keep_vis).max(min_x);
        let min_y = workspace.y;
        let max_y = (workspace
            .bottom_i32()
            .saturating_sub(self.titlebar_height as i32))
        .max(min_y);
        self.rect.x = self.rect.x.clamp(min_x, max_x);
        self.rect.y = self.rect.y.clamp(min_y, max_y);
    }

    pub fn is_interacting(&self) -> bool {
        self.dragging || self.resizing.any()
    }

    /// Processes chrome interactions (dragging, resizing, min/max/close buttons).
    pub fn handle_chrome_event(
        &mut self,
        event: &Event,
        workspace: Rect,
    ) -> (EventOutcome, WindowAction) {
        if !self.is_visible() {
            return (EventOutcome::IGNORED, WindowAction::None);
        }

        let btns = self.control_button_rects();
        match *event {
            Event::MouseMove { pos, .. } => {
                if self.dragging {
                    let nx = pos.x - self.drag_offset.x;
                    let ny = pos.y - self.drag_offset.y;
                    self.rect.x = nx;
                    self.rect.y = ny;
                    self.clamp_to_workspace(workspace);
                    return (
                        EventOutcome::CONSUMED.with_cursor(CursorIcon::Move),
                        WindowAction::Moved,
                    );
                }
                if self.resizing.any() {
                    let dx = pos.x - self.resize_anchor_mouse.x;
                    let dy = pos.y - self.resize_anchor_mouse.y;
                    let mut left = self.resize_anchor_rect.left();
                    let mut top = self.resize_anchor_rect.top();
                    let mut right = self.resize_anchor_rect.right();
                    let mut bottom = self.resize_anchor_rect.bottom();

                    if self.resizing.left {
                        left = (left + dx as i64).min(right - self.min_size.width as i64);
                    }
                    if self.resizing.right {
                        right = (right + dx as i64).max(left + self.min_size.width as i64);
                    }
                    if self.resizing.top {
                        top = (top + dy as i64)
                            .max(workspace.top())
                            .min(bottom - self.min_size.height as i64);
                    }
                    if self.resizing.bottom {
                        bottom = (bottom + dy as i64)
                            .min(workspace.bottom())
                            .max(top + self.min_size.height as i64);
                    }
                    if let Some(new_r) = Rect::from_edges(left, top, right, bottom) {
                        self.rect = new_r;
                    }
                    return (
                        EventOutcome::CONSUMED.with_cursor(self.resizing.cursor()),
                        WindowAction::Resized,
                    );
                }

                // Hover chrome buttons
                let hit_btn = btns
                    .iter()
                    .position(|r| r.contains_point(pos))
                    .map(|i| i as u8);
                let diff = hit_btn != self.hovered_btn;
                self.hovered_btn = hit_btn;
                if hit_btn.is_some() {
                    return (
                        EventOutcome {
                            consumed: true,
                            redraw: diff,
                            cursor: Some(CursorIcon::Pointer),
                        },
                        WindowAction::None,
                    );
                }
                let edge = self.detect_resize_edge(pos);
                if edge.any() {
                    return (
                        EventOutcome {
                            consumed: false,
                            redraw: diff,
                            cursor: Some(edge.cursor()),
                        },
                        WindowAction::None,
                    );
                }
                if self.titlebar_rect().contains_point(pos) {
                    return (
                        EventOutcome {
                            consumed: false,
                            redraw: diff,
                            cursor: Some(CursorIcon::Default),
                        },
                        WindowAction::None,
                    );
                }
                if diff {
                    (EventOutcome::REDRAW, WindowAction::None)
                } else {
                    (EventOutcome::IGNORED, WindowAction::None)
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                clicks,
                ..
            } => {
                // Check chrome buttons first
                if btns[0].contains_point(pos) {
                    self.minimized = true;
                    return (EventOutcome::CONSUMED, WindowAction::Minimized);
                }
                if btns[1].contains_point(pos) {
                    let act = self.toggle_maximize(workspace);
                    return (EventOutcome::CONSUMED, act);
                }
                if btns[2].contains_point(pos) {
                    self.open = false;
                    return (EventOutcome::CONSUMED, WindowAction::Closed);
                }

                // Check resize border
                let edge = self.detect_resize_edge(pos);
                if edge.any() {
                    self.resizing = edge;
                    self.resize_anchor_mouse = pos;
                    self.resize_anchor_rect = self.rect;
                    return (
                        EventOutcome::CONSUMED.with_cursor(edge.cursor()),
                        WindowAction::Focused,
                    );
                }

                // Check title bar drag or double-click maximize
                if self.titlebar_rect().contains_point(pos) {
                    if clicks >= 2 && self.resizable {
                        let act = self.toggle_maximize(workspace);
                        return (EventOutcome::CONSUMED, act);
                    }
                    if self.maximized {
                        // Restore cleanly centered under cursor before dragging.
                        let ratio =
                            ((pos.x - self.rect.x) as f32) / (self.rect.width.max(1) as f32);
                        self.maximized = false;
                        self.rect = self.restore_rect;
                        self.rect.x = pos.x - ((self.rect.width as f32) * ratio).round() as i32;
                        self.rect.y = workspace.y;
                    }
                    self.dragging = true;
                    self.drag_offset = Point::new(pos.x - self.rect.x, pos.y - self.rect.y);
                    return (
                        EventOutcome::CONSUMED.with_cursor(CursorIcon::Move),
                        WindowAction::Focused,
                    );
                }

                if self.rect.contains_point(pos) {
                    return (EventOutcome::IGNORED, WindowAction::Focused);
                }
                (EventOutcome::IGNORED, WindowAction::None)
            }
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if self.dragging || self.resizing.any() {
                    self.dragging = false;
                    self.resizing = ResizeEdge::default();
                    return (EventOutcome::CONSUMED, WindowAction::None);
                }
                (EventOutcome::IGNORED, WindowAction::None)
            }
            _ => (EventOutcome::IGNORED, WindowAction::None),
        }
    }

    fn shadow_style(&self, theme: &Theme, active: bool) -> Option<ShadowStyle> {
        (theme.enable_shadows && !self.maximized).then(|| ShadowStyle {
            offset_x: 0,
            offset_y: if active { 10 } else { 6 },
            blur: if active { 24.0 } else { 14.0 },
            spread: 0.0,
            color: if active {
                theme.shadow_color
            } else {
                theme.shadow_color.mul_alpha(0.65)
            },
            cutout_interior: true,
        })
    }

    /// Conservative visual bounds of the frame and its shadow, before any workspace clip.
    pub fn paint_bounds(&self, theme: &Theme, active: bool) -> Rect {
        self.shadow_style(theme, active)
            .filter(|shadow| shadow.color.a != 0)
            .map_or(self.rect, |shadow| {
                self.rect.union(shadow.paint_bounds(self.rect))
            })
    }

    /// Renders window drop shadow, frame, title bar, and calls `draw_body` clipped to `client_rect()`.
    pub fn render_with<F>(
        &self,
        renderer: &mut Renderer<'_>,
        theme: &Theme,
        active: bool,
        draw_body: F,
    ) where
        F: FnOnce(&mut Renderer<'_>, Rect),
    {
        if !self.is_visible() {
            return;
        }
        let radius = if self.maximized {
            0.0
        } else {
            theme.border_radius + 2.0
        };
        if let Some(shadow) = self.shadow_style(theme, active) {
            renderer.draw_shadow(self.rect, radius, shadow);
        }

        // Main window body background
        renderer.fill_rounded_rect(self.rect, radius, theme.surface);

        // Titlebar fill clipped to top strip
        let tb = self.titlebar_rect();
        renderer.with_clip(tb, |r| {
            let tb_col = if active {
                theme.titlebar_active
            } else {
                theme.titlebar_inactive
            };
            r.fill_rounded_rect(self.rect, radius, tb_col);
            // Subtle accent top highlight bar when active
            if active {
                r.fill_rect(Rect::new(tb.x, tb.y, tb.width, 2), theme.accent);
            }
        });
        // Titlebar bottom separator
        renderer.fill_rect(
            Rect::new(tb.x + 1, tb.bottom_i32() - 1, tb.width.saturating_sub(2), 1),
            theme.border,
        );

        // Window icon + title
        let mut title_x = tb.x + 10;
        if let Some(ref icon) = self.icon {
            let icon_y = tb.y + ((tb.height as i32) - 18) / 2;
            renderer.draw_image(
                icon,
                Rect::new(title_x, icon_y, 18, 18),
                ScaleMode::Bilinear,
            );
            title_x += 24;
        }
        let btns = self.control_button_rects();
        let title_w = (btns[0].x - title_x - 8).max(0) as u32;
        renderer.draw_text_in_rect(
            Rect::new(title_x, tb.y, title_w, tb.height),
            &self.title,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_bold(),
            if active {
                theme.titlebar_text
            } else {
                theme.text_secondary
            },
        );

        // Window control buttons (Minimize, Maximize/Restore, Close)
        let labels = ["-", if self.maximized { "o" } else { "+" }, "x"];
        for (i, (&btn_r, &lbl)) in btns.iter().zip(labels.iter()).enumerate() {
            let is_hov = self.hovered_btn == Some(i as u8);
            let bg = if is_hov {
                if i == 2 {
                    theme.danger
                } else {
                    theme.surface_hover
                }
            } else {
                Color::TRANSPARENT
            };
            if bg.a > 0 {
                renderer.fill_rounded_rect(btn_r, 4.0, bg);
            }
            let txt = if is_hov && i == 2 {
                Color::WHITE
            } else if active {
                theme.titlebar_text
            } else {
                theme.text_secondary
            };
            renderer.draw_text_in_rect(
                btn_r,
                lbl,
                TextAlign::Center,
                VerticalAlign::Center,
                theme.font_bold(),
                txt,
            );
        }

        // Clipped client area
        let client = self.client_rect();
        renderer.with_clip(client, |r| {
            draw_body(r, client);
        });

        // Outer window border
        let border_col = if active {
            theme.accent.with_alpha(180)
        } else {
            theme.border_strong
        };
        renderer.stroke_rounded_rect(self.rect, radius, border_col, 1.2);
    }
}

/// Manages z-order, active focus, and workspace clamping across multiple `InternalWindow`s.
#[derive(Debug, Default, Clone)]
pub struct WindowManager {
    /// Ordered from back (`0`) to front (`len - 1`).
    windows: Vec<InternalWindow>,
}

impl WindowManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_window(&mut self, window: InternalWindow) {
        self.windows.push(window);
    }

    /// Removes a window completely by ID, deterministically dropping its resources.
    pub fn remove_window(&mut self, id: &str) -> Option<InternalWindow> {
        let pos = self.windows.iter().position(|w| w.id == id)?;
        Some(self.windows.remove(pos))
    }

    /// Drops all closed (`!open`) windows and shrinks excess vector capacity if large.
    pub fn purge_closed(&mut self) -> usize {
        let before = self.windows.len();
        self.windows.retain(|w| w.open);
        if self.windows.capacity() > self.windows.len().saturating_mul(2).max(16) {
            self.windows.shrink_to_fit();
        }
        before - self.windows.len()
    }

    /// Computes conservative visibility and occlusion culling across all managed windows.
    ///
    /// Returns a `VisibilityReport` aligned 1:1 with `self.windows()` (back-to-front).
    /// Non-opaque windows never occlude windows underneath them; non-maximized rounded windows
    /// only occlude using their strictly opaque inner rectangle so rounded corners never glitch.
    pub fn compute_visibility(&self, workspace: Rect, border_radius: f32) -> VisibilityReport {
        // When floating opaque windows have rounded corners, use each window's strictly
        // opaque inset rectangle as the occluder against lower surfaces while keeping
        // full `w.rect` as the window's own subject rectangle.
        if border_radius > 0.5
            && self
                .windows
                .iter()
                .any(|w| w.is_visible() && w.opaque && !w.maximized)
        {
            return self.compute_visibility_rounded(workspace, border_radius);
        }
        let descriptors: Vec<SurfaceDescriptor> = self
            .windows
            .iter()
            .enumerate()
            .map(|(idx, w)| SurfaceDescriptor {
                id: idx as u64,
                rect: w.rect,
                visible: w.open,
                minimized: w.minimized,
                opaque: w.is_visible() && w.opaque,
            })
            .collect();
        compute_visibility(workspace, &descriptors)
    }

    fn compute_visibility_rounded(&self, workspace: Rect, border_radius: f32) -> VisibilityReport {
        use crate::visibility::{rect_subtract, VisibilityResult, VisibilityState};

        let mut results = vec![
            VisibilityResult {
                id: 0,
                state: VisibilityState::Hidden,
            };
            self.windows.len()
        ];
        let mut opaque_above: Vec<Rect> = Vec::with_capacity(self.windows.len());
        let mut rendered_count = 0usize;
        let mut skipped_hidden = 0usize;
        let mut skipped_occluded = 0usize;
        let mut partially_clipped = 0usize;
        let mut occluded_pixels_saved = 0u64;

        for (i, w) in self.windows.iter().enumerate().rev() {
            if !w.is_visible() || w.rect.is_empty() {
                skipped_hidden += 1;
                results[i] = VisibilityResult {
                    id: i as u64,
                    state: VisibilityState::Hidden,
                };
                continue;
            }
            let Some(clipped_vp) = w.rect.intersect(workspace) else {
                skipped_hidden += 1;
                results[i] = VisibilityResult {
                    id: i as u64,
                    state: VisibilityState::Hidden,
                };
                continue;
            };
            let full_area = (clipped_vp.width as u64) * (clipped_vp.height as u64);
            let mut vis = vec![clipped_vp];
            let mut touched = false;
            for &occ in &opaque_above {
                if vis.iter().any(|r| r.intersect(occ).is_some()) {
                    touched = true;
                    let mut next = Vec::with_capacity(vis.len() + 2);
                    for r in vis {
                        if r.intersect(occ).is_some() {
                            next.extend(rect_subtract(r, occ));
                        } else {
                            next.push(r);
                        }
                    }
                    vis = next;
                    if vis.is_empty() {
                        break;
                    }
                }
            }
            let state = if vis.is_empty() {
                skipped_occluded += 1;
                occluded_pixels_saved = occluded_pixels_saved.saturating_add(full_area);
                VisibilityState::FullyOccluded
            } else if !touched {
                rendered_count += 1;
                VisibilityState::FullyVisible { rect: clipped_vp }
            } else {
                rendered_count += 1;
                partially_clipped += 1;
                let vis_area: u64 = vis.iter().fold(0u64, |acc, r| {
                    acc.saturating_add((r.width as u64).saturating_mul(r.height as u64))
                });
                occluded_pixels_saved =
                    occluded_pixels_saved.saturating_add(full_area.saturating_sub(vis_area));
                let bounding_clip = vis
                    .iter()
                    .copied()
                    .reduce(Rect::union)
                    .unwrap_or(Rect::ZERO);
                VisibilityState::PartiallyVisible {
                    visible_rects: vis,
                    bounding_clip,
                }
            };
            results[i] = VisibilityResult {
                id: i as u64,
                state,
            };
            let occ = w.opaque_occluder_rect(border_radius);
            if let Some(occ_vp) = occ.intersect(workspace) {
                opaque_above.push(occ_vp);
            }
        }

        let mut bg = if workspace.is_empty() {
            Vec::new()
        } else {
            vec![workspace]
        };
        for &occ in &opaque_above {
            if bg.is_empty() {
                break;
            }
            let mut next = Vec::with_capacity(bg.len() + 2);
            for r in bg {
                if r.intersect(occ).is_some() {
                    next.extend(rect_subtract(r, occ));
                } else {
                    next.push(r);
                }
            }
            bg = next;
        }
        VisibilityReport {
            background_occluded: bg.is_empty(),
            background_visible_rects: bg,
            surfaces: results,
            rendered_count,
            skipped_hidden,
            skipped_occluded,
            partially_clipped,
            occluded_pixels_saved,
        }
    }

    pub fn windows(&self) -> &[InternalWindow] {
        &self.windows
    }

    pub fn windows_mut(&mut self) -> &mut [InternalWindow] {
        &mut self.windows
    }

    pub fn get(&self, id: &str) -> Option<&InternalWindow> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut InternalWindow> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    /// Returns the ID of the topmost visible window, if any.
    pub fn active_id(&self) -> Option<&str> {
        self.windows
            .iter()
            .rev()
            .find(|w| w.is_visible())
            .map(|w| w.id.as_str())
    }

    /// Brings the window matching `id` to the front of the z-order and un-minimizes/opens it.
    pub fn focus_or_open(&mut self, id: &str) -> bool {
        if let Some(pos) = self.windows.iter().position(|w| w.id == id) {
            let mut w = self.windows.remove(pos);
            w.open = true;
            w.minimized = false;
            self.windows.push(w);
            true
        } else {
            false
        }
    }

    /// Toggles minimize/focus for taskbar button clicks.
    pub fn toggle_from_taskbar(&mut self, id: &str) {
        let is_top = self.active_id() == Some(id);
        if let Some(pos) = self.windows.iter().position(|w| w.id == id) {
            if is_top && !self.windows[pos].minimized {
                self.windows[pos].minimized = true;
            } else {
                let mut w = self.windows.remove(pos);
                w.open = true;
                w.minimized = false;
                self.windows.push(w);
            }
        }
    }

    pub fn clamp_all(&mut self, workspace: Rect) {
        for w in &mut self.windows {
            w.clamp_to_workspace(workspace);
        }
    }

    /// Cascades all currently open windows neatly across `workspace`.
    pub fn cascade(&mut self, workspace: Rect) {
        let mut step = 0i32;
        for w in &mut self.windows {
            if w.open {
                w.maximized = false;
                w.minimized = false;
                w.rect.x = workspace.x + 48 + step * 32;
                w.rect.y = workspace.y + 32 + step * 28;
                w.clamp_to_workspace(workspace);
                step += 1;
            }
        }
    }

    /// Returns the ID of the topmost visible window containing `pos`.
    pub fn hit_test(&self, pos: Point) -> Option<String> {
        for w in self.windows.iter().rev() {
            if w.is_visible() && w.rect.inflate(2).contains_point(pos) {
                return Some(w.id.clone());
            }
        }
        None
    }

    /// Returns the ID of any window currently dragging or resizing.
    pub fn interacting_id(&self) -> Option<String> {
        self.windows
            .iter()
            .rev()
            .find(|w| w.is_visible() && w.is_interacting())
            .map(|w| w.id.clone())
    }
}
