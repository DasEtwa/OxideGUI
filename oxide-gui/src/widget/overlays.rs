//! Overlay & popup widgets: `Dropdown`, `TooltipManager`, `ContextMenu`, and `ModalDialog`.

use crate::color::Color;
use crate::event::{CursorIcon, Event, EventOutcome, KeyCode, MouseButton};
use crate::font::{measure_text, TextAlign, VerticalAlign};
use crate::math::{Point, Rect, Size};
use crate::renderer::{Renderer, ShadowStyle};
use crate::theme::Theme;
use crate::widget::buttons::{Button, ButtonVariant};
use crate::widget::{draw_focus_ring, Widget, WidgetContext, WidgetId};

/// Reusable dropdown select widget with overlay popup rendering and keyboard navigation.
///
/// Call `render(...)` during the regular layout pass to draw the closed trigger box,
/// and `render_popup(...)` during the overlay pass so the dropdown list renders above sibling panels.
#[derive(Debug, Clone)]
pub struct Dropdown {
    id: WidgetId,
    pub options: Vec<String>,
    pub selected: usize,
    pub bounds: Rect,
    pub enabled: bool,
    pub open: bool,
    pub max_visible_items: usize,
    hovered_trigger: bool,
    hovered_item: Option<usize>,
    changed: Option<usize>,
}

impl Dropdown {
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
            bounds: Rect::new(0, 0, 180, 32),
            enabled: true,
            open: false,
            max_visible_items: 8,
            hovered_trigger: false,
            hovered_item: None,
            changed: None,
        }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn selected_label(&self) -> &str {
        self.options
            .get(self.selected)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }

    pub fn popup_rect(&self, viewport: Size) -> Rect {
        let item_h = 28u32;
        let visible = self.options.len().min(self.max_visible_items).max(1) as u32;
        let h = visible * item_h + 6;
        let mut y = self.bounds.bottom_i32() + 2;
        if y + (h as i32) > viewport.height as i32 && self.bounds.y >= (h as i32) + 4 {
            y = self.bounds.y - (h as i32) - 2;
        }
        Rect::new(self.bounds.x, y, self.bounds.width.max(120), h)
    }

    /// Handles popup overlay events before regular widgets when `self.open` is true.
    pub fn handle_popup_event(
        &mut self,
        event: &Event,
        ctx: &mut WidgetContext<'_>,
        viewport: Size,
    ) -> EventOutcome {
        if !self.open {
            return EventOutcome::IGNORED;
        }
        let popup = self.popup_rect(viewport);
        let item_h = 28i32;
        match *event {
            Event::MouseMove { pos, .. } => {
                if popup.contains_point(pos) {
                    let idx = ((pos.y - popup.y - 3) / item_h).max(0) as usize;
                    let hit = if idx < self.options.len() {
                        Some(idx)
                    } else {
                        None
                    };
                    let diff = hit != self.hovered_item;
                    self.hovered_item = hit;
                    return EventOutcome {
                        consumed: true,
                        redraw: diff,
                        cursor: Some(CursorIcon::Pointer),
                    };
                }
                self.hovered_item = None;
                EventOutcome::IGNORED
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if popup.contains_point(pos) {
                    let idx = ((pos.y - popup.y - 3) / item_h).max(0) as usize;
                    if idx < self.options.len() {
                        if idx != self.selected {
                            self.selected = idx;
                            self.changed = Some(idx);
                        }
                        self.open = false;
                        return EventOutcome::CONSUMED;
                    }
                }
                if self.bounds.contains_point(pos) {
                    self.open = false;
                    return EventOutcome::CONSUMED;
                }
                // Click outside closes dropdown cleanly.
                self.open = false;
                EventOutcome::REDRAW
            }
            Event::KeyDown { key, .. } => match key {
                KeyCode::Escape => {
                    self.open = false;
                    EventOutcome::CONSUMED
                }
                KeyCode::Down => {
                    if !self.options.is_empty() {
                        let next = self.hovered_item.unwrap_or(self.selected).saturating_add(1)
                            % self.options.len();
                        self.hovered_item = Some(next);
                        ctx.request_focus(self.id);
                    }
                    EventOutcome::CONSUMED
                }
                KeyCode::Up => {
                    if !self.options.is_empty() {
                        let len = self.options.len();
                        let cur = self.hovered_item.unwrap_or(self.selected);
                        self.hovered_item = Some((cur + len - 1) % len);
                    }
                    EventOutcome::CONSUMED
                }
                KeyCode::Enter | KeyCode::Space => {
                    if let Some(idx) = self.hovered_item {
                        if idx < self.options.len() && idx != self.selected {
                            self.selected = idx;
                            self.changed = Some(idx);
                        }
                    }
                    self.open = false;
                    EventOutcome::CONSUMED
                }
                _ => EventOutcome::IGNORED,
            },
            _ => EventOutcome::IGNORED,
        }
    }

    /// Renders the floating dropdown menu list on top of everything else when open.
    pub fn render_popup(&self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        if !self.open || self.options.is_empty() {
            return;
        }
        let popup = self.popup_rect(viewport);
        if theme.enable_shadows {
            renderer.draw_shadow(
                popup,
                theme.border_radius,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 6,
                    blur: 14.0,
                    spread: 0.0,
                    color: theme.shadow_color,
                    cutout_interior: true,
                },
            );
        }
        renderer.fill_rounded_rect(popup, theme.border_radius, theme.surface_elevated);
        renderer.stroke_rounded_rect(popup, theme.border_radius, theme.border_strong, 1.0);

        let item_h = 28i32;
        renderer.with_clip(popup, |r| {
            for (i, opt) in self.options.iter().take(self.max_visible_items).enumerate() {
                let row = Rect::new(
                    popup.x + 3,
                    popup.y + 3 + (i as i32) * item_h,
                    popup.width.saturating_sub(6),
                    item_h as u32,
                );
                let is_sel = i == self.selected;
                let is_hov = self.hovered_item == Some(i);
                if is_hov {
                    r.fill_rounded_rect(row, 4.0, theme.accent);
                } else if is_sel {
                    r.fill_rounded_rect(row, 4.0, theme.selection_bg);
                }
                let txt_col = if is_hov {
                    theme.text_on_accent
                } else {
                    theme.text_primary
                };
                let label_rect =
                    Rect::new(row.x + 8, row.y, row.width.saturating_sub(24), row.height);
                r.draw_text_in_rect(
                    label_rect,
                    opt,
                    TextAlign::Left,
                    VerticalAlign::Center,
                    if is_sel {
                        theme.font_bold()
                    } else {
                        theme.font_regular()
                    },
                    txt_col,
                );
                if is_sel {
                    let chk_rect = Rect::new(row.right_i32() - 20, row.y, 16, row.height);
                    r.draw_text_in_rect(
                        chk_rect,
                        "\u{2713}",
                        TextAlign::Center,
                        VerticalAlign::Center,
                        theme.font_bold(),
                        txt_col,
                    );
                }
            }
        });
    }
}

impl Widget for Dropdown {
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
            self.open = false;
            self.hovered_trigger = false;
            return EventOutcome::IGNORED;
        }
        match *event {
            Event::MouseMove { pos, .. } => {
                let inside = self.bounds.contains_point(pos);
                let diff = inside != self.hovered_trigger;
                self.hovered_trigger = inside;
                if inside {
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
                    ctx.request_focus(self.id);
                    self.open = !self.open;
                    self.hovered_item = Some(self.selected);
                    EventOutcome::CONSUMED.with_cursor(CursorIcon::Pointer)
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::KeyDown {
                key: KeyCode::Enter | KeyCode::Space,
                ..
            } if ctx.is_focused(self.id) => {
                self.open = !self.open;
                self.hovered_item = Some(self.selected);
                EventOutcome::CONSUMED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool) {
        if self.bounds.is_empty() {
            return;
        }
        let bg = if !self.enabled {
            theme.surface_alt
        } else if self.hovered_trigger || self.open {
            theme.surface_hover
        } else {
            theme.input_bg
        };
        let border = if !self.enabled {
            theme.border
        } else if self.open || focused {
            theme.border_focused
        } else {
            theme.border_strong
        };
        renderer.fill_rounded_rect(self.bounds, theme.border_radius, bg);
        renderer.stroke_rounded_rect(
            self.bounds,
            theme.border_radius,
            border,
            if self.open || focused { 1.5 } else { 1.0 },
        );

        let text_r = Rect::new(
            self.bounds.x + 10,
            self.bounds.y,
            self.bounds.width.saturating_sub(32),
            self.bounds.height,
        );
        renderer.draw_text_in_rect(
            text_r,
            self.selected_label(),
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_regular(),
            if self.enabled {
                theme.text_primary
            } else {
                theme.text_disabled
            },
        );
        let arrow_r = Rect::new(
            self.bounds.right_i32() - 24,
            self.bounds.y,
            20,
            self.bounds.height,
        );
        renderer.draw_text_in_rect(
            arrow_r,
            if self.open { "\u{25B2}" } else { "\u{25BC}" },
            TextAlign::Center,
            VerticalAlign::Center,
            theme.font_small(),
            if self.enabled {
                theme.text_secondary
            } else {
                theme.text_disabled
            },
        );
        if focused && self.enabled && !self.open {
            draw_focus_ring(renderer, self.bounds, theme.border_radius, theme);
        }
    }
}

/// Hover tooltip request reported by a widget during mouse movement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooltipRequest {
    pub widget_id: WidgetId,
    pub anchor: Point,
    pub text: String,
}

/// Manages hover tooltip delay, visibility, screen clamping, and rendering.
#[derive(Debug, Clone)]
pub struct TooltipManager {
    active_widget: Option<WidgetId>,
    anchor: Point,
    text: String,
    hover_start_ms: u64,
    last_elapsed_ms: u64,
    pub delay_ms: u64,
    visible: bool,
}

impl Default for TooltipManager {
    fn default() -> Self {
        Self {
            active_widget: None,
            anchor: Point::ZERO,
            text: String::new(),
            hover_start_ms: 0,
            last_elapsed_ms: 0,
            delay_ms: 350,
            visible: false,
        }
    }
}

impl TooltipManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_visible(&self) -> bool {
        self.visible && !self.text.is_empty()
    }

    pub fn update_hover(&mut self, request: Option<TooltipRequest>, elapsed_ms: u64) -> bool {
        self.last_elapsed_ms = elapsed_ms;
        match request {
            Some(req) => {
                let was_visible = self.visible;
                if self.active_widget != Some(req.widget_id) {
                    self.active_widget = Some(req.widget_id);
                    self.hover_start_ms = elapsed_ms;
                    self.visible = self.delay_ms == 0;
                }
                self.anchor = req.anchor;
                self.text = req.text;
                // Switching targets can hide an already-painted tooltip until the new delay expires.
                was_visible || self.visible
            }
            None => {
                let was = self.visible;
                self.active_widget = None;
                self.text.clear();
                self.visible = false;
                was
            }
        }
    }

    pub fn tick(&mut self, elapsed_ms: u64) -> bool {
        self.last_elapsed_ms = elapsed_ms;
        if self.active_widget.is_some()
            && !self.visible
            && elapsed_ms.saturating_sub(self.hover_start_ms) >= self.delay_ms
        {
            self.visible = true;
            return true;
        }
        false
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.active_widget = None;
    }

    pub fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        if !self.is_visible() {
            return;
        }
        let font = theme.font_small();
        let text_sz = measure_text(&self.text, font);
        let pad_x = 10u32;
        let pad_y = 6u32;
        let w = text_sz.width + pad_x * 2;
        let h = text_sz.height + pad_y * 2;

        let mut x = self.anchor.x + 12;
        let mut y = self.anchor.y + 18;
        if x + (w as i32) > viewport.width as i32 - 6 {
            x = (viewport.width as i32 - (w as i32) - 6).max(4);
        }
        if y + (h as i32) > viewport.height as i32 - 6 {
            y = (self.anchor.y - (h as i32) - 8).max(4);
        }
        let rect = Rect::new(x, y, w, h);

        if theme.enable_shadows {
            renderer.draw_shadow(
                rect,
                5.0,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 4,
                    blur: 10.0,
                    spread: 0.0,
                    color: theme.shadow_color,
                    cutout_interior: true,
                },
            );
        }
        renderer.fill_rounded_rect(rect, 5.0, theme.tooltip_bg);
        renderer.stroke_rounded_rect(rect, 5.0, theme.border_strong, 1.0);
        renderer.draw_text_in_rect(
            rect,
            &self.text,
            TextAlign::Center,
            VerticalAlign::Center,
            font,
            theme.tooltip_text,
        );
    }
}

/// Entry inside a `ContextMenu`.
#[derive(Debug, Clone)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub shortcut: Option<String>,
    pub enabled: bool,
    pub checked: bool,
    pub is_separator: bool,
}

impl MenuItem {
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            shortcut: None,
            enabled: true,
            checked: false,
            is_separator: false,
        }
    }

    pub fn separator() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            shortcut: None,
            enabled: false,
            checked: false,
            is_separator: true,
        }
    }

    pub fn with_shortcut(mut self, sc: impl Into<String>) -> Self {
        self.shortcut = Some(sc.into());
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

/// Floating context menu popup supporting hover selection, checkmarks, shortcuts,
/// separators, screen-edge clamping, and click-outside dismissal.
#[derive(Debug, Clone, Default)]
pub struct ContextMenu {
    pub open: bool,
    pub anchor: Point,
    pub items: Vec<MenuItem>,
    hovered: Option<usize>,
    selected_id: Option<String>,
}

impl ContextMenu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn show(&mut self, anchor: Point, items: Vec<MenuItem>) {
        self.anchor = anchor;
        self.items = items;
        self.hovered = None;
        self.selected_id = None;
        self.open = !self.items.is_empty();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.hovered = None;
    }

    pub fn take_selected(&mut self) -> Option<String> {
        self.selected_id.take()
    }

    fn compute_rect(&self, theme: &Theme, viewport: Size) -> Rect {
        let font = theme.font_regular();
        let mut max_w = 170u32;
        let mut h = 8u32;
        for item in &self.items {
            if item.is_separator {
                h += 9;
            } else {
                h += 28;
                let lw = measure_text(&item.label, font).width;
                let sw = item
                    .shortcut
                    .as_deref()
                    .map(|s| measure_text(s, theme.font_small()).width + 20)
                    .unwrap_or(0);
                max_w = max_w.max(lw + sw + 44);
            }
        }
        let mut x = self.anchor.x;
        let mut y = self.anchor.y;
        if x + (max_w as i32) > viewport.width as i32 - 6 {
            x = (viewport.width as i32 - (max_w as i32) - 6).max(4);
        }
        if y + (h as i32) > viewport.height as i32 - 6 {
            y = (viewport.height as i32 - (h as i32) - 6).max(4);
        }
        Rect::new(x, y, max_w, h)
    }

    fn item_rects(&self, menu_rect: Rect) -> Vec<Rect> {
        let mut out = Vec::with_capacity(self.items.len());
        let mut y = menu_rect.y + 4;
        for item in &self.items {
            let h = if item.is_separator { 9 } else { 28 };
            out.push(Rect::new(
                menu_rect.x + 4,
                y,
                menu_rect.width.saturating_sub(8),
                h,
            ));
            y += h as i32;
        }
        out
    }

    pub fn handle_event(&mut self, event: &Event, theme: &Theme, viewport: Size) -> EventOutcome {
        if !self.open {
            return EventOutcome::IGNORED;
        }
        let rect = self.compute_rect(theme, viewport);
        let rects = self.item_rects(rect);
        match *event {
            Event::MouseMove { pos, .. } => {
                let hit = rects
                    .iter()
                    .enumerate()
                    .find(|&(i, r)| {
                        !self.items[i].is_separator
                            && self.items[i].enabled
                            && r.contains_point(pos)
                    })
                    .map(|(i, _)| i);
                let diff = hit != self.hovered;
                self.hovered = hit;
                if rect.contains_point(pos) {
                    EventOutcome {
                        consumed: true,
                        redraw: diff,
                        cursor: Some(if hit.is_some() {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Default
                        }),
                    }
                } else if diff {
                    EventOutcome::REDRAW
                } else {
                    EventOutcome::IGNORED
                }
            }
            Event::MouseDown { pos, button, .. } => {
                if rect.contains_point(pos) && button == MouseButton::Left {
                    if let Some((i, _)) = rects.iter().enumerate().find(|&(i, r)| {
                        !self.items[i].is_separator
                            && self.items[i].enabled
                            && r.contains_point(pos)
                    }) {
                        self.selected_id = Some(self.items[i].id.clone());
                        self.close();
                    }
                    EventOutcome::CONSUMED
                } else {
                    self.close();
                    EventOutcome::REDRAW
                }
            }
            Event::KeyDown {
                key: KeyCode::Escape,
                ..
            } => {
                self.close();
                EventOutcome::CONSUMED
            }
            _ => EventOutcome::IGNORED,
        }
    }

    pub fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        if !self.open || self.items.is_empty() {
            return;
        }
        let rect = self.compute_rect(theme, viewport);
        if theme.enable_shadows {
            renderer.draw_shadow(
                rect,
                theme.border_radius,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 8,
                    blur: 18.0,
                    spread: 0.0,
                    color: theme.shadow_color,
                    cutout_interior: true,
                },
            );
        }
        renderer.fill_rounded_rect(rect, theme.border_radius, theme.surface_elevated);
        renderer.stroke_rounded_rect(rect, theme.border_radius, theme.border_strong, 1.0);

        let rects = self.item_rects(rect);
        for (i, (item, r)) in self.items.iter().zip(rects.iter()).enumerate() {
            if item.is_separator {
                renderer.fill_rect(
                    Rect::new(r.x + 6, r.y + 4, r.width.saturating_sub(12), 1),
                    theme.border,
                );
                continue;
            }
            let is_hov = self.hovered == Some(i) && item.enabled;
            if is_hov {
                renderer.fill_rounded_rect(*r, 4.0, theme.accent);
            }
            let col = if !item.enabled {
                theme.text_disabled
            } else if is_hov {
                theme.text_on_accent
            } else {
                theme.text_primary
            };
            if item.checked {
                renderer.draw_text_in_rect(
                    Rect::new(r.x + 4, r.y, 16, r.height),
                    "\u{2713}",
                    TextAlign::Center,
                    VerticalAlign::Center,
                    theme.font_bold(),
                    col,
                );
            }
            renderer.draw_text_in_rect(
                Rect::new(r.x + 22, r.y, r.width.saturating_sub(28), r.height),
                &item.label,
                TextAlign::Left,
                VerticalAlign::Center,
                theme.font_regular(),
                col,
            );
            if let Some(ref sc) = item.shortcut {
                let sc_col = if is_hov {
                    theme.text_on_accent
                } else {
                    theme.text_secondary
                };
                renderer.draw_text_in_rect(
                    Rect::new(r.x + 8, r.y, r.width.saturating_sub(16), r.height),
                    sc,
                    TextAlign::Right,
                    VerticalAlign::Center,
                    theme.font_small(),
                    sc_col,
                );
            }
        }
    }
}

/// Action button specification for `ModalDialog`.
#[derive(Debug, Clone)]
pub struct ModalButton {
    pub id: String,
    pub label: String,
    pub variant: ButtonVariant,
}

impl ModalButton {
    pub fn new(id: impl Into<String>, label: impl Into<String>, variant: ButtonVariant) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant,
        }
    }
}

/// Centered modal dialog with dimmed backdrop that intercepts all underlying input
/// until confirmed or dismissed.
#[derive(Debug, Clone)]
pub struct ModalDialog {
    pub open: bool,
    pub title: String,
    pub message: String,
    pub width: u32,
    buttons: Vec<(String, Button)>,
    result: Option<String>,
    focused_btn: usize,
}

impl Default for ModalDialog {
    fn default() -> Self {
        Self {
            open: false,
            title: String::new(),
            message: String::new(),
            width: 420,
            buttons: Vec::new(),
            result: None,
            focused_btn: 0,
        }
    }
}

impl ModalDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn show(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        buttons: Vec<ModalButton>,
    ) {
        self.title = title.into();
        self.message = message.into();
        self.buttons = buttons
            .into_iter()
            .map(|b| (b.id, Button::new(b.label).with_variant(b.variant)))
            .collect();
        self.focused_btn = 0;
        self.result = None;
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn take_result(&mut self) -> Option<String> {
        self.result.take()
    }

    fn dialog_rect(&self, viewport: Size) -> Rect {
        let w = self.width.min(viewport.width.saturating_sub(40)).max(260);
        let h = 196u32.min(viewport.height.saturating_sub(40)).max(140);
        Rect::new(
            ((viewport.width as i32) - (w as i32)) / 2,
            ((viewport.height as i32) - (h as i32)) / 2,
            w,
            h,
        )
    }

    fn layout_buttons(&mut self, dialog: Rect) {
        let btn_w = 104u32;
        let btn_h = 34u32;
        let gap = 10i32;
        let mut x = dialog.right_i32() - 16;
        let y = dialog.bottom_i32() - btn_h as i32 - 14;
        for (_, btn) in self.buttons.iter_mut().rev() {
            x -= btn_w as i32;
            btn.set_bounds(Rect::new(x, y, btn_w, btn_h));
            x -= gap;
        }
    }

    /// Processes events while modal is open (consumes all events to block underlying UI).
    pub fn handle_event(
        &mut self,
        event: &Event,
        ctx: &mut WidgetContext<'_>,
        viewport: Size,
    ) -> EventOutcome {
        if !self.open {
            return EventOutcome::IGNORED;
        }
        let dialog = self.dialog_rect(viewport);
        self.layout_buttons(dialog);

        match event {
            Event::KeyDown {
                key: KeyCode::Escape,
                ..
            } => {
                self.result = Some(String::from("cancel"));
                self.open = false;
                return EventOutcome::CONSUMED;
            }
            Event::KeyDown {
                key: KeyCode::Tab,
                modifiers,
                ..
            } if !self.buttons.is_empty() => {
                let len = self.buttons.len();
                self.focused_btn = if modifiers.shift {
                    (self.focused_btn + len - 1) % len
                } else {
                    (self.focused_btn + 1) % len
                };
                return EventOutcome::CONSUMED;
            }
            Event::KeyDown {
                key: KeyCode::Enter | KeyCode::Space,
                ..
            } if !self.buttons.is_empty() => {
                let id = self.buttons[self.focused_btn.min(self.buttons.len() - 1)]
                    .0
                    .clone();
                self.result = Some(id);
                self.open = false;
                return EventOutcome::CONSUMED;
            }
            _ => {}
        }

        let mut cursor = None;
        for (id, btn) in &mut self.buttons {
            let res = btn.handle_event(event, ctx);
            if res.cursor.is_some() {
                cursor = res.cursor;
            }
            if btn.take_clicked() {
                self.result = Some(id.clone());
                self.open = false;
                return EventOutcome::CONSUMED;
            }
        }
        // Modal consumes all pointer/key events so nothing underneath reacts.
        match event {
            Event::MouseMove { .. }
            | Event::MouseDown { .. }
            | Event::MouseUp { .. }
            | Event::MouseWheel { .. }
            | Event::KeyDown { .. }
            | Event::KeyUp { .. }
            | Event::CharInput { .. } => EventOutcome {
                consumed: true,
                redraw: true,
                cursor,
            },
            _ => EventOutcome::IGNORED,
        }
    }

    pub fn render(&mut self, renderer: &mut Renderer<'_>, theme: &Theme, viewport: Size) {
        if !self.open {
            return;
        }
        let full = Rect::new(0, 0, viewport.width, viewport.height);
        renderer.fill_rect(full, theme.backdrop_dim);

        let dialog = self.dialog_rect(viewport);
        self.layout_buttons(dialog);

        if theme.enable_shadows {
            renderer.draw_shadow(
                dialog,
                theme.border_radius + 2.0,
                ShadowStyle {
                    offset_x: 0,
                    offset_y: 12,
                    blur: 28.0,
                    spread: 0.0,
                    color: Color::rgba(0, 0, 0, 160),
                    cutout_interior: true,
                },
            );
        }

        renderer.fill_rounded_rect(dialog, theme.border_radius + 2.0, theme.surface);
        renderer.stroke_rounded_rect(dialog, theme.border_radius + 2.0, theme.border_strong, 1.2);

        // Header bar
        let hdr = Rect::new(dialog.x, dialog.y, dialog.width, 40);
        renderer.fill_rounded_rect(hdr, theme.border_radius + 2.0, theme.surface_elevated);
        renderer.fill_rect(
            Rect::new(
                dialog.x + 1,
                hdr.bottom_i32() - 1,
                dialog.width.saturating_sub(2),
                1,
            ),
            theme.border,
        );
        renderer.draw_text_in_rect(
            Rect::new(hdr.x + 16, hdr.y, hdr.width.saturating_sub(32), hdr.height),
            &self.title,
            TextAlign::Left,
            VerticalAlign::Center,
            theme.font_bold(),
            theme.text_primary,
        );

        // Wrapped message body
        let body = Rect::new(
            dialog.x + 18,
            hdr.bottom_i32() + 14,
            dialog.width.saturating_sub(36),
            dialog.height.saturating_sub(110),
        );
        renderer.draw_text_wrapped(
            body,
            &self.message,
            theme.font_regular(),
            theme.text_secondary,
        );

        for (i, (_, btn)) in self.buttons.iter().enumerate() {
            btn.render(renderer, theme, i == self.focused_btn);
        }
    }
}
