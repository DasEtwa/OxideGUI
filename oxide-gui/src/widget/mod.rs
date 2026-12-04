//! Reusable, configurable, application-agnostic GUI widget suite.
//!
//! Includes buttons, icon buttons, toggle buttons, checkboxes, radio buttons,
//! horizontal/vertical sliders and scrollbars, scrollable containers, labels,
//! single-line and multi-line text inputs, password inputs, dropdown menus,
//! progress bars, tabs, panels, layout containers, tooltips, modal dialogs,
//! context menus, draggable internal windows, and image views.

pub mod buttons;
pub mod containers;
pub mod inputs;
pub mod meter;
pub mod overlays;
pub mod sparkline;
pub mod text;
pub mod window;

use std::sync::atomic::{AtomicU64, Ordering};

use crate::event::{Event, EventOutcome, KeyCode};
use crate::math::{Point, Rect};
use crate::platform::AppControl;
use crate::renderer::Renderer;
use crate::theme::Theme;

pub use buttons::{
    Button, ButtonVariant, Checkbox, IconButton, RadioGroup, ToggleButton, ToggleStyle,
};
pub use containers::{Container, ImageFit, ImageView, Panel, TabBar, TabItem};
pub use inputs::{Label, Orientation, ProgressBar, ScrollContainer, Scrollbar, Slider};
pub use meter::{Meter, MeterEasing, MeterMotion, MeterShape};
pub use overlays::{
    ContextMenu, Dropdown, MenuItem, ModalButton, ModalDialog, TooltipManager, TooltipRequest,
};
pub use sparkline::Sparkline;
pub use text::{PasswordInput, TextArea, TextInput};
pub use window::{InternalWindow, WindowAction, WindowManager};

/// Unique identifier for a widget instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct WidgetId(pub u64);

static NEXT_WIDGET_ID: AtomicU64 = AtomicU64::new(1);

impl WidgetId {
    /// Generates a fresh, process-unique widget identifier.
    pub fn next() -> Self {
        Self(NEXT_WIDGET_ID.fetch_add(1, Ordering::Relaxed))
    }

    pub const fn from_raw(id: u64) -> Self {
        Self(id)
    }
}

/// Interactive visual state flags tracked by widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WidgetState {
    pub enabled: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub selected: bool,
}

impl WidgetState {
    pub const fn normal() -> Self {
        Self {
            enabled: true,
            hovered: false,
            pressed: false,
            focused: false,
            selected: false,
        }
    }
}

/// Abstract clipboard access for text editing widgets (backed by Win32 or in-memory in tests).
pub trait ClipboardProvider {
    fn get_text(&self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

impl ClipboardProvider for AppControl<'_> {
    fn get_text(&self) -> Option<String> {
        self.get_clipboard_text()
    }

    fn set_text(&mut self, text: &str) {
        self.set_clipboard_text(text);
    }
}

/// Simple in-memory clipboard useful for headless testing.
#[derive(Debug, Default)]
pub struct MemoryClipboard {
    pub text: Option<String>,
}

impl ClipboardProvider for MemoryClipboard {
    fn get_text(&self) -> Option<String> {
        self.text.clone()
    }

    fn set_text(&mut self, text: &str) {
        self.text = Some(text.to_string());
    }
}

/// Manages keyboard focus and Tab / Shift+Tab navigation across focusable widgets.
#[derive(Debug, Default, Clone)]
pub struct FocusManager {
    focused: Option<WidgetId>,
    order: Vec<WidgetId>,
}

impl FocusManager {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub const fn focused(&self) -> Option<WidgetId> {
        self.focused
    }

    #[inline]
    pub fn is_focused(&self, id: WidgetId) -> bool {
        self.focused == Some(id)
    }

    #[inline]
    pub fn set_focus(&mut self, id: Option<WidgetId>) {
        self.focused = id;
    }

    #[inline]
    pub fn clear_focus(&mut self) {
        self.focused = None;
    }

    /// Updates the ordered list of currently focusable (enabled & visible) widgets.
    pub fn set_focus_order(&mut self, ids: Vec<WidgetId>) {
        self.order = ids;
        if let Some(cur) = self.focused {
            if !self.order.contains(&cur) && !self.order.is_empty() {
                // Keep focus only if still valid or let caller clear explicitly.
            }
        }
    }

    /// Moves focus forward to the next widget in `order` (wrapping around).
    pub fn focus_next(&mut self) -> Option<WidgetId> {
        if self.order.is_empty() {
            return None;
        }
        let next = match self
            .focused
            .and_then(|id| self.order.iter().position(|&x| x == id))
        {
            Some(idx) => self.order[(idx + 1) % self.order.len()],
            None => self.order[0],
        };
        self.focused = Some(next);
        Some(next)
    }

    /// Moves focus backward to the previous widget in `order` (wrapping around).
    pub fn focus_prev(&mut self) -> Option<WidgetId> {
        if self.order.is_empty() {
            return None;
        }
        let prev = match self
            .focused
            .and_then(|id| self.order.iter().position(|&x| x == id))
        {
            Some(idx) => self.order[(idx + self.order.len() - 1) % self.order.len()],
            None => self.order[self.order.len() - 1],
        };
        self.focused = Some(prev);
        Some(prev)
    }

    /// Handles `Tab` / `Shift+Tab` key-down events. Returns `true` if focus changed.
    pub fn handle_tab_event(&mut self, event: &Event) -> bool {
        if let Event::KeyDown {
            key: KeyCode::Tab,
            modifiers,
            ..
        } = event
        {
            if !self.order.is_empty() {
                if modifiers.shift {
                    self.focus_prev();
                } else {
                    self.focus_next();
                }
                return true;
            }
        }
        false
    }
}

/// Shared interaction context passed during widget event dispatch.
pub struct WidgetContext<'a> {
    pub theme: &'a Theme,
    pub focus: &'a mut FocusManager,
    pub clipboard: Option<&'a mut dyn ClipboardProvider>,
    pub hovered_tooltip: Option<TooltipRequest>,
    pub elapsed_ms: u64,
}

impl<'a> WidgetContext<'a> {
    pub fn new(theme: &'a Theme, focus: &'a mut FocusManager) -> Self {
        Self {
            theme,
            focus,
            clipboard: None,
            hovered_tooltip: None,
            elapsed_ms: 0,
        }
    }

    pub fn with_clipboard(mut self, clipboard: &'a mut dyn ClipboardProvider) -> Self {
        self.clipboard = Some(clipboard);
        self
    }

    pub fn with_elapsed_ms(mut self, elapsed_ms: u64) -> Self {
        self.elapsed_ms = elapsed_ms;
        self
    }

    #[inline]
    pub fn is_focused(&self, id: WidgetId) -> bool {
        self.focus.is_focused(id)
    }

    #[inline]
    pub fn request_focus(&mut self, id: WidgetId) {
        self.focus.set_focus(Some(id));
    }

    #[inline]
    pub fn clipboard_get(&self) -> Option<String> {
        self.clipboard.as_ref().and_then(|c| c.get_text())
    }

    #[inline]
    pub fn clipboard_set(&mut self, text: &str) {
        if let Some(c) = self.clipboard.as_deref_mut() {
            c.set_text(text);
        }
    }

    #[inline]
    pub fn report_tooltip(&mut self, id: WidgetId, anchor: Point, text: &str) {
        if !text.is_empty() {
            self.hovered_tooltip = Some(TooltipRequest {
                widget_id: id,
                anchor,
                text: text.to_string(),
            });
        }
    }
}

/// Common interface implemented by OxideGUI widgets for polymorphic containers and focus routing.
pub trait Widget {
    fn id(&self) -> WidgetId;
    fn bounds(&self) -> Rect;
    fn set_bounds(&mut self, rect: Rect);

    fn is_enabled(&self) -> bool {
        true
    }

    fn is_focusable(&self) -> bool {
        false
    }

    fn handle_event(&mut self, event: &Event, ctx: &mut WidgetContext<'_>) -> EventOutcome;

    fn render(&self, renderer: &mut Renderer<'_>, theme: &Theme, focused: bool);
}

/// Helper to draw a standard accessible keyboard focus outline around a widget.
pub(crate) fn draw_focus_ring(renderer: &mut Renderer<'_>, rect: Rect, radius: f32, theme: &Theme) {
    let ring = rect.inflate(2);
    renderer.stroke_rounded_rect(ring, radius + 2.0, theme.border_focused, 2.0);
}
