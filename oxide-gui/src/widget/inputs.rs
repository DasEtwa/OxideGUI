//! Range, scrolling, label, and progress widgets: `Slider`, `Scrollbar`,
//! `ScrollContainer`, `Label`, and `ProgressBar`.

use crate::color::{Color, Fill, LinearGradient};
use crate::event::{CursorIcon, Event, EventOutcome, KeyCode, MouseButton};
use crate::font::{FontStyle, TextAlign, VerticalAlign};
use crate::math::{Point, Rect, Size};
use crate::renderer::Renderer;
use crate::theme::Theme;
use crate::widget::{draw_focus_ring, Widget, WidgetContext, WidgetId};

/// Axis orientation for sliders and scrollbars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

/// Horizontal or vertical numeric slider with dragging, track-click, and keyboard control.
#[derive(Debug, Clone)]
pub struct Slider {
    id: WidgetId,
    pub orientation: Orientation,
    pub bounds: Rect,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub value: f32,
    pub enabled: bool,
    pub accent_override: Option<Color>,
    pub tooltip: Option<String>,
    hovered: bool,
    dragging: bool,
    changed: Option<f32>,
}

impl Slider {
    pub fn new(orientation: Orientation, min: f32, max: f32, value: f32) -> Self {
        let hi = if max <= min { min + 1.0 } else { max };
        Self {
            id: WidgetId::next(),
            orientation,
            bounds: match orientation {
                Orientation::Horizontal => Rect::new(0, 0, 180, 24),
                Orientation::Vertical => Rect::new(0, 0, 24, 160),
            },
            min,
            max: hi,
            step: 0.0,
            value: value.clamp(min, hi),
            enabled: true,
            accent_override: None,
            tooltip: None,
            hovered: false,
            dragging: false,
            changed: None,
        }
    }

    pub fn horizontal(min: f32, max: f32, value: f32) -> Self {
        Self::new(Orientation::Horizontal, min, max, value)
    }

    pub fn vertical(min: f32, max: f32, value: f32) -> Self {
        Self::new(Orientation::Vertical, min, max, value)
    }

    pub fn with_step(mut self, step: f32) -> Self {
        self.step = step.max(0.0);
        self
    }

    pub fn with_accent(mut self, color: Color) -> Self {
        self.accent_override = Some(color);
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_tooltip(mut self, tip: impl Into<String>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }

    pub fn normalized(&self) -> f32 {
        let span = (self.max - self.min).max(1e-6);
        ((self.value - self.min) / span).clamp(0.0, 1.0)
    }

    pub fn set_value(&mut self, value: f32) {
        let mut v = value.clamp(self.min, self.max);
        if self.step > 0.0 {
            v = self.min + ((v - self.min) / self.step).round() * self.step;
            v = v.clamp(self.min, self.max);
        }
        if (v - self.value).abs() > 1e-5 {
            self.value = v;
            self.changed = Some(v);
        }
    }

    pub fn take_changed(&mut self) -> Option<f32> {
        self.changed.take()
    }

    fn update_from_point(&mut self, pos: Point) {
        let pad = 9.0f32;
        let t = match self.orientation {
            Orientation::Horizontal => {
                let start = self.bounds.x as f32 + pad;
                let span = (self.bounds.width as f32 - pad * 2.0).max(1.0);
                ((pos.x as f32 - start) / span).clamp(0.0, 1.0)
            }
            Orientation::Vertical => {
                // Bottom = min, Top = max (standard vertical fader convention).
                let top = self.bounds.y as f32 + pad;
                let span = (self.bounds.height as f32 - pad * 2.0).max(1.0);
                (1.0 - ((pos.y as f32 - top) / span)).clamp(0.0, 1.0)
            }
        };
        let target = self.min + t * (self.max - self.min);
        self.set_value(target);
    }
}

impl Widget for Slider {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn is_focusable(&self) -> bool {
        self.enabled
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if !self.enabled {
            self.hovered = false;
            self.dragging = false;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
                if self.dragging {
                    self.update_from_point(pos);
                    return EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer);
                }
                let inside = self.bounds.contains_point(pos);
                let diff = inside != self.hovered;
                self.hovered = inside;
                if inside {
                    if let Some(ref tip) = self.tooltip {
                        ctx.report_tooltip(self.id, pos, tip);
                    }
                    EventOutcome {
                        consumed: false,
                        redraw: diff,
                        cursor: Some(CursorIcon::Pointer),
                    }
                } else if diff {
                    EventOutcome::REDRAW
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.bounds.contains_point(pos) {
                    self.dragging = true;
                    ctx.request_focus(self.id);
                    self.update_from_point(pos);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if self.dragging {
                    self.dragging = false;
                    EventOutcome::CONSUMED
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let inc = if self.step > 0.0 {
                    self.step
                } else {
                    (self.max - self.min) * 0.05
                };
                match key {
                    KeyCode::Right | KeyCode::Up => {
                        self.set_value(self.value + inc);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Left | KeyCode::Down => {
                        self.set_value(self.value - inc);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::Home => {
                        self.set_value(self.min);
                        EventOutcome::CONSUMED
                    }
                    KeyCode::End => {
                        self.set_value(self.max);
                        EventOutcome::CONSUMED
                    }
                    _ => EventOutcome::IGNORED,
                }
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let accent = if !self.enabled {
            theme.text_disabled
        } else {
            self.accent_override.unwrap_or(theme.accent)
        };
        let t = self.normalized();
        let pad = 9i32;

        match self.orientation {
            Orientation::Horizontal => {
                let cy = self.bounds.y + (self.bounds.height as i32) / 2;
                let track_w = self.bounds.width.saturating_sub((pad * 2) as u32).max(2);
                let track = Rect::new(self.bounds.x + pad, cy - 3, track_w, 6);
                renderer.fill_rounded_rect(track, 3.0, theme.scrollbar_track);
                let fill_w = ((track_w as f32) * t).round() as u32;
                if fill_w > 0 {
                    renderer.fill_rounded_rect(Rect::new(track.x, track.y, fill_w, 6), 3.0, accent);
                }
                let thumb_x = (track.x as f32) + (track_w as f32) * t;
                let thumb_r = if self.dragging {
                    8.5
                } else if self.hovered {
                    8.0
                } else {
                    7.2
                };
                renderer.fill_circle(thumb_x, cy as f32, thumb_r, Color::WHITE);
                renderer.stroke_circle(thumb_x, cy as f32, thumb_r, accent, 2.0);
            }
            Orientation::Vertical => {
                let cx = self.bounds.x + (self.bounds.width as i32) / 2;
                let track_h = self.bounds.height.saturating_sub((pad * 2) as u32).max(2);
                let track = Rect::new(cx - 3, self.bounds.y + pad, 6, track_h);
                renderer.fill_rounded_rect(track, 3.0, theme.scrollbar_track);
                let fill_h = ((track_h as f32) * t).round() as u32;
                if fill_h > 0 {
                    let fy = track.bottom_i32() - fill_h as i32;
                    renderer.fill_rounded_rect(Rect::new(track.x, fy, 6, fill_h), 3.0, accent);
                }
                let thumb_y = (track.bottom_i32() as f32) - (track_h as f32) * t;
                let thumb_r = if self.dragging {
                    8.5
                } else if self.hovered {
                    8.0
                } else {
                    7.2
                };
                renderer.fill_circle(cx as f32, thumb_y, thumb_r, Color::WHITE);
                renderer.stroke_circle(cx as f32, thumb_y, thumb_r, accent, 2.0);
            }
        }

        if focused && self.enabled {
            draw_focus_ring(renderer, self.bounds, 4.0, theme);
        }
    }
}

/// Horizontal or vertical scrollbar with proportional thumb, thumb dragging, and track paging.
#[derive(Debug, Clone)]
pub struct Scrollbar {
    id: WidgetId,
    pub orientation: Orientation,
    pub bounds: Rect,
    pub content_size: f32,
    pub viewport_size: f32,
    pub offset: f32,
    pub enabled: bool,
    hovered_thumb: bool,
    dragging: bool,
    drag_start_mouse: i32,
    drag_start_offset: f32,
    changed: Option<f32>,
}

impl Scrollbar {
    pub fn new(orientation: Orientation) -> Self {
        Self {
            id: WidgetId::next(),
            orientation,
            bounds: match orientation {
                Orientation::Horizontal => Rect::new(0, 0, 200, 14),
                Orientation::Vertical => Rect::new(0, 0, 14, 200),
            },
            content_size: 400.0,
            viewport_size: 200.0,
            offset: 0.0,
            enabled: true,
            hovered_thumb: false,
            dragging: false,
            drag_start_mouse: 0,
            drag_start_offset: 0.0,
            changed: None,
        }
    }

    pub fn horizontal() -> Self {
        Self::new(Orientation::Horizontal)
    }

    pub fn vertical() -> Self {
        Self::new(Orientation::Vertical)
    }

    pub fn max_offset(&self) -> f32 {
        (self.content_size - self.viewport_size).max(0.0)
    }

    pub fn set_metrics(&mut self, content_size: f32, viewport_size: f32) {
        self.content_size = content_size.max(0.0);
        self.viewport_size = viewport_size.max(1.0);
        self.offset = self.offset.clamp(0.0, self.max_offset());
    }

    pub fn set_offset(&mut self, offset: f32) {
        let clamped = offset.clamp(0.0, self.max_offset());
        if (clamped - self.offset).abs() > 1e-4 {
            self.offset = clamped;
            self.changed = Some(clamped);
        }
    }

    pub fn scroll_by(&mut self, delta: f32) -> bool {
        let prev = self.offset;
        self.set_offset(self.offset + delta);
        (self.offset - prev).abs() > 1e-4
    }

    pub fn take_changed(&mut self) -> Option<f32> {
        self.changed.take()
    }

    pub fn thumb_rect(&self) -> Rect {
        let track_len = match self.orientation {
            Orientation::Horizontal => self.bounds.width as f32,
            Orientation::Vertical => self.bounds.height as f32,
        };
        if track_len <= 4.0 {
            return self.bounds;
        }
        let max_off = self.max_offset();
        let ratio = if self.content_size <= 0.0 || max_off <= 0.0 {
            1.0
        } else {
            (self.viewport_size / self.content_size).clamp(0.05, 1.0)
        };
        let min_thumb = 24.0f32.min(track_len);
        let thumb_len = (track_len * ratio).max(min_thumb).min(track_len);
        let travel = (track_len - thumb_len).max(0.0);
        let frac = if max_off <= 0.0 {
            0.0
        } else {
            (self.offset / max_off).clamp(0.0, 1.0)
        };
        let pos = (travel * frac).round() as i32;
        match self.orientation {
            Orientation::Horizontal => Rect::new(
                self.bounds.x + pos,
                self.bounds.y + 2,
                thumb_len.round().max(4.0) as u32,
                self.bounds.height.saturating_sub(4).max(4),
            ),
            Orientation::Vertical => Rect::new(
                self.bounds.x + 2,
                self.bounds.y + pos,
                self.bounds.width.saturating_sub(4).max(4),
                thumb_len.round().max(4.0) as u32,
            ),
        }
    }
}

impl Widget for Scrollbar {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn is_enabled(&self) -> bool {
        self.enabled
    }

    fn handle_event(&mut self, event: &Event, _ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if !self.enabled || self.bounds.is_empty() {
            self.dragging = false;
            self.hovered_thumb = false;
            return EventOutcome::IGNORED;
        }
        let thumb = self.thumb_rect();
        match *event {
            Event::MouseMove { pos, .. } => {
                if self.dragging {
                    let track_len = match self.orientation {
                        Orientation::Horizontal => self.bounds.width as f32,
                        Orientation::Vertical => self.bounds.height as f32,
                    };
                    let thumb_len = match self.orientation {
                        Orientation::Horizontal => thumb.width as f32,
                        Orientation::Vertical => thumb.height as f32,
                    };
                    let travel = (track_len - thumb_len).max(1.0);
                    let cur_mouse = match self.orientation {
                        Orientation::Horizontal => pos.x,
                        Orientation::Vertical => pos.y,
                    };
                    let delta_px = (cur_mouse - self.drag_start_mouse) as f32;
                    let delta_off = (delta_px / travel) * self.max_offset();
                    self.set_offset(self.drag_start_offset + delta_off);
                    return EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer);
                }
                let hov = thumb.contains_point(pos);
                let diff = hov != self.hovered_thumb;
                self.hovered_thumb = hov;
                if hov {
                    EventOutcome {
                        consumed: false,
                        redraw: diff,
                        cursor: Some(CursorIcon::Pointer),
                    }
                } else if diff {
                    EventOutcome::REDRAW
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if thumb.contains_point(pos) {
                    self.dragging = true;
                    self.drag_start_mouse = match self.orientation {
                        Orientation::Horizontal => pos.x,
                        Orientation::Vertical => pos.y,
                    };
                    self.drag_start_offset = self.offset;
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else if self.bounds.contains_point(pos) {
                    // Page up/down on track click.
                    let page = (self.viewport_size * 0.85).max(20.0);
                    let before = match self.orientation {
                        Orientation::Horizontal => pos.x < thumb.x,
                        Orientation::Vertical => pos.y < thumb.y,
                    };
                    self.scroll_by(if before { -page } else { page });
                    EventOutcome::CONSUMED
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if self.dragging {
                    self.dragging = false;
                    EventOutcome::CONSUMED
                } else {
                    EventOutcome::IGNORED
                }
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        renderer.fill_rounded_rect(self.bounds, 4.0, theme.scrollbar_track);
        let thumb = self.thumb_rect();
        let col = if !self.enabled {
            theme.border
        } else if self.dragging {
            theme.accent
        } else if self.hovered_thumb {
            theme.scrollbar_thumb_hover
        } else {
            theme.scrollbar_thumb
        };
        let r = (thumb.width.min(thumb.height) as f32) * 0.5;
        renderer.fill_rounded_rect(thumb, r, col);
    }
}

/// Scrollable viewport container with automatic or explicit horizontal and vertical scrollbars,
/// strict viewport clipping, and mouse-wheel scrolling.
#[derive(Debug, Clone)]
pub struct ScrollContainer {
    id: WidgetId,
    pub bounds: Rect,
    pub content_size: Size,
    pub h_bar: Scrollbar,
    pub v_bar: Scrollbar,
    pub scrollbar_thickness: u32,
    pub wheel_step: f32,
    pub show_border: bool,
}

impl ScrollContainer {
    pub fn new(bounds: Rect, content_size: Size) -> Self {
        let mut s = Self {
            id: WidgetId::next(),
            bounds,
            content_size,
            h_bar: Scrollbar::horizontal(),
            v_bar: Scrollbar::vertical(),
            scrollbar_thickness: 14,
            wheel_step: 36.0,
            show_border: true,
        };
        s.sync_layout();
        s
    }

    pub fn set_content_size(&mut self, size: Size) {
        self.content_size = size;
        self.sync_layout();
    }

    pub fn needs_v_bar(&self) -> bool {
        let avail_h =
            self.bounds
                .height
                .saturating_sub(if self.content_size.width > self.bounds.width {
                    self.scrollbar_thickness
                } else {
                    0
                });
        self.content_size.height > avail_h
    }

    pub fn needs_h_bar(&self) -> bool {
        let avail_w =
            self.bounds
                .width
                .saturating_sub(if self.content_size.height > self.bounds.height {
                    self.scrollbar_thickness
                } else {
                    0
                });
        self.content_size.width > avail_w
    }

    pub fn sync_layout(&mut self) {
        let show_v = self.needs_v_bar();
        let show_h = self.needs_h_bar();
        let t = self.scrollbar_thickness;
        let vw = self.bounds.width.saturating_sub(if show_v { t } else { 0 });
        let vh = self
            .bounds
            .height
            .saturating_sub(if show_h { t } else { 0 });

        self.v_bar.set_bounds(if show_v {
            Rect::new(self.bounds.x + vw as i32, self.bounds.y, t, vh)
        } else {
            Rect::ZERO
        });
        self.h_bar.set_bounds(if show_h {
            Rect::new(self.bounds.x, self.bounds.y + vh as i32, vw, t)
        } else {
            Rect::ZERO
        });
        self.v_bar
            .set_metrics(self.content_size.height as f32, vh.max(1) as f32);
        self.h_bar
            .set_metrics(self.content_size.width as f32, vw.max(1) as f32);
    }

    /// Returns the visible inner content viewport (excluding scrollbar strips).
    pub fn viewport_rect(&self) -> Rect {
        let t = self.scrollbar_thickness;
        let vw = self
            .bounds
            .width
            .saturating_sub(if self.needs_v_bar() { t } else { 0 });
        let vh = self
            .bounds
            .height
            .saturating_sub(if self.needs_h_bar() { t } else { 0 });
        Rect::new(self.bounds.x, self.bounds.y, vw, vh)
    }

    /// Returns the top-left screen position where `(0, 0)` of scrolled content should be drawn.
    pub fn content_origin(&self) -> Point {
        Point::new(
            self.bounds.x - self.h_bar.offset.round() as i32,
            self.bounds.y - self.v_bar.offset.round() as i32,
        )
    }

    pub fn scroll_x(&self) -> f32 {
        self.h_bar.offset
    }

    pub fn scroll_y(&self) -> f32 {
        self.v_bar.offset
    }

    pub fn set_scroll(&mut self, x: f32, y: f32) {
        self.h_bar.set_offset(x);
        self.v_bar.set_offset(y);
    }

    /// Renders background, clipped content via `draw_content`, and active scrollbars.
    pub fn render_with<F>(&self, renderer: &mut Renderer<'_>, theme: &Theme, draw_content: F)
    where
        F: FnOnce(&mut Renderer<'_>, Point, Rect),
    {
        if self.bounds.is_empty() {
            return;
        }
        renderer.fill_rect(self.bounds, theme.surface_alt);
        let vp = self.viewport_rect();
        let origin = self.content_origin();
        renderer.with_clip(vp, |r| {
            draw_content(r, origin, vp);
        });
        if !self.v_bar.bounds().is_empty() {
            self.v_bar.render(renderer, theme, false);
        }
        if !self.h_bar.bounds().is_empty() {
            self.h_bar.render(renderer, theme, false);
        }
        // Corner junction when both bars are visible.
        if !self.v_bar.bounds().is_empty() && !self.h_bar.bounds().is_empty() {
            renderer.fill_rect(
                Rect::new(
                    vp.right_i32(),
                    vp.bottom_i32(),
                    self.scrollbar_thickness,
                    self.scrollbar_thickness,
                ),
                theme.scrollbar_track,
            );
        }
        if self.show_border {
            renderer.stroke_rect(self.bounds, theme.border, 1);
        }
    }
}

impl Widget for ScrollContainer {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
        self.sync_layout();
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        let mut out = EventOutcome::IGNORED;
        if !self.v_bar.bounds().is_empty() {
            let v_res = self.v_bar.handle_event(event, ctx);
            out.merge(v_res);
            if v_res.consumed {
                return out;
            }
        }
        if !self.h_bar.bounds().is_empty() {
            let h_res = self.h_bar.handle_event(event, ctx);
            out.merge(h_res);
            if h_res.consumed {
                return out;
            }
        }
        if let Event::MouseWheel {
            pos,
            delta_x,
            delta_y,
            ..
        } = *event
        {
            if self.bounds.contains_point(pos) {
                let mut moved = false;
                if delta_y.abs() > 0.0 && self.v_bar.max_offset() > 0.0 {
                    moved |= self.v_bar.scroll_by(-delta_y * self.wheel_step);
                }
                if delta_x.abs() > 0.0 && self.h_bar.max_offset() > 0.0 {
                    moved |= self.h_bar.scroll_by(-delta_x * self.wheel_step);
                }
                if moved {
                    return EventOutcome::CONSUMED;
                }
            }
        }
        out
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _focused: bool) {
        self.render_with(renderer, theme, |_, _, _| {});
    }
}

/// Non-interactive text label widget supporting wrapping, alignment, and custom color/style.
#[derive(Debug, Clone)]
pub struct Label {
    id: WidgetId,
    pub text: String,
    pub bounds: Rect,
    pub align: TextAlign,
    pub v_align: VerticalAlign,
    pub bold: bool,
    pub monospace: bool,
    pub scale_override: Option<f32>,
    pub color_override: Option<Color>,
    pub secondary: bool,
    pub wrap: bool,
}

impl Label {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            text: text.into(),
            bounds: Rect::new(0, 0, 160, 22),
            align: TextAlign::Left,
            v_align: VerticalAlign::Center,
            bold: false,
            monospace: false,
            scale_override: None,
            color_override: None,
            secondary: false,
            wrap: false,
        }
    }

    pub fn with_bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    pub fn with_secondary(mut self, secondary: bool) -> Self {
        self.secondary = secondary;
        self
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.color_override = Some(color);
        self
    }

    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale_override = Some(scale);
        self
    }

    pub fn font_style(&self, theme: &Theme) -> FontStyle {
        FontStyle {
            scale: self.scale_override.unwrap_or(theme.font_scale),
            bold: self.bold,
            monospace: self.monospace,
        }
    }
}

impl Widget for Label {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn handle_event(&mut self, _event: &Event, _ctx: &mut WidgetContext<'_>) -> EventOutcome {
        EventOutcome::IGNORED
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _focused: bool) {
        if self.bounds.is_empty() || self.text.is_empty() {
            return;
        }
        let col = self.color_override.unwrap_or(if self.secondary {
            theme.text_secondary
        } else {
            theme.text_primary
        });
        let font = self.font_style(theme);
        if self.wrap {
            renderer.draw_text_wrapped(self.bounds, &self.text, font, col);
        } else {
            renderer.draw_text_in_rect(
                self.bounds,
                &self.text,
                self.align,
                self.v_align,
                font,
                col,
            );
        }
    }
}

/// Determinate or indeterminate progress bar supporting gradient fill and text overlay.
#[derive(Debug, Clone)]
pub struct ProgressBar {
    id: WidgetId,
    pub bounds: Rect,
    /// Progress value in `0.0..=1.0`.
    pub value: f32,
    pub indeterminate: bool,
    pub phase: f32,
    pub show_label: bool,
    pub custom_label: Option<String>,
    pub fill_color: Option<Color>,
    pub use_gradient: bool,
}

impl ProgressBar {
    pub fn new(value: f32) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::new(0, 0, 220, 22),
            value: value.clamp(0.0, 1.0),
            indeterminate: false,
            phase: 0.0,
            show_label: true,
            custom_label: None,
            fill_color: None,
            use_gradient: true,
        }
    }

    pub fn with_indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.fill_color = Some(color);
        self
    }

    pub fn set_value(&mut self, value: f32) {
        self.value = value.clamp(0.0, 1.0);
    }

    pub fn advance_animation(&mut self, elapsed_ms: u64) {
        if self.indeterminate {
            self.phase = ((elapsed_ms % 1600) as f32) / 1600.0;
        }
    }
}

impl Widget for ProgressBar {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn handle_event(&mut self, event: &Event, _ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if self.indeterminate {
            if let Event::Tick { elapsed_ms } = *event {
                self.advance_animation(elapsed_ms);
                return EventOutcome::REDRAW;
            }
        }
        EventOutcome::IGNORED
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let radius = (self.bounds.height as f32 * 0.4).min(theme.border_radius);
        renderer.fill_rounded_rect(self.bounds, radius, theme.scrollbar_track);
        let base_accent = self.fill_color.unwrap_or(theme.accent);
        let fill: Fill = if self.use_gradient {
            Fill::Linear(LinearGradient::horizontal(
                base_accent.darken(0.08),
                base_accent.lighten(0.18),
            ))
        } else {
            Fill::Solid(base_accent)
        };

        if self.indeterminate {
            let seg_w = (self.bounds.width as f32 * 0.32).max(20.0) as u32;
            let span = (self.bounds.width + seg_w) as f32;
            let sx = self.bounds.x - seg_w as i32 + (span * self.phase).round() as i32;
            let bar = Rect::new(sx, self.bounds.y, seg_w, self.bounds.height);
            renderer.with_clip(self.bounds, |r| {
                r.fill_rounded_rect(bar, radius, fill);
            });
        } else {
            let w = ((self.bounds.width as f32) * self.value.clamp(0.0, 1.0)).round() as u32;
            if w > 0 {
                let bar = Rect::new(self.bounds.x, self.bounds.y, w, self.bounds.height);
                renderer.with_clip(self.bounds, |r| {
                    r.fill_rounded_rect(bar, radius, fill);
                });
            }
        }

        renderer.stroke_rounded_rect(self.bounds, radius, theme.border, 1.0);

        if self.show_label && !self.indeterminate {
            let label = self
                .custom_label
                .clone()
                .unwrap_or_else(|| format!("{}%", (self.value * 100.0).round() as u32));
            let text_col = if self.value > 0.55 {
                theme.text_on_accent
            } else {
                theme.text_primary
            };
            renderer.draw_text_in_rect(
                self.bounds,
                &label,
                TextAlign::Center,
                VerticalAlign::Center,
                theme.font_small().with_bold(true),
                text_col,
            );
        }
    }
}
