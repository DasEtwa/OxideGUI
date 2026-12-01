//! Structural and media widgets: `Panel`, `Container` (nested flex layout container),
//! `TabBar`, and `ImageView`.

use crate::color::{Color, Fill};
use crate::event::{CursorIcon, Event, EventOutcome, KeyCode, MouseButton};
use crate::font::{measure_text, TextAlign, VerticalAlign};
use crate::layout::{FlexLayout, SizeConstraint};
use crate::math::{Edges, Point, Rect};
use crate::png::{Image, ScaleMode};
use crate::renderer::{Renderer, ShadowStyle};
use crate::theme::Theme;
use crate::widget::{draw_focus_ring, Widget, WidgetContext, WidgetId};

/// Styled panel surface supporting solid/gradient fills, borders, rounded corners,
/// optional drop shadows, and an optional header title.
#[derive(Debug, Clone)]
pub struct Panel {
    id: WidgetId,
    pub bounds: Rect,
    pub title: Option<String>,
    pub fill_override: Option<Fill>,
    pub border_override: Option<Color>,
    pub radius_override: Option<f32>,
    pub shadow: bool,
    pub padding: Edges,
}

impl Panel {
    pub fn new(bounds: Rect) -> Self {
        Self {
            id: WidgetId::next(),
            bounds,
            title: None,
            fill_override: None,
            border_override: None,
            radius_override: None,
            shadow: false,
            padding: Edges::all(10),
        }
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn with_fill(mut self, fill: impl Into<Fill>) -> Self {
        self.fill_override = Some(fill.into());
        self
    }

    pub fn with_border(mut self, color: Color) -> Self {
        self.border_override = Some(color);
        self
    }

    pub fn with_radius(mut self, radius: f32) -> Self {
        self.radius_override = Some(radius);
        self
    }

    pub fn with_shadow(mut self, shadow: bool) -> Self {
        self.shadow = shadow;
        self
    }

    pub fn with_padding(mut self, padding: Edges) -> Self {
        self.padding = padding;
        self
    }

    /// Returns the usable inner content area (accounting for padding and optional header).
    pub fn content_rect(&self, theme: &Theme) -> Rect {
        let mut r = self.bounds.inset(self.padding);
        if self.title.is_some() {
            let hdr_h = theme.scaled_u32(26);
            r.y += hdr_h as i32;
            r.height = r.height.saturating_sub(hdr_h);
        }
        r
    }
}

impl Widget for Panel {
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
        if self.bounds.is_empty() {
            return;
        }
        let radius = self.radius_override.unwrap_or(theme.border_radius);
        if self.shadow && theme.enable_shadows {
            renderer.draw_shadow(
                self.bounds,
                radius,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 4,
                    blur: 12.0,
                    spread: 0.0,
                    color: theme.shadow_color,
                    cutout_interior: true,
                },
            );
        }
        let fill = self
            .fill_override
            .clone()
            .unwrap_or(Fill::Solid(theme.panel_bg));
        renderer.fill_rounded_rect(self.bounds, radius, fill);
        let border = self.border_override.unwrap_or(theme.border);
        if border.a > 0 {
            renderer.stroke_rounded_rect(self.bounds, radius, border, 1.0);
        }
        if let Some(ref title) = self.title {
            let hdr_h = theme.scaled_u32(26);
            let hdr_rect = Rect::new(
                self.bounds.x + self.padding.left,
                self.bounds.y + 4,
                self.bounds
                    .width
                    .saturating_sub(self.padding.horizontal().max(0) as u32),
                hdr_h,
            );
            renderer.draw_text_in_rect(
                hdr_rect,
                title,
                TextAlign::Left,
                VerticalAlign::Center,
                theme.font_bold(),
                theme.text_primary,
            );
            let sep_y = self.bounds.y + hdr_h as i32 + 4;
            renderer.fill_rect(
                Rect::new(
                    self.bounds.x + 1,
                    sep_y,
                    self.bounds.width.saturating_sub(2),
                    1,
                ),
                theme.border,
            );
        }
    }
}

/// Reusable nested layout container owning child `Widget`s arranged by `FlexLayout`,
/// with clipping, optional panel styling, and automatic focus/event propagation.
pub struct Container {
    id: WidgetId,
    pub bounds: Rect,
    pub layout: FlexLayout,
    pub clip_children: bool,
    pub background: Option<Fill>,
    pub border: Option<Color>,
    pub radius: f32,
    children: Vec<(Box<dyn Widget>, SizeConstraint)>,
}

impl Container {
    pub fn new(layout: FlexLayout) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            layout,
            clip_children: true,
            background: None,
            border: None,
            radius: 6.0,
            children: Vec::new(),
        }
    }

    pub fn with_background(mut self, fill: impl Into<Fill>) -> Self {
        self.background = Some(fill.into());
        self
    }

    pub fn with_border(mut self, color: Color) -> Self {
        self.border = Some(color);
        self
    }

    pub fn with_clip(mut self, clip: bool) -> Self {
        self.clip_children = clip;
        self
    }

    pub fn add_child<W: Widget + 'static>(&mut self, widget: W, constraint: SizeConstraint) {
        self.children.push((Box::new(widget), constraint));
        if !self.bounds.is_empty() {
            self.relayout();
        }
    }

    pub fn children_len(&self) -> usize {
        self.children.len()
    }

    pub fn child(&self, index: usize) -> Option<&dyn Widget> {
        self.children.get(index).map(|(w, _)| w.as_ref())
    }

    pub fn child_mut(&mut self, index: usize) -> Option<&mut (dyn Widget + 'static)> {
        self.children.get_mut(index).map(|(w, _)| w.as_mut())
    }

    /// Recomputes layout rectangles for all child widgets recursively.
    pub fn relayout(&mut self) {
        let constraints: Vec<SizeConstraint> = self.children.iter().map(|(_, c)| *c).collect();
        let rects = self.layout.compute(self.bounds, &constraints);
        for ((child, _), rect) in self.children.iter_mut().zip(rects) {
            child.set_bounds(rect);
        }
    }

    /// Collects all focusable child widget IDs in layout order.
    pub fn collect_focusable(&self, out: &mut Vec<WidgetId>) {
        for (child, _) in &self.children {
            if child.is_focusable() && child.is_enabled() {
                out.push(child.id());
            }
        }
    }

    /// Renders this container and its children, using `focused_id` to highlight the active child.
    pub fn render_tree(
        &self,
        renderer: &mut Renderer<'_>,
        theme: &Theme,
        focused_id: Option<WidgetId>,
    ) {
        if self.bounds.is_empty() {
            return;
        }
        if let Some(ref bg) = self.background {
            renderer.fill_rounded_rect(self.bounds, self.radius, bg.clone());
        }
        if let Some(border) = self.border {
            renderer.stroke_rounded_rect(self.bounds, self.radius, border, 1.0);
        }
        let draw_children = |r: &mut Renderer<'_>| {
            for (child, _) in &self.children {
                let is_focused = focused_id == Some(child.id());
                child.render(r, theme, is_focused);
            }
        };
        if self.clip_children {
            renderer.with_clip(self.bounds, draw_children);
        } else {
            draw_children(renderer);
        }
    }
}

impl Widget for Container {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
        self.relayout();
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        // Clip mouse hit-tests to container bounds if clip_children is enabled.
        if self.clip_children {
            if let Event::MouseDown { pos, .. } | Event::MouseWheel { pos, .. } = event {
                if !self.bounds.contains_point(*pos) {
                    return EventOutcome::IGNORED;
                }
            }
        }
        let mut combined = EventOutcome::IGNORED;
        for (child, _) in &mut self.children {
            let res = child.handle_event(event, ctx);
            combined.merge(res);
            if res.consumed {
                break;
            }
        }
        combined
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, _focused: bool) {
        self.render_tree(renderer, theme, None);
    }
}

/// Metadata for a single tab inside `TabBar`.
#[derive(Debug, Clone)]
pub struct TabItem {
    pub label: String,
    pub enabled: bool,
}

impl TabItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            enabled: true,
        }
    }

    pub fn disabled(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            enabled: false,
        }
    }
}

/// Interactive tabbed navigation header with keyboard Left/Right switching and disabled tab support.
#[derive(Debug, Clone)]
pub struct TabBar {
    id: WidgetId,
    pub tabs: Vec<TabItem>,
    pub active: usize,
    pub bounds: Rect,
    hovered_tab: Option<usize>,
    changed: Option<usize>,
}

impl TabBar {
    pub fn new(tabs: Vec<TabItem>) -> Self {
        Self {
            id: WidgetId::next(),
            tabs,
            active: 0,
            bounds: Rect::new(0, 0, 400, 34),
            hovered_tab: None,
            changed: None,
        }
    }

    pub fn from_labels<I, S>(labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::new(labels.into_iter().map(TabItem::new).collect())
    }

    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }

    fn tab_rects(&self, theme: &Theme) -> Vec<Rect> {
        let mut rects = Vec::with_capacity(self.tabs.len());
        let mut x = self.bounds.x + 4;
        let font = theme.font_bold();
        for tab in &self.tabs {
            let w = (measure_text(&tab.label, font).width + 26).max(76);
            rects.push(Rect::new(
                x,
                self.bounds.y + 2,
                w,
                self.bounds.height.saturating_sub(2),
            ));
            x += w as i32 + 4;
        }
        rects
    }
}

impl Widget for TabBar {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, rect: Rect) {
        self.bounds = rect;
    }

    fn is_focusable(&self) -> bool {
        !self.tabs.is_empty()
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if self.tabs.is_empty() {
            return EventOutcome::IGNORED;
        }
        let rects = self.tab_rects(ctx.theme);
        match *event {
            Event::MouseMove { pos, .. } => {
                let hit = rects
                    .iter()
                    .enumerate()
                    .find(|&(i, r)| self.tabs[i].enabled && r.contains_point(pos))
                    .map(|(i, _)| i);
                let diff = hit != self.hovered_tab;
                self.hovered_tab = hit;
                if hit.is_some() {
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
                if let Some((i, _)) = rects
                    .iter()
                    .enumerate()
                    .find(|&(i, r)| self.tabs[i].enabled && r.contains_point(pos))
                {
                    ctx.request_focus(self.id);
                    if i != self.active {
                        self.active = i;
                        self.changed = Some(i);
                    }
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let step: isize = match key {
                    KeyCode::Right => 1,
                    KeyCode::Left => -1,
                    _ => return EventOutcome::IGNORED,
                };
                let len = self.tabs.len() as isize;
                for offset in 1..=len {
                    let cand = (self.active as isize + step * offset).rem_euclid(len) as usize;
                    if self.tabs[cand].enabled {
                        if cand != self.active {
                            self.active = cand;
                            self.changed = Some(cand);
                        }
                        return EventOutcome::CONSUMED;
                    }
                }
                EventOutcome::IGNORED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        renderer.fill_rect(self.bounds, theme.surface_alt);
        // Bottom baseline border
        renderer.fill_rect(
            Rect::new(
                self.bounds.x,
                self.bounds.bottom_i32() - 1,
                self.bounds.width,
                1,
            ),
            theme.border,
        );

        let rects = self.tab_rects(theme);
        renderer.with_clip(self.bounds, |r| {
            for (i, (tab, rect)) in self.tabs.iter().zip(rects.iter()).enumerate() {
                let is_active = i == self.active;
                let is_hov = self.hovered_tab == Some(i);
                let bg = if is_active {
                    theme.surface
                } else if is_hov && tab.enabled {
                    theme.surface_hover.with_alpha(150)
                } else {
                    Color::TRANSPARENT
                };
                if bg.a > 0 {
                    r.fill_rounded_rect(*rect, 5.0, bg);
                }
                if is_active {
                    // Active accent underline bar
                    r.fill_rect(
                        Rect::new(
                            rect.x + 6,
                            rect.bottom_i32() - 3,
                            rect.width.saturating_sub(12),
                            3,
                        ),
                        theme.accent,
                    );
                }
                let txt_col = if !tab.enabled {
                    theme.text_disabled
                } else if is_active {
                    theme.text_primary
                } else {
                    theme.text_secondary
                };
                let font = if is_active {
                    theme.font_bold()
                } else {
                    theme.font_regular()
                };
                r.draw_text_in_rect(
                    *rect,
                    &tab.label,
                    TextAlign::Center,
                    VerticalAlign::Center,
                    font,
                    txt_col,
                );
            }
        });
        if focused {
            draw_focus_ring(renderer, self.bounds, 4.0, theme);
        }
    }
}

/// How an image fits inside an `ImageView` container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageFit {
    /// Scales preserving aspect ratio so the entire image fits inside bounds.
    Contain,
    /// Scales preserving aspect ratio to fill bounds (may clip edges).
    Cover,
    /// Stretches to exact widget bounds.
    Stretch,
    /// Displays at explicit zoom multiplier (`1.0` = 100%) centered or panned.
    Zoom(f32),
}

/// Reusable image container widget with transparency checkerboard, scaling filter selection,
/// zoom/fit modes, and safe clipping.
#[derive(Debug, Clone)]
pub struct ImageView {
    id: WidgetId,
    pub image: Option<Image>,
    pub bounds: Rect,
    pub fit: ImageFit,
    pub scale_mode: ScaleMode,
    pub show_checkerboard: bool,
    pub show_border: bool,
    pub pan: Point,
    pub empty_message: String,
}

impl ImageView {
    pub fn new(image: Option<Image>) -> Self {
        Self {
            id: WidgetId::next(),
            image,
            bounds: Rect::new(0, 0, 200, 160),
            fit: ImageFit::Contain,
            scale_mode: ScaleMode::Bilinear,
            show_checkerboard: true,
            show_border: true,
            pan: Point::ZERO,
            empty_message: String::from("No image loaded"),
        }
    }

    pub fn with_fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn with_scale_mode(mut self, mode: ScaleMode) -> Self {
        self.scale_mode = mode;
        self
    }

    pub fn with_checkerboard(mut self, show: bool) -> Self {
        self.show_checkerboard = show;
        self
    }

    /// Computes the destination rectangle for the currently loaded image.
    pub fn image_dst_rect(&self) -> Option<Rect> {
        let img = self.image.as_ref()?;
        let iw = img.width() as f32;
        let ih = img.height() as f32;
        let bw = self.bounds.width as f32;
        let bh = self.bounds.height as f32;
        if bw <= 0.0 || bh <= 0.0 {
            return None;
        }
        let (dw, dh) = match self.fit {
            ImageFit::Stretch => (bw, bh),
            ImageFit::Contain => {
                let s = (bw / iw).min(bh / ih);
                (iw * s, ih * s)
            }
            ImageFit::Cover => {
                let s = (bw / iw).max(bh / ih);
                (iw * s, ih * s)
            }
            ImageFit::Zoom(z) => {
                let z = z.clamp(0.05, 16.0);
                (iw * z, ih * z)
            }
        };
        let dw_u = dw.round().max(1.0) as u32;
        let dh_u = dh.round().max(1.0) as u32;
        let x = self.bounds.x + ((self.bounds.width as i32 - dw_u as i32) / 2) + self.pan.x;
        let y = self.bounds.y + ((self.bounds.height as i32 - dh_u as i32) / 2) + self.pan.y;
        Some(Rect::new(x, y, dw_u, dh_u))
    }
}

impl Widget for ImageView {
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
        if self.bounds.is_empty() {
            return;
        }
        renderer.with_clip(self.bounds, |r| {
            if self.show_checkerboard {
                let (c1, c2) = match theme.mode {
                    crate::theme::ThemeMode::Dark => {
                        (Color::rgb(42, 48, 60), Color::rgb(58, 66, 82))
                    }
                    crate::theme::ThemeMode::Light => {
                        (Color::rgb(235, 239, 245), Color::rgb(208, 215, 224))
                    }
                };
                r.draw_checkerboard(self.bounds, 10, c1, c2);
            } else {
                r.fill_rect(self.bounds, theme.surface_alt);
            }

            if let (Some(ref img), Some(dst)) = (&self.image, self.image_dst_rect()) {
                r.draw_image(img, dst, self.scale_mode);
            } else {
                r.draw_text_in_rect(
                    self.bounds,
                    &self.empty_message,
                    TextAlign::Center,
                    VerticalAlign::Center,
                    theme.font_regular(),
                    theme.text_secondary,
                );
            }
        });

        if self.show_border {
            renderer.stroke_rect(self.bounds, theme.border, 1);
        }
    }
}
