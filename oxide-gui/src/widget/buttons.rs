//! Interactive button and selection widgets: `Button`, `IconButton`, `ToggleButton`,
//! `Checkbox`, and `RadioGroup`.

use crate::color::Color;
use crate::event::{CursorIcon, Event, EventOutcome, KeyCode, MouseButton};
use crate::font::{measure_text, TextAlign, VerticalAlign};
use crate::layout::Direction;
use crate::math::{Point, PointF, Rect};
use crate::png::{Image, ScaleMode};
use crate::renderer::{LineStyle, Renderer};
use crate::theme::{Theme, WidgetStyle};
use crate::widget::{draw_focus_ring, Widget, WidgetContext, WidgetId};

/// Visual style preset for buttons.
#[derive(Debug, Clone, PartialEq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Success,
    Custom(WidgetStyle),
}

/// Reusable push button supporting variants, hover/pressed/focused/selected/disabled states,
/// tooltips, and keyboard Space/Enter activation.
#[derive(Debug, Clone)]
pub struct Button {
    id: WidgetId,
    pub label: String,
    pub bounds: Rect,
    pub variant: ButtonVariant,
    pub enabled: bool,
    pub selected: bool,
    pub tooltip: Option<String>,
    hovered: bool,
    pressed: bool,
    clicked: bool,
}

impl Button {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            label: label.into(),
            bounds: Rect::new(0, 0, 110, 34),
            variant: ButtonVariant::Secondary,
            enabled: true,
            selected: false,
            tooltip: None,
            hovered: false,
            pressed: false,
            clicked: false,
        }
    }

    pub fn with_variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn with_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = bounds;
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Returns `true` once if the button was clicked since the last check.
    pub fn take_clicked(&mut self) -> bool {
        let was = self.clicked;
        self.clicked = false;
        was
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    pub fn is_pressed(&self) -> bool {
        self.pressed
    }

    fn resolve_colors(&self, theme: &Theme) -> (Color, Color, Color, f32) {
        if !self.enabled {
            return (
                theme.surface_alt,
                theme.border,
                theme.text_disabled,
                theme.border_radius,
            );
        }
        match &self.variant {
            ButtonVariant::Primary => {
                let bg = if self.pressed {
                    theme.accent_pressed
                } else if self.hovered {
                    theme.accent_hover
                } else {
                    theme.accent
                };
                (
                    bg,
                    bg.darken(0.1),
                    theme.text_on_accent,
                    theme.border_radius,
                )
            }
            ButtonVariant::Secondary => {
                let bg = if self.pressed {
                    theme.surface_pressed
                } else if self.selected {
                    theme.selection_bg.blend_over(theme.surface)
                } else if self.hovered {
                    theme.surface_hover
                } else {
                    theme.surface_elevated
                };
                let border = if self.selected {
                    theme.accent
                } else {
                    theme.border_strong
                };
                (bg, border, theme.text_primary, theme.border_radius)
            }
            ButtonVariant::Ghost => {
                let bg = if self.pressed {
                    theme.surface_pressed
                } else if self.selected {
                    theme.selection_bg
                } else if self.hovered {
                    theme.surface_hover.with_alpha(180)
                } else {
                    Color::TRANSPARENT
                };
                let border = if self.selected {
                    theme.accent
                } else {
                    Color::TRANSPARENT
                };
                (bg, border, theme.text_primary, theme.border_radius)
            }
            ButtonVariant::Danger => {
                let bg = if self.pressed {
                    theme.danger.darken(0.18)
                } else if self.hovered {
                    theme.danger.lighten(0.12)
                } else {
                    theme.danger
                };
                (bg, bg.darken(0.15), Color::WHITE, theme.border_radius)
            }
            ButtonVariant::Success => {
                let bg = if self.pressed {
                    theme.success.darken(0.18)
                } else if self.hovered {
                    theme.success.lighten(0.12)
                } else {
                    theme.success
                };
                (bg, bg.darken(0.15), Color::WHITE, theme.border_radius)
            }
            ButtonVariant::Custom(style) => {
                let base = style.background.unwrap_or(theme.surface_elevated);
                let bg = if self.pressed {
                    style
                        .background_pressed
                        .unwrap_or_else(|| base.darken(0.15))
                } else if self.hovered {
                    style.background_hover.unwrap_or_else(|| base.lighten(0.12))
                } else {
                    base
                };
                let border = style.border.unwrap_or(theme.border_strong);
                let txt = style.text_color.unwrap_or_else(|| bg.contrast_text());
                let radius = style.border_radius.unwrap_or(theme.border_radius);
                (bg, border, txt, radius)
            }
        }
    }
}

impl Widget for Button {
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
            self.pressed = false;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
                let inside = self.bounds.contains_point(pos);
                let changed = inside != self.hovered;
                self.hovered = inside;
                if inside {
                    if let Some(ref tip) = self.tooltip {
                        ctx.report_tooltip(self.id, pos, tip);
                    }
                    EventOutcome {
                        consumed: false,
                        redraw: changed,
                        cursor: Some(CursorIcon::Pointer),
                    }
                } else if changed {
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
                    self.pressed = true;
                    ctx.request_focus(self.id);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.pressed {
                    self.pressed = false;
                    if self.bounds.contains_point(pos) {
                        self.clicked = true;
                    }
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown {
                key: KeyCode::Enter | KeyCode::Space,
                ..
            } if ctx.is_focused(self.id) => {
                self.clicked = true;
                EventOutcome::CONSUMED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let (bg, border, text_color, radius) = self.resolve_colors(theme);
        if bg.a > 0 {
            renderer.fill_rounded_rect(self.bounds, radius, bg);
        }
        if border.a > 0 {
            renderer.stroke_rounded_rect(self.bounds, radius, border, 1.0);
        }
        let font = match &self.variant {
            ButtonVariant::Custom(s) => {
                if let Some(sc) = s.font_scale {
                    theme.font_bold().with_scale(sc)
                } else {
                    theme.font_regular()
                }
            }
            ButtonVariant::Primary | ButtonVariant::Danger | ButtonVariant::Success => {
                theme.font_bold()
            }
            _ => theme.font_regular(),
        };
        let text_rect = self.bounds.translate(0, if self.pressed { 1 } else { 0 });
        renderer.draw_text_in_rect(
            text_rect,
            &self.label,
            TextAlign::Center,
            VerticalAlign::Center,
            font,
            text_color,
        );
        if focused && self.enabled {
            draw_focus_ring(renderer, self.bounds, radius, theme);
        }
    }
}

/// Reusable button rendering a transparent PNG icon with an optional text label.
#[derive(Debug, Clone)]
pub struct IconButton {
    id: WidgetId,
    pub icon: Image,
    pub label: Option<String>,
    pub bounds: Rect,
    pub variant: ButtonVariant,
    pub icon_size: u32,
    pub enabled: bool,
    pub selected: bool,
    pub tooltip: Option<String>,
    hovered: bool,
    pressed: bool,
    clicked: bool,
}

impl IconButton {
    pub fn new(icon: Image) -> Self {
        Self {
            id: WidgetId::next(),
            icon,
            label: None,
            bounds: Rect::new(0, 0, 40, 40),
            variant: ButtonVariant::Ghost,
            icon_size: 24,
            enabled: true,
            selected: false,
            tooltip: None,
            hovered: false,
            pressed: false,
            clicked: false,
        }
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn with_variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn with_icon_size(mut self, size: u32) -> Self {
        self.icon_size = size.max(8);
        self
    }

    pub fn with_tooltip(mut self, tip: impl Into<String>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }

    pub fn with_bounds(mut self, bounds: Rect) -> Self {
        self.bounds = bounds;
        self
    }

    pub fn take_clicked(&mut self) -> bool {
        let c = self.clicked;
        self.clicked = false;
        c
    }
}

impl Widget for IconButton {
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
            self.pressed = false;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
                let inside = self.bounds.contains_point(pos);
                let changed = inside != self.hovered;
                self.hovered = inside;
                if inside {
                    if let Some(ref tip) = self.tooltip {
                        ctx.report_tooltip(self.id, pos, tip);
                    }
                    EventOutcome {
                        consumed: false,
                        redraw: changed,
                        cursor: Some(CursorIcon::Pointer),
                    }
                } else if changed {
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
                    self.pressed = true;
                    ctx.request_focus(self.id);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.pressed {
                    self.pressed = false;
                    if self.bounds.contains_point(pos) {
                        self.clicked = true;
                    }
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown {
                key: KeyCode::Enter | KeyCode::Space,
                ..
            } if ctx.is_focused(self.id) => {
                self.clicked = true;
                EventOutcome::CONSUMED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let dummy = Button {
            id: self.id,
            label: String::new(),
            bounds: self.bounds,
            variant: self.variant.clone(),
            enabled: self.enabled,
            selected: self.selected,
            tooltip: None,
            hovered: self.hovered,
            pressed: self.pressed,
            clicked: false,
        };
        let (bg, border, text_color, radius) = dummy.resolve_colors(theme);
        if bg.a > 0 {
            renderer.fill_rounded_rect(self.bounds, radius, bg);
        }
        if border.a > 0 {
            renderer.stroke_rounded_rect(self.bounds, radius, border, 1.0);
        }

        let sz = self
            .icon_size
            .min(self.bounds.width.saturating_sub(8))
            .min(self.bounds.height.saturating_sub(8));
        let y_off = if self.pressed { 1 } else { 0 };
        let prev_op = renderer.opacity();
        if !self.enabled {
            renderer.set_opacity(prev_op * 0.45);
        }
        if let Some(ref lbl) = self.label {
            let font = theme.font_regular();
            let text_sz = measure_text(lbl, font);
            let gap = 6i32;
            let total_w = (sz as i32) + gap + (text_sz.width as i32);
            let start_x = self.bounds.x + ((self.bounds.width as i32 - total_w) / 2).max(6);
            let icon_y = self.bounds.y + (self.bounds.height as i32 - sz as i32) / 2 + y_off;
            renderer.draw_image(
                &self.icon,
                Rect::new(start_x, icon_y, sz, sz),
                ScaleMode::Bilinear,
            );
            let text_rect = Rect::new(
                start_x + sz as i32 + gap,
                self.bounds.y + y_off,
                (self.bounds.right_i32() - (start_x + sz as i32 + gap) - 4).max(0) as u32,
                self.bounds.height,
            );
            renderer.draw_text_in_rect(
                text_rect,
                lbl,
                TextAlign::Left,
                VerticalAlign::Center,
                font,
                text_color,
            );
        } else {
            let ix = self.bounds.x + (self.bounds.width as i32 - sz as i32) / 2;
            let iy = self.bounds.y + (self.bounds.height as i32 - sz as i32) / 2 + y_off;
            renderer.draw_image(&self.icon, Rect::new(ix, iy, sz, sz), ScaleMode::Bilinear);
        }
        renderer.set_opacity(prev_op);

        if focused && self.enabled {
            draw_focus_ring(renderer, self.bounds, radius, theme);
        }
    }
}

/// Visual presentation style for `ToggleButton`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToggleStyle {
    /// Highlighted stateful push button.
    Button,
    /// Modern sliding pill toggle switch with optional label.
    #[default]
    Switch,
}

/// Stateful on/off toggle button or sliding switch.
#[derive(Debug, Clone)]
pub struct ToggleButton {
    id: WidgetId,
    pub label: String,
    pub bounds: Rect,
    pub active: bool,
    pub style: ToggleStyle,
    pub enabled: bool,
    pub tooltip: Option<String>,
    hovered: bool,
    pressed: bool,
    changed: Option<bool>,
}

impl ToggleButton {
    pub fn new(label: impl Into<String>, active: bool) -> Self {
        Self {
            id: WidgetId::next(),
            label: label.into(),
            bounds: Rect::new(0, 0, 140, 30),
            active,
            style: ToggleStyle::Switch,
            enabled: true,
            tooltip: None,
            hovered: false,
            pressed: false,
            changed: None,
        }
    }

    pub fn with_style(mut self, style: ToggleStyle) -> Self {
        self.style = style;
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

    pub fn take_changed(&mut self) -> Option<bool> {
        self.changed.take()
    }
}

impl Widget for ToggleButton {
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
            self.pressed = false;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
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
                    self.pressed = true;
                    ctx.request_focus(self.id);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.pressed {
                    self.pressed = false;
                    if self.bounds.contains_point(pos) {
                        self.active = !self.active;
                        self.changed = Some(self.active);
                    }
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown {
                key: KeyCode::Space | KeyCode::Enter,
                ..
            } if ctx.is_focused(self.id) => {
                self.active = !self.active;
                self.changed = Some(self.active);
                EventOutcome::CONSUMED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        match self.style {
            ToggleStyle::Button => {
                let (bg, border, txt) = if !self.enabled {
                    (theme.surface_alt, theme.border, theme.text_disabled)
                } else if self.active {
                    let c = if self.pressed {
                        theme.accent_pressed
                    } else if self.hovered {
                        theme.accent_hover
                    } else {
                        theme.accent
                    };
                    (c, c.darken(0.1), theme.text_on_accent)
                } else {
                    let c = if self.pressed {
                        theme.surface_pressed
                    } else if self.hovered {
                        theme.surface_hover
                    } else {
                        theme.surface_elevated
                    };
                    (c, theme.border_strong, theme.text_primary)
                };
                renderer.fill_rounded_rect(self.bounds, theme.border_radius, bg);
                renderer.stroke_rounded_rect(self.bounds, theme.border_radius, border, 1.0);
                renderer.draw_text_in_rect(
                    self.bounds,
                    &self.label,
                    TextAlign::Center,
                    VerticalAlign::Center,
                    if self.active {
                        theme.font_bold()
                    } else {
                        theme.font_regular()
                    },
                    txt,
                );
                if focused && self.enabled {
                    draw_focus_ring(renderer, self.bounds, theme.border_radius, theme);
                }
            }
            ToggleStyle::Switch => {
                let track_w = 42u32;
                let track_h = 22u32;
                let track_y = self.bounds.y + (self.bounds.height as i32 - track_h as i32) / 2;
                let track = Rect::new(self.bounds.x, track_y, track_w, track_h);
                let track_bg = if !self.enabled {
                    theme.surface_alt
                } else if self.active {
                    if self.hovered {
                        theme.accent_hover
                    } else {
                        theme.accent
                    }
                } else if self.hovered {
                    theme.border_strong
                } else {
                    theme.border
                };
                renderer.fill_rounded_rect(track, (track_h as f32) * 0.5, track_bg);
                let knob_r = 8.0f32;
                let knob_cx = if self.active {
                    (track.right_i32() as f32) - 11.0
                } else {
                    (track.x as f32) + 11.0
                };
                let knob_cy = (track.y as f32) + (track.height as f32) * 0.5;
                let knob_col = if self.enabled {
                    Color::WHITE
                } else {
                    theme.text_disabled
                };
                renderer.fill_circle(knob_cx, knob_cy, knob_r, knob_col);

                if !self.label.is_empty() {
                    let lbl_rect = Rect::new(
                        track.right_i32() + 10,
                        self.bounds.y,
                        self.bounds.width.saturating_sub(track_w + 10),
                        self.bounds.height,
                    );
                    renderer.draw_text_in_rect(
                        lbl_rect,
                        &self.label,
                        TextAlign::Left,
                        VerticalAlign::Center,
                        theme.font_regular(),
                        if self.enabled {
                            theme.text_primary
                        } else {
                            theme.text_disabled
                        },
                    );
                }
                if focused && self.enabled {
                    draw_focus_ring(renderer, track, (track_h as f32) * 0.5, theme);
                }
            }
        }
    }
}

/// Reusable checkbox widget with crisp vector checkmark.
#[derive(Debug, Clone)]
pub struct Checkbox {
    id: WidgetId,
    pub label: String,
    pub bounds: Rect,
    pub checked: bool,
    pub enabled: bool,
    pub tooltip: Option<String>,
    hovered: bool,
    pressed: bool,
    changed: Option<bool>,
}

impl Checkbox {
    pub fn new(label: impl Into<String>, checked: bool) -> Self {
        Self {
            id: WidgetId::next(),
            label: label.into(),
            bounds: Rect::new(0, 0, 160, 26),
            checked,
            enabled: true,
            tooltip: None,
            hovered: false,
            pressed: false,
            changed: None,
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_tooltip(mut self, tip: impl Into<String>) -> Self {
        self.tooltip = Some(tip.into());
        self
    }

    pub fn take_changed(&mut self) -> Option<bool> {
        self.changed.take()
    }
}

impl Widget for Checkbox {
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
            self.pressed = false;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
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
                    self.pressed = true;
                    ctx.request_focus(self.id);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.pressed {
                    self.pressed = false;
                    if self.bounds.contains_point(pos) {
                        self.checked = !self.checked;
                        self.changed = Some(self.checked);
                    }
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown {
                key: KeyCode::Space | KeyCode::Enter,
                ..
            } if ctx.is_focused(self.id) => {
                self.checked = !self.checked;
                self.changed = Some(self.checked);
                EventOutcome::CONSUMED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let box_sz = 18u32;
        let bx = self.bounds.x;
        let by = self.bounds.y + (self.bounds.height as i32 - box_sz as i32) / 2;
        let box_rect = Rect::new(bx, by, box_sz, box_sz);

        let (fill, border) = if !self.enabled {
            (theme.surface_alt, theme.border)
        } else if self.checked {
            let c = if self.hovered {
                theme.accent_hover
            } else {
                theme.accent
            };
            (c, c)
        } else {
            let b = if self.hovered {
                theme.accent
            } else {
                theme.border_strong
            };
            (theme.input_bg, b)
        };
        renderer.fill_rounded_rect(box_rect, 4.0, fill);
        renderer.stroke_rounded_rect(box_rect, 4.0, border, 1.5);

        if self.checked {
            let check_col = if self.enabled {
                theme.text_on_accent
            } else {
                theme.text_disabled
            };
            let style = LineStyle::solid(check_col, 2.2);
            let p0 = PointF::new(bx as f32 + 4.2, by as f32 + 9.2);
            let p1 = PointF::new(bx as f32 + 7.6, by as f32 + 12.8);
            let p2 = PointF::new(bx as f32 + 13.8, by as f32 + 5.2);
            renderer.draw_line(p0, p1, style);
            renderer.draw_line(p1, p2, style);
        }

        let lbl_rect = Rect::new(
            box_rect.right_i32() + 8,
            self.bounds.y,
            self.bounds.width.saturating_sub(box_sz + 8),
            self.bounds.height,
        );
        renderer.draw_text_in_rect(
            lbl_rect,
            &self.label,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_regular(),
            if self.enabled {
                theme.text_primary
            } else {
                theme.text_disabled
            },
        );
        if focused && self.enabled {
            draw_focus_ring(renderer, box_rect, 4.0, theme);
        }
    }
}

/// Mutually exclusive radio button group supporting horizontal or vertical layout and keyboard navigation.
#[derive(Debug, Clone)]
pub struct RadioGroup {
    id: WidgetId,
    pub options: Vec<String>,
    pub selected: usize,
    pub direction: Direction,
    pub bounds: Rect,
    pub enabled: bool,
    hovered_index: Option<usize>,
    changed: Option<usize>,
}

impl RadioGroup {
    pub fn new(options: Vec<String>, selected: usize) -> Self {
        let sel = if options.is_empty() {
            0
        } else {
            selected.min(options.len() - 1)
        };
        Self {
            id: WidgetId::next(),
            options,
            selected: sel,
            direction: Direction::Vertical,
            bounds: Rect::new(0, 0, 180, 84),
            enabled: true,
            hovered_index: None,
            changed: None,
        }
    }

    pub fn with_direction(mut self, direction: Direction) -> Self {
        self.direction = direction;
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }

    fn item_rects(&self) -> Vec<Rect> {
        let n = self.options.len();
        if n == 0 || self.bounds.is_empty() {
            return Vec::new();
        }
        let mut rects = Vec::with_capacity(n);
        match self.direction {
            Direction::Vertical => {
                let item_h = (self.bounds.height / n as u32).max(24);
                for i in 0..n {
                    rects.push(Rect::new(
                        self.bounds.x,
                        self.bounds.y + (i as i32) * (item_h as i32),
                        self.bounds.width,
                        item_h,
                    ));
                }
            }
            Direction::Horizontal => {
                let item_w = (self.bounds.width / n as u32).max(40);
                for i in 0..n {
                    rects.push(Rect::new(
                        self.bounds.x + (i as i32) * (item_w as i32),
                        self.bounds.y,
                        item_w,
                        self.bounds.height,
                    ));
                }
            }
        }
        rects
    }

    fn hit_item(&self, pos: Point) -> Option<usize> {
        self.item_rects()
            .into_iter()
            .position(|r| r.contains_point(pos))
    }
}

impl Widget for RadioGroup {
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
        self.enabled && !self.options.is_empty()
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome {
        if !self.enabled || self.options.is_empty() {
            self.hovered_index = None;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
                let hit = self.hit_item(pos);
                let diff = hit != self.hovered_index;
                self.hovered_index = hit;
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
                if let Some(idx) = self.hit_item(pos) {
                    ctx.request_focus(self.id);
                    if idx != self.selected {
                        self.selected = idx;
                        self.changed = Some(idx);
                    }
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let len = self.options.len();
                let next = match key {
                    KeyCode::Down | KeyCode::Right => Some((self.selected + 1) % len),
                    KeyCode::Up | KeyCode::Left => Some((self.selected + len - 1) % len),
                    _ => None,
                };
                if let Some(idx) = next {
                    if idx != self.selected {
                        self.selected = idx;
                        self.changed = Some(idx);
                    }
                    EventOutcome::CONSUMED
                } else {
                    EventOutcome::IGNORED
                }
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() || self.options.is_empty() {
            return;
        }
        let rects = self.item_rects();
        for (i, (opt, r)) in self.options.iter().zip(rects.iter()).enumerate() {
            let cx = r.x as f32 + 10.0;
            let cy = r.y as f32 + (r.height as f32) * 0.5;
            let is_sel = i == self.selected;
            let is_hov = self.hovered_index == Some(i);

            let ring_col = if !self.enabled {
                theme.border
            } else if is_sel || is_hov {
                theme.accent
            } else {
                theme.border_strong
            };
            renderer.fill_circle(cx, cy, 8.5, theme.input_bg);
            renderer.stroke_circle(cx, cy, 8.5, ring_col, 1.6);
            if is_sel {
                let dot_col = if self.enabled {
                    theme.accent
                } else {
                    theme.text_disabled
                };
                renderer.fill_circle(cx, cy, 4.5, dot_col);
            }

            let lbl_rect = Rect::new(r.x + 24, r.y, r.width.saturating_sub(24), r.height);
            renderer.draw_text_in_rect(
                lbl_rect,
                opt,
                TextAlign::Left,
                VerticalAlign::Center,
                theme.font_regular(),
                if self.enabled {
                    theme.text_primary
                } else {
                    theme.text_disabled
                },
            );
        }
        if focused && self.enabled {
            draw_focus_ring(renderer, self.bounds, 4.0, theme);
        }
    }
}
